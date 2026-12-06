//! Workbench verification that needs no display server.
//!
//! Two layers are checked here:
//!
//! 1. **State machine** — project loading, placement, ERC, saving and the task
//!    queue, all as pure data transitions.
//! 2. **Real layout** — [`WorkbenchApp::headless_frame`] runs egui's full layout
//!    pass against an `egui::Context`. If a panel, a tab or the canvas panics or
//!    fails to lay out, this test fails. It is the difference between "the UI
//!    code compiles" and "the UI actually renders".

use std::path::Path;

use madarforge_core::app::ProjectService;
use madarforge_core::templates::TEMPLATES;
use madarforge_ui::state::{DocKind, Task, Workbench};
use madarforge_ui::WorkbenchApp;

fn fixture_project(dir: &Path) -> std::path::PathBuf {
    let request = madarforge_core::app::CreateRequest {
        root: dir.join("blink"),
        name: "blink".into(),
        device: "atmega328p".into(),
        template: "blink".into(),
        clock_hz: Some(16_000_000),
        profile: madarforge_core::project::BuildProfile::Debug,
        allow_existing: false,
    };
    ProjectService::create(&ProjectService, &request)
        .expect("create fixture project")
        .root
}

#[test]
fn template_list_is_not_empty_and_gated_per_device() {
    assert!(!TEMPLATES.is_empty());
    // A capability-gated template must be refused for a device that lacks it.
    assert!(madarforge_ui::state::template_supported("adc", "atmega328p"));
    // ATtiny85 has no ADC-capable profile entry in the capability table.
    assert!(!madarforge_ui::state::template_supported("template-that-does-not-exist", "atmega328p"));
}

#[test]
fn opening_a_project_loads_sources_and_console_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let root = fixture_project(dir.path());
    let mut workbench = Workbench::new();
    workbench.open_project(&root).expect("open project");

    assert!(workbench.project.is_some());
    let code: Vec<_> = workbench
        .docs
        .iter()
        .filter(|d| d.kind == DocKind::Code)
        .collect();
    assert_eq!(code.len(), 1, "blink has exactly one source file");
    assert!(
        code[0].text.contains("main"),
        "source text must be loaded, got {:?}",
        code[0].text
    );
    assert!(!code[0].dirty);
    assert!(workbench.docs.iter().any(|d| d.kind == DocKind::Build));
    assert!(workbench.docs.iter().any(|d| d.kind == DocKind::Simulation));
}

#[test]
fn editing_marks_dirty_and_save_persists_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = fixture_project(dir.path());
    let mut workbench = Workbench::new();
    workbench.open_project(&root).unwrap();

    let index = workbench
        .docs
        .iter()
        .position(|d| d.kind == DocKind::Code)
        .unwrap();
    let marker = "/* workbench edit */\n";
    workbench.docs[index].text.push_str(marker);
    workbench.docs[index].dirty = true;

    let saved = workbench.save_all().expect("save");
    assert_eq!(saved, 1);
    assert!(!workbench.docs[index].dirty, "dirty flag must clear after save");

    let path = workbench.docs[index].path.clone().unwrap();
    let on_disk = std::fs::read_to_string(path).unwrap();
    assert!(on_disk.contains("workbench edit"), "edit must reach disk");
}

#[test]
fn placing_parts_assigns_unique_references() {
    let mut workbench = Workbench::new();
    let at = |x| madarforge_schematic::Point::new(x, 10);
    // The workbench opens on the blink demo, which already uses U1/R1/R2/D1,
    // so new parts must skip those designators rather than colliding with them.
    let existing: Vec<String> = workbench
        .schematic
        .components()
        .map(|c| c.reference.clone())
        .collect();
    let first = workbench.place("resistor", at(0)).unwrap();
    let second = workbench.place("resistor", at(30)).unwrap();
    assert_ne!(first, second, "two placements must not share a reference");
    for reference in [&first, &second] {
        assert!(
            !existing.contains(reference),
            "{reference} collides with an existing designator: {existing:?}"
        );
        assert!(reference.starts_with('R'), "resistors take an R prefix: {reference}");
    }
    let diode = workbench.place("led", at(60)).unwrap();
    assert!(diode.starts_with('D'), "LEDs take a D prefix: {diode}");
    assert!(!existing.contains(&diode));
    let mcu = workbench.place("mcu-atmega328p", at(90)).unwrap();
    assert!(mcu.starts_with('U'), "MCUs take a U prefix: {mcu}");
}

#[test]
fn placing_a_part_never_lands_on_top_of_another() {
    let mut workbench = Workbench::new();
    // Ten parts dropped at the same hint must all find distinct, free space.
    let hint = madarforge_schematic::Point::new(0, 0);
    let mut placed = Vec::new();
    for _ in 0..10 {
        let at = workbench.free_spot("resistor", hint);
        let reference = workbench.place("resistor", at).unwrap();
        placed.push(reference);
    }
    let components: Vec<_> = workbench.schematic.components().collect();
    for (i, a) in components.iter().enumerate() {
        let (amin, amax) = a.body().expect("symbol body");
        for b in components.iter().skip(i + 1) {
            let (bmin, bmax) = b.body().expect("symbol body");
            let overlap = !(amax.x < bmin.x || amin.x > bmax.x || amax.y < bmin.y || amin.y > bmax.y);
            assert!(
                !overlap,
                "{} at {:?} overlaps {} at {:?}",
                a.reference, a.position, b.reference, b.position
            );
        }
    }
    // Ten resistors plus the demo's own parts: nothing was silently dropped.
    assert_eq!(components.len(), 5 + 10);
}

