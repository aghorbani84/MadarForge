//! Toolchain discovery.
//!
//! Nothing is assumed to exist just because the OS is Linux: every tool is
//! probed, its version parsed, and its status reported explicitly. Custom
//! toolchain roots can be registered without root privileges.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use madarforge_core::diagnostics::codes;
use madarforge_core::{Diagnostic, Severity};

use crate::run::{run_command, RunLimits};

/// A tool that MadarForge can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tool {
    /// C compiler front-end for AVR.
    AvrGcc,
    /// C++ compiler front-end for AVR.
    AvrGxx,
    /// Assembler.
    AvrAs,
    /// Linker.
    AvrLd,
    /// Object copy (ELF -> HEX).
    AvrObjcopy,
    /// Section size reporter.
    AvrSize,
    /// Programmer.
    Avrdude,
    /// Simulator.
    Simavr,
    /// Debugger.
    AvrGdb,
}

impl Tool {
    /// Executable names to probe, in order.
    pub fn candidates(&self) -> &'static [&'static str] {
        match self {
            Tool::AvrGcc => &["avr-gcc"],
            Tool::AvrGxx => &["avr-g++"],
            Tool::AvrAs => &["avr-as"],
            Tool::AvrLd => &["avr-ld"],
            Tool::AvrObjcopy => &["avr-objcopy"],
            Tool::AvrSize => &["avr-size"],
            Tool::Avrdude => &["avrdude"],
            Tool::Simavr => &["simavr", "run_avr"],
            Tool::AvrGdb => &["avr-gdb"],
        }
    }

    /// Arguments used to query the version.
    fn version_args(&self) -> &'static [&'static str] {
        match self {
            Tool::Avrdude => &["-?"],
            _ => &["--version"],
        }
    }

    /// Package providing the tool on Arch Linux, for install hints.
    pub fn arch_package(&self) -> &'static str {
        match self {
            Tool::AvrGcc | Tool::AvrGxx | Tool::AvrAs | Tool::AvrLd | Tool::AvrObjcopy
            | Tool::AvrSize => "avr-gcc",
            Tool::Avrdude => "avrdude",
            Tool::Simavr => "simavr",
            Tool::AvrGdb => "avr-gdb",
        }
    }

    /// Whether the tool is required for a minimal working build+simulate flow.
    pub fn required(&self) -> bool {
        matches!(
            self,
            Tool::AvrGcc | Tool::AvrObjcopy | Tool::AvrSize
        )
    }

    /// All tools in display order.
    pub fn all() -> &'static [Tool] {
        &[
            Tool::AvrGcc,
            Tool::AvrGxx,
            Tool::AvrAs,
            Tool::AvrLd,
            Tool::AvrObjcopy,
            Tool::AvrSize,
            Tool::Avrdude,
            Tool::Simavr,
            Tool::AvrGdb,
        ]
    }

    /// Stable identifier, used in machine-readable reports.
    pub fn id(&self) -> &'static str {
        match self {
            Tool::AvrGcc => "avr-gcc",
            Tool::AvrGxx => "avr-g++",
            Tool::AvrAs => "avr-as",
            Tool::AvrLd => "avr-ld",
            Tool::AvrObjcopy => "avr-objcopy",
            Tool::AvrSize => "avr-size",
            Tool::Avrdude => "avrdude",
            Tool::Simavr => "simavr",
            Tool::AvrGdb => "avr-gdb",
        }
    }
}

/// Discovery status of one tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolchainStatus {
    /// Found, executable and version-parsed.
    Ready {
        /// Resolved executable path.
        path: PathBuf,
        /// Reported version line (first line of output).
        version: String,
    },
    /// Found but not executable.
    NotExecutable {
        /// Path that was found.
        path: PathBuf,
    },
    /// Not found on PATH or in custom roots.
    Missing,
}

/// Finding for one tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolInfo {
    /// Which tool.
    pub tool: Tool,
    /// Discovery status.
    pub status: ToolchainStatus,
    /// Actionable diagnostic when not ready.
    pub diagnostic: Option<Diagnostic>,
}

impl ToolInfo {
    /// True when the tool is ready to use.
    pub fn is_ready(&self) -> bool {
        matches!(self.status, ToolchainStatus::Ready { .. })
    }

