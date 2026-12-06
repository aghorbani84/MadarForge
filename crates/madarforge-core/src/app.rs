//! Application services that orchestrate project lifecycle and builds.
//!
//! The UI layer owns no domain rules: it calls [`ProjectService`] and receives
//! structured [`BuildOutcome`] values. Build execution itself is abstracted
//! behind the [`ProjectBuilder`] trait so that the app can be tested with a
//! fake builder while production code uses `madarforge-toolchain`.

use std::path::{Path, PathBuf};

use crate::diagnostics::Diagnostic;
use crate::project::{self, Project, ProjectError, ProjectFile};
use crate::templates::{self, TemplateError};

/// Request to create a project from the wizard.
#[derive(Debug, Clone)]
pub struct CreateRequest {
    /// Directory to create (must be empty or non-existent unless `allow_existing`).
    pub root: PathBuf,
    /// Project name.
    pub name: String,
    /// Verified device identifier.
    pub device: String,
    /// Template identifier.
    pub template: String,
    /// Clock overriding the device default, if any.
    pub clock_hz: Option<u32>,
    /// Optimization profile.
    pub profile: crate::project::BuildProfile,
    /// Allow writing into an existing non-empty directory.
    pub allow_existing: bool,
}

/// Memory numbers reported by `avr-size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryReport {
    /// Program (flash) bytes used.
    pub flash_used: u32,
    /// SRAM bytes used (data + bss).
    pub sram_used: u32,
    /// EEPROM bytes used.
    pub eeprom_used: u32,
    /// Total flash available.
    pub flash_total: u32,
    /// Total SRAM available.
    pub sram_total: u32,
}

impl MemoryReport {
    /// Flash usage in percent (0-100).
    pub fn flash_percent(&self) -> f32 {
        if self.flash_total == 0 {
            0.0
        } else {
            (self.flash_used as f32 / self.flash_total as f32) * 100.0
        }
    }

    /// SRAM usage in percent (0-100).
    pub fn sram_percent(&self) -> f32 {
        if self.sram_total == 0 {
            0.0
        } else {
            (self.sram_used as f32 / self.sram_total as f32) * 100.0
        }
    }
}

/// Artifacts produced by a successful build.
#[derive(Debug, Clone, Default)]
pub struct BuildArtifacts {
    /// ELF path (contains debug info when the profile keeps it).
    pub elf: Option<PathBuf>,
    /// Intel HEX path (firmware for the programmer).
    pub hex: Option<PathBuf>,
    /// MAP path when linker map generation is available.
    pub map: Option<PathBuf>,
    /// LST (disassembly listing) path when available.
    pub lst: Option<PathBuf>,
}

/// Result of a build attempt.
#[derive(Debug, Clone)]
pub struct BuildOutcome {
    /// True only if every stage succeeded and artifacts exist.
    pub success: bool,
    /// Diagnostics from tools (errors, warnings, notes).
    pub diagnostics: Vec<Diagnostic>,
    /// Artifacts that were produced (may be partial on failure).
    pub artifacts: BuildArtifacts,
    /// Memory usage, when the toolchain could report it.
    pub memory: Option<MemoryReport>,
    /// Wall-clock build duration in milliseconds.
    pub duration_ms: u128,
    /// True when the build was cancelled by the user.
    pub cancelled: bool,
    /// Captured stdout/stderr tail useful for the build console.
    pub log: String,
}

impl BuildOutcome {
    /// Number of error diagnostics.
    pub fn error_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.is_error()).count()
    }

    /// Number of warning diagnostics.
    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == crate::diagnostics::Severity::Warning)
            .count()
    }
}

/// Port implemented by `madarforge-toolchain` (real tools) and test doubles.
pub trait ProjectBuilder {
    /// Build the project. Must be cancellable, bounded and never panic.
    fn build(&self, project: &Project) -> BuildOutcome;

    /// Human-readable name of the backend, shown in the build console.
    fn backend_name(&self) -> &str;
}

/// High-level project operations used by both the CLI and the UI.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProjectService;

impl ProjectService {
    /// Create a project from a wizard request.
    pub fn create(&self, request: &CreateRequest) -> Result<Project, ProjectError> {
        let profile = project::device(&request.device).ok_or_else(|| {
            ProjectError::UnsupportedDevice {
                id: request.device.clone(),
                supported: project::DEVICES.iter().map(|d| d.id).collect::<Vec<_>>().join(", "),
            }
        })?;
        let mut file = ProjectFile::new(request.name.clone(), profile.id)?;
        file.project.clock_hz = request.clock_hz.unwrap_or(profile.default_clock_hz);
        file.build.profile = request.profile;
        if let Some(tpl) = templates::template(&request.template) {
            file.project.language = tpl.language;
        }
        let source = templates::render(&request.template, profile)
            .map_err(template_error)?
            .to_string();
        let extension = templates::source_extension(&request.template);
        file.build.sources = vec![format!("src/main.{extension}")];
        file.validate()?;
        Project::create(
            &request.root,
            file,
            &source,
            request.allow_existing,
        )
    }

