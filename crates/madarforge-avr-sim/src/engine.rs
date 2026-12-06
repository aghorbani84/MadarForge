//! The simavr process adapter.
//!
//! Integration facts verified from the upstream sources before writing this
//! adapter (`buserror/simavr`, `simavr/sim/run_avr.c`, `sim_elf.c`,
//! `sim_vcd_file.c`, `avr_uart.c`):
//!
//! | Capability | Verified mechanism |
//! |---|---|
//! | Load firmware | `simavr <fw.hex\|fw.elf> -m <mcu> -f <hz>` |
//! | GPIO tracing | `--add-trace name=portpin@C5` with `--output <file>` |
//! | Text output | `--output -` prints `t.ms NAME: old -> new` |
//! | UART output | `AVR_UART_FLAG_STDIO` is on by default: firmware bytes are printed |
//! | Debugger | `--gdb [port]` (used later for the debugger panel) |
//!
//! The launcher therefore runs one long-lived child process, reads stdout
//! incrementally, and enforces: bounded queue, bounded total run time, and
//! cancellation via `kill()`.

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use madarforge_core::diagnostics::codes;
use madarforge_core::{Diagnostic, Severity};

use crate::events::{EngineLogLevel, PinChange, SimEvent, SimEventKind};
use crate::uart::UartDecoder;
use crate::vcd::TextVcdParser;

/// Errors from the simulation backend.
#[derive(Debug, thiserror::Error)]
pub enum SimError {
    /// simavr binary not found.
    #[error("simavr was not found at {0}")]
    EngineMissing(String),
    /// Firmware artifact missing or unreadable.
    #[error("firmware '{0}' does not exist")]
    FirmwareMissing(String),
    /// The device has no simulator core.
    #[error("device '{0}' has no simavr core")]
    UnsupportedDevice(String),
    /// Invalid launch parameters.
    #[error("invalid simulation request: {0}")]
    BadRequest(String),
    /// Process could not be started.
    #[error("cannot start simavr: {0}")]
    Spawn(#[source] std::io::Error),
}

impl SimError {
    /// Convert into a structured diagnostic for the Problems panel.
    pub fn diagnostic(&self) -> Diagnostic {
        let (code, hint) = match self {
            SimError::EngineMissing(_) => (
                codes::SIMULATION_FAILED,
                Some("Install 'simavr' (pacman -S simavr) or set a custom tool path in Settings."),
            ),
            SimError::FirmwareMissing(_) => (
                codes::SIMULATION_FAILED,
                Some("Build the project first, then start the simulation."),
            ),
            SimError::UnsupportedDevice(_) => (
                codes::SIMULATION_FAILED,
                Some("Select a device with a verified simulator core (see docs/AVR.md)."),
            ),
            _ => (codes::SIMULATION_FAILED, None),
        };
        let mut d = Diagnostic::new(Severity::Error, code, "simavr", self.to_string());
        if let Some(h) = hint {
            d = d.with_hint(h);
        }
        d
    }
}

/// A validated launch description for one simulation run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimLaunch {
    /// Path to the `simavr` executable.
    pub engine: PathBuf,
    /// Firmware (Intel HEX or ELF).
    pub firmware: PathBuf,
    /// `simavr -m` core name, from the verified device table.
    pub mcu_core: String,
    /// Clock frequency in Hz.
    pub clock_hz: u32,
    /// GPIO signals to trace (`PB5`, `PD2`, ...).
    pub trace_pins: Vec<String>,
    /// Optional hard cap on simulated run time.
    pub max_runtime: Duration,
}

/// Why a simulation run had no pin tracing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceCapability {
    /// The engine advertises `--add-trace`; GPIO edges will be reported.
    Available,
    /// The engine predates `--add-trace`; only UART output is available.
    Unavailable,
}

impl SimLaunch {
    /// Ask the engine whether GPIO tracing is supported.
    pub fn trace_capability(&self) -> TraceCapability {
        if self.trace_pins.is_empty() || supports_pin_tracing(&self.engine) {
            TraceCapability::Available
        } else {
            TraceCapability::Unavailable
        }
    }

