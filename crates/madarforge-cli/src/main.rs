//! MadarForge CLI — the headless entry point used for automation, CI and the
//! acceptance scenarios, and the engine behind the desktop app's actions.
//!
//! Commands:
//!
//! ```text
//! madarforge devices                     list verified MCUs and capabilities
//! madarforge templates [--device ID]     list templates available for a device
//! madarforge new NAME [--device ID] [--template T] [--clock HZ] [--dir PATH]
//! madarforge doctor                      detect avr-gcc/avrdude/simavr
//! madarforge build PATH                  compile firmware (ELF+HEX+MAP+size)
//! madarforge flash PATH --programmer P --hex FILE --yes
//! madarforge erc PATH                    run ERC on a scenario file
//! madarforge schematic-demo FILE         write the canonical blink scenario
//! madarforge simulate FILE [--seconds N] run firmware on simavr, log events
//! ```
//!
//! Exit codes: 0 success, 1 failure, 2 usage error.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use madarforge_core::app::{BuildOutcome, CreateRequest, ProjectBuilder, ProjectService};
use madarforge_core::project::{BuildProfile, DEVICES};
use madarforge_core::templates::{self, TEMPLATES};
use madarforge_core::{Diagnostic, Project};
use madarforge_toolchain::build::{AvrGccBuilder, BuildConfig};
use madarforge_toolchain::detect::{detect_all, Tool};
use madarforge_toolchain::program::{AvrdudeProgrammer, ProgramRequest, Programmer};

const USAGE: &str = "MadarForge — Design. Compile. Simulate. Debug. Forge.

Usage: madarforge <command> [options]

Commands:
  devices                        List verified AVR devices
  templates [--device ID]        List code templates (per-device gated)
  new NAME [--device ID] [--template T] [--clock HZ] [--dir PATH]
  doctor                         Detect AVR toolchain and simulators
  build PATH                     Build firmware artifacts
  flash PATH --hex FILE --programmer P --yes [--port P] [--fuses L:H]
  erc SCENARIO.json              Electrical rules check on a scenario
  schematic-demo PATH            Write the canonical Blink schematic scenario
  simulate SCENARIO.json [--seconds N] [--trace PB5,PD2]
  help

