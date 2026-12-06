//! The single `unsafe` boundary of this crate.
//!
//! # Why this exists
//!
//! Every other module in the workspace is `#![forbid(unsafe_code)]`. Terminating
//! a child *process group* however needs one libc call, because Rust's standard
//! library only exposes `Child::kill` (single process). Killing just the child
//! leaves its descendants alive: a compiler driver that spawned `cc1` or an
//! assembler can outlive a cancelled build, keep pipes open, and stall the
//! caller. That is a real, observed failure mode, so the syscall is justified.
//!
//! This module is the *only* place in MadarForge that is allowed to use
//! `unsafe`, and it holds a single, fully documented operation. The crate
//! manifest denies `unsafe_code` and re-allows it for `sys` alone, which keeps
//! the boundary explicit and reviewable.
//!
//! # Safety invariant
//!
//! [`kill_process_group`] takes a `u32` child id, never a pointer; it cannot
//! cause memory unsafety. Its only effect is delivering `SIGKILL` to a process
//! group. Callers must have started the child with `process_group(0)` so that
//! the group id equals the child id; otherwise the signal would address a group
//! the caller does not own. Both preconditions are enforced at the call site in
//! [`crate::run`].

/// Send `SIGKILL` to the process group led by `pid`.
///
/// Returns `true` when the signal was delivered.
///
/// # Safety
///
/// The caller must guarantee that `pid` is a child started with
/// `process_group(0)` (so the process group id equals `pid`) and that the child
/// has not been reaped and its id reused by another group. In practice this is
/// satisfied by calling it on a `std::process::Child` that is still owned and
/// not yet waited on.
#[cfg(unix)]
pub unsafe fn kill_process_group(pid: u32) -> bool {
    // A negative pid addresses the process group with that id.
    // SAFETY: `kill` takes integers only; a negative pid targets a group, and
    // the caller guarantees the group belongs to us. No memory is involved.
    unsafe { libc::kill(-(pid as libc::pid_t), libc::SIGKILL) == 0 }
}

/// Send `SIGKILL` to the process group led by `pid`.
///
/// On non-Unix platforms there are no process groups; this is a no-op that
/// reports failure so the caller falls back to `Child::kill`.
pub fn kill_process_group_portable(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: see `kill_process_group`; identical preconditions.
        unsafe { kill_process_group(pid) }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}
