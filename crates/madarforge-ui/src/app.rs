//! The workbench shell: layout, panels and input handling.
//!
//! This module owns *layout and rendering only*. It reads [`Workbench`], draws
//! it, and queues [`Task`]s. Anything that blocks — a build, an ERC pass, a file
//! dialog — runs after the frame, so the window never stalls on a compile.

use eframe::egui;
use egui::{Align, Color32, Layout, RichText, Stroke, Vec2};

use crate::canvas::{self, CanvasState};
use crate::state::{DocKind, DiagnosticFilter, Task, Workbench};
use crate::theme;

/// Application entry point handed to `eframe`.
pub struct WorkbenchApp {
    state: Workbench,
    canvas: CanvasState,
    frame_timer: crate::state::FrameTimer,
    last_frame_ms: f32,
}

impl WorkbenchApp {
    /// Create the app, optionally opening a project directory.
    pub fn new(project: Option<std::path::PathBuf>) -> Self {
        let mut state = Workbench::new();
        if let Some(root) = project {
            if let Err(err) = state.open_project(&root) {
                state.status = format!("could not open project: {err}");
            }
        }
        Self {
            state,
            canvas: CanvasState::default(),
            frame_timer: crate::state::FrameTimer::default(),
            last_frame_ms: 0.0,
        }
    }

    /// Borrow the workbench state (tests and the headless smoke run use this).
    pub fn state(&self) -> &Workbench {
        &self.state
    }

    /// Mutable access for tests.
    pub fn state_mut(&mut self) -> &mut Workbench {
        &mut self.state
    }

