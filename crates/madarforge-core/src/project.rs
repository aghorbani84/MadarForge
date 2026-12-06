//! The versioned, portable MadarForge project model.
//!
//! A project is a directory containing `madarforge.toml`, a `src/` tree of
//! sources and a `build/` output directory. The TOML file stores only
//! *project-relative* paths so a project directory can be moved or archived
//! without breaking. On-disk format:
//!
//! ```toml
//! schema_version = 1
//! [project]
//! name = "blink"
//! mcu = "atmega328p"
//! clock_hz = 16000000
//! [build]
//! sources = ["src/main.c"]
//! profile = "release"
//! optimization = "s"
//! defines = []
//! ```
//!
//! Loading never trusts the file: the schema version is checked, unknown
//! devices are rejected against a verified capability list ([`McuProfile`]),
//! and every path goes through [`crate::paths::validate_relative`].

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::paths::{self, PathError};

/// Current on-disk schema version. Bump on every breaking format change.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// File name of the project manifest.
pub const MANIFEST_NAME: &str = "madarforge.toml";

/// Default output directory for build artifacts, relative to the project root.
pub const BUILD_DIR: &str = "build";

/// A verified AVR device profile.
///
/// A device is listed here **only** after its avr-gcc `-mmcu=` name, its
/// simulator core and its programming path have been verified. The `support`
/// field documents exactly what has been validated so the UI never promises
/// more than the backend can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McuProfile {
    /// Stable identifier used in project files, e.g. `atmega328p`.
    pub id: &'static str,
    /// Marketing name, e.g. `ATmega328P`.
    pub display_name: &'static str,
    /// `-mmcu=` argument accepted by avr-gcc.
    pub gcc_mcu: &'static str,
    /// Value accepted by `avrdude -p`.
    pub avrdude_part: &'static str,
    /// Core name accepted by `simavr -m`.
    pub sim_core: &'static str,
    /// Flash size in bytes.
    pub flash_bytes: u32,
    /// SRAM size in bytes.
    pub sram_bytes: u32,
    /// EEPROM size in bytes.
    pub eeprom_bytes: u32,
    /// Default (power-on) clock frequency in Hz used by the templates.
    pub default_clock_hz: u32,
    /// Simulation verification status, see [`SimSupport`].
    pub sim_support: SimSupport,
}

/// How well a device is verified in the simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimSupport {
    /// Core exists upstream and was exercised by MadarForge integration tests.
    Verified,
    /// Core exists upstream but only partially exercised.
    Partial,
    /// No simulator core currently.
    Unsupported,
}

impl McuProfile {
    /// Verified capabilities of this device (see [`crate::templates`]).
    pub fn capabilities(&self) -> &'static [crate::templates::Peripheral] {
        crate::templates::capabilities(self.id)
    }

    /// Memory numbers for display ("Flash 32 KiB / SRAM 2 KiB / EEPROM 1 KiB").
    pub fn memory_summary(&self) -> String {
        format!(
            "Flash {} KiB / SRAM {} KiB / EEPROM {} B",
            self.flash_bytes / 1024,
            self.sram_bytes / 1024,
            self.eeprom_bytes
        )
    }
}

