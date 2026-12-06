//! Bounded, cancellable, shell-free process execution.
//!
//! Every external tool invocation in MadarForge goes through [`run_command`].
//! Guarantees:
//!
//! 1. **No shell** — the child is spawned directly from an argument vector.
//! 2. **Bounded output** — stdout/stderr are captured up to a limit; the excess
//!    is drained and discarded so the child can never block on a full pipe.
//! 3. **Bounded time** — the child *and its descendants* are killed after
//!    `timeout`: the child gets its own process group, so a compiler driver
//!    that spawned helpers cannot outlive the deadline.
//! 4. **Bounded environment** — the child receives a minimal, explicit
//!    environment (`PATH`, `LC_ALL=C`) so locale and secrets cannot leak in.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Limits applied to a single child process.
#[derive(Debug, Clone, Copy)]
pub struct RunLimits {
    /// Maximum wall-clock time.
    pub timeout: Duration,
    /// Maximum captured bytes per stream.
    pub max_output_bytes: usize,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(120),
            max_output_bytes: 256 * 1024,
        }
    }
}

/// Result of a finished (or killed) child process.
#[derive(Debug, Clone)]
pub struct CommandOutcome {
    /// Exit code, or `None` when the process was killed by a signal/timeout.
    pub exit_code: Option<i32>,
    /// Captured stdout (possibly truncated).
    pub stdout: String,
    /// Captured stderr (possibly truncated).
    pub stderr: String,
    /// True when the process was killed because it exceeded the timeout.
    pub timed_out: bool,
    /// True when either stream was truncated.
    pub truncated: bool,
    /// Wall-clock duration.
    pub duration: Duration,
}

impl CommandOutcome {
    /// Successful exit (code 0, not timed out).
    pub fn success(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out
    }
}

/// Errors that prevent starting or completing a process.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// The executable could not be started.
    #[error("cannot start '{program}': {source}")]
    Spawn {
        /// Executable path or name.
        program: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
}

fn sanitize_env(command: &mut Command) {
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    command.env("LC_ALL", "C");
    command.env("LANG", "C");
}

fn drain<R: Read + Send + 'static>(
    mut reader: R,
    limit: usize,
    tx: mpsc::Sender<(Vec<u8>, bool)>,
) {
    thread::spawn(move || {
        let mut kept = Vec::with_capacity(4096);
        let mut buf = [0u8; 8192];
        let mut truncated = false;
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if kept.len() < limit {
                        let room = limit - kept.len();
                        let take = room.min(n);
                        kept.extend_from_slice(&buf[..take]);
                        if take < n {
                            truncated = true;
                        }
                    } else {
                        truncated = true;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send((kept, truncated));
    });
}

/// Linux `ETXTBSY`: "text file busy" — `execve` of a file open for writing.
///
/// The value is compared numerically because `ErrorKind::ExecutableFileBusy`
/// only exists since Rust 1.83 and this workspace supports 1.80. On platforms
/// where the number means something else the comparison simply never matches,
/// and the original error is returned unchanged.
#[cfg(all(unix, target_os = "linux"))]
const ETXTBSY: i32 = 26;

/// Is this error "text file busy"?
fn is_text_file_busy(err: &std::io::Error) -> bool {
    #[cfg(all(unix, target_os = "linux"))]
    {
        err.raw_os_error() == Some(ETXTBSY)
    }
    #[cfg(not(all(unix, target_os = "linux")))]
    {
        let _ = err;
        false
    }
}

/// Spawn, retrying briefly on `ETXTBSY`.
///
/// `execve` refuses to start a file that any process holds open for writing. A
/// sibling process forking at the wrong moment transiently inherits the
/// writer's descriptors, so a freshly written helper script can fail to execute
/// with `ExecutableFileBusy`. The window is microseconds wide; a short bounded
/// retry is the correct fix.
fn spawn_retrying(command: &mut Command) -> std::io::Result<std::process::Child> {
    let mut attempt = 0;
    loop {
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(err) if is_text_file_busy(&err) && attempt < 40 => {
                attempt += 1;
                thread::sleep(Duration::from_millis(25));
            }
            Err(err) => return Err(err),
        }
    }
}

