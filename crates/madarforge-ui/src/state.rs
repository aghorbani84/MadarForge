//! Application state, independent of any drawing code.
//!
//! Everything here is plain data plus pure transitions. The egui layer only
//! *renders* this state and *queues* commands; it never owns logic. That split
//! keeps the workbench testable without a display server.
//!
//! One honest caveat: the pan offset is stored as `egui::Vec2`. That is a
//! two-float value, not a renderer dependency, but it does mean this module is
//! not *literally* GUI-free and a different shell would touch that field. The
//! types that matter — the schematic, ERC, builds, simulation and tasks — come
//! from GUI-free domain crates, which is what keeps the UI stack replaceable.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use madarforge_core::app::{BuildOutcome, MemoryReport, ProjectService};
use madarforge_core::project::{Project, DEVICES};
use madarforge_core::templates::{self, TEMPLATES};
use madarforge_core::Diagnostic;
use madarforge_schematic::model::{Orientation, Point, Schematic};
use madarforge_schematic::scenario::Scenario;
use madarforge_schematic::{erc_check, ErcSeverity};
use madarforge_toolchain::build::{AvrGccBuilder, BuildConfig};
use madarforge_toolchain::detect::{detect_all, Tool};

/// Which document a tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    /// Editable source code.
    Code,
    /// Schematic canvas.
    Circuit,
    /// Simulation output and pin trace.
    Simulation,
    /// Build console and diagnostics.
    Build,
}

impl DocKind {
    /// Tab title.
    pub fn title(self) -> &'static str {
        match self {
            DocKind::Code => "Code",
            DocKind::Circuit => "Circuit",
            DocKind::Simulation => "Simulation",
            DocKind::Build => "Build",
        }
    }

    /// All kinds, in tab order.
    pub fn all() -> &'static [DocKind] {
        &[
            DocKind::Code,
            DocKind::Circuit,
            DocKind::Build,
            DocKind::Simulation,
        ]
    }
}

/// One open document.
#[derive(Debug, Clone)]
pub struct Document {
    /// Stable identifier (the file name for code, else the kind).
    pub id: String,
    /// What the tab renders.
    pub kind: DocKind,
    /// Code text, for [`DocKind::Code`].
    pub text: String,
    /// File on disk, for [`DocKind::Code`].
    pub path: Option<PathBuf>,
    /// True when [`Document::text`] differs from what is on disk.
    pub dirty: bool,
}

impl Document {
    fn code(path: PathBuf, text: String) -> Self {
        let id = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".to_string());
        Self {
            id,
            kind: DocKind::Code,
            text,
            path: Some(path),
            dirty: false,
        }
    }

    fn console(kind: DocKind) -> Self {
        Self {
            id: kind.title().to_string(),
            kind,
            text: String::new(),
            path: None,
            dirty: false,
        }
    }

    /// Append a console line.
    pub fn push_line(&mut self, line: impl AsRef<str>) {
        self.text.push_str(line.as_ref());
        self.text.push('\n');
    }
}

/// A blocking action the UI thread must perform outside the paint pass.
///
/// Painting must never block: a build takes seconds and the window would freeze.
/// The UI therefore *queues* work and executes it after the frame, which also
/// makes "what happens when the user clicks Build" testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    /// Build the open project.
    Build,
    /// Run the electrical rule check on the schematic.
    Erc,
    /// Save every dirty document.
    SaveAll,
    /// Open a project directory.
    OpenProject(PathBuf),
}

/// Severity-filtered diagnostic list for the bottom panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticFilter {
    /// Show everything.
    All,
    /// Show errors only.
    Errors,
}

impl DiagnosticFilter {
    /// Does `diagnostic` pass this filter?
    pub fn accepts(self, diagnostic: &Diagnostic) -> bool {
        match self {
            DiagnosticFilter::All => true,
            DiagnosticFilter::Errors => diagnostic.is_error(),
        }
    }
}

/// Result of the last simulation run, for the Simulation tab.
#[derive(Debug, Clone, Default)]
pub struct SimulationReport {
    /// Number of pin transitions observed.
    pub transitions: usize,
    /// Signals that were traced.
    pub traced: Vec<String>,
    /// Human-readable status (including honest "unavailable" messages).
    pub status: String,
}

