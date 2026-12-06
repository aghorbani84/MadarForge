//! `avr-gcc` build orchestration.
//!
//! The builder produces exactly the artifacts MadarForge promises in the UI:
//! ELF (with debug info for both profiles), Intel HEX for the programmer, a
//! linker MAP, and an optional disassembly listing. Memory usage is parsed
//! from real `avr-size` output and cross-checked against the device profile.

use std::path::{Path, PathBuf};
use std::time::Instant;

use madarforge_core::app::{BuildArtifacts, BuildOutcome, MemoryReport, ProjectBuilder};
use madarforge_core::diagnostics::codes;
use madarforge_core::{Diagnostic, Project, Severity};

use crate::diagnose::{parse_gcc_diagnostics, parse_avrdude_diagnostics};
use crate::run::{run_command, CommandOutcome, RunLimits};

/// Which `avr-size` output format to query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryReportSource {
    /// `avr-size -A` (per-section, parseable everywhere).
    AvrSizeA,
    /// `avr-size --format=avr --mcu=` (modern avr-gcc).
    AvrSizeFormat,
}

/// Resolved tool paths and policy for a build.
#[derive(Debug, Clone)]
pub struct BuildConfig {
    /// `avr-gcc` path.
    pub gcc: PathBuf,
    /// `avr-objcopy` path.
    pub objcopy: PathBuf,
    /// `avr-size` path.
    pub size: PathBuf,
    /// Toolchain root prefix used to derive sibling tools when possible.
    pub prefix: Option<PathBuf>,
    /// Extra flags appended to every invocation (advanced).
    pub extra_flags: Vec<String>,
    /// Preferred size format.
    pub size_source: MemoryReportSource,
    /// Per-process limits.
    pub limits: RunLimits,
}

impl BuildConfig {
    /// Derive a configuration from a toolchain root (e.g. `/usr/bin`), if all
    /// required tools exist there.
    pub fn from_tool_root(root: &Path) -> Option<Self> {
        let gcc = root.join("avr-gcc");
        let objcopy = root.join("avr-objcopy");
        let size = root.join("avr-size");
        if gcc.is_file() && objcopy.is_file() && size.is_file() {
            Some(Self {
                gcc,
                objcopy,
                size,
                prefix: Some(root.to_path_buf()),
                extra_flags: Vec::new(),
                size_source: MemoryReportSource::AvrSizeA,
                limits: RunLimits::default(),
            })
        } else {
            None
        }
    }

    /// Construct from explicit tool paths (used by tests with fake tools).
    pub fn new(gcc: impl Into<PathBuf>, objcopy: impl Into<PathBuf>, size: impl Into<PathBuf>) -> Self {
        Self {
            gcc: gcc.into(),
            objcopy: objcopy.into(),
            size: size.into(),
            prefix: None,
            extra_flags: Vec::new(),
            size_source: MemoryReportSource::AvrSizeA,
            limits: RunLimits::default(),
        }
    }
}

/// The real builder.
#[derive(Debug, Clone)]
pub struct AvrGccBuilder {
    config: BuildConfig,
}

impl AvrGccBuilder {
    /// Create a builder from a resolved configuration.
    pub fn new(config: BuildConfig) -> Self {
        Self { config }
    }

    /// Access the configuration.
    pub fn config(&self) -> &BuildConfig {
        &self.config
    }

    fn flags_for(&self, project: &Project) -> Result<Vec<String>, String> {
        let dev = project.file.mcu().map_err(|e| e.to_string())?;
        let mut flags: Vec<String> = vec![
            format!("-mmcu={}", dev.gcc_mcu),
            format!("-DF_CPU={}UL", project.file.project.clock_hz),
            "-Wall".into(),
            "-Wextra".into(),
            "-std=gnu11".into(),
            "-ffunction-sections".into(),
            "-fdata-sections".into(),
        ];
        for f in project.file.build.profile.optimization_flags() {
            flags.push((*f).into());
        }
        for d in &project.file.build.defines {
            flags.push(format!("-D{d}"));
        }
        for inc in &project.file.build.include_dirs {
            let rel = madarforge_core::paths::from_project_string(inc).map_err(|e| e.to_string())?;
            flags.push("-I".into());
            flags.push(project.root.join(rel).display().to_string());
        }
        flags.extend(project.file.build.extra_flags.iter().cloned());
        flags.extend(self.config.extra_flags.iter().cloned());
        Ok(flags)
    }
}

