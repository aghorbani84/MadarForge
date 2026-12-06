//! MadarForge core: toolchain-independent domain model.
//!
//! This crate deliberately contains **no UI and no process execution** so that
//! every rule here can be unit-tested deterministically. It owns:
//!
//! * the versioned, portable project model ([`project`]),
//! * path-containment rules that protect against traversal
//!   ([`paths`]),
//! * the AVR firmware template library used by the project wizard
//!   ([`templates`]),
//! * shared diagnostics types with stable machine-readable codes
//!   ([`diagnostics`]),
//! * the CLI-facing application services (project creation, build
//!   orchestration through the [`ProjectBuilder`] port) in [`app`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod app;
pub mod diagnostics;
pub mod paths;
pub mod project;
pub mod templates;

pub use app::{BuildOutcome, ProjectBuilder, ProjectService};
pub use diagnostics::{Diagnostic, Severity, SourceSpan};
pub use project::{
    BuildProfile, BuildSettings, McuProfile, Project, ProjectError, ProjectFile, ProjectMeta,
    ProjectValidationError, SourceFile, CURRENT_SCHEMA_VERSION,
};