/// The whole workbench state.
pub struct Workbench {
    /// Open project, if any.
    pub project: Option<Project>,
    /// Open documents.
    pub docs: Vec<Document>,
    /// Index of the active tab.
    pub active: usize,
    /// Selected pan/zoom for the schematic canvas.
    pub zoom: f32,
    /// Canvas pan offset in screen units.
    pub pan: egui::Vec2,
    /// Schematic being edited (mirrors the project's scenario when loaded).
    pub schematic: Schematic,
    /// Last build outcome.
    pub last_build: Option<BuildOutcome>,
    /// Diagnostics currently listed in the bottom panel.
    pub diagnostics: Vec<Diagnostic>,
    /// Filter for the diagnostics list.
    pub filter: DiagnosticFilter,
    /// Last simulation result.
    pub simulation: SimulationReport,
    /// Queued blocking work.
    pub pending: Vec<Task>,
    /// Status line text (bottom bar).
    pub status: String,
    /// Options panel visibility.
    pub show_inspector: bool,
    /// Command palette visibility.
    pub show_palette: bool,
    /// Command palette query buffer.
    pub palette_query: String,
    /// Text buffer for the "open project" path field.
    pub open_path: String,
    /// Set when the canvas should zoom/pan to fit the whole schematic.
    pub fit_request: bool,
}

impl Default for Workbench {
    fn default() -> Self {
        Self {
            project: None,
            docs: Vec::new(),
            active: 0,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            // Start from the canonical blink demo rather than an empty canvas:
            // an empty workbench teaches nothing, and `Schematic::new()` would
            // (correctly) report a missing MCU the moment ERC runs.
            schematic: load_or_default_schematic(Path::new(".")),
            last_build: None,
            diagnostics: Vec::new(),
            filter: DiagnosticFilter::All,
            simulation: SimulationReport::default(),
            pending: Vec::new(),
            status: "Ready".to_string(),
            show_inspector: true,
            show_palette: false,
            palette_query: String::new(),
            open_path: String::new(),
            fit_request: true,
        }
    }
}

impl Workbench {
    /// Create a workbench with no project open.
    pub fn new() -> Self {
        Self::default()
    }

    /// Open a project: read the manifest, load its sources and schematic.
    pub fn open_project(&mut self, root: &Path) -> Result<(), String> {
        let project = ProjectService::open(&ProjectService, root).map_err(|e| e.to_string())?;
        self.docs.retain(|d| d.kind != DocKind::Code);

        let mut loaded = Vec::new();
        for source in project.source_files() {
            let path = project.root.join(&source.path);
            match std::fs::read_to_string(&path) {
                Ok(text) => loaded.push(Document::code(path, text)),
                Err(err) => {
                    self.status = format!("cannot read {}: {err}", path.display());
                }
            }
        }
        if loaded.is_empty() {
            let path = project.root.join("src/main.c");
            loaded.push(Document::code(path, String::new()));
        }

        for kind in [DocKind::Build, DocKind::Simulation] {
            if !self.docs.iter().any(|d| d.kind == kind) {
                self.docs.push(Document::console(kind));
            }
        }
        // Keep console tabs after code tabs, then insert code at the front.
        loaded.extend(self.docs.drain(..).filter(|d| d.kind != DocKind::Code));
        self.docs = loaded;

        self.schematic = load_or_default_schematic(&project.root);
        self.fit_request = true;
        self.project = Some(project);
        self.active = 0;
        self.status = "Project opened".to_string();
        Ok(())
    }

    /// Index of the active document.
    pub fn active_doc(&mut self) -> Option<&mut Document> {
        self.docs.get_mut(self.active)
    }

    /// Queue a task for the next post-frame pass.
    pub fn queue(&mut self, task: Task) {
        self.pending.push(task);
    }

    /// Take the queued tasks.
    pub fn take_tasks(&mut self) -> Vec<Task> {
        std::mem::take(&mut self.pending)
    }

