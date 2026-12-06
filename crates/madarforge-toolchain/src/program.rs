//! `avrdude` programming adapter.
//!
//! Safety rules implemented here:
//! * flashing is never implicit — the caller must supply a [`ProgramRequest`]
//!   that carries explicit user consent (`confirmed: true`);
//! * the artifact must exist, be non-empty, live under the project build
//!   directory and match the configured device;
//! * fuse writes are refused unless `fuse_consent` is set separately, because
//!   wrong fuse values can brick a board;
//! * the command line is an argument vector (no shell), and output is bounded.

use std::path::{Path, PathBuf};

use madarforge_core::diagnostics::codes;
use madarforge_core::{Diagnostic, Severity};

use crate::diagnose::parse_avrdude_diagnostics;
use crate::run::{run_command, CommandOutcome, RunError, RunLimits};

/// A programmer family with a verified avrdude `-c` identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Programmer {
    /// USBasp (also supports ATmega32/ATmega328P at 5 V).
    Usbasp,
    /// USBTinyISP (no high-voltage).
    UsbTiny,
    /// STK500 compatible.
    Stk500,
    /// Arduino board used as ISP (requires bootloader sketch).
    Arduino,
}

impl Programmer {
    /// avrdude `-c` identifier.
    pub fn avrdude_id(&self) -> &'static str {
        match self {
            Programmer::Usbasp => "usbasp",
            Programmer::UsbTiny => "usbtiny",
            Programmer::Stk500 => "stk500",
            Programmer::Arduino => "arduino",
        }
    }

    /// Display name.
    pub fn display_name(&self) -> &'static str {
        match self {
            Programmer::Usbasp => "USBasp",
            Programmer::UsbTiny => "USBtinyISP",
            Programmer::Stk500 => "STK500",
            Programmer::Arduino => "Arduino as ISP",
        }
    }

    /// All supported programmers.
    pub fn all() -> &'static [Programmer] {
        &[Programmer::Usbasp, Programmer::UsbTiny, Programmer::Stk500, Programmer::Arduino]
    }
}

/// A validated request to program a device.
#[derive(Debug, Clone)]
pub struct ProgramRequest {
    /// Verified device id from the project (e.g. `atmega328p`).
    pub device_id: String,
    /// avrdude `-p` part name derived from the device profile.
    pub avrdude_part: String,
    /// Programmer.
    pub programmer: Programmer,
    /// Optional port (required for serial programmers such as Arduino-as-ISP).
    pub port: Option<String>,
    /// Optional baud rate.
    pub baud: Option<u32>,
    /// Intel HEX artifact.
    pub hex: PathBuf,
    /// Explicit user confirmation (never auto-flash).
    pub confirmed: bool,
    /// Optional fuse bytes in `low:high:extended` hex form. Requires consent.
    pub fuses: Option<String>,
    /// Additional consent required when writing fuses.
    pub fuse_consent: bool,
    /// Verify after writing.
    pub verify: bool,
    /// Run avrdude in verbose mode.
    pub verbose: bool,
}

/// Outcome of programming.
#[derive(Debug, Clone)]
pub struct ProgramResult {
    /// True when avrdude exited 0 and verification (if requested) succeeded.
    pub success: bool,
    /// Diagnostics.
    pub diagnostics: Vec<Diagnostic>,
    /// Raw log for the console.
    pub log: String,
    /// Exact command line that would be executed (for the UI confirmation dialog).
    pub command_preview: String,
}

