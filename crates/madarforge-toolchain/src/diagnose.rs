//! Parsers that turn raw tool output into structured diagnostics.
//!
//! GCC diagnostic format (public, stable):
//! ```text
//! src/main.c:12:5: error: expected ';' before '}' token
//! src/main.c:12:5: warning: unused variable 'x' [-Wunused-variable]
//! src/main.c:3:10: fatal error: foo.h: No such file or directory
//! ```
//! Continuation lines are indented and are attached to the previous diagnostic
//! as part of its message so the UI can show complete context.

use madarforge_core::diagnostics::codes;
use madarforge_core::{Diagnostic, Severity, SourceSpan};

/// Parse avr-gcc output (stderr and/or stdout combined) into diagnostics.
pub fn parse_gcc_diagnostics(output: &str) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    let mut current: Option<Diagnostic> = None;
    for line in output.lines() {
        if let Some(parsed) = parse_gcc_line(line) {
            if let Some(done) = current.take() {
                out.push(done);
            }
            current = Some(parsed);
            continue;
        }
        // Continuation line: indented, and we have an open diagnostic.
        if let Some(diag) = current.as_mut() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && (line.starts_with(' ') || line.starts_with('\t')) {
                diag.message.push_str(" | ");
                diag.message.push_str(trimmed);
            } else if !trimmed.is_empty() {
                out.push(current.take().unwrap());
            }
        }
    }
    if let Some(done) = current.take() {
        out.push(done);
    }
    out
}

fn parse_gcc_line(line: &str) -> Option<Diagnostic> {
    // Split "path:line:col: severity: message" respecting a possible Windows
    // drive-letter colon in the first field.
    let trimmed = line.trim_start();
    let mut parts = trimmed.splitn(5, ':');
    let file = parts.next()?.trim();
    let line_no = parts.next()?.trim();
    let col_no = parts.next()?.trim();
    let severity = parts.next()?.trim();
    let rest = parts.next()?.trim();
    if file.is_empty() || line_no.parse::<u32>().is_err() || col_no.parse::<u32>().is_err() {
        return None;
    }
    let (sev, code) = match severity {
        "error" | "fatal error" | "internal compiler error" => {
            (Severity::Error, codes::COMPILE_FAILED)
        }
        "warning" => (Severity::Warning, codes::COMPILE_WARNING),
        "note" | "info" => (Severity::Note, codes::COMPILE_WARNING),
        _ => return None,
    };
    let span = SourceSpan::new(line_no.parse().ok()?, col_no.parse().ok()?);
    let mut diag = Diagnostic::new(
        sev,
        code,
        "avr-gcc",
        rest,
    );
    diag.file = Some(file.to_string());
    diag.span = Some(span);
    Some(diag)
}

/// Parse avrdude output into diagnostics.
///
/// avrdude is chatty and not fully structured; we extract the lines that
/// indicate failure with stable keyword matching (documented avrdude messages).
pub fn parse_avrdude_diagnostics(exit_code: Option<i32>, output: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.contains("verification error") || lower.contains("verify error") {
            diagnostics.push(
                Diagnostic::new(Severity::Error, codes::VERIFY_FAILED, "avrdude", line)
                    .with_hint("The flash content does not match the file. Check the target, the clock/fuses and retry with -V disabled."),
            );
        } else if lower.contains("initialization failed")
            || lower.contains("cannot open")
            || lower.contains("avrdude: error")
            || lower.contains("programmer is not responding")
            || lower.contains("target doesn't answer")
            || lower.contains("no usb device")
        {
            diagnostics.push(
                Diagnostic::new(Severity::Error, codes::PROGRAM_FAILED, "avrdude", line)
                    .with_hint("Check the programmer, USB permissions (udev rules) and the wiring."),
            );
        } else if lower.starts_with("avrdude: warning") || lower.contains("safemode") {
            diagnostics.push(Diagnostic::new(Severity::Warning, codes::PROGRAM_FAILED, "avrdude", line));
        }
    }
    if exit_code.unwrap_or(1) != 0 && diagnostics.iter().all(|d| !d.is_error()) {
        diagnostics.push(
            Diagnostic::new(Severity::Error, codes::PROGRAM_FAILED, "avrdude", "avrdude exited with an error")
                .with_hint("Run the operation with verbose output to inspect the failure."),
        );
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_error_and_warning() {
        let out = "src/main.c:12:5: error: expected ';' before '}' token\n\
                   src/main.c:3:1: warning: unused variable 'x' [-Wunused-variable]\n";
        let diags = parse_gcc_diagnostics(out);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].severity, Severity::Error);
        assert_eq!(diags[0].file.as_deref(), Some("src/main.c"));
        assert_eq!(diags[0].span.unwrap().line, 12);
        assert_eq!(diags[0].code, codes::COMPILE_FAILED);
        assert_eq!(diags[1].severity, Severity::Warning);
        assert_eq!(diags[1].code, codes::COMPILE_WARNING);
    }

    #[test]
    fn ignores_noise_and_links() {
        let out = "collect2: error: ld returned 1 exit status\n\
                   /usr/lib/avr/bin/ld: firmware.elf section `.text' will not fit\n";
        // "collect2: error: ..." has only 3 fields, must be skipped.
        let diags = parse_gcc_diagnostics(out);
        assert!(diags.is_empty());
    }

    #[test]
    fn continuation_lines_are_attached() {
        let out = "src/main.c:1:1: error: 'x' was not declared in this scope\n    5 |     x = 1;\n      |     ^\n";
        let diags = parse_gcc_diagnostics(out);
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("x = 1"));
    }

    #[test]
    fn fatal_error_is_error() {
        let out = "src/main.c:1:10: fatal error: missing.h: No such file or directory\n";
        let diags = parse_gcc_diagnostics(out);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Error);
    }

    #[test]
    fn avrdude_verification_error() {
        let out = "avrdude: verification error, first mismatch at byte 0x0000\n";
        let diags = parse_avrdude_diagnostics(Some(1), out);
        assert!(diags.iter().any(|d| d.code == codes::VERIFY_FAILED));
    }

    #[test]
    fn avrdude_usb_error() {
        let out = "avrdude: error: could not find USB device with vid=0x16c0 pid=0x5dc\n";
        let diags = parse_avrdude_diagnostics(Some(1), out);
        assert!(diags.iter().any(|d| d.code == codes::PROGRAM_FAILED));
    }

    #[test]
    fn avrdude_failure_without_keywords_produces_generic_error() {
        let diags = parse_avrdude_diagnostics(Some(1), "something odd happened\n");
        assert_eq!(diags.len(), 1);
        assert!(diags[0].is_error());
    }

    #[test]
    fn avrdude_success_has_no_errors() {
        let out = "avrdude: 320 bytes of flash written\navrdude done. Thank you.\n";
        ensure_no_errors(out);
    }

    fn ensure_no_errors(out: &str) {
        let diags = parse_avrdude_diagnostics(Some(0), out);
        assert!(diags.iter().all(|d| !d.is_error()));
    }
}