    /// Run one headless frame against an egui context without a window.
    ///
    /// This is how the UI is verified in CI: layout, panels and interactions run
    /// for real, but no display server or GL context is needed.
    pub fn headless_frame(&mut self, ctx: &egui::Context) {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            self.layout(ctx);
        });
    }

    fn layout(&mut self, ctx: &egui::Context) {
        self.top_toolbar(ctx);
        self.bottom_status(ctx);
        self.left_explorer(ctx);
        self.right_inspector(ctx);
        self.bottom_panel(ctx);
        self.central_tabs(ctx);
        if self.state.show_palette {
            self.palette(ctx);
        }
    }

    // ---- toolbar ---------------------------------------------------------

    fn top_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar")
            .exact_height(42.0)
            .frame(egui::Frame::none().fill(theme::BG_RAISED).inner_margin(egui::Margin::symmetric(8.0, 6.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("MADARFORGE")
                            .strong()
                            .color(theme::ACCENT)
                            .size(15.0),
                    );
                    ui.add_space(10.0);
                    ui.separator();

                    if ui
                        .add(egui::Button::new("Build").fill(theme::ACCENT_DIM))
                        .on_hover_text("Compile the project (avr-gcc)")
                        .clicked()
                    {
                        self.state.queue(Task::Build);
                    }
                    if ui.button("Clean").on_hover_text("Remove build artifacts").clicked() {
                        if let Some(project) = self.state.project.as_ref() {
                            let _ = std::fs::remove_dir_all(project.build_dir());
                            self.state.status = "Build directory removed".to_string();
                        }
                    }
                    if ui.button("ERC").on_hover_text("Electrical rule check").clicked() {
                        self.state.queue(Task::Erc);
                    }
                    if ui
                        .button("Simulate")
                        .on_hover_text("Run firmware on simavr (CLI: madarforge simulate)")
                        .clicked()
                    {
                        self.state.active = self
                            .state
                            .docs
                            .iter()
                            .position(|d| d.kind == DocKind::Simulation)
                            .unwrap_or(0);
                        self.state.status =
                            "Simulation runs from the CLI until the in-app engine lands".to_string();
                    }
                    ui.separator();
                    ui.menu_button("Device", |ui| {
                        let current = self
                            .state
                            .project
                            .as_ref()
                            .map(|p| p.file.project.mcu.clone())
                            .unwrap_or_default();
                        for id in crate::state::device_ids() {
                            let selected = id == current;
                            if ui.selectable_label(selected, id).clicked() {
                                self.state.status = format!(
                                    "Device change to {id} is not applied in-session; edit madarforge.toml"
                                );
                            }
                        }
                    });
                    ui.separator();
                    if ui.button("Command").on_hover_text("Command palette (Ctrl+K)").clicked() {
                        self.state.show_palette = true;
                    }
                    if ui.button("Settings").clicked() {
                        self.state.show_inspector = !self.state.show_inspector;
                    }
                    if ui
                        .button("Rescan")
                        .on_hover_text("Re-detect the toolchain and fit the canvas")
                        .clicked()
                    {
                        self.state.fit_request = true;
                        self.state.status = "Canvas fitted".to_string();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (text, colour) = match &self.state.last_build {
                            Some(outcome) if outcome.success => {
                                ("build ok".to_string(), theme::OK)
                            }
                            Some(outcome) => (
                                format!("{} error(s)", outcome.error_count()),
                                theme::ERROR,
                            ),
                            None => ("no build yet".to_string(), theme::TEXT_DIM),
                        };
                        ui.label(RichText::new(text).color(colour).size(12.0));
                        ui.label(
                            RichText::new(format!("{:.1} ms/frame", self.last_frame_ms))
                                .color(theme::TEXT_DIM)
                                .size(11.0),
                        )
                        .on_hover_text("Measured render time for the last frame");
                    });
                });
            });
    }

    // ---- status ----------------------------------------------------------

    fn bottom_status(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(24.0)
            .frame(egui::Frame::none().fill(theme::BG_RAISED).inner_margin(egui::Margin::symmetric(10.0, 3.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.state.status).color(theme::TEXT).size(11.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let doc = self
                            .state
                            .docs
                            .get(self.state.active)
                            .map(|d| d.id.clone())
                            .unwrap_or_else(|| "—".to_string());
                        let dirty = self
                            .state
                            .docs
                            .get(self.state.active)
                            .map(|d| d.dirty)
                            .unwrap_or(false);
                        ui.label(
                            RichText::new(format!(
                                "{}{}  ·  {}",
                                doc,
                                if dirty { " •" } else { "" },
                                self.state
                                    .project
                                    .as_ref()
                                    .map(|p| p.file.project.mcu.clone())
                                    .unwrap_or_else(|| "no project".into())
                            ))
                            .color(theme::TEXT_DIM)
                            .size(11.0),
                        );
                    });
                });
            });
    }

    // ---- explorer --------------------------------------------------------

    fn left_explorer(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("explorer")
            .default_width(220.0)
            .frame(egui::Frame::none().fill(theme::BG_PANEL).inner_margin(egui::Margin::same(8.0)))
            .show(ctx, |ui| {
                ui.label(RichText::new("PROJECT").color(theme::TEXT_DIM).size(10.5).strong());
                ui.add_space(4.0);
                match self.state.project.as_ref() {
                    None => {
                        ui.label(RichText::new("No project open").color(theme::TEXT_DIM));
                        ui.add_space(4.0);
                        // A typed path, not a native file dialog: no extra GUI
                        // dependency, and it works over SSH and in headless
                        // verification. A portal-based picker can return later
                        // without touching the rest of the shell.
                        ui.label(RichText::new("Open a project by path").size(11.0).color(theme::TEXT_DIM));
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.state.open_path)
                                .hint_text("/path/to/project")
                                .desired_width(f32::INFINITY),
                        );
                        let submit = response.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (ui.button("Open").clicked() || submit)
                            && !self.state.open_path.trim().is_empty()
                        {
                            let path = std::path::PathBuf::from(self.state.open_path.trim());
                            self.state.queue(Task::OpenProject(path));
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        // Without a project, the canvas still shows the canonical
                        // blink demo, so the workbench is never an empty void.
                        ui.label(
                            RichText::new("Showing the built-in blink example")
                                .size(10.5)
                                .color(theme::TEXT_DIM),
                        );
                        let specs: Vec<(&'static str, &'static str, &'static str)> =
                            madarforge_schematic::COMPONENT_SPECS
                                .iter()
                                .map(|s| (s.id, s.display_name, s.accent))
                                .collect();
                        ui.add_space(2.0);
                        ui.label(RichText::new("PARTS").color(theme::TEXT_DIM).size(10.5).strong());
                        for (id, name, accent) in specs {
                            let colour = theme::accent(accent);
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(format!("▣  {name}")).color(colour).size(11.5),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .clicked()
                            {
                                // Place below the demo's ground bus, where there is
                                // free space, rather than on top of the circuit.
                                let hint = madarforge_schematic::Point::new(20, 80);
                                let at = self.state.free_spot(id, hint);
                                match self.state.place(id, at) {
                                    Ok(reference) => {
                                        self.state.status =
                                            format!("Placed {reference} ({id})");
                                        self.state.fit_request = true;
                                    }
                                    Err(err) => self.state.status = format!("place failed: {err}"),
                                }
                            }
                        }
                    }
                    Some(project) => {
                        let name = project.file.project.name.clone();
                        ui.label(RichText::new(name).strong().size(13.0));
                        let mcu = project.file.project.mcu.clone();
                        let clock = project.file.project.clock_hz;
                        ui.label(
                            RichText::new(format!("{mcu} @ {:.1} MHz", clock as f64 / 1e6))
                                .color(theme::TEXT_DIM)
                                .size(11.0),
                        );
                        ui.add_space(6.0);
                        ui.separator();

                        let sources: Vec<(String, String)> = project
                            .source_files()
                            .into_iter()
                            .map(|s| (s.path, s.extension))
                            .collect();
                        for (path, _ext) in sources {
                            let label = path.rsplit('/').next().unwrap_or(&path).to_string();
                            let open = self.state.docs.iter().position(|d| d.id == label);
                            let selected = open == Some(self.state.active);
                            if ui.selectable_label(selected, label).clicked() {
                                if let Some(index) = open {
                                    self.state.active = index;
                                }
                            }
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.label(RichText::new("PARTS").color(theme::TEXT_DIM).size(10.5).strong());
                        ui.add_space(2.0);
                        for spec in madarforge_schematic::COMPONENT_SPECS {
                            let colour = theme::accent(spec.accent);
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(format!("▣  {}", spec.display_name))
                                            .color(colour)
                                            .size(11.5),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text(format!(
                                    "{} — {}",
                                    spec.id,
                                    match spec.sim {
                                        madarforge_schematic::SimClass::Simulatable => "simulatable",
                                        madarforge_schematic::SimClass::Electrical => {
                                            "electrically validated"
                                        }
                                        madarforge_schematic::SimClass::VisualOnly => "visual only",
                                    }
                                ))
                                .clicked()
                            {
                                let hint = madarforge_schematic::Point::new(20, 80);
                                let at = self.state.free_spot(spec.id, hint);
                                match self.state.place(spec.id, at) {
                                    Ok(reference) => {
                                        self.state.status = format!("Placed {reference} ({})", spec.id);
                                        self.state.active = self
                                            .state
                                            .docs
                                            .iter()
                                            .position(|d| d.kind == DocKind::Circuit)
                                            .unwrap_or(self.state.active);
                                    }
                                    Err(err) => self.state.status = format!("place failed: {err}"),
                                }
                            }
                        }
                    }
                }
            });
    }

    // ---- inspector -------------------------------------------------------

    fn right_inspector(&mut self, ctx: &egui::Context) {
        if !self.state.show_inspector {
            return;
        }
        egui::SidePanel::right("inspector")
            .default_width(260.0)
            .frame(egui::Frame::none().fill(theme::BG_PANEL).inner_margin(egui::Margin::same(8.0)))
            .show(ctx, |ui| {
                ui.label(RichText::new("INSPECTOR").color(theme::TEXT_DIM).size(10.5).strong());
                ui.add_space(4.0);

                if let Some(selected) = self.canvas.selected {
                    if let Some(component) = self.state.schematic.component(selected) {
                        ui.label(RichText::new(&component.reference).strong().size(14.0));
                        ui.label(
                            RichText::new(&component.type_id).color(theme::TEXT_DIM).size(11.0),
                        );
                        ui.add_space(4.0);
                        let spec = component.spec();
                        if let Some(spec) = spec {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("class").color(theme::TEXT_DIM).size(11.0));
                                let (text, colour) = match spec.sim {
                                    madarforge_schematic::SimClass::Simulatable => {
                                        ("simulatable", theme::OK)
                                    }
                                    madarforge_schematic::SimClass::Electrical => {
                                        ("electrically validated", theme::ACCENT)
                                    }
                                    madarforge_schematic::SimClass::VisualOnly => {
                                        ("visual only — not simulated", theme::WARN)
                                    }
                                };
                                ui.label(RichText::new(text).color(colour).size(11.0));
                            });
                        }
                        ui.separator();
                        ui.label(RichText::new("pins").color(theme::TEXT_DIM).size(10.5));
                        for (name, position) in component.pins().iter() {
                            ui.label(
                                RichText::new(format!("{}  ({}, {})", name, position.x, position.y))
                                    .size(11.0)
                                    .color(theme::TEXT_DIM),
                            );
                        }
                    }
                } else {
                    ui.label(RichText::new("Nothing selected").color(theme::TEXT_DIM).size(11.5));
                }

                ui.add_space(10.0);
                ui.separator();
                ui.label(RichText::new("MEMORY").color(theme::TEXT_DIM).size(10.5).strong());
                match self.state.last_build.as_ref().and_then(|b| b.memory.as_ref()) {
                    Some(memory) => {
                        memory_bar(ui, "flash", memory.flash_used, memory.flash_total, theme::ACCENT);
                        memory_bar(ui, "SRAM", memory.sram_used, memory.sram_total, theme::WARN);
                    }
                    None => {
                        ui.label(
                            RichText::new("build once to measure")
                                .color(theme::TEXT_DIM)
                                .size(11.0),
                        );
                    }
                }
            });
    }

    fn bottom_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("diagnostics")
            .resizable(true)
            .default_height(170.0)
            .frame(egui::Frame::none().fill(theme::BG_PANEL).inner_margin(egui::Margin::same(8.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("DIAGNOSTICS").color(theme::TEXT_DIM).size(10.5).strong());
                    ui.add_space(8.0);
                    let total = self.state.diagnostics.len();
                    let errors = self
                        .state
                        .diagnostics
                        .iter()
                        .filter(|d| d.is_error())
                        .count();
                    ui.label(
                        RichText::new(format!("{errors} error(s) · {total} total"))
                            .size(11.0)
                            .color(if errors > 0 { theme::ERROR } else { theme::TEXT_DIM }),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut errors_only = self.state.filter == DiagnosticFilter::Errors;
                        if ui.checkbox(&mut errors_only, "errors only").changed() {
                            self.state.filter = if errors_only {
                                DiagnosticFilter::Errors
                            } else {
                                DiagnosticFilter::All
                            };
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let visible: Vec<(bool, String, String, String)> = self
                        .state
                        .visible_diagnostics()
                        .iter()
                        .map(|d| {
                            (
                                d.is_error(),
                                d.severity.to_string(),
                                d.code.clone(),
                                d.message.clone(),
                            )
                        })
                        .collect();
                    if visible.is_empty() {
                        ui.label(
                            RichText::new("No diagnostics. Build or run ERC.")
                                .color(theme::TEXT_DIM)
                                .size(11.5),
                        );
                    }
                    for (is_error, severity, code, message) in visible {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{severity:>7}"))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::severity(is_error)),
                            );
                            ui.label(RichText::new(code).monospace().size(10.5).color(theme::TEXT_DIM));
                            ui.label(RichText::new(message).size(11.5));
                        });
                    }
                });
            });
    }

    // ---- central tabs ----------------------------------------------------

    fn central_tabs(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::BG_DEEP))
            .show(ctx, |ui| {
                let mut tabs: Vec<(usize, String, bool)> = self
                    .state
                    .docs
                    .iter()
                    .enumerate()
                    .map(|(index, doc)| (index, doc.id.clone(), doc.dirty))
                    .collect();
                if tabs.is_empty() {
                    tabs.push((usize::MAX, "Circuit".to_string(), false));
                }

                ui.horizontal(|ui| {
                    for (index, title, dirty) in tabs {
                        let selected = index == self.state.active
                            || (index == usize::MAX && self.state.docs.is_empty());
                        let text = if dirty { format!("{title} •") } else { title };
                        let response = ui.selectable_label(selected, RichText::new(text).size(12.0));
                        if response.clicked() && index != usize::MAX {
                            self.state.active = index;
                        }
                    }
                });
                ui.separator();

                // A single document open: decide by kind. With no project the
                // Circuit tab is always available so the canvas is never empty.
                let kind = self
                    .state
                    .docs
                    .get(self.state.active)
                    .map(|d| d.kind)
                    .unwrap_or(DocKind::Circuit);

                match kind {
                    DocKind::Code => self.code_view(ui),
                    DocKind::Circuit => {
                        canvas::show(ui, &mut self.state, &mut self.canvas);
                    }
                    DocKind::Build | DocKind::Simulation => self.console_view(ui, kind),
                }
            });
    }

    fn code_view(&mut self, ui: &mut egui::Ui) {
        // Read the header facts first, then take the mutable borrow for the
        // editor. Holding `docs.get_mut(..)` across a closure that also needs
        // `self.state` is what the borrow checker rejects.
        let (title, lines) = match self.state.docs.get(self.state.active) {
            Some(doc) => (
                doc.path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                doc.text.lines().count(),
            ),
            None => return,
        };
        let mut save = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).color(theme::TEXT_DIM).size(11.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Save").clicked() {
                    save = true;
                }
                ui.label(
                    RichText::new(format!("{lines} lines"))
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                );
            });
        });
        if save {
            self.state.queue(Task::SaveAll);
        }

        let Some(doc) = self.state.docs.get_mut(self.state.active) else {
            return;
        };
        let response = ui.add(
            egui::TextEdit::multiline(&mut doc.text)
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(30),
        );
        if response.changed() {
            doc.dirty = true;
        }
    }

    fn console_view(&mut self, ui: &mut egui::Ui, kind: DocKind) {
        let text = self
            .state
            .docs
            .iter()
            .find(|d| d.kind == kind)
            .map(|d| d.text.clone())
            .unwrap_or_default();
        egui::ScrollArea::both()
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(text).monospace().size(11.5).color(theme::TEXT))
                        .selectable(true),
                );
            });
    }

    fn palette(&mut self, ctx: &egui::Context) {
        let mut run: Option<String> = None;
        egui::Window::new("Command palette")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 80.0))
            .show(ctx, |ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.state.palette_query)
                        .hint_text("type a command…")
                        .desired_width(320.0),
                );
                response.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.state.show_palette = false;
                }
                ui.separator();
                let commands: Vec<&'static str> = self
                    .state
                    .palette_commands(&self.state.palette_query)
                    .to_vec();
                for command in commands {
                    if ui.selectable_label(false, command).clicked() {
                        run = Some(command.to_string());
                    }
                }
                if let Some(command) = run {
                    self.state.show_palette = false;
                    self.state.palette_query.clear();
                    self.run_command(&command);
                }
            });
    }

    /// Dispatch a palette command by name.
    pub fn run_command(&mut self, command: &str) {
        match command {
            "Build project" => self.state.queue(Task::Build),
            "Run ERC" => self.state.queue(Task::Erc),
            "Save all" => self.state.queue(Task::SaveAll),
            "Simulate" => self.state.status = "Run `madarforge simulate` for the engine".into(),
            "Toggle inspector" => self.state.show_inspector = !self.state.show_inspector,
            "Zoom in" => self.state.zoom = (self.state.zoom * 1.25).clamp(0.25, 6.0),
            "Zoom out" => self.state.zoom = (self.state.zoom / 1.25).clamp(0.25, 6.0),
            "Reset view" => {
                self.state.zoom = 1.0;
                self.state.pan = Vec2::ZERO;
            }
            "Select MCU" | "Select resistor" | "Select LED" => {
                self.state.status = "Click the part in the PARTS list to place it".into();
            }
            other => self.state.status = format!("unknown command: {other}"),
        }
    }
}