    /// Resolved path when ready.
    pub fn path(&self) -> Option<&Path> {
        match &self.status {
            ToolchainStatus::Ready { path, .. } => Some(path),
            ToolchainStatus::NotExecutable { path } => Some(path),
            ToolchainStatus::Missing => None,
        }
    }
}

/// Full discovery report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainReport {
    /// Per-tool findings.
    pub tools: BTreeMap<&'static str, ToolInfo>,
}

impl ToolchainReport {
    /// Look up one tool's finding.
    pub fn get(&self, tool: Tool) -> Option<&ToolInfo> {
        self.tools.get(tool.id())
    }

    /// True when every required tool is ready.
    pub fn can_build(&self) -> bool {
        [Tool::AvrGcc, Tool::AvrObjcopy, Tool::AvrSize]
            .iter()
            .all(|t| self.get(*t).map(|i| i.is_ready()).unwrap_or(false))
    }

    /// True when a programmer is available (flashing is possible).
    pub fn can_program(&self) -> bool {
        self.get(Tool::Avrdude).map(|i| i.is_ready()).unwrap_or(false)
    }

    /// True when a simulator is available.
    pub fn can_simulate(&self) -> bool {
        self.get(Tool::Simavr).map(|i| i.is_ready()).unwrap_or(false)
    }

    /// Diagnostics for everything that is missing or broken.
    pub fn problems(&self) -> Vec<Diagnostic> {
        self.tools.values().filter_map(|i| i.diagnostic.clone()).collect()
    }
}

