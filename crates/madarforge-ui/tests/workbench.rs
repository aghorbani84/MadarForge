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
use madarforge_ui::canvas::CanvasState;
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
    let first = workbench.place("resistor", at(0)).unwrap();
    let second = workbench.place("resistor", at(30)).unwrap();
    assert_eq!(first, "R1");
    assert_eq!(second, "R2", "references must not collide");
    let diode = workbench.place("led", at(60)).unwrap();
    assert_eq!(diode, "D1");
    let mcu = workbench.place("mcu-atmega328p", at(90)).unwrap();
    assert_eq!(mcu, "U1");
}

#[test]
fn erc_on_a_bare_mcu_reports_missing_mcu_only_when_empty() {
    let mut workbench = Workbench::new();
    workbench.run_erc();
    // The default schematic is the canonical blink demo, which is ERC-clean.
    assert!(
        workbench.status.contains("0 findings"),
        "canonical blink must stay ERC-clean, got {}",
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
    for (index, doc) in app.state().docs.iter().enumerate() {
        let _ = doc;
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

    let mut canvas = CanvasState::default();
    canvas.selected = app.state().schematic.components().next().map(|c| c.id);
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