fn combine(out: &CommandOutcome) -> String {
    format!("{}\n{}", out.stdout, out.stderr)
}

fn tool_failure(program: &Path, out: &CommandOutcome) -> Diagnostic {
    if out.timed_out {
        Diagnostic::new(
            Severity::Error,
            codes::COMPILE_FAILED,
            program.display().to_string(),
            format!("{} exceeded its time limit", program.display()),
        )
        .with_hint("The build was killed to protect the UI. Check for an infinite macro expansion or a hung tool.")
    } else {
        Diagnostic::new(
            Severity::Error,
            codes::COMPILE_FAILED,
            program.display().to_string(),
            format!("{} exited with {:?}", program.display(), out.exit_code),
        )
    }
}

impl ProjectBuilder for AvrGccBuilder {
    fn build(&self, project: &Project) -> BuildOutcome {
        let started = Instant::now();
        let mut diagnostics: Vec<Diagnostic> = Vec::new();
        let mut log = String::new();
        let mut artifacts = BuildArtifacts::default();
        let build_dir = project.build_dir();
        if let Err(e) = std::fs::create_dir_all(&build_dir) {
            diagnostics.push(Diagnostic::new(
                Severity::Error,
                codes::ARTIFACT_MISSING,
                "build",
                format!("cannot create build directory: {e}"),
            ));
            return BuildOutcome {
                success: false,
                diagnostics,
                artifacts,
                memory: None,
                duration_ms: started.elapsed().as_millis(),
                cancelled: false,
                log,
            };
        }

        let flags = match self.flags_for(project) {
            Ok(flags) => flags,
            Err(e) => {
                diagnostics.push(Diagnostic::new(Severity::Error, codes::PROJECT_PARSE, "project", e));
                return BuildOutcome {
                    success: false,
                    diagnostics,
                    artifacts,
                    memory: None,
                    duration_ms: started.elapsed().as_millis(),
                    cancelled: false,
                    log,
                };
            }
        };

        let stem = project.firmware_stem();
        let elf = build_dir.join(format!("{stem}.elf"));
        let hex = build_dir.join(format!("{stem}.hex"));
        let map = build_dir.join(format!("{stem}.map"));
        let lst = build_dir.join(format!("{stem}.lst"));

        let sources = match project.resolved_sources() {
            Ok(s) => s,
            Err(e) => {
                diagnostics.push(Diagnostic::new(Severity::Error, codes::PROJECT_PATH, "project", e.to_string()));
                return BuildOutcome {
                    success: false,
                    diagnostics,
                    artifacts,
                    memory: None,
                    duration_ms: started.elapsed().as_millis(),
                    cancelled: false,
                    log,
                };
            }
        };

        // ---- compile + link -------------------------------------------------
        let mut args: Vec<String> = flags.clone();
        for src in &sources {
            args.push(src.display().to_string());
        }
        args.push("-o".into());
        args.push(elf.display().to_string());
        args.push(format!("-Wl,-Map={}", map.display()));
        args.push("-Wl,--gc-sections".into());

        let gcc_out = match run_command(&self.config.gcc, &args, None, self.config.limits) {
            Ok(out) => out,
            Err(e) => {
                diagnostics.push(Diagnostic::new(
                    Severity::Error,
                    codes::COMPILE_FAILED,
                    "avr-gcc",
                    format!("cannot run avr-gcc: {e}"),
                ));
                return BuildOutcome {
                    success: false,
                    diagnostics,
                    artifacts,
                    memory: None,
                    duration_ms: started.elapsed().as_millis(),
                    cancelled: false,
                    log,
                };
            }
        };
        log.push_str(&combine(&gcc_out));
        diagnostics.extend(parse_gcc_diagnostics(&combine(&gcc_out)));
        if !gcc_out.success() {
            diagnostics.push(tool_failure(&self.config.gcc, &gcc_out));
            if map.is_file() {
                artifacts.map = Some(map);
            }
            return BuildOutcome {
                success: false,
                diagnostics,
                artifacts,
                memory: None,
                duration_ms: started.elapsed().as_millis(),
                cancelled: false,
                log,
            };
        }
        artifacts.elf = Some(elf.clone());
        artifacts.map = Some(map.clone());

        // ---- ELF -> HEX -----------------------------------------------------
        let obj_args = vec![
            "-O".to_string(),
            "ihex".into(),
            "-R".into(),
            ".eeprom".into(),
            elf.display().to_string(),
            hex.display().to_string(),
        ];
        let obj_out = match run_command(&self.config.objcopy, &obj_args, None, self.config.limits) {
            Ok(out) => out,
            Err(e) => {
                diagnostics.push(Diagnostic::new(
                    Severity::Error,
                    codes::ARTIFACT_MISSING,
                    "avr-objcopy",
                    format!("cannot run avr-objcopy: {e}"),
                ));
                return BuildOutcome {
                    success: false,
                    diagnostics,
                    artifacts,
                    memory: None,
                    duration_ms: started.elapsed().as_millis(),
                    cancelled: false,
                    log,
                };
            }
        };
        log.push_str(&combine(&obj_out));
        if !obj_out.success() || !hex.is_file() {
            diagnostics.push(tool_failure(&self.config.objcopy, &obj_out));
            diagnostics.push(Diagnostic::new(
                Severity::Error,
                codes::ARTIFACT_MISSING,
                "avr-objcopy",
                "HEX artifact was not produced",
            ));
            return BuildOutcome {
                success: false,
                diagnostics,
                artifacts,
                memory: None,
                duration_ms: started.elapsed().as_millis(),
                cancelled: false,
                log,
            };
        }
        artifacts.hex = Some(hex.clone());

        // ---- listing (best effort) -----------------------------------------
        if let Some(prefix) = &self.config.prefix {
            let objdump = prefix.join("avr-objdump");
            if objdump.is_file() {
                let lst_args = vec![
                    "-h".into(),
                    "-S".into(),
                    elf.display().to_string(),
                ];
                if let Ok(out) = run_command(&objdump, &lst_args, None, self.config.limits) {
                    if out.success() && !out.stdout.is_empty() && std::fs::write(&lst, &out.stdout).is_ok() {
                        artifacts.lst = Some(lst.clone());
                    }
                }
            }
        }

        // ---- memory report --------------------------------------------------
        let size_out = match self.config.size_source {
            MemoryReportSource::AvrSizeA => {
                run_command(&self.config.size, &["-A".into(), elf.display().to_string()], None, self.config.limits)
            }
            MemoryReportSource::AvrSizeFormat => run_command(
                &self.config.size,
                &[
                    "--format=avr".into(),
                    format!("--mcu={}", project.file.project.mcu),
                    elf.display().to_string(),
                ],
                None,
                self.config.limits,
            ),
        };
        let memory = match size_out {
            Ok(out) if out.success() => {
                log.push_str(&combine(&out));
                let report = match self.config.size_source {
                    MemoryReportSource::AvrSizeA => parse_size_a(&out.stdout),
                    MemoryReportSource::AvrSizeFormat => parse_size_format_avr(&out.stdout),
                };
                match (report, project.file.mcu()) {
                    (Some(mut m), Ok(dev)) => {
                        m.flash_total = dev.flash_bytes;
                        m.sram_total = dev.sram_bytes;
                        Some(m)
                    }
                    (Some(m), Err(_)) => Some(m),
                    (None, _) => None,
                }
            }
            Ok(out) => {
                log.push_str(&combine(&out));
                diagnostics.push(Diagnostic::new(
                    Severity::Warning,
                    codes::ARTIFACT_MISSING,
                    "avr-size",
                    "memory usage could not be determined",
                ));
                None
            }
            Err(e) => {
                diagnostics.push(Diagnostic::new(
                    Severity::Warning,
                    codes::ARTIFACT_MISSING,
                    "avr-size",
                    format!("avr-size failed: {e}"),
                ));
                None
            }
        };

        let success = artifacts.elf.is_some()
            && artifacts.hex.is_some()
            && !diagnostics.iter().any(|d| d.is_error());
        BuildOutcome {
            success,
            diagnostics,
            artifacts,
            memory,
            duration_ms: started.elapsed().as_millis(),
            cancelled: false,
            log,
        }
    }