/// The verified device catalogue. Only devices that have been validated end to
/// end against avr-gcc + avrdude (and simavr where `sim_support` says so) are
/// listed. This intentionally starts small.
pub const DEVICES: &[McuProfile] = &[
    McuProfile {
        id: "atmega328p",
        display_name: "ATmega328P",
        gcc_mcu: "atmega328p",
        avrdude_part: "m328p",
        sim_core: "atmega328p",
        flash_bytes: 32 * 1024,
        sram_bytes: 2 * 1024,
        eeprom_bytes: 1024,
        default_clock_hz: 16_000_000,
        sim_support: SimSupport::Verified,
    },
    McuProfile {
        id: "atmega32",
        display_name: "ATmega32",
        gcc_mcu: "atmega32",
        avrdude_part: "m32",
        sim_core: "atmega32",
        flash_bytes: 32 * 1024,
        sram_bytes: 2 * 1024,
        eeprom_bytes: 1024,
        default_clock_hz: 16_000_000,
        sim_support: SimSupport::Partial,
    },
    McuProfile {
        id: "atmega16",
        display_name: "ATmega16",
        gcc_mcu: "atmega16",
        avrdude_part: "m16",
        sim_core: "atmega16",
        flash_bytes: 16 * 1024,
        sram_bytes: 1024,
        eeprom_bytes: 512,
        default_clock_hz: 8_000_000,
        sim_support: SimSupport::Verified,
    },
    McuProfile {
        id: "attiny85",
        display_name: "ATtiny85",
        gcc_mcu: "attiny85",
        avrdude_part: "t85",
        sim_core: "attiny85",
        flash_bytes: 8 * 1024,
        sram_bytes: 512,
        eeprom_bytes: 512,
        default_clock_hz: 8_000_000,
        sim_support: SimSupport::Verified,
    },
];

/// Look up a verified device profile by identifier.
pub fn device(id: &str) -> Option<&'static McuProfile> {
    DEVICES.iter().find(|d| d.id.eq_ignore_ascii_case(id))
}

/// Default target device for new projects.
pub const DEFAULT_DEVICE: &str = "atmega328p";

/// Build profile selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildProfile {
    /// `-O0 -g`: debuggable, no optimization.
    Debug,
    /// `-Os`: size-optimized, release.
    Release,
}

impl BuildProfile {
    /// avr-gcc optimization flags for this profile.
    pub fn optimization_flags(&self) -> &'static [&'static str] {
        match self {
            BuildProfile::Debug => &["-O0", "-g"],
            BuildProfile::Release => &["-Os", "-g"],
        }
    }

    /// String form used in project files.
    pub fn as_str(&self) -> &'static str {
        match self {
            BuildProfile::Debug => "debug",
            BuildProfile::Release => "release",
        }
    }
}

/// Everything needed to produce firmware from source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSettings {
    /// Project-relative list of C/assembly sources.
    pub sources: Vec<String>,
    /// Include directories, project-relative.
    #[serde(default)]
    pub include_dirs: Vec<String>,
    /// Preprocessor defines (`NAME` or `NAME=value`).
    #[serde(default)]
    pub defines: Vec<String>,
    /// Build profile.
    pub profile: BuildProfile,
    /// Additional flags appended verbatim to avr-gcc (advanced users only).
    #[serde(default)]
    pub extra_flags: Vec<String>,
}

impl Default for BuildSettings {
    fn default() -> Self {
        Self {
            sources: vec!["src/main.c".into()],
            include_dirs: Vec::new(),
            defines: Vec::new(),
            profile: BuildProfile::Release,
            extra_flags: Vec::new(),
        }
    }
}

/// Project metadata section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMeta {
    /// Human-readable project name.
    pub name: String,
    /// Verified device identifier, see [`DEVICES`].
    pub mcu: String,
    /// CPU frequency in Hz used for `F_CPU`.
    pub clock_hz: u32,
    /// Optional free-form description.
    #[serde(default)]
    pub description: String,
    /// Language of the primary source files.
    #[serde(default)]
    pub language: Language,
}

/// Primary source language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// C, compiled with avr-gcc.
    #[default]
    C,
    /// AVR assembly, compiled with avr-gcc (`.S`) or assembled with avr-as.
    Assembly,
}

/// Engineer-visible project summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMetadata {
    /// Project name.
    pub name: String,
    /// Device identifier.
    pub mcu: String,
    /// Clock frequency.
    pub clock_hz: u32,
    /// Language name.
    pub language: String,
    /// Build profile name.
    pub profile: String,
    /// Number of build sources.
    pub source_count: usize,
}