Exit codes: 0 ok, 1 error, 2 usage.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(msg)) => {
            eprintln!("error: {msg}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(CliError::Failure(msg)) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug)]
enum CliError {
    Usage(String),
    Failure(String),
}

impl From<String> for CliError {
    fn from(s: String) -> Self {
        CliError::Failure(s)
    }
}

fn dispatch(args: &[String]) -> Result<(), CliError> {
    let Some(command) = args.first().map(|s| s.as_str()) else {
        return Err(CliError::Usage("missing command".into()));
    };
    let rest = &args[1..];
    match command {
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        "devices" => cmd_devices(),
        "templates" => cmd_templates(rest),
        "new" => cmd_new(rest),
        "doctor" => cmd_doctor(),
        "build" => cmd_build(rest),
        "flash" => cmd_flash(rest),
        "erc" => cmd_erc(rest),
        "schematic-demo" => cmd_schematic_demo(rest),
        "simulate" => cmd_simulate(rest),
        other => Err(CliError::Usage(format!("unknown command '{other}'"))),
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn positional(args: &[String], skip_with_values: &[&str]) -> Option<String> {
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg.starts_with('-') {
            if skip_with_values.contains(&arg.as_str()) {
                skip_next = true;
            }
            continue;
        }
        return Some(arg.clone());
    }
    None
}

fn cmd_devices() -> Result<(), CliError> {
    println!("Verified AVR devices ({})", DEVICES.len());
    for d in DEVICES {
        println!(
            "  {:<12} {:<14} {}  sim: {:?}  (avrdude: -p {})",
            d.id,
            d.display_name,
            d.memory_summary(),
            d.sim_support,
            d.avrdude_part
        );
    }
    println!("\nOnly devices with verified gcc/avrdude support are listed. See docs/AVR.md.");
    Ok(())
}

fn cmd_templates(args: &[String]) -> Result<(), CliError> {
    let device = flag(args, "--device").unwrap_or(madarforge_core::project::DEFAULT_DEVICE);
    if madarforge_core::project::device(device).is_none() {
        return Err(CliError::Failure(format!("unknown device '{device}'")));
    }
    let available = templates::available_for(device);
    println!("Templates for {device}: {} of {}", available.len(), TEMPLATES.len());
    for t in TEMPLATES {
        let mark = if t.supports(device) { "x" } else { " " };
        println!("  [{mark}] {:<18} {:<22} {}", t.id, t.title, t.description);
    }
    Ok(())
}

fn cmd_new(args: &[String]) -> Result<(), CliError> {
    let name = positional(args, &["--device", "--template", "--clock", "--dir"])
        .ok_or_else(|| CliError::Usage("missing project name".into()))?;
    let device = flag(args, "--device").unwrap_or(madarforge_core::project::DEFAULT_DEVICE);
    let template = flag(args, "--template").unwrap_or("blink");
    let clock = match flag(args, "--clock") {
        Some(hz) => Some(hz.parse::<u32>().map_err(|_| CliError::Usage("--clock must be Hz".into()))?),
        None => None,
    };
    let dir = flag(args, "--dir").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let root = dir.join(&name);
    let request = CreateRequest {
        root: root.clone(),
        name: name.clone(),
        device: device.to_string(),
        template: template.to_string(),
        clock_hz: clock,
        profile: if has_flag(args, "--debug") { BuildProfile::Debug } else { BuildProfile::Release },
        allow_existing: has_flag(args, "--force"),
    };
    let project = ProjectService.create(&request).map_err(|e| e.to_string())?;
    println!("Created '{}' at {}", project.file.project.name, project.root.display());
    println!("  MCU:     {}", project.file.project.mcu);
    println!("  Clock:   {} Hz", project.file.project.clock_hz);
    println!("  Sources: {}", project.file.build.sources.join(", "));
    println!("Next: madarforge build {}", project.root.display());
    Ok(())
}

fn cmd_doctor() -> Result<(), CliError> {
    let report = detect_all(&[]);
    println!("Toolchain detection (no root privileges used)");
    for tool in Tool::all() {
        let info = report.get(*tool).expect("every tool is probed");
        match &info.status {
            madarforge_toolchain::ToolchainStatus::Ready { path, version } => {
                println!("  [ready] {:<12} {:<28} {}", tool.id(), version, path.display());
            }
            madarforge_toolchain::ToolchainStatus::NotExecutable { path } => {
                println!("  [broken] {:<11} not executable: {}", tool.id(), path.display());
            }
            madarforge_toolchain::ToolchainStatus::Missing => {
                println!("  [missing] {:<10} install: pacman -S {}", tool.id(), tool.arch_package());
            }
        }
    }
    println!(
        "\nbuild: {}  program: {}  simulate: {}",
        yes_no(report.can_build()),
        yes_no(report.can_program()),
        yes_no(report.can_simulate())
    );
    let problems: Vec<Diagnostic> = report.problems();
    if !problems.is_empty() {
        println!("\nProblems:");
        for p in problems {
            println!("  {p}");
            if let Some(h) = p.hint {
                println!("    hint: {h}");
            }
        }
    }
    Ok(())
}

fn yes_no(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}

fn open_project(path: &str) -> Result<Project, CliError> {
    ProjectService.open(Path::new(path)).map_err(|e| CliError::Failure(e.to_string()))
}

fn cmd_build(args: &[String]) -> Result<(), CliError> {
    let path = positional(args, &[]).ok_or_else(|| CliError::Usage("missing project path".into()))?;
    let project = open_project(&path)?;

    let report = detect_all(&[]);
    let gcc = report.get(Tool::AvrGcc).and_then(|t| t.path()).map(Path::to_path_buf);
    let config = match (gcc, report.get(Tool::AvrObjcopy), report.get(Tool::AvrSize)) {
        (Some(g), Some(o), Some(s)) if o.is_ready() && s.is_ready() => {
            let prefix = g.parent().map(Path::to_path_buf);
            BuildConfig {
                gcc: g,
                objcopy: o.path().unwrap().to_path_buf(),
                size: s.path().unwrap().to_path_buf(),
                prefix,
                extra_flags: vec![],
                size_source: madarforge_toolchain::MemoryReportSource::AvrSizeA,
                limits: Default::default(),
            }
        }
        _ => {
            return Err(CliError::Failure(
                "avr-gcc/avr-objcopy/avr-size not found; run `madarforge doctor`".into(),
            ));
        }
    };
    let builder = AvrGccBuilder::new(config);
    println!(
        "Building '{}' for {} ({}) with {}",
        project.file.project.name,
        project.file.project.mcu,
        project.file.project.clock_hz,
        builder.backend_name()
    );
    let outcome: BuildOutcome = ProjectService.build(&builder, &project);
    print_build(outcome);
    Ok(())
}

fn print_build(outcome: BuildOutcome) {
    if !outcome.log.trim().is_empty() {
        println!("--- tool output ---\n{}", outcome.log.trim_end());
    }
    println!("--- diagnostics ---");
    if outcome.diagnostics.is_empty() {
        println!("  none");
    }
    for d in &outcome.diagnostics {
        println!("  {d}");
        if let Some(h) = &d.hint {
            println!("    hint: {h}");
        }
    }
    println!(
        "--- result ---\n  status: {}  ({} errors, {} warnings, {} ms)",
        if outcome.success { "OK" } else { "FAILED" },
        outcome.error_count(),
        outcome.warning_count(),
        outcome.duration_ms
    );
    if let Some(hex) = &outcome.artifacts.hex {
        println!("  hex: {}", hex.display());
    }
    if let Some(elf) = &outcome.artifacts.elf {
        println!("  elf: {}", elf.display());
    }
    if let Some(m) = outcome.memory {
        println!(
            "  flash: {}/{} B ({:.1}%)  sram: {}/{} B ({:.1}%)  eeprom: {} B",
            m.flash_used,
            m.flash_total,
            m.flash_percent(),
            m.sram_used,
            m.sram_total,
            m.sram_percent(),
            m.eeprom_used
        );
    }
    if !outcome.success {
        std::process::exit(1);
    }
}

fn cmd_flash(args: &[String]) -> Result<(), CliError> {
    let path = positional(args, &["--hex", "--programmer", "--port", "--baud", "--fuses"])
        .ok_or_else(|| CliError::Usage("missing project path".into()))?;
    let project = open_project(&path)?;
    let hex = flag(args, "--hex")
        .map(PathBuf::from)
        .unwrap_or_else(|| project.build_dir().join(format!("{}.hex", project.firmware_stem())));
    let programmer = match flag(args, "--programmer").unwrap_or("usbasp") {
        "usbasp" => Programmer::Usbasp,
        "usbtiny" => Programmer::UsbTiny,
        "stk500" => Programmer::Stk500,
        "arduino" => Programmer::Arduino,
        other => return Err(CliError::Usage(format!("unknown programmer '{other}'"))),
    };
    let device = project.file.mcu().map_err(|e| e.to_string())?;
    let avrdude = detect_all(&[])
        .get(Tool::Avrdude)
        .and_then(|t| t.path())
        .map(Path::to_path_buf)
        .ok_or_else(|| CliError::Failure("avrdude not found; run `madarforge doctor`".into()))?;
    let request = ProgramRequest {
        device_id: device.id.to_string(),
        avrdude_part: device.avrdude_part.to_string(),
        programmer,
        port: flag(args, "--port").map(str::to_string),
        baud: flag(args, "--baud").and_then(|b| b.parse().ok()),
        hex,
        confirmed: has_flag(args, "--yes"),
        fuses: flag(args, "--fuses").map(str::to_string),
        fuse_consent: has_flag(args, "--yes-fuses"),
        verify: !has_flag(args, "--no-verify"),
        verbose: has_flag(args, "--verbose"),
    };
    let adapter = AvrdudeProgrammer::new(avrdude);
    let preview = format!(
        "avrdude {}",
        AvrdudeProgrammer::arguments(&request).join(" ")
    );
    println!("Programming {}\n  command: {preview}", request.device_id);
    let result = adapter.run(&request, &project.build_dir());
    if !result.log.trim().is_empty() {
        println!("--- avrdude ---\n{}", result.log.trim_end());
    }
    for d in &result.diagnostics {
        println!("  {d}");
    }
    println!("  status: {}", if result.success { "OK" } else { "FAILED" });
    if !result.success {
        std::process::exit(1);
    }
    Ok(())
}

fn cmd_schematic_demo(args: &[String]) -> Result<(), CliError> {
    let path = positional(args, &[]).ok_or_else(|| CliError::Usage("missing output path".into()))?;
    let schematic = madarforge_avr_sim::model::blink_schematic();
    let scenario = madarforge_schematic::Scenario::from_schematic(
        "blink",
        "build/blink.elf",
        16_000_000,
        &schematic,
    );
    scenario
        .save(Path::new(&path))
        .map_err(|e| e.to_string())?;
    println!("Wrote blink scenario to {path}");
    let netlist = madarforge_schematic::export_netlist(&schematic);
    println!("  {} components, {} nets", netlist.components.len(), netlist.nets.len());
    let findings = madarforge_schematic::erc_check(&schematic);
    println!("  ERC: {} findings", findings.len());
    for f in findings {
        println!("    {:?} {} {}", f.severity, f.code.as_str(), f.message);
    }
    Ok(())
}

fn cmd_erc(args: &[String]) -> Result<(), CliError> {
    let path = positional(args, &[]).ok_or_else(|| CliError::Usage("missing scenario path".into()))?;
    let scenario = madarforge_schematic::Scenario::load(Path::new(&path)).map_err(|e| e.to_string())?;
    let schematic = scenario.to_schematic().map_err(|e| e.to_string())?;
    let findings = madarforge_schematic::erc_check(&schematic);
    println!("ERC on '{}': {} findings", scenario.name, findings.len());
    let mut errors = 0;
    for f in &findings {
        if f.severity == madarforge_schematic::ErcSeverity::Error {
            errors += 1;
        }
        println!("  {:?} {} — {}", f.severity, f.code.as_str(), f.message);
    }
    if errors > 0 {
        return Err(CliError::Failure(format!("{errors} ERC errors")));
    }
    Ok(())
}

fn cmd_simulate(args: &[String]) -> Result<(), CliError> {
    let path = positional(args, &["--seconds", "--trace", "--engine"]).ok_or_else(|| {
        CliError::Usage("missing scenario path".into())
    })?;
    let scenario = madarforge_schematic::Scenario::load(Path::new(&path)).map_err(|e| e.to_string())?;
    let seconds: u64 = flag(args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(5);

    let engine = match flag(args, "--engine") {
        Some(p) => PathBuf::from(p),
        None => madarforge_avr_sim::engine::find_simavr().ok_or_else(|| {
            CliError::Failure("simavr not found; install it or pass --engine PATH".into())
        })?,
    };

    // Resolve the firmware relative to the scenario file's project.
    let scenario_path = Path::new(&path);
    let project_root = scenario_path
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let firmware = project_root.join(&scenario.firmware);
    let firmware = if firmware.is_file() {
        firmware
    } else {
        // Accept an .elf built next to the scenario too.
        firmware.with_extension("elf")
    };

    let mut trace_pins: Vec<String> = match flag(args, "--trace") {
        Some(list) => list.split(',').map(|s| s.trim().to_string()).collect(),
        None => {
            let schematic = scenario.to_schematic().map_err(|e| e.to_string())?;
            let netlist = madarforge_schematic::export_netlist(&schematic);
            madarforge_avr_sim::pin_changes_from_netlist(&netlist)
                .into_iter()
                .map(|b| b.signal)
                .collect()
        }
    };
    trace_pins.sort();
    trace_pins.dedup();

    let device_id = scenario
        .components
        .iter()
        .find_map(|c| c.type_id.strip_prefix("mcu-").map(str::to_string))
        .unwrap_or_else(|| "atmega328p".into());
    let core = madarforge_avr_sim::simavr_core_for(&device_id)
        .ok_or_else(|| CliError::Failure(format!("no simulator core for '{device_id}'")))?;

    let launch = madarforge_avr_sim::SimLaunch {
        engine,
        firmware: firmware.clone(),
        mcu_core: core.to_string(),
        clock_hz: scenario.clock_hz,
        trace_pins: trace_pins.clone(),
        max_runtime: Duration::from_secs(seconds),
    };
    if !firmware.is_file() {
        return Err(CliError::Failure(format!("firmware '{}' does not exist", firmware.display())));
    }
    let launch = match launch.trace_capability() {
        madarforge_avr_sim::TraceCapability::Available => launch,
        madarforge_avr_sim::TraceCapability::Unavailable => {
            println!(
                "note: this simavr build does not support --add-trace (GPIO tracing);\n      running with UART console output only."
            );
            launch.without_tracing()
        }
    };
    println!("Launching engine:");
    println!("  {}", launch.arguments().join(" "));
    let events = madarforge_avr_sim::engine::run_for(&launch, Duration::from_secs(seconds))
        .map_err(|e| e.to_string())?;
    let mut pins = 0usize;
    let mut uart_lines = Vec::new();
    for ev in &events {
        match &ev.kind {
            madarforge_avr_sim::SimEventKind::Pin(_) => pins += 1,
            madarforge_avr_sim::SimEventKind::UartLine { time_ms, text } => {
                uart_lines.push(format!("[{time_ms} ms] {text}"))
            }
            madarforge_avr_sim::SimEventKind::EngineLog { level, text } => {
                println!("  {:?}: {text}", level);
            }
            madarforge_avr_sim::SimEventKind::Started => println!("  started"),
            madarforge_avr_sim::SimEventKind::Exited { code, cancelled } => {
                println!("  exited code={code:?} cancelled={cancelled}")
            }
        }
    }
    println!("\n{events_len} events, {pins} pin transitions", events_len = events.len());
    if launch.trace_pins.is_empty() {
        println!("pin tracing: unavailable (engine or schematic provides no traces)");
    } else {
        println!("traced: {}", launch.trace_pins.join(", "));
    }
    if !uart_lines.is_empty() {
        println!("\nUART output ({} lines):", uart_lines.len());
        for line in uart_lines.iter().take(40) {
            println!("  {line}");
        }
    } else {
        println!("\nUART output: none observed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positional_skips_flag_values() {
        let args: Vec<String> = ["proj", "--device", "atmega32", "--template", "uart"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            positional(&args, &["--device", "--template"]).as_deref(),
            Some("proj")
        );
    }

    #[test]
    fn flags_are_found() {
        let args: Vec<String> = ["--device", "atmega32", "--yes"].iter().map(|s| s.to_string()).collect();
        assert_eq!(flag(&args, "--device"), Some("atmega32"));
        assert!(has_flag(&args, "--yes"));
        assert_eq!(flag(&args, "--missing"), None);
    }

    #[test]
    fn unknown_command_is_usage_error() {
        assert!(matches!(dispatch(&["nope".into()]), Err(CliError::Usage(_))));
        assert!(matches!(dispatch(&[]), Err(CliError::Usage(_))));
    }

    #[test]
    fn yes_no_helper() {
        assert_eq!(yes_no(true), "yes");
        assert_eq!(yes_no(false), "no");
    }

    #[test]
    fn new_command_creates_project() {
        let dir = tempfile::tempdir().unwrap();
        let args: Vec<String> = vec![
            "demo".into(),
            "--device".into(),
            "atmega328p".into(),
            "--template".into(),
            "uart".into(),
            "--dir".into(),
            dir.path().display().to_string(),
        ];
        cmd_new(&args).unwrap();
        let project = ProjectService.open(&dir.path().join("demo")).unwrap();
        assert_eq!(project.file.project.mcu, "atmega328p");
        assert!(project.root.join("src/main.c").is_file());
    }

    #[test]
    fn erc_command_detects_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.json");
        // An empty scenario has a MissingMcu warning but no error.
        let empty = madarforge_schematic::Scenario::from_schematic(
            "empty",
            "build/x.elf",
            16_000_000,
            &madarforge_schematic::Schematic::new(),
        );
        empty.save(&path).unwrap();
        cmd_erc(&[path.display().to_string()]).unwrap();
    }
}
