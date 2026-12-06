//! Structured, machine-readable diagnostics shared by compiler, programmer,
//! simulator and the UI. Codes are stable (`MFxxxx`) and documented, which lets
//! automation and tests assert on them without parsing human text.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Severity of a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Hints and informational messages.
    Note,
    /// Something looks wrong but does not block the operation.
    Warning,
    /// The operation failed.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Note => f.write_str("note"),
            Severity::Warning => f.write_str("warning"),
            Severity::Error => f.write_str("error"),
        }
    }
}

/// A span inside a file (1-based line/column, byte offsets optional).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub column: u32,
    /// Optional 0-based byte offset.
    pub byte_offset: Option<u64>,
}

impl SourceSpan {
    /// Create a span from a 1-based line and column.
    pub fn new(line: u32, column: u32) -> Self {
        Self { line, column, byte_offset: None }
    }
}

/// One diagnostic emitted by a subsystem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Stable code such as `MF2001` (see docs/DIAGNOSTICS.md).
    pub code: String,
    /// Human-readable message, language-neutral (English).
    pub message: String,
    /// Severity.
    pub severity: Severity,
    /// Originating file, project-relative when possible.
    pub file: Option<String>,
    /// Position within `file`.
    pub span: Option<SourceSpan>,
    /// Suggested resolution.
    pub hint: Option<String>,
    /// Subsystem that produced it (`avr-gcc`, `avrdude`, `simavr`, ...).
    pub origin: String,
}

impl Diagnostic {
    /// Construct a new diagnostic with the required fields.
    pub fn new(severity: Severity, code: impl Into<String>, origin: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            severity,
            file: None,
            span: None,
            hint: None,
            origin: origin.into(),
        }
    }

    /// Attach a source location.
    pub fn at(mut self, file: impl Into<String>, span: SourceSpan) -> Self {
        self.file = Some(file.into());
        self.span = Some(span);
        self
    }

    /// Attach a resolution hint.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// True when this diagnostic blocks an operation.
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [{}] {}", self.severity, self.code, self.message)?;
        if let Some(file) = &self.file {
            f.write_str(" (")?;
            f.write_str(file)?;
            if let Some(span) = self.span {
                write!(f, ":{}:{}", span.line, span.column)?;
            }
            f.write_str(")")?;
        }
        Ok(())
    }
}

/// Stable diagnostic codes used across the workspace.
pub mod codes {
    /// Toolchain discovery: required tool missing.
    pub const TOOL_MISSING: &str = "MF1001";
    /// Toolchain discovery: tool exists but is not executable.
    pub const TOOL_NOT_EXECUTABLE: &str = "MF1002";
    /// Toolchain discovery: tool produced unparseable version output.
    pub const TOOL_VERSION_UNKNOWN: &str = "MF1003";
    /// avr-gcc: compilation failed.
    pub const COMPILE_FAILED: &str = "MF2001";
    /// avr-gcc: warning emitted.
    pub const COMPILE_WARNING: &str = "MF2002";
    /// avr-gcc: artifact (hex) missing after a "successful" build.
    pub const ARTIFACT_MISSING: &str = "MF2003";
    /// avrdude: programming failed.
    pub const PROGRAM_FAILED: &str = "MF3001";
    /// avrdude: verification mismatch.
    pub const VERIFY_FAILED: &str = "MF3002";
    /// simavr: simulation process exited with an error.
    pub const SIMULATION_FAILED: &str = "MF4001";
    /// simavr: engine reported an error line.
    pub const SIMULATION_ENGINE: &str = "MF4002";
    /// Project: schema too new for this build.
    pub const PROJECT_SCHEMA_NEWER: &str = "MF5001";
    /// Project: file could not be parsed.
    pub const PROJECT_PARSE: &str = "MF5002";
    /// Project: path escaped the project root.
    pub const PROJECT_PATH: &str = "MF5003";
    /// Schematic: electrical rule violation.
    pub const ERC: &str = "MF6001";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_includes_location() {
        let d = Diagnostic::new(Severity::Error, codes::COMPILE_FAILED, "avr-gcc", "expected ';'")
            .at("src/main.c", SourceSpan::new(12, 5));
        assert_eq!(d.to_string(), "error [MF2001] expected ';' (src/main.c:12:5)");
        assert!(d.is_error());
    }

    #[test]
    fn hint_is_optional() {
        let d = Diagnostic::new(Severity::Warning, codes::COMPILE_WARNING, "avr-gcc", "unused");
        assert!(d.hint.is_none());
        assert!(!d.is_error());
        assert_eq!(d.severity, Severity::Warning);
    }

    #[test]
    fn severity_ordering_is_note_warning_error() {
        assert!(Severity::Note < Severity::Warning);
        assert!(Severity::Warning < Severity::Error);
    }
}