/// Terminate a child together with everything it spawned.
fn kill_process_tree(child: &mut std::process::Child) {
    // The child was started with `process_group(0)`, so its process group id
    // equals its pid; the helper in `sys` documents the safety contract.
    let _ = crate::sys::kill_process_group_portable(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// Run a program with an argument vector, stdin data, and bounded resources.
pub fn run_command(
    program: &Path,
    args: &[String],
    stdin: Option<&str>,
    limits: RunLimits,
) -> Result<CommandOutcome, RunError> {
    let program_display = program.display().to_string();
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    sanitize_env(&mut command);
    // Give the child its own process group so the whole tree can be signalled.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

    let started = Instant::now();
    let mut child = spawn_retrying(&mut command).map_err(|source| RunError::Spawn {
        program: program_display.clone(),
        source,
    })?;

    if let (Some(data), Some(mut sink)) = (stdin, child.stdin.take()) {
        let bytes = data.as_bytes().to_vec();
        thread::spawn(move || {
            let _ = sink.write_all(&bytes);
            let _ = sink.flush();
        });
    }

    let (tx_out, rx_out) = mpsc::channel();
    let (tx_err, rx_err) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        drain(out, limits.max_output_bytes, tx_out.clone());
    }
    if let Some(err) = child.stderr.take() {
        drain(err, limits.max_output_bytes, tx_err.clone());
    }

    let mut timed_out = false;
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() >= limits.timeout {
                    kill_process_tree(&mut child);
                    timed_out = true;
                    break None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                kill_process_tree(&mut child);
                break None;
            }
        }
    };

    // Join readers (they finish when the pipes close). The wait is bounded in
    // case a stray descendant inherited a pipe and ignored the group kill.
    let (out_bytes, out_trunc) = rx_out
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|_| (Vec::new(), true));
    let (err_bytes, err_trunc) = rx_err
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|_| (Vec::new(), true));

    Ok(CommandOutcome {
        exit_code: exit_status.and_then(|s| s.code()),
        stdout: String::from_utf8_lossy(&out_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&err_bytes).into_owned(),
        timed_out,
        truncated: out_trunc || err_trunc,
        duration: started.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(program: &str, args: &[&str]) -> CommandOutcome {
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run_command(Path::new(program), &argv, None, RunLimits::default()).unwrap()
    }

    #[test]
    fn captures_stdout_and_exit_code() {
        let out = outcome("sh", &["-c", "printf hello"]);
        // NOTE: tests invoke sh as *the program under test*, never to build
        // tool command lines; argument separation is still exercised.
        assert_eq!(out.stdout, "hello");
        assert_eq!(out.exit_code, Some(0));
        assert!(out.success());
    }

    #[test]
    fn captures_stderr_and_nonzero_exit() {
        let out = outcome("sh", &["-c", "echo boom 1>&2; exit 3"]);
        assert_eq!(out.stderr.trim(), "boom");
        assert_eq!(out.exit_code, Some(3));
        assert!(!out.success());
    }

    #[test]
    fn arguments_are_not_shell_interpreted() {
        // A literal `; rm -rf /` argument must arrive as one argument.
        let out = super::run_command(
            Path::new("printf"),
            &["%s".into(), "; rm -rf /".into()],
            None,
            RunLimits::default(),
        )
        .unwrap();
        assert_eq!(out.stdout, "; rm -rf /");
    }

    #[test]
    fn timeout_kills_process() {
        let limits = RunLimits {
            timeout: Duration::from_millis(200),
            max_output_bytes: 1024,
        };
        let start = Instant::now();
        // The grandchild (`sleep`) must die with its parent; otherwise it keeps
        // the pipe open and the call stalls for the full sleep duration.
        let out = run_command(
            Path::new("sh"),
            &["-c".into(), "sleep 5 & wait".into()],
            None,
            limits,
        )
        .unwrap();
        assert!(out.timed_out);
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "timeout must return promptly, took {:?}",
            start.elapsed()
        );
        assert!(!out.success());
    }

    #[test]
    fn output_is_truncated_at_the_limit() {
        let limits = RunLimits {
            timeout: Duration::from_secs(5),
            max_output_bytes: 16,
        };
        let out = run_command(
            Path::new("sh"),
            &["-c".into(), "head -c 100000 /dev/zero | tr '\\0' 'x'".into()],
            None,
            limits,
        )
        .unwrap();
        assert_eq!(out.stdout.len(), 16);
        assert!(out.truncated);
    }

    #[test]
    fn missing_program_is_a_spawn_error() {
        let err = run_command(
            Path::new("/nonexistent/definitely-not-a-tool"),
            &[],
            None,
            RunLimits::default(),
        )
        .unwrap_err();
        assert!(matches!(err, RunError::Spawn { .. }));
    }

    #[test]
    fn stdin_is_delivered() {
        let out = run_command(
            Path::new("cat"),
            &[],
            Some("payload"),
            RunLimits::default(),
        )
        .unwrap();
        assert_eq!(out.stdout, "payload");
    }

    #[test]
    fn environment_is_minimal() {
        let out = outcome("sh", &["-c", "env"]);
        for line in out.stdout.lines() {
            let key = line.split('=').next().unwrap_or("");
            assert!(matches!(key, "PATH" | "LC_ALL" | "LANG" | "PWD" | "SHLVL" | "_"), "leaked env {key}");
        }
    }
}