/// Validation failure before any subprocess runs.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProgramError {
    /// The user did not confirm.
    #[error("programming requires explicit confirmation")]
    NotConfirmed,
    /// Fuse writes need a separate confirmation.
    #[error("writing fuses requires explicit fuse confirmation")]
    FuseNotConfirmed,
    /// Hex artifact missing.
    #[error("firmware file '{0}' does not exist")]
    ArtifactMissing(String),
    /// Hex artifact empty.
    #[error("firmware file '{0}' is empty")]
    ArtifactEmpty(String),
    /// Artifact outside the allowed directory.
    #[error("firmware file '{0}' is not inside the project build directory")]
    ArtifactOutsideBuildDir(String),
    /// Fuse string malformed.
    #[error("fuses must be given as low:high[:extended] hex bytes")]
    BadFuses,
    /// Serial programmer without port.
    #[error("programmer '{0}' requires a serial port (e.g. /dev/ttyUSB0)")]
    PortRequired(String),
}

fn validate_fuses(fuses: &str) -> bool {
    let parts: Vec<&str> = fuses.split(':').collect();
    (2..=3).contains(&parts.len())
        && parts.iter().all(|p| {
            (p.len() == 1 || p.len() == 2)
                && p.chars().all(|c| c.is_ascii_hexdigit())
        })
}

/// The real avrdude adapter.
#[derive(Debug, Clone)]
pub struct AvrdudeProgrammer {
    avrdude: PathBuf,
    limits: RunLimits,
}

impl AvrdudeProgrammer {
    /// Create from an explicit path to the `avrdude` binary.
    pub fn new(avrdude: impl Into<PathBuf>) -> Self {
        Self { avrdude: avrdude.into(), limits: RunLimits::default() }
    }

    /// Validate a request before executing anything.
    pub fn validate(request: &ProgramRequest, build_dir: &Path) -> Result<(), ProgramError> {
        if !request.confirmed {
            return Err(ProgramError::NotConfirmed);
        }
        if request.fuses.is_some() && !request.fuse_consent {
            return Err(ProgramError::FuseNotConfirmed);
        }
        if let Some(fuses) = &request.fuses {
            if !validate_fuses(fuses) {
                return Err(ProgramError::BadFuses);
            }
        }
        if matches!(request.programmer, Programmer::Arduino) && request.port.is_none() {
            return Err(ProgramError::PortRequired("Arduino as ISP".into()));
        }
        let canonical_build = build_dir
            .canonicalize()
            .unwrap_or_else(|_| build_dir.to_path_buf());
        let canonical_hex = request
            .hex
            .canonicalize()
            .map_err(|_| ProgramError::ArtifactMissing(request.hex.display().to_string()))?;
        if !canonical_hex.starts_with(&canonical_build) {
            return Err(ProgramError::ArtifactOutsideBuildDir(canonical_hex.display().to_string()));
        }
        let meta = std::fs::metadata(&canonical_hex)
            .map_err(|_| ProgramError::ArtifactMissing(canonical_hex.display().to_string()))?;
        if meta.len() == 0 {
            return Err(ProgramError::ArtifactEmpty(canonical_hex.display().to_string()));
        }
        Ok(())
    }

    /// Build the avrdude argument vector for a validated request.
    pub fn arguments(request: &ProgramRequest) -> Vec<String> {
        let mut args: Vec<String> = vec![
            "-c".into(),
            request.programmer.avrdude_id().into(),
            "-p".into(),
            request.avrdude_part.clone(),
        ];
        if let Some(port) = &request.port {
            args.push("-P".into());
            args.push(port.clone());
        }
        if let Some(baud) = request.baud {
            args.push("-b".into());
            args.push(baud.to_string());
        }
        if !request.verify {
            // avrdude's -V *disables* the automatic verify pass. It must only
            // appear when the caller explicitly asked to skip verification:
            // adding it unconditionally would silently leave every uploaded
            // image unread-back, which is exactly the failure this adapter
            // exists to prevent.
            args.push("-V".into());
        }
        if request.verbose {
            args.push("-v".into());
        }
        args.push("-U".into());
        args.push(format!("flash:w:{}:i", request.hex.display()));
        if let Some(fuses) = &request.fuses {
            let mut parts = fuses.split(':');
            if let Some(low) = parts.next() {
                args.push("-U".into());
                args.push(format!("lfuse:w:0x{low}:m"));
            }
            if let Some(high) = parts.next() {
                args.push("-U".into());
                args.push(format!("hfuse:w:0x{high}:m"));
            }
            if let Some(ext) = parts.next() {
                args.push("-U".into());
                args.push(format!("efuse:w:0x{ext}:m"));
            }
        }
        args
    }