    fn backend_name(&self) -> &str {
        "avr-gcc"
    }
}

/// Parse `avr-size -A` output.
///
/// Example:
/// ```text
/// firmware.elf  :
/// section                    size      addr
/// .data                        16   8388864
/// .text                       274         0
/// .bss                          8   8388880
/// .eeprom                       0   8388864
/// Total                       ...
/// ```
pub fn parse_size_a(text: &str) -> Option<MemoryReport> {
    let mut text_bytes: u32 = 0;
    let mut data_bytes: u32 = 0;
    let mut bss_bytes: u32 = 0;
    let mut eeprom_bytes: u32 = 0;
    let mut saw_section = false;
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(name) = fields.next() else { continue };
        let Some(size_str) = fields.next() else { continue };
        let Ok(size) = size_str.parse::<u32>() else { continue };
        saw_section = true;
        match name {
            ".text" | ".bootloader" | ".fini" | ".init" | ".vectors" | ".progmem" => text_bytes += size,
            ".data" => data_bytes += size,
            ".bss" | ".noinit" => bss_bytes += size,
            ".eeprom" => eeprom_bytes += size,
            _ => {
                // Other flash-resident sections are counted as flash unless
                // they are clearly debug (non-alloc) sections.
                if name.starts_with(".debug")
                    || name.starts_with(".comment")
                    || name.starts_with(".symtab")
                    || name.starts_with(".strtab")
                    || name.starts_with(".shstrtab")
                    || name.starts_with(".stab")
                {
                    continue;
                }
                if name.starts_with(".rodata") || name.starts_with(".gnu") {
                    text_bytes += size;
                }
            }
        }
    }
    if !saw_section {
        return None;
    }
    Some(MemoryReport {
        flash_used: text_bytes + data_bytes,
        sram_used: data_bytes + bss_bytes,
        eeprom_used: eeprom_bytes,
        flash_total: 0,
        sram_total: 0,
    })
}