/// A source file tracked by the project, with its canonical project path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Project-relative path in forward-slash form.
    pub path: String,
    /// File extension (`c`, `h`, `S`, ...).
    pub extension: String,
    /// Whether this file is a build input.
    pub is_source: bool,
}

/// The manifest exactly as stored on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
    /// Schema version of this manifest.
    pub schema_version: u32,
    /// Project metadata.
    pub project: ProjectMeta,
    /// Build configuration.
    pub build: BuildSettings,
}

/// A project opened from (or created in) a directory, with resolved paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// Absolute project root directory.
    pub root: PathBuf,
    /// Manifest contents.
    pub file: ProjectFile,
}

/// Errors produced by project operations.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    /// Filesystem failure.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path involved.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// TOML parse failure.
    #[error("cannot parse project manifest: {0}")]
    Parse(#[from] toml::de::Error),
    /// TOML serialization failure.
    #[error("cannot serialize project manifest: {0}")]
    Serialize(#[from] toml::ser::Error),
    /// Schema is newer than this build understands.
    #[error("project schema version {found} is newer than supported version {supported}")]
    SchemaTooNew {
        /// Version found in the file.
        found: u32,
        /// Highest version this build supports.
        supported: u32,
    },
    /// Schema version 0 or otherwise unusable.
    #[error("project schema version {0} is invalid")]
    SchemaInvalid(u32),
    /// A stored path escaped the project root.
    #[error("invalid project path: {0}")]
    Path(#[from] PathError),
    /// A source file referenced by the manifest does not exist.
    #[error("source file '{0}' does not exist")]
    MissingSource(String),
    /// Referenced source file is not contained in the project root.
    #[error("source path '{0}' is outside the project")]
    SourceOutsideProject(String),
    /// Device is not in the verified catalogue.
    #[error("unsupported MCU '{id}' (supported: {supported})")]
    UnsupportedDevice {
        /// Requested identifier.
        id: String,
        /// Comma-separated list of supported identifiers.
        supported: String,
    },
    /// Validation errors for a project file.
    #[error("invalid project: {0}")]
    Validation(#[from] ProjectValidationError),
}

/// Semantic validation failures that make a project unloadable.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProjectValidationError {
    /// Name is empty.
    #[error("project name must not be empty")]
    EmptyName,
    /// Clock frequency is zero.
    #[error("clock_hz must be greater than zero")]
    ZeroClock,
    /// No sources configured.
    #[error("at least one source file is required")]
    NoSources,
    /// Unsupported device.
    #[error("unsupported MCU '{0}'")]
    UnsupportedDevice(String),
    /// Duplicate source entry.
    #[error("duplicate source '{0}'")]
    DuplicateSource(String),
    /// Invalid project path.
    #[error("invalid path '{0}': {1}")]
    InvalidPath(String, String),
}

fn unsupported(id: &str) -> ProjectError {
    ProjectError::UnsupportedDevice {
        id: id.to_string(),
        supported: DEVICES.iter().map(|d| d.id).collect::<Vec<_>>().join(", "),
    }
}

impl ProjectFile {
    /// A new, validated, current-schema manifest.
    pub fn new(name: impl Into<String>, device_id: &str) -> Result<Self, ProjectError> {
        let profile = device(device_id).ok_or_else(|| unsupported(device_id))?;
        let file = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            project: ProjectMeta {
                name: name.into(),
                mcu: profile.id.to_string(),
                clock_hz: profile.default_clock_hz,
                description: String::new(),
                language: Language::C,
            },
            build: BuildSettings::default(),
        };
        file.validate()?;
        Ok(file)
    }

    /// The verified profile of this project's MCU.
    pub fn mcu(&self) -> Result<&'static McuProfile, ProjectError> {
        device(&self.project.mcu).ok_or_else(|| unsupported(&self.project.mcu))
    }

    /// Validate semantic constraints and every stored path.
    pub fn validate(&self) -> Result<(), ProjectValidationError> {
        if self.project.name.trim().is_empty() {
            return Err(ProjectValidationError::EmptyName);
        }
        if self.project.clock_hz == 0 {
            return Err(ProjectValidationError::ZeroClock);
        }
        if device(&self.project.mcu).is_none() {
            return Err(ProjectValidationError::UnsupportedDevice(self.project.mcu.clone()));
        }
        if self.build.sources.is_empty() {
            return Err(ProjectValidationError::NoSources);
        }
        let mut seen = std::collections::BTreeSet::new();
        for source in &self.build.sources {
            let normalized = paths::from_project_string(source)
                .map_err(|e| ProjectValidationError::InvalidPath(source.clone(), e.to_string()))?;
            let key = normalized.to_string_lossy().into_owned();
            if !seen.insert(key) {
                return Err(ProjectValidationError::DuplicateSource(source.clone()));
            }
        }
        for include in &self.build.include_dirs {
            paths::from_project_string(include)
                .map_err(|e| ProjectValidationError::InvalidPath(include.clone(), e.to_string()))?;
        }
        for define in &self.build.defines {
            if define.trim().is_empty() || define.contains(char::is_whitespace) {
                return Err(ProjectValidationError::InvalidPath(
                    define.clone(),
                    "defines must be non-empty and contain no whitespace".into(),
                ));
            }
        }
        Ok(())
    }

    /// Serialize to TOML text with the schema version pinned first.
    pub fn to_toml(&self) -> Result<String, ProjectError> {
        let mut text = toml::to_string_pretty(self)?;
        // Guarantee the version line is first for human readability.
        if !text.starts_with("schema_version") {
            let mut body = String::new();
            for line in text.lines() {
                if line.trim_start().starts_with("schema_version") {
                    continue;
                }
                body.push_str(line);
                body.push('\n');
            }
            text = format!("schema_version = {}\n{}", self.schema_version, body);
        }
        Ok(text)
    }

    /// Parse and migrate TOML text, rejecting future schemas.
    pub fn from_toml(text: &str) -> Result<Self, ProjectError> {
        // Read the version first through a minimal struct so that a future
        // schema produces a precise error instead of a generic parse failure.
        #[derive(Deserialize)]
        struct VersionProbe {
            schema_version: Option<u32>,
        }
        let probe: VersionProbe = toml::from_str(text)?;
        match probe.schema_version {
            Some(v) if v == CURRENT_SCHEMA_VERSION => {
                let file: Self = toml::from_str(text)?;
                file.validate()?;
                Ok(file)
            }
            Some(v) if v > CURRENT_SCHEMA_VERSION => Err(ProjectError::SchemaTooNew {
                found: v,
                supported: CURRENT_SCHEMA_VERSION,
            }),
            Some(0) => Err(ProjectError::SchemaInvalid(0)),
            Some(v) => migrate(v, text),
            None => Err(ProjectError::SchemaInvalid(0)),
        }
    }
}