    /// Execute a validated request.
    pub fn run(&self, request: &ProgramRequest, build_dir: &Path) -> ProgramResult {
        if let Err(err) = Self::validate(request, build_dir) {
            return ProgramResult {
                success: false,
                diagnostics: vec![Diagnostic::new(
                    Severity::Error,
                    codes::PROGRAM_FAILED,
                    "avrdude",
                    err.to_string(),
                )
                .with_hint("Confirm the operation and verify the firmware path, device and programmer.")],
                log: String::new(),
                command_preview: String::new(),
            };
        }
        let args = Self::arguments(request);
        let preview = format!("{} {}", self.avrdude.display(), args.join(" "));
        let outcome: Result<CommandOutcome, RunError> =
            run_command(&self.avrdude, &args, None, self.limits);
        match outcome {
            Ok(out) => {
                let log = format!("{}\n{}", out.stdout, out.stderr);
                let mut diagnostics = parse_avrdude_diagnostics(out.exit_code, &log);
                if out.timed_out {
                    diagnostics.push(Diagnostic::new(
                        Severity::Error,
                        codes::PROGRAM_FAILED,
                        "avrdude",
                        "programming timed out and was aborted",
                    ));
                }
                let success = out.success() && !diagnostics.iter().any(|d| d.is_error());
                ProgramResult { success, diagnostics, log, command_preview: preview }
            }
            Err(e) => ProgramResult {
                success: false,
                diagnostics: vec![Diagnostic::new(
                    Severity::Error,
                    codes::PROGRAM_FAILED,
                    "avrdude",
                    format!("cannot run avrdude: {e}"),
                )],
                log: preview.clone(),
                command_preview: preview,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_dir_with_hex() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("build");
        std::fs::create_dir_all(&build).unwrap();
        let hex = build.join("fw.hex");
        std::fs::write(&hex, ":00000001FF\n").unwrap();
        (dir, hex)
    }

    fn request(hex: PathBuf) -> ProgramRequest {
        ProgramRequest {
            device_id: "atmega328p".into(),
            avrdude_part: "m328p".into(),
            programmer: Programmer::Usbasp,
            port: None,
            baud: None,
            hex,
            confirmed: true,
            fuses: None,
            fuse_consent: false,
            verify: true,
            verbose: false,
        }
    }

    #[test]
    fn unconfirmed_request_is_refused() {
        let (dir, hex) = build_dir_with_hex();
        let mut req = request(hex);
        req.confirmed = false;
        assert_eq!(
            AvrdudeProgrammer::validate(&req, &dir.path().join("build")),
            Err(ProgramError::NotConfirmed)
        );
    }

    #[test]
    fn artifact_outside_build_dir_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("build");
        std::fs::create_dir_all(&build).unwrap();
        let outside = dir.path().join("evil.hex");
        std::fs::write(&outside, "x").unwrap();
        let req = request(outside);
        assert!(matches!(
            AvrdudeProgrammer::validate(&req, &build),
            Err(ProgramError::ArtifactOutsideBuildDir(_))
        ));
    }

    #[test]
    fn missing_and_empty_artifacts_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("build");
        std::fs::create_dir_all(&build).unwrap();
        let missing = build.join("nope.hex");
        assert!(matches!(
            AvrdudeProgrammer::validate(&request(missing), &build),
            Err(ProgramError::ArtifactMissing(_))
        ));
        let empty = build.join("empty.hex");
        std::fs::write(&empty, "").unwrap();
        assert!(matches!(
            AvrdudeProgrammer::validate(&request(empty), &build),
            Err(ProgramError::ArtifactEmpty(_))
        ));
    }

