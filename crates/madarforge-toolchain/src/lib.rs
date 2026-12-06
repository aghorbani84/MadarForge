//! Toolchain integration: tool discovery, `avr-gcc` builds and `avrdude`
//! programming.
//!
//! Design rules (see docs/SECURITY.md):
//! * commands are always passed as explicit argument vectors — never through a
//!   shell, so user-supplied names cannot inject commands;
//! * every process runs with a timeout and bounded captured output;
//! * tool output is parsed into [`madarforge_core::Diagnostic`]s;
//! * nothing here requires root, and nothing installs packages.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod build;
pub mod detect;
pub mod diagnose;
pub mod program;
pub mod run;

pub use build::{BuildConfig, AvrGccBuilder, MemoryReportSource};
pub use detect::{Tool, ToolInfo, ToolchainReport, ToolchainStatus};
pub use diagnose::{parse_avrdude_diagnostics, parse_gcc_diagnostics};
pub use program::{AvrdudeProgrammer, ProgramError, ProgramRequest, ProgramResult, Programmer};
pub use run::{run_command, CommandOutcome, RunError, RunLimits};
