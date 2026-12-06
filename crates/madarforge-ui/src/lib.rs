//! The MadarForge workbench UI.
//!
//! # Scope
//!
//! This crate is the **shell**: layout, input and painting. It contains no
//! electrical, build or simulation logic — those live in the domain crates and
//! are called through [`state::Workbench`]. The dependency arrow only ever points
//! from this crate into the domain, never back.
//!
//! # Why egui, and what that does *not* claim
//!
//! The mission brief requires the UI stack to be chosen on measurement, and
//! [`docs/ARCHITECTURE.md`](https://github.com/aghorbani84/MadarForge/blob/main/docs/ARCHITECTURE.md)
//! records Dioxus as the intended candidate. This shell is built on egui so the
//! workbench is real and usable now; **no claim is made that egui beat Dioxus or
//! Slint**, because no comparative benchmark has been run. The mitigation is
//! architectural: every domain crate is GUI-free, and [`state`] holds all logic
//! as plain data, so swapping the shell is a contained change rather than a
//! rewrite.
//!
//! # Headless verification
//!
//! [`app::WorkbenchApp::headless_frame`] runs a full layout pass against an
//! `egui::Context` with no window or GL context. CI uses it to prove the UI
//! actually builds and lays out, on a machine with no display server.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod app;
pub mod canvas;
pub mod state;
pub mod theme;

pub use app::WorkbenchApp;
pub use state::{DocKind, Task, Workbench};