    /// Build the open project and record the outcome.
    ///
    /// Blocking: call this from the post-frame pass, never during painting.
    pub fn run_build(&mut self) -> Result<(), String> {
        let Some(project) = self.project.as_ref() else {
            return Err("no project open".to_string());
        };
        let report = detect_all(&[]);
        let gcc = report
            .get(Tool::AvrGcc)
            .and_then(|t| t.path())
            .ok_or_else(|| "avr-gcc not found; run `madarforge doctor`".to_string())?;
        let objcopy = report
            .get(Tool::AvrObjcopy)
            .and_then(|t| t.path())
            .ok_or_else(|| "avr-objcopy not found".to_string())?;
        let size = report
            .get(Tool::AvrSize)
            .and_then(|t| t.path())
            .ok_or_else(|| "avr-size not found".to_string())?;

        let config = BuildConfig {
            gcc: gcc.to_path_buf(),
            objcopy: objcopy.to_path_buf(),
            size: size.to_path_buf(),
            prefix: gcc.parent().map(Path::to_path_buf),
            extra_flags: Vec::new(),
            size_source: madarforge_toolchain::build::MemoryReportSource::AvrSizeA,
            limits: Default::default(),
        };
        let outcome = ProjectService::build(&ProjectService, &AvrGccBuilder::new(config), project);

        self.diagnostics = outcome.diagnostics.clone();
        self.status = if outcome.success {
            match outcome.memory.as_ref().and_then(memory_line) {
                Some(line) => format!("Build OK · {line}"),
                None => "Build OK".to_string(),
            }
        } else {
            format!("Build failed · {} error(s)", outcome.error_count())
        };
        let console = self.console_mut(DocKind::Build);
        console.push_line(format!(
            "=== build {} ms: {} ===",
            outcome.duration_ms,
            if outcome.success { "ok" } else { "failed" }
        ));
        for line in outcome.log.lines().take(200) {
            console.push_line(line);
        }
        self.last_build = Some(outcome);
        Ok(())
    }

    /// Run ERC and put the findings in the diagnostics panel.
    pub fn run_erc(&mut self) {
        let findings = erc_check(&self.schematic);
        self.diagnostics = findings
            .iter()
            .map(|f| {
                let severity = match f.severity {
                    ErcSeverity::Error => madarforge_core::Severity::Error,
                    ErcSeverity::Warning => madarforge_core::Severity::Warning,
                    ErcSeverity::Info => madarforge_core::Severity::Note,
                };
                Diagnostic::new(severity, f.code.as_str(), "schematic", f.message.clone())
            })
            .collect();
        let errors = findings
            .iter()
            .filter(|f| f.severity == ErcSeverity::Error)
            .count();
        self.status = if findings.is_empty() {
            "ERC: 0 findings".to_string()
        } else {
            format!("ERC: {} finding(s), {errors} error(s)", findings.len())
        };
    }

    /// Write every dirty document back to disk.
    pub fn save_all(&mut self) -> Result<usize, String> {
        let mut saved = 0;
        for doc in self.docs.iter_mut().filter(|d| d.dirty) {
            if let Some(path) = doc.path.clone() {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, &doc.text).map_err(|e| e.to_string())?;
                doc.dirty = false;
                saved += 1;
            }
        }
        if let Some(project) = self.project.as_ref() {
            let scenario = Scenario::from_schematic(
                &project.file.project.name,
                &project.firmware_stem(),
                project.file.project.clock_hz,
                &self.schematic,
            );
            let path = project.root.join("schematics/workbench.json");
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            scenario.save(&path).map_err(|e| e.to_string())?;
        }
        self.status = if saved == 0 {
            "Nothing to save".to_string()
        } else {
            format!("Saved {saved} file(s)")
        };
        Ok(saved)
    }

    fn console_mut(&mut self, kind: DocKind) -> &mut Document {
        if let Some(index) = self.docs.iter().position(|d| d.kind == kind) {
            return &mut self.docs[index];
        }
        self.docs.push(Document::console(kind));
        let last = self.docs.len() - 1;
        &mut self.docs[last]
    }

    /// Diagnostics passing the active filter.
    pub fn visible_diagnostics(&self) -> Vec<&Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| self.filter.accepts(d))
            .collect()
    }

    /// Add a component at a grid position, with a unique reference designator.
    /// A free spot for a new part near `hint`, clear of every existing body.
    ///
    /// Placing a part on top of another symbol looks like the editor dropped it,
    /// so the click point is a hint: the part goes to the nearest spot to its
    /// right whose body box does not overlap anything already drawn. The size
    /// comes from the symbol itself, so this stays correct when geometry changes.
    pub fn free_spot(&self, type_id: &str, hint: Point) -> Point {
        let half = madarforge_schematic::spec_for(type_id)
            .map(|spec| spec.symbol.half)
            .unwrap_or((6, 6));
        let mut candidate = hint;
        for _ in 0..200 {
            let (min, max) = (
                Point::new(candidate.x - half.0, candidate.y - half.1),
                Point::new(candidate.x + half.0, candidate.y + half.1),
            );
            let clear = self.schematic.components().all(|c| match c.body() {
                Some((cmin, cmax)) => {
                    max.x < cmin.x || min.x > cmax.x || max.y < cmin.y || min.y > cmax.y
                }
                None => true,
            });
            if clear {
                return candidate;
            }
            // Step right by a full body width plus a gutter, staying on the row.
            candidate.x += half.0 * 2 + 14;
        }
        candidate
    }

    /// Place a new instance of `type_id` at `at`, returning its reference.
    ///
    /// The reference is the lowest free designator for the part's prefix
    /// (`R1`, `R2`, …), so deleting `R1` and adding a resistor reuses `R1`
    /// while never duplicating a live one.
    pub fn place(&mut self, type_id: &str, at: Point) -> Result<String, String> {
        let prefix = reference_prefix(type_id);
        let reference = (1..)
            .map(|n| format!("{prefix}{n}"))
            .find(|candidate| {
                !self
                    .schematic
                    .components()
                    .any(|c| &c.reference == candidate)
            })
            .unwrap();
        self.schematic
            .add_component(type_id, &reference, at, Orientation::Deg0)
            .map_err(|e| e.to_string())?;
        Ok(reference)
    }

    /// Commands available in the palette, filtered by `query`.
    pub fn palette_commands(&self, query: &str) -> Vec<&'static str> {
        let needle = query.trim().to_ascii_lowercase();
        PALETTE_COMMANDS
            .iter()
            .copied()
            .filter(|c| needle.is_empty() || c.to_ascii_lowercase().contains(&needle))
            .collect()
    }
}