    /// Open an existing project.
    pub fn open(&self, root: &Path) -> Result<Project, ProjectError> {
        Project::open(root)
    }

    /// Run a build through the supplied builder.
    pub fn build<B: ProjectBuilder>(&self, builder: &B, project: &Project) -> BuildOutcome {
        if let Err(err) = project.file.validate() {
            return BuildOutcome {
                success: false,
                diagnostics: vec![Diagnostic::new(
                    crate::diagnostics::Severity::Error,
                    crate::diagnostics::codes::PROJECT_PARSE,
                    "project",
                    format!("project configuration is invalid: {err}"),
                )],
                artifacts: BuildArtifacts::default(),
                memory: None,
                duration_ms: 0,
                cancelled: false,
                log: String::new(),
            };
        }
        builder.build(project)
    }
}

fn template_error(err: TemplateError) -> ProjectError {
    ProjectError::Validation(crate::project::ProjectValidationError::InvalidPath(
        "template".into(),
        err.to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{BuildProfile, Language};

    struct FakeBuilder {
        calls: std::cell::Cell<usize>,
    }

    impl ProjectBuilder for FakeBuilder {
        fn build(&self, project: &Project) -> BuildOutcome {
            self.calls.set(self.calls.get() + 1);
            assert!(project.root.is_dir());
            BuildOutcome {
                success: true,
                diagnostics: vec![],
                artifacts: BuildArtifacts {
                    elf: Some(project.build_dir().join("fw.elf")),
                    hex: Some(project.build_dir().join("fw.hex")),
                    map: None,
                    lst: None,
                },
                memory: Some(MemoryReport {
                    flash_used: 100,
                    sram_used: 10,
                    eeprom_used: 0,
                    flash_total: 32768,
                    sram_total: 2048,
                }),
                duration_ms: 5,
                cancelled: false,
                log: "ok".into(),
            }
        }
        fn backend_name(&self) -> &str {
            "fake"
        }
    }

    fn request(root: &Path, tpl: &str) -> CreateRequest {
        CreateRequest {
            root: root.to_path_buf(),
            name: "blink".into(),
            device: "atmega328p".into(),
            template: tpl.into(),
            clock_hz: None,
            profile: BuildProfile::Release,
            allow_existing: false,
        }
    }

    #[test]
    fn create_blink_project_from_wizard() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let p = service.create(&request(&dir.path().join("blink"), "blink")).unwrap();
        let src = std::fs::read_to_string(p.root.join("src/main.c")).unwrap();
        assert!(src.contains("int main"));
        assert!(src.contains("DDB5"));
        assert_eq!(p.file.project.language, Language::C);
        assert_eq!(p.file.build.sources, vec!["src/main.c"]);
    }

    #[test]
    fn create_assembly_project_uses_asm_extension() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let p = service.create(&request(&dir.path().join("asm"), "blink-asm")).unwrap();
        assert_eq!(p.file.build.sources, vec!["src/main.S"]);
        assert!(p.root.join("src/main.S").is_file());
        assert_eq!(p.file.project.language, Language::Assembly);
    }

    #[test]
    fn clock_override_is_applied() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let mut req = request(&dir.path().join("p"), "blink");
        req.clock_hz = Some(8_000_000);
        let p = service.create(&req).unwrap();
        assert_eq!(p.file.project.clock_hz, 8_000_000);
    }

    #[test]
    fn unknown_device_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let mut req = request(&dir.path().join("p"), "blink");
        req.device = "stm32".into();
        assert!(matches!(service.create(&req), Err(ProjectError::UnsupportedDevice { .. })));
        assert!(!dir.path().join("p").exists());
    }

    #[test]
    fn unsupported_template_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let mut req = request(&dir.path().join("p"), "uart");
        req.device = "attiny85".into();
        assert!(service.create(&req).is_err());
    }

    #[test]
    fn build_forwards_to_backend_and_reports_memory() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let p = service.create(&request(&dir.path().join("blink"), "blink")).unwrap();
        let builder = FakeBuilder { calls: std::cell::Cell::new(0) };
        let out = service.build(&builder, &p);
        assert!(out.success);
        assert_eq!(builder.calls.get(), 1);
        let mem = out.memory.unwrap();
        assert!((mem.flash_percent() - 0.3).abs() < 0.01);
        assert!(mem.sram_percent() > 0.0);
        assert_eq!(builder.backend_name(), "fake");
    }

    #[test]
    fn invalid_project_never_reaches_backend() {
        let dir = tempfile::tempdir().unwrap();
        let service = ProjectService;
        let mut p = service.create(&request(&dir.path().join("blink"), "blink")).unwrap();
        p.file.build.sources.clear();
        let builder = FakeBuilder { calls: std::cell::Cell::new(0) };
        let out = service.build(&builder, &p);
        assert!(!out.success);
        assert_eq!(builder.calls.get(), 0);
        assert_eq!(out.error_count(), 1);
    }

    #[test]
    fn zero_total_memory_reports_zero_percent() {
        let m = MemoryReport::default();
        assert_eq!(m.flash_percent(), 0.0);
        assert_eq!(m.sram_percent(), 0.0);
    }
}