/// Parse `avr-size --format=avr` output.
/// ```text
/// AVR Memory Usage
/// ----------------
/// Device: atmega328p
/// Program:     274 bytes (0.8% Full)
/// Data:         24 bytes (1.2% Full)
/// ```
pub fn parse_size_format_avr(text: &str) -> Option<MemoryReport> {
    let mut report = MemoryReport::default();
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Program:") {
            if let Some(n) = first_number(rest) {
                report.flash_used = n;
                found = true;
            }
        } else if let Some(rest) = line.strip_prefix("Data:") {
            if let Some(n) = first_number(rest) {
                report.sram_used = n;
                found = true;
            }
        } else if let Some(rest) = line.strip_prefix("EEPROM:") {
            if let Some(n) = first_number(rest) {
                report.eeprom_used = n;
            }
        }
    }
    if found {
        Some(report)
    } else {
        None
    }
}

fn first_number(s: &str) -> Option<u32> {
    s.split_whitespace().next()?.trim_end_matches(',').parse().ok()
}

/// Parse avrdude output for diagnostics (re-export convenience used by the CLI).
pub fn avrdude_diagnostics(exit_code: Option<i32>, output: &str) -> Vec<Diagnostic> {
    parse_avrdude_diagnostics(exit_code, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE_A: &str = "\
firmware.elf  :
section            size      addr
.data                 2   8388704
.text               274         0
.bss                  4   8388706
.rodata              16         0
.eeprom               0   8388864
.debug_info        1024         0
Total              ...
";

    #[test]
    fn parses_avr_size_a() {
        let m = parse_size_a(SIZE_A).unwrap();
        assert_eq!(m.flash_used, 274 + 16 + 2);
        assert_eq!(m.sram_used, 2 + 4);
        assert_eq!(m.eeprom_used, 0);
    }

    #[test]
    fn parses_avr_size_format_avr() {
        let text = "AVR Memory Usage\n----------------\nDevice: atmega328p\n\nProgram:     274 bytes (0.8% Full)\n(.text + .data + .bootloader)\n\nData:         24 bytes (1.2% Full)\n(.data + .bss + .noinit)\n\n";
        let m = parse_size_format_avr(text).unwrap();
        assert_eq!(m.flash_used, 274);
        assert_eq!(m.sram_used, 24);
    }

    #[test]
    fn unparseable_size_output_is_none() {
        assert!(parse_size_a("nothing useful here").is_none());
        assert!(parse_size_format_avr("garbage").is_none());
    }

    // ---- integration with fake GCC tools --------------------------------

    struct FakeTools {
        _dir: tempfile::TempDir,
        config: BuildConfig,
    }

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::io::Write as _;
        let path = dir.join(name);
        {
            let mut f = std::fs::File::create(&path).unwrap();
            f.write_all(format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
            f.sync_all().unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    fn fake_tools(behavior: &str) -> FakeTools {
        let dir = tempfile::tempdir().unwrap();
        let gcc = match behavior {
            "ok" | "nohex" => script(dir.path(), "avr-gcc", "for a in \"$@\"; do if [ \"$prev\" = \"-o\" ]; then : > \"$a\"; fi; prev=\"$a\"; done; echo ok"),
            "fail" => script(dir.path(), "avr-gcc", "echo 'src/main.c:3:1: error: bad' 1>&2; exit 1"),
            _ => unreachable!(),
        };
        let objcopy = match behavior {
            "nohex" => script(dir.path(), "avr-objcopy", "exit 0"),
            _ => script(dir.path(), "avr-objcopy", "for a in \"$@\"; do last=\"$a\"; done; : > \"$last\""),
        };
        let size = script(dir.path(), "avr-size", "cat <<'EOF'\n.data 2 0\n.text 100 0\n.bss 4 0\nEOF");
        let config = BuildConfig::new(gcc, objcopy, size);
        FakeTools { _dir: dir, config }
    }

    fn sample_project(dir: &Path) -> Project {
        let file = madarforge_core::ProjectFile::new("blink", "atmega328p").unwrap();
        Project::create(dir, file, "int main(void){}\n", false).unwrap()
    }

    #[test]
    fn successful_build_produces_all_artifacts() {
        let tools = fake_tools("ok");
        let dir = tempfile::tempdir().unwrap();
        let project = sample_project(&dir.path().join("p"));
        let outcome = AvrGccBuilder::new(tools.config).build(&project);
        assert!(outcome.success, "diagnostics: {:?}", outcome.diagnostics);
        assert!(outcome.artifacts.elf.is_some());
        assert!(outcome.artifacts.hex.is_some());
        assert!(outcome.artifacts.map.is_some());
        let mem = outcome.memory.unwrap();
        assert_eq!(mem.flash_used, 102);
        assert_eq!(mem.sram_used, 6);
        assert_eq!(mem.flash_total, 32 * 1024);
        assert_eq!(mem.sram_total, 2048);
    }

    #[test]
    fn compile_failure_is_reported_with_location_and_no_artifacts() {
        let tools = fake_tools("fail");
        let dir = tempfile::tempdir().unwrap();
        let project = sample_project(&dir.path().join("p"));
        let outcome = AvrGccBuilder::new(tools.config).build(&project);
        assert!(!outcome.success);
        assert!(outcome.artifacts.hex.is_none());
        assert!(outcome.diagnostics.iter().any(|d| d.file.as_deref() == Some("src/main.c")));
        assert!(outcome.error_count() >= 1);
    }

    #[test]
    fn missing_hex_artifact_fails_the_build() {
        let tools = fake_tools("nohex");
        let dir = tempfile::tempdir().unwrap();
        let project = sample_project(&dir.path().join("p"));
        let outcome = AvrGccBuilder::new(tools.config).build(&project);
        assert!(!outcome.success);
        assert!(outcome
            .diagnostics
            .iter()
            .any(|d| d.code == codes::ARTIFACT_MISSING));
    }

    #[test]
    fn missing_gcc_binary_yields_error_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        let project = sample_project(&dir.path().join("p"));
        let config = BuildConfig::new("/missing/avr-gcc", "/missing/objcopy", "/missing/size");
        let outcome = AvrGccBuilder::new(config).build(&project);
        assert!(!outcome.success);
        assert!(outcome.diagnostics[0].message.contains("cannot run avr-gcc"));
    }

    #[test]
    fn build_config_from_tool_root_requires_all_tools() {
        let dir = tempfile::tempdir().unwrap();
        assert!(BuildConfig::from_tool_root(dir.path()).is_none());
        std::fs::write(dir.path().join("avr-gcc"), "").unwrap();
        std::fs::write(dir.path().join("avr-objcopy"), "").unwrap();
        std::fs::write(dir.path().join("avr-size"), "").unwrap();
        assert!(BuildConfig::from_tool_root(dir.path()).is_some());
    }

    #[test]
    fn builder_reports_backend_name() {
        let tools = fake_tools("ok");
        assert_eq!(AvrGccBuilder::new(tools.config).backend_name(), "avr-gcc");
    }
}