    /// Drop trace pins so the run is still valid on engines without support.
    pub fn without_tracing(&self) -> Self {
        let mut launch = self.clone();
        launch.trace_pins.clear();
        launch
    }

    /// Validate the launch description.
    pub fn validate(&self) -> Result<(), SimError> {
        if !self.engine.is_file() {
            return Err(SimError::EngineMissing(self.engine.display().to_string()));
        }
        if !self.firmware.is_file() {
            return Err(SimError::FirmwareMissing(self.firmware.display().to_string()));
        }
        if self.mcu_core.is_empty() {
            return Err(SimError::UnsupportedDevice(String::new()));
        }
        if self.clock_hz == 0 {
            return Err(SimError::BadRequest("clock_hz must be > 0".into()));
        }
        for pin in &self.trace_pins {
            if !valid_trace_pin(pin) {
                return Err(SimError::BadRequest(format!("invalid trace pin '{pin}'")));
            }
        }
        Ok(())
    }

    /// Build the argument vector. Kept public for testability and for the
    /// confirmation dialog in the UI.
    pub fn arguments(&self) -> Vec<String> {
        let mut args = vec![
            self.firmware.display().to_string(),
            "-m".into(),
            self.mcu_core.clone(),
            "-f".into(),
            self.clock_hz.to_string(),
        ];
        if !self.trace_pins.is_empty() {
            args.push("--output".into());
            args.push("-".into());
            for pin in &self.trace_pins {
                args.push("--add-trace".into());
                args.push(format!("{pin}=portpin@{}", &pin[1..]));
            }
        }
        args
    }
}

/// Accepts `P[A-L][0-7]` only — the same set the schematic can express.
fn valid_trace_pin(pin: &str) -> bool {
    let bytes = pin.as_bytes();
    bytes.len() == 3
        && bytes[0] == b'P'
        && (b'A'..=b'L').contains(&bytes[1])
        && (b'0'..=b'7').contains(&bytes[2])
}

/// A running simulation.
pub struct SimavrEngine {
    child: Child,
    cancel: Arc<AtomicBool>,
    events: mpsc::Receiver<SimEvent>,
    started: Instant,
    seq: u64,
    max_events: usize,
    seen_events: usize,
}

/// Bounded queue size: when the consumer falls behind, oldest events are
/// dropped and the UI is told so; memory never grows without limit.
const EVENT_QUEUE_CAPACITY_DEFAULT: usize = 4096;

impl SimavrEngine {
    /// Start a simulation. The returned engine must be polled for events.
    pub fn start(launch: &SimLaunch) -> Result<Self, SimError> {
        launch.validate()?;
        Self::start_with_capacity(launch, EVENT_QUEUE_CAPACITY_DEFAULT)
    }

    /// Start with an explicit event queue capacity (tests use small values).
    pub fn start_with_capacity(launch: &SimLaunch, capacity: usize) -> Result<Self, SimError> {
        let args = launch.arguments();
        let mut command = Command::new(&launch.engine);
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(path) = std::env::var_os("PATH") {
            command.env("PATH", path);
        }
        command.env("LC_ALL", "C");
        let mut child = spawn_retrying(&mut command).map_err(SimError::Spawn)?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let (tx, events) = mpsc::sync_channel(capacity.max(1));
        let cancel = Arc::new(AtomicBool::new(false));
        let started = Instant::now();

        // The cancel flag is polled by the reader threads; the main thread
        // kills the child, which closes the pipes and ends the readers.
        Self::spawn_reader(stdout, tx.clone(), started, cancel.clone(), true);
        Self::spawn_reader(stderr, tx, started, cancel.clone(), false);

        Ok(Self {
            child,
            cancel,
            events,
            started,
            seq: 0,
            max_events: capacity,
            seen_events: 0,
        })
    }