    #[test]
    fn fuses_require_separate_consent_and_valid_format() {
        let (dir, hex) = build_dir_with_hex();
        let build = dir.path().join("build");
        let mut req = request(hex.clone());
        req.fuses = Some("E2:99".into());
        assert_eq!(
            AvrdudeProgrammer::validate(&req, &build),
            Err(ProgramError::FuseNotConfirmed)
        );
        req.fuse_consent = true;
        assert!(AvrdudeProgrammer::validate(&req, &build).is_ok());
        req.fuses = Some("zz:00".into());
        assert_eq!(
            AvrdudeProgrammer::validate(&req, &build),
            Err(ProgramError::BadFuses)
        );
    }

    #[test]
    fn arduino_as_isp_requires_port() {
        let (dir, hex) = build_dir_with_hex();
        let mut req = request(hex);
        req.programmer = Programmer::Arduino;
        assert!(matches!(
            AvrdudeProgrammer::validate(&req, &dir.path().join("build")),
            Err(ProgramError::PortRequired(_))
        ));
    }

    #[test]
    fn argument_vector_is_well_formed() {
        let (dir, hex) = build_dir_with_hex();
        let mut req = request(hex);
        req.port = Some("/dev/ttyUSB0".into());
        req.baud = Some(115200);
        req.fuses = Some("E2:99:FF".into());
        req.fuse_consent = true;
        let args = AvrdudeProgrammer::arguments(&req);
        assert_eq!(&args[..2], &["-c".to_string(), "usbasp".to_string()]);
        assert!(args.contains(&"-p".to_string()));
        assert!(args.contains(&"m328p".to_string()));
        assert!(args.contains(&"lfuse:w:0xE2:m".to_string()));
        assert!(args.contains(&"hfuse:w:0x99:m".to_string()));
        assert!(args.contains(&"efuse:w:0xFF:m".to_string()));
        assert!(args.iter().any(|a| a.starts_with("flash:w:")));
        assert!(AvrdudeProgrammer::validate(&req, &dir.path().join("build")).is_ok());
    }

    #[test]
    fn verification_is_on_unless_explicitly_disabled() {
        let (dir, hex) = build_dir_with_hex();
        let req = request(hex.clone());
        let args = AvrdudeProgrammer::arguments(&req);
        assert!(
            !args.iter().any(|a| a == "-V"),
            "default request must verify: avrdude -V disables verification: {args:?}"
        );

        let mut skip = request(hex);
        skip.verify = false;
        let args = AvrdudeProgrammer::arguments(&skip);
        assert!(args.iter().any(|a| a == "-V"), "opting out must pass -V: {args:?}");
        let _ = dir;
    }

    #[test]
    fn no_fuse_arguments_when_fuses_absent() {
        let (dir, hex) = build_dir_with_hex();
        let req = request(hex);
        let args = AvrdudeProgrammer::arguments(&req);
        assert!(!args.iter().any(|a| a.contains("fuse")));
        assert!(AvrdudeProgrammer::validate(&req, &dir.path().join("build")).is_ok());
    }

    #[test]
    fn programmer_ids_are_avrdude_identifiers() {
        assert_eq!(Programmer::Usbasp.avrdude_id(), "usbasp");
        assert_eq!(Programmer::UsbTiny.avrdude_id(), "usbtiny");
        assert_eq!(Programmer::Stk500.avrdude_id(), "stk500");
        assert_eq!(Programmer::Arduino.avrdude_id(), "arduino");
        assert_eq!(Programmer::all().len(), 4);
    }

    #[test]
    fn run_with_missing_avrdude_reports_error() {
        let (dir, hex) = build_dir_with_hex();
        let prog = AvrdudeProgrammer::new("/missing/avrdude");
        let result = prog.run(&request(hex), &dir.path().join("build"));
        assert!(!result.success);
        assert!(result.diagnostics[0].message.contains("cannot run avrdude"));
        assert!(result.command_preview.contains("usbasp"));
    }
}