/// Every command the palette can run.
pub const PALETTE_COMMANDS: &[&str] = &[
    "Build project",
    "Run ERC",
    "Save all",
    "Simulate",
    "Toggle inspector",
    "Zoom in",
    "Zoom out",
    "Reset view",
    "Select MCU",
    "Select resistor",
    "Select LED",
];

/// Reference designator prefix for a component type.
pub fn reference_prefix(type_id: &str) -> &'static str {
    if type_id.starts_with("mcu") {
        "U"
    } else if type_id == "resistor" {
        "R"
    } else if type_id == "led" {
        "D"
    } else if type_id == "capacitor" {
        "C"
    } else if type_id == "button" {
        "SW"
    } else if type_id == "vcc" || type_id == "gnd" {
        "P"
    } else {
        "X"
    }
}

/// Load `schematics/workbench.json` if it exists, else the canonical blink demo.
pub fn load_or_default_schematic(root: &Path) -> Schematic {
    let path = root.join("schematics/workbench.json");
    if let Ok(scenario) = Scenario::load(&path) {
        if let Ok(schematic) = scenario.to_schematic() {
            return schematic;
        }
    }
    madarforge_avr_sim::model::blink_schematic()
}

/// Format a memory report as a single line.
fn memory_line(memory: &MemoryReport) -> Option<String> {
    if memory.flash_total == 0 {
        return None;
    }
    Some(format!(
        "flash {}/{} B ({:.1}%) · SRAM {}/{} B ({:.1}%)",
        memory.flash_used,
        memory.flash_total,
        memory.flash_percent(),
        memory.sram_used,
        memory.sram_total,
        memory.sram_percent()
    ))
}

/// Devices offered in the wizard, for the UI layer to render.
pub fn device_ids() -> Vec<&'static str> {
    DEVICES.iter().map(|d| d.id).collect()
}

/// Templates offered in the wizard, for the UI layer to render.
pub fn template_ids() -> Vec<&'static str> {
    TEMPLATES.iter().map(|t| t.id).collect()
}

/// Does `device` support `template`?
pub fn template_supported(template_id: &str, device_id: &str) -> bool {
    templates::template(template_id)
        .map(|t| t.supports(device_id))
        .unwrap_or(false)
}

/// Parse the clock field of a project, tolerating user input.
pub fn parse_clock_hz(text: &str) -> Option<u32> {
    text.trim()
        .replace('_', "")
        .parse::<u32>()
        .ok()
        .filter(|hz| *hz > 0)
}

/// A small, deterministic frame-timing helper used by the diagnostics overlay.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTimer {
    last: Option<Instant>,
}

impl FrameTimer {
    /// Record a frame and return the elapsed time since the previous one.
    pub fn tick(&mut self, now: Instant) -> Option<Duration> {
        let delta = self.last.map(|previous| now.duration_since(previous));
        self.last = Some(now);
        delta
    }
}