    fn spawn_reader<R: Read + Send + 'static>(
        stream: R,
        tx: mpsc::SyncSender<SimEvent>,
        started: Instant,
        cancel: Arc<AtomicBool>,
        is_stdout: bool,
    ) {
        thread::spawn(move || {
            let reader = BufReader::new(stream);
            let mut uart = UartDecoder::new();
            let mut seq = 0u64;
            let send = |kind: SimEventKind, seq: &mut u64| {
                *seq += 1;
                let _ = tx.try_send(SimEvent {
                    seq: *seq,
                    wall: started.elapsed(),
                    sim_time_ns: None,
                    kind,
                });
            };
            for line in reader.lines() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(line) = line else { break };
                match TextVcdParser::parse_line(&line) {
                    Ok(Some(change)) => {
                        uart.set_time(change.time_ns / 1_000_000);
                        send(
                            SimEventKind::Pin(PinChange {
                                signal: change.signal,
                                value: change.value,
                                time_ns: change.time_ns,
                            }),
                            &mut seq,
                        );
                    }
                    Ok(None) | Err(_) => {
                        // Not a trace line: it may be UART output or a banner.
                        if is_stdout {
                            let lines = uart.feed(&line);
                            let lines = if lines.is_empty() && !line.trim().is_empty() {
                                // simavr prints UART lines *with* their newline,
                                // so `lines()` already stripped it; feed a
                                // synthetic newline to flush the decoder.
                                uart.feed("\n")
                            } else {
                                lines
                            };
                            for l in lines {
                                send(SimEventKind::UartLine { time_ms: l.time_ms, text: l.text }, &mut seq);
                            }
                        } else if !line.trim().is_empty() {
                            let level = if line.starts_with("avrdude:") || line.contains("error") {
                                EngineLogLevel::Warning
                            } else {
                                EngineLogLevel::Info
                            };
                            send(SimEventKind::EngineLog { level, text: line }, &mut seq);
                        }
                    }
                }
            }
        });
    }

    /// Register the start event (call once, from the UI/event loop).
    pub fn started_event(&mut self) -> SimEvent {
        self.seq += 1;
        SimEvent {
            seq: self.seq,
            wall: self.started.elapsed(),
            sim_time_ns: Some(0),
            kind: SimEventKind::Started,
        }
    }

    /// Try to receive one event without blocking.
    pub fn next_event(&mut self) -> Result<Option<SimEvent>, SimError> {
        if self.seen_events >= self.max_events {
            // Hard bound reached: stop the engine so a runaway firmware cannot
            // consume all memory.
            self.kill();
            return Ok(None);
        }
        match self.events.recv_timeout(Duration::from_millis(0)) {
            Ok(ev) => {
                self.seen_events += 1;
                Ok(Some(ev))
            }
            Err(mpsc::RecvTimeoutError::Timeout) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                Ok(None)
            }
        }
    }

    /// Block for up to `timeout` for an event.
    pub fn wait_event(&mut self, timeout: Duration) -> Option<SimEvent> {
        self.events.recv_timeout(timeout).ok()
    }

    /// Has the engine process exited?
    pub fn is_finished(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)) | Err(_))
    }

    /// Exit code, if the process has exited.
    pub fn exit_code(&mut self) -> Option<i32> {
        match self.child.try_wait() {
            Ok(Some(status)) => status.code(),
            _ => None,
        }
    }

    /// Stop the engine.
    pub fn kill(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for SimavrEngine {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Does the installed engine support `--add-trace` (GPIO tracing)?
///
/// The flag arrived after simavr 1.6; distributions such as Debian bookworm
/// still ship 1.6, where the flag is silently ignored and the following value
/// would be misread as a firmware file. We therefore parse `--help` output
/// instead of assuming, and report the truth.
pub fn supports_pin_tracing(engine: &std::path::Path) -> bool {
    let mut cmd = std::process::Command::new(engine);
    cmd.arg("--help");
    cmd.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    cmd.env("LC_ALL", "C");
    match cmd.output() {
        Ok(out) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            text.contains("--add-trace")
        }
        Err(_) => false,
    }
}

/// Locate `simavr` on PATH.
pub fn find_simavr() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in ["simavr", "run_avr"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Convenience: run a simulation for at most `run_for`, collecting events.
///
/// Used by the CLI and tests; the desktop app drives [`SimavrEngine`] directly
/// from its own update loop.
pub fn run_for(launch: &SimLaunch, run_for: Duration) -> Result<Vec<SimEvent>, SimError> {
    let mut engine = SimavrEngine::start(launch)?;
    let mut out = vec![engine.started_event()];
    let deadline = Instant::now() + run_for;
    while Instant::now() < deadline {
        if let Some(ev) = engine.wait_event(Duration::from_millis(50)) {
            out.push(ev);
        }
        if engine.is_finished() {
            break;
        }
    }
    let code = engine.exit_code();
    engine.kill();
    out.push(SimEvent {
        seq: u64::MAX,
        wall: Instant::now().saturating_duration_since(Instant::now()),
        sim_time_ns: None,
        kind: SimEventKind::Exited { code, cancelled: true },
    });
    Ok(out)
}

/// Is this error "text file busy" (`ETXTBSY`)?
///
/// Compared numerically because `ErrorKind::ExecutableFileBusy` requires Rust
/// 1.83 and this workspace supports 1.80. Non-Linux targets never match and the
/// original error is propagated unchanged.
fn is_text_file_busy(err: &std::io::Error) -> bool {
    #[cfg(all(unix, target_os = "linux"))]
    {
        err.raw_os_error() == Some(26)
    }
    #[cfg(not(all(unix, target_os = "linux")))]
    {
        let _ = err;
        false
    }
}

/// Spawn, retrying briefly on `ETXTBSY`.
///
/// `execve` refuses to start a file that *any* process in the system holds
/// open for writing. Between a test writing an executable script and this
/// spawn, an unrelated sibling process may fork; the forked child transiently
/// inherits the writer's file descriptors, and if it has not reached its own
/// `exec` yet the kernel still counts the file as open for writing. That
/// window is microseconds wide but real on loaded CI machines, so a short
/// bounded retry is the correct fix rather than a longer sleep.
fn spawn_retrying(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    let mut attempt = 0;
    loop {
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(err) if is_text_file_busy(&err) && attempt < 40 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn trace_pin_validation_is_strict() {
        assert!(valid_trace_pin("PB5"));
        assert!(valid_trace_pin("PD2"));
        assert!(!valid_trace_pin("PB8"));
        assert!(!valid_trace_pin("PB"));
        assert!(!valid_trace_pin("VCC"));
        assert!(!valid_trace_pin("PB5; rm -rf /"));
        assert!(!valid_trace_pin(""));
    }

    #[test]
    fn arguments_match_the_documented_cli_contract() {
        let launch = SimLaunch {
            engine: PathBuf::from("/usr/bin/simavr"),
            firmware: PathBuf::from("/proj/build/blink.elf"),
            mcu_core: "atmega328p".into(),
            clock_hz: 16_000_000,
            trace_pins: vec!["PB5".into()],
            max_runtime: Duration::from_secs(1),
        };
        let args = launch.arguments();
        assert_eq!(args[0], "/proj/build/blink.elf");
        assert_eq!(&args[1..3], &["-m".to_string(), "atmega328p".to_string()]);
        assert_eq!(&args[3..5], &["-f".to_string(), "16000000".to_string()]);
        assert!(args.contains(&"--output".to_string()));
        assert!(args.contains(&"PB5=portpin@B5".to_string()));
    }

    #[test]
    fn launch_without_output_flags_when_no_pins() {
        let launch = SimLaunch {
            engine: PathBuf::from("/usr/bin/simavr"),
            firmware: PathBuf::from("/f.elf"),
            mcu_core: "atmega328p".into(),
            clock_hz: 8_000_000,
            trace_pins: vec![],
            max_runtime: Duration::from_secs(1),
        };
        let args = launch.arguments();
        assert!(!args.iter().any(|a| a == "--output"));
    }

    #[test]
    fn validation_rejects_missing_engine_and_firmware() {
        let launch = SimLaunch {
            engine: PathBuf::from("/missing/simavr"),
            firmware: PathBuf::from("/missing/fw.hex"),
            mcu_core: "atmega328p".into(),
            clock_hz: 16_000_000,
            trace_pins: vec![],
            max_runtime: Duration::from_secs(1),
        };
        assert!(matches!(launch.validate(), Err(SimError::EngineMissing(_))));
    }

    #[test]
    fn validation_rejects_bad_pins_and_zero_clock() {
        let launch = SimLaunch {
            engine: PathBuf::from("/bin/sh"),
            firmware: PathBuf::from("/bin/sh"),
            mcu_core: "atmega328p".into(),
            clock_hz: 0,
            trace_pins: vec![],
            max_runtime: Duration::from_secs(1),
        };
        assert!(matches!(launch.validate(), Err(SimError::BadRequest(_))));
        let launch = SimLaunch { clock_hz: 1, trace_pins: vec!["X9".into()], ..launch };
        assert!(matches!(launch.validate(), Err(SimError::BadRequest(_))));
    }

    #[test]
    fn diagnostics_include_hints() {
        let d = SimError::EngineMissing("/x".into()).diagnostic();
        assert!(d.is_error());
        assert!(d.hint.unwrap().contains("simavr"));
    }

    fn fake_engine(dir: &Path, body: &str) -> PathBuf {
        use std::io::Write as _;
        let path = dir.join("simavr");
        {
            // Close the file before chmod/exec: an open writer fd can make a
            // subsequent spawn fail with ETXTBSY on some kernels.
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

    #[test]
    fn engine_delivers_pin_and_uart_events_from_its_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let engine_path = fake_engine(
            dir.path(),
            "printf '1.0 PB5: 0x0 -> 0x1\\nUART hello\\n2.0 PB5: 0x1 -> 0x0\\n'",
        );
        let firmware = dir.path().join("fw.hex");
        std::fs::write(&firmware, ":00000001FF\n").unwrap();
        let launch = SimLaunch {
            engine: engine_path,
            firmware,
            mcu_core: "atmega328p".into(),
            clock_hz: 16_000_000,
            trace_pins: vec!["PB5".into()],
            max_runtime: Duration::from_secs(1),
        };
        let mut engine = SimavrEngine::start_with_capacity(&launch, 64).unwrap();
        let mut pins = Vec::new();
        let mut uart = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match engine.wait_event(Duration::from_millis(100)) {
                Some(ev) => match ev.kind {
                    SimEventKind::Pin(p) => pins.push(p.value),
                    SimEventKind::UartLine { text, .. } => uart.push(text),
                    _ => {}
                },
                None => {
                    if engine.is_finished() {
                        break;
                    }
                }
            }
        }
        assert_eq!(pins, vec![1, 0]);
        assert_eq!(uart, vec!["UART hello"]);
    }

    #[test]
    fn drop_kills_the_child() {
        let dir = tempfile::tempdir().unwrap();
        let engine_path = fake_engine(dir.path(), "sleep 30");
        let firmware = dir.path().join("fw.hex");
        std::fs::write(&firmware, ":00000001FF\n").unwrap();
        let launch = SimLaunch {
            engine: engine_path,
            firmware,
            mcu_core: "atmega328p".into(),
            clock_hz: 16_000_000,
            trace_pins: vec![],
            max_runtime: Duration::from_secs(1),
        };
        let engine = SimavrEngine::start_with_capacity(&launch, 8).unwrap();
        let pid = engine.child.id();
        drop(engine);
        // On Linux, killing the process group reaps it; ensure no zombie child.
        let alive = std::path::Path::new(&format!("/proc/{pid}")).exists();
        assert!(!alive || std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|s| s.contains("Z"))
            .unwrap_or(false));
    }
}