fn memory_bar(ui: &mut egui::Ui, label: &str, used: u32, total: u32, colour: Color32) -> f32 {
    let fraction = if total == 0 {
        0.0
    } else {
        (used as f32 / total as f32).clamp(0.0, 1.0)
    };
    ui.label(RichText::new(format!("{label}  {used}/{total} B")).size(11.0).color(theme::TEXT_DIM));
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 8.0),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, 2.0, theme::BG_DEEP);
    let filled = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
    ui.painter().rect_filled(filled, 2.0, colour);
    ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0_f32, theme::LINE));
    fraction
}

/// Run the desktop workbench.
pub fn run(project: Option<std::path::PathBuf>) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_title("MadarForge — AVR workbench"),
        ..Default::default()
    };
    eframe::run_native(
        "MadarForge",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(theme::visuals());
            Ok(Box::new(WorkbenchApp::new(project)))
        }),
    )
}

impl eframe::App for WorkbenchApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = std::time::Instant::now();
        if let Some(delta) = self.frame_timer.tick(now) {
            self.last_frame_ms = delta.as_secs_f32() * 1000.0;
        }
        let frames_before = self.state.pending.len();
        self.layout(ctx);
        let _ = frames_before;

        // Keyboard: command palette.
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.state.show_palette = true;
        }

        // Run queued work *after* painting so the window never freezes.
        for task in self.state.take_tasks() {
            match task {
                Task::Build => {
                    if let Err(err) = self.state.run_build() {
                        self.state.status = format!("build: {err}");
                    }
                }
                Task::Erc => self.state.run_erc(),
                Task::SaveAll => {
                    if let Err(err) = self.state.save_all() {
                        self.state.status = format!("save: {err}");
                    }
                }
                Task::OpenProject(root) => {
                    if let Err(err) = self.state.open_project(&root) {
                        self.state.status = format!("open: {err}");
                    }
                }
            }
            ctx.request_repaint();
        }
    }
}
