//! Toolchain integration: tool discovery, `avr-gcc` builds and `avrdude`
//! programming.
//!
//! Design rules (see docs/SECURITY.md):
//! * commands are always passed as explicit argument vectors — never through a
//!   shell, so user-supplied names cannot inject commands;
//! * every process runs with a timeout and bounded captured output;
//! * tool output is parsed into [`madarforge_core::Diagnostic`]s;
//! * nothing here requires root, and nothing installs packages.

// All code is safe Rust except one documented syscall in a private module.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

pub mod build;
pub mod detect;
pub mod diagnose;
pub mod program;
pub mod run;
// The single justified exception: sending `SIGKILL` to a child *process group*
// has no safe-Rust equivalent, and killing only the direct child leaks the
// descendants of compiler driver processes. The boundary is `sys` and nothing
// else — see that module for the full safety argument.
#[allow(unsafe_code)]
mod sys;

pub use build::{BuildConfig, AvrGccBuilder, MemoryReportSource};
pub use detect::{Tool, ToolInfo, ToolchainReport, ToolchainStatus};
pub use diagnose::{parse_avrdude_diagnostics, parse_gcc_diagnostics};
pub use program::{AvrdudeProgrammer, ProgramError, ProgramRequest, ProgramResult, Programmer};
pub use run::{run_command, CommandOutcome, RunError, RunLimits};