/// Locate an executable either in a custom root or on PATH.
fn locate(tool: &Tool, custom_roots: &[PathBuf]) -> Option<PathBuf> {
    for root in custom_roots {
        for candidate in tool.candidates() {
            let path = root.join(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for candidate in tool.candidates() {
            let path = dir.join(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Extract a version string from arbitrary tool output.
///
/// We deliberately do not attempt semantic-version parsing: tools print free
/// text, and claiming a parsed version we did not verify would be worse than
/// reporting the raw first meaningful line.
pub fn first_version_line(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && l.chars().any(|c| c.is_ascii_digit()))
        .map(|l| l.to_string())
}

/// Probe every tool.
///
/// `custom_roots` are searched before `PATH` so users can override.
pub fn detect_all(custom_roots: &[PathBuf]) -> ToolchainReport {
    let mut tools = BTreeMap::new();
    for tool in Tool::all() {
        let info = match locate(tool, custom_roots) {
            None => ToolInfo {
                tool: *tool,
                status: ToolchainStatus::Missing,
                diagnostic: Some(
                    Diagnostic::new(
                        if tool.required() { Severity::Error } else { Severity::Warning },
                        codes::TOOL_MISSING,
                        "toolchain",
                        format!("{} was not found", tool.id()),
                    )
                    .with_hint(format!(
                        "Install the '{}' package (pacman -S {}) or set a custom toolchain root.",
                        tool.arch_package(),
                        tool.arch_package()
                    )),
                ),
            },
            Some(path) if !is_executable(&path) => ToolInfo {
                tool: *tool,
                status: ToolchainStatus::NotExecutable { path: path.clone() },
                diagnostic: Some(
                    Diagnostic::new(
                        Severity::Error,
                        codes::TOOL_NOT_EXECUTABLE,
                        "toolchain",
                        format!("{} at {} is not executable", tool.id(), path.display()),
                    )
                    .with_hint("Check file permissions (chmod +x) or your toolchain root."),
                ),
            },
            Some(path) => {
                let args: Vec<String> = tool.version_args().iter().map(|s| s.to_string()).collect();
                let probe = run_command(
                    &path,
                    &args,
                    None,
                    RunLimits {
                        timeout: std::time::Duration::from_secs(5),
                        max_output_bytes: 8192,
                    },
                );
                match probe {
                    Ok(out) if out.exit_code.is_some() => {
                        let combined = format!("{}\n{}", out.stdout, out.stderr);
                        match first_version_line(&combined) {
                            Some(version) => ToolInfo {
                                tool: *tool,
                                status: ToolchainStatus::Ready { path, version },
                                diagnostic: None,
                            },
                            None => ToolInfo {
                                tool: *tool,
                                status: ToolchainStatus::Ready {
                                    path,
                                    version: "unknown".into(),
                                },
                                diagnostic: Some(Diagnostic::new(
                                    Severity::Warning,
                                    codes::TOOL_VERSION_UNKNOWN,
                                    "toolchain",
                                    format!("{} did not report a version", tool.id()),
                                )),
                            },
                        }
                    }
                    _ => ToolInfo {
                        tool: *tool,
                        status: ToolchainStatus::NotExecutable { path: path.clone() },
                        diagnostic: Some(Diagnostic::new(
                            Severity::Error,
                            codes::TOOL_NOT_EXECUTABLE,
                            "toolchain",
                            format!("{} at {} failed to run", tool.id(), path.display()),
                        )),
                    },
                }
            }
        };
        tools.insert(tool.id(), info);
    }
    ToolchainReport { tools }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_extraction() {
        let sample = "\n\navr-gcc (GCC) 14.2.0\nCopyright (C) 2024\n";
        assert_eq!(first_version_line(sample).unwrap(), "avr-gcc (GCC) 14.2.0");
        assert!(first_version_line("no digits here").is_none());
        assert!(first_version_line("").is_none());
    }

    #[test]
    fn missing_tools_are_reported_not_assumed() {
        // Detection searches PATH too, so this assertion must not depend on the
        // machine: a tool counts as present only through an executable file.
        let report = detect_all(&[PathBuf::from("/definitely/not/a/toolchain")]);
        for (id, info) in &report.tools {
            match &info.status {
                ToolchainStatus::Ready { path, .. }
                | ToolchainStatus::NotExecutable { path } => {
                    assert!(path.exists(), "{id} reported at a nonexistent path: {}", path.display());
                }
                ToolchainStatus::Missing => {}
            }
        }
        if !report.can_build() {
            assert!(report.problems().len() >= Tool::all().len());
        }
        // Whatever the host, every tool is described: a missing one carries an
        // install hint naming the Arch package, never a silent "assume present".
        let gcc = report.get(Tool::AvrGcc).unwrap();
        if gcc.status == ToolchainStatus::Missing {
            let hint = gcc.diagnostic.as_ref().unwrap().hint.as_deref().unwrap();
            assert!(hint.contains("avr-gcc"));
        }
    }

    #[test]
    fn required_vs_optional_severity() {
        // Severity is a property of the tool, independent of the host: a
        // missing required tool is an error, a missing optional one a warning.
        let report = detect_all(&[]);
        let objcopy = report.get(Tool::AvrObjcopy).unwrap();
        let gdb = report.get(Tool::AvrGdb).unwrap();
        if let Some(diagnostic) = &objcopy.diagnostic {
            assert_eq!(diagnostic.severity, Severity::Error);
        }
        if let Some(diagnostic) = &gdb.diagnostic {
            assert_eq!(diagnostic.severity, Severity::Warning);
        }
        assert!(Tool::AvrObjcopy.required());
        assert!(!Tool::AvrGdb.required());
    }

    #[test]
    fn custom_root_is_searched_first() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("avr-gcc");
        std::fs::write(&fake, "#!/bin/sh\necho 'avr-gcc (fake) 1.0'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let report = detect_all(&[dir.path().to_path_buf()]);
        let gcc = report.get(Tool::AvrGcc).unwrap();
        match &gcc.status {
            ToolchainStatus::Ready { path, version } => {
                assert_eq!(path, &fake);
                assert!(version.contains("avr-gcc"));
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn non_executable_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("avrdude");
        std::fs::write(&fake, "x").unwrap();
        let report = detect_all(&[dir.path().to_path_buf()]);
        assert!(matches!(
            report.get(Tool::Avrdude).unwrap().status,
            ToolchainStatus::NotExecutable { .. }
        ));
    }

    #[test]
    fn tool_metadata_is_complete() {
        for tool in Tool::all() {
            assert!(!tool.candidates().is_empty());
            assert!(!tool.arch_package().is_empty());
            assert!(!tool.id().is_empty());
        }
        assert!(Tool::AvrGcc.required());
        assert!(!Tool::Avrdude.required());
    }
}