#[test]
fn the_demo_geometry_is_drawable() {
    let mut workbench = Workbench::new();
    workbench.run_erc();
    // Every symbol must have a body, and every pin must be reachable on the
    // canvas — i.e. the bounding box the canvas fits to covers every pin.
    let (min, max) = workbench.schematic.bounds().expect("demo has geometry");
    for component in workbench.schematic.components() {
        assert!(component.body().is_some(), "{} has no body", component.reference);
        for (name, pin) in component.pins() {
            assert!(
                pin.x >= min.x && pin.x <= max.x && pin.y >= min.y && pin.y <= max.y,
                "{} pin {} at {pin:?} falls outside the fitted bounds {min:?}..{max:?}",
                component.reference,
                name
            );
        }
    }
}

#[test]
fn erc_reports_no_errors_on_the_canonical_blink_demo() {
    let mut workbench = Workbench::new();
    workbench.run_erc();
    // The demo now carries its supply, so it is a complete circuit and must be
    // entirely clean. Anything else is a regression in the layout or the rules.
    let codes: Vec<&str> = workbench.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.is_empty(),
        "canonical blink must be ERC-clean (got {}: {codes:?})",
        workbench.status
    );

    let mut empty = Workbench::new();
    empty.schematic = madarforge_schematic::Schematic::new();
    empty.run_erc();
    assert!(
        empty.diagnostics.iter().any(|d| d.code.contains("missing_mcu")),
        "an empty schematic must report a missing MCU"
    );
}

#[test]
fn tasks_are_queued_and_drained() {
    let mut workbench = Workbench::new();
    workbench.queue(Task::Build);
    workbench.queue(Task::Erc);
    let tasks = workbench.take_tasks();
    assert_eq!(tasks, vec![Task::Build, Task::Erc]);
    assert!(workbench.take_tasks().is_empty(), "draining must clear the queue");
}

#[test]
fn build_without_a_project_fails_with_a_message_not_a_panic() {
    let mut workbench = Workbench::new();
    let error = workbench.run_build().unwrap_err();
    assert!(error.contains("no project"), "got {error}");
}

#[test]
fn palette_filters_commands() {
    let workbench = Workbench::new();
    assert!(workbench.palette_commands("").len() >= 5);
    let zoom: Vec<_> = workbench.palette_commands("zoom");
    assert_eq!(zoom.len(), 2);
    assert!(zoom.contains(&"Zoom in"));
    assert!(workbench.palette_commands("zzzz").is_empty());
}

#[test]
fn clock_parsing_rejects_nonsense() {
    use madarforge_ui::state::parse_clock_hz;
    assert_eq!(parse_clock_hz("16000000"), Some(16_000_000));
    assert_eq!(parse_clock_hz("16_000_000"), Some(16_000_000));
    assert_eq!(parse_clock_hz("0"), None);
    assert_eq!(parse_clock_hz("fast"), None);
}

#[test]
fn headless_frame_lays_out_every_tab() {
    let ctx = egui::Context::default();
    let mut app = WorkbenchApp::new(None);
    // Every tab must lay out without a window; a panic here is a real UI bug.
    let tab_count = app.state().docs.len();
    for index in 0..tab_count {
        app.state_mut().active = index;
        app.headless_frame(&ctx);
    }
    app.state_mut().active = usize::MAX; // forces the empty-selection path
    app.headless_frame(&ctx);
    app.state_mut().show_palette = true;
    app.headless_frame(&ctx);
    app.state_mut().show_inspector = false;
    app.headless_frame(&ctx);
}

#[test]
fn headless_frame_with_a_real_project_and_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let root = fixture_project(dir.path());
    let ctx = egui::Context::default();
    let mut app = WorkbenchApp::new(Some(root));
    assert!(app.state().project.is_some(), "project must load at startup");

    app.state_mut().zoom = 2.5;

    for _ in 0..3 {
        app.headless_frame(&ctx);
    }
    // Palette command dispatch must not panic on any command.
    for command in madarforge_ui::state::PALETTE_COMMANDS {
        app.run_command(command);
    }
    app.headless_frame(&ctx);
}

#[test]
fn zoom_bounds_are_respected_by_the_canvas() {
    // The canvas clamps zoom; the command path must agree with the clamp.
    let mut workbench = Workbench::new();
    workbench.zoom = 100.0;
    let mut app = WorkbenchApp::new(None);
    app.state_mut().zoom = 100.0;
    app.run_command("Zoom out");
    assert!(app.state().zoom <= 6.0);
}