/// Migration hook for older schemas. Version 1 is the first published schema,
/// so nothing to migrate yet; the function exists so future migrations have a
/// single, tested home.
fn migrate(_from: u32, _text: &str) -> Result<ProjectFile, ProjectError> {
    Err(ProjectError::SchemaInvalid(0))
}

impl Project {
    /// Create a new project in `root` (which is created if missing).
    ///
    /// The directory is populated with the manifest and the template files
    /// supplied by the caller. An existing non-empty directory is refused
    /// unless `allow_existing` is true.
    pub fn create(
        root: impl AsRef<Path>,
        file: ProjectFile,
        source_text: &str,
        allow_existing: bool,
    ) -> Result<Self, ProjectError> {
        file.validate()?;
        let root = root.as_ref().to_path_buf();
        if root.exists() {
            let is_empty = fs::read_dir(&root)
                .map_err(|source| ProjectError::Io { path: root.clone(), source })?
                .next()
                .is_none();
            if !is_empty && !allow_existing {
                return Err(ProjectError::Io {
                    path: root.clone(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "project directory is not empty",
                    ),
                });
            }
        }
        fs::create_dir_all(root.join(BUILD_DIR))
            .map_err(|source| ProjectError::Io { path: root.clone(), source })?;
        let primary = file
            .build
            .sources
            .first()
            .cloned()
            .ok_or(ProjectValidationError::NoSources)?;
        let relative = paths::from_project_string(&primary)?;
        let main_path = paths::contained_join(&root, &relative)?;
        if let Some(parent) = main_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|source| ProjectError::Io { path: parent.to_path_buf(), source })?;
        }
        fs::write(&main_path, source_text)
            .map_err(|source| ProjectError::Io { path: main_path, source })?;
        let project = Self { root, file };
        project.save()?;
        Ok(project)
    }

    /// Open an existing project directory, validating it before use.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let root = root.as_ref().to_path_buf();
        let manifest = root.join(MANIFEST_NAME);
        let text = fs::read_to_string(&manifest)
            .map_err(|source| ProjectError::Io { path: manifest, source })?;
        let file = ProjectFile::from_toml(&text)?;
        let project = Self { root, file };
        project.check_sources_exist()?;
        Ok(project)
    }

    /// Verify every configured source exists and stays inside the project.
    pub fn check_sources_exist(&self) -> Result<(), ProjectError> {
        for source in &self.file.build.sources {
            let relative = paths::from_project_string(source)?;
            let full = paths::contained_join(&self.root, &relative)
                .map_err(|_| ProjectError::SourceOutsideProject(source.clone()))?;
            if !full.is_file() {
                return Err(ProjectError::MissingSource(source.clone()));
            }
        }
        Ok(())
    }

    /// The directory receiving build artifacts.
    pub fn build_dir(&self) -> PathBuf {
        self.root.join(BUILD_DIR)
    }

    /// Firmware base name (`<project name>` sanitized to `[A-Za-z0-9_-]`).
    pub fn firmware_stem(&self) -> String {
        let stem: String = self
            .file
            .project
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        if stem.is_empty() {
            "firmware".into()
        } else {
            stem
        }
    }

    /// Source files as resolved, contained absolute paths.
    pub fn resolved_sources(&self) -> Result<Vec<PathBuf>, ProjectError> {
        self.file
            .build
            .sources
            .iter()
            .map(|s| {
                let rel = paths::from_project_string(s)?;
                Ok(paths::contained_join(&self.root, &rel)?)
            })
            .collect()
    }

    /// Persist the manifest atomically (write to a temporary file, then rename)
    /// so a crash can never leave a truncated `madarforge.toml` behind.
    pub fn save(&self) -> Result<(), ProjectError> {
        self.file.validate()?;
        let manifest = self.root.join(MANIFEST_NAME);
        let text = self.file.to_toml()?;
        let tmp = self.root.join(format!(".{MANIFEST_NAME}.tmp"));
        {
            let mut f = fs::File::create(&tmp)
                .map_err(|source| ProjectError::Io { path: tmp.clone(), source })?;
            f.write_all(text.as_bytes())
                .map_err(|source| ProjectError::Io { path: tmp.clone(), source })?;
            f.sync_all()
                .map_err(|source| ProjectError::Io { path: tmp.clone(), source })?;
        }
        fs::rename(&tmp, &manifest)
            .map_err(|source| ProjectError::Io { path: manifest, source })?;
        Ok(())
    }

    /// Backup the manifest next to itself (`madarforge.toml.bak-<n>`).
    ///
    /// Returns the backup path. Used by the UI before destructive migrations.
    pub fn backup_manifest(&self) -> Result<PathBuf, ProjectError> {
        let manifest = self.root.join(MANIFEST_NAME);
        for n in 1..=99u32 {
            let candidate = self.root.join(format!("{MANIFEST_NAME}.bak-{n}"));
            if !candidate.exists() {
                fs::copy(&manifest, &candidate)
                    .map_err(|source| ProjectError::Io { path: candidate.clone(), source })?;
                return Ok(candidate);
            }
        }
        Err(ProjectError::Io {
            path: manifest,
            source: std::io::Error::new(std::io::ErrorKind::AlreadyExists, "too many backups"),
        })
    }

    /// Source files with derived metadata.
    pub fn source_files(&self) -> Vec<SourceFile> {
        let mut files: Vec<SourceFile> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for path in &self.file.build.sources {
            if !seen.insert(path.clone()) {
                continue;
            }
            files.push(SourceFile {
                path: path.clone(),
                extension: Path::new(path).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
                is_source: true,
            });
        }
        for dir in &self.file.build.include_dirs {
            let full = self.root.join(dir);
            if let Ok(entries) = fs::read_dir(&full) {
                let mut names: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|n| n.ends_with(".h"))
                    .collect();
                names.sort();
                for name in names {
                    let rel = format!("{dir}/{name}");
                    if seen.insert(rel.clone()) {
                        files.push(SourceFile { path: rel, extension: "h".into(), is_source: false });
                    }
                }
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files
    }

    /// Engineer-visible summary of the project (used by the UI header and CLI).
    pub fn metadata(&self) -> ProjectMetadata {
        ProjectMetadata {
            name: self.file.project.name.clone(),
            mcu: self.file.project.mcu.clone(),
            clock_hz: self.file.project.clock_hz,
            language: format!("{:?}", self.file.project.language),
            profile: self.file.build.profile.as_str().to_string(),
            source_count: self.file.build.sources.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ProjectFile {
        ProjectFile::new("blink", "atmega328p").unwrap()
    }

    #[test]
    fn device_catalogue_is_consistent() {
        for d in DEVICES {
            assert!(!d.id.is_empty());
            assert_eq!(device(d.id).unwrap().id, d.id);
            assert!(d.gcc_mcu.starts_with("atmega") || d.gcc_mcu.starts_with("attiny"));
        }
        assert_eq!(device("ATmega328P").unwrap().id, "atmega328p");
        assert!(device("atmega9999").is_none());
    }

    #[test]
    fn new_project_file_is_valid_and_versioned() {
        let f = sample();
        assert_eq!(f.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(f.project.mcu, "atmega328p");
        assert_eq!(f.project.clock_hz, 16_000_000);
        assert_eq!(f.mcu().unwrap().flash_bytes, 32 * 1024);
        assert_eq!(f.build.sources, vec!["src/main.c"]);
    }

    #[test]
    fn unknown_device_is_rejected() {
        let err = ProjectFile::new("x", "nope").unwrap_err();
        assert!(matches!(err, ProjectError::UnsupportedDevice { .. }));
    }

    #[test]
    fn toml_round_trip_preserves_state() {
        let f = sample();
        let text = f.to_toml().unwrap();
        assert!(text.starts_with("schema_version = 1"));
        let back = ProjectFile::from_toml(&text).unwrap();
        assert_eq!(f, back);
    }

    #[test]
    fn future_schema_is_rejected_with_precise_error() {
        let text = "schema_version = 99\n[project]\nname='x'\nmcu='atmega328p'\nclock_hz=1\n[build]\nsources=['src/main.c']\nprofile='release'\n";
        match ProjectFile::from_toml(text) {
            Err(ProjectError::SchemaTooNew { found, supported }) => {
                assert_eq!(found, 99);
                assert_eq!(supported, CURRENT_SCHEMA_VERSION);
            }
            other => panic!("expected SchemaTooNew, got {other:?}"),
        }
    }

    #[test]
    fn missing_schema_version_is_invalid() {
        let text = "[project]\nname='x'\nmcu='atmega328p'\nclock_hz=1\n[build]\nsources=['src/main.c']\nprofile='release'\n";
        assert!(matches!(ProjectFile::from_toml(text), Err(ProjectError::SchemaInvalid(0))));
    }

    #[test]
    fn traversal_path_in_source_is_rejected() {
        let mut f = sample();
        f.build.sources = vec!["../../etc/passwd".into()];
        assert!(matches!(f.validate(), Err(ProjectValidationError::InvalidPath(..))));
    }

    #[test]
    fn duplicate_sources_are_rejected() {
        let mut f = sample();
        f.build.sources = vec!["src/main.c".into(), "./src/main.c".into()];
        assert!(matches!(f.validate(), Err(ProjectValidationError::DuplicateSource(_))));
    }

    #[test]
    fn whitespace_in_define_is_rejected() {
        let mut f = sample();
        f.build.defines = vec!["BAD FLAG".into()];
        assert!(f.validate().is_err());
    }

    #[test]
    fn empty_name_and_zero_clock_rejected() {
        let mut f = sample();
        f.project.name = "  ".into();
        assert_eq!(f.validate(), Err(ProjectValidationError::EmptyName));
        let mut f = sample();
        f.project.clock_hz = 0;
        assert_eq!(f.validate(), Err(ProjectValidationError::ZeroClock));
    }

    #[test]
    fn no_sources_rejected() {
        let mut f = sample();
        f.build.sources.clear();
        assert_eq!(f.validate(), Err(ProjectValidationError::NoSources));
    }

    #[test]
    fn firmware_stem_is_sanitized() {
        let dir = tempfile::tempdir().unwrap();
        let mut f = sample();
        f.project.name = "blink v2/µ".into();
        let p = Project::create(dir.path().join("p"), f, "int main(){}", false).unwrap();
        assert_eq!(p.firmware_stem(), "blink_v2__");
    }

    #[test]
    fn create_open_save_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("blink");
        let p = Project::create(&root, sample(), "int main(void){for(;;){}}\n", false).unwrap();
        assert!(root.join("src/main.c").is_file());
        assert!(root.join(BUILD_DIR).is_dir());
        assert!(root.join(MANIFEST_NAME).is_file());
        assert_eq!(p.resolved_sources().unwrap().len(), 1);

        let reopened = Project::open(&root).unwrap();
        assert_eq!(reopened.file, p.file);

        let mut modified = reopened.clone();
        modified.file.project.name = "blink2".into();
        modified.save().unwrap();
        assert_eq!(Project::open(&root).unwrap().file.project.name, "blink2");
    }

    #[test]
    fn create_refuses_non_empty_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("keep.txt"), "x").unwrap();
        let err = Project::create(dir.path(), sample(), "", false).unwrap_err();
        assert!(matches!(err, ProjectError::Io { .. }));
        // ...but allow_existing overrides.
        assert!(Project::create(dir.path(), sample(), "", true).is_ok());
    }

    #[test]
    fn open_reports_missing_source() {
        let dir = tempfile::tempdir().unwrap();
        let p = Project::create(dir.path().join("x"), sample(), "x", false).unwrap();
        std::fs::remove_file(p.root.join("src/main.c")).unwrap();
        assert!(matches!(Project::open(&p.root), Err(ProjectError::MissingSource(_))));
    }

    #[test]
    fn open_reports_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MANIFEST_NAME), "not toml [").unwrap();
        assert!(matches!(Project::open(dir.path()), Err(ProjectError::Parse(_))));
    }

    #[test]
    fn backup_manifest_creates_numbered_copies() {
        let dir = tempfile::tempdir().unwrap();
        let p = Project::create(dir.path().join("b"), sample(), "x", false).unwrap();
        let b1 = p.backup_manifest().unwrap();
        let b2 = p.backup_manifest().unwrap();
        assert!(b1.is_file() && b2.is_file());
        assert_ne!(b1, b2);
    }

    #[test]
    fn profile_flags() {
        assert!(BuildProfile::Debug.optimization_flags().contains(&"-O0"));
        assert!(BuildProfile::Release.optimization_flags().contains(&"-Os"));
        assert_eq!(BuildProfile::Debug.as_str(), "debug");
    }
}
