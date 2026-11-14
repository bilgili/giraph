//! The one owner of every platform difference (add-windows-target D1).
//!
//! `unix.rs` and `windows.rs` give the same items with the same behaviour;
//! this module re-exports the one of the target. The callers (`supervise`,
//! `watch`, `state`, `store::sqlite`, `install`, `embed`) use only these
//! items and have no `cfg` branch of their own:
//!
//! - [`WorkerTree`]: a worker and every process that it starts; `Drop` ends
//!   them all. [`detach`] starts a daemon tree, and [`watch_supervisor`] is
//!   the worker side of the tree rule.
//! - [`cancel_on_signals`]: the process-wide cancel flag.
//! - [`Link`], [`link_from_env`], [`ready_from_env`]: the supervisor link
//!   (D4) and the readiness line of `watch -d`.
//! - [`StopServer`], [`StopClient`], [`VerifiedPeer`]: the stop channel (D5),
//!   with the check that the peer runs as this user inside them.
//! - [`private_dir`], [`open_private`], [`check_owned_file`]: the state
//!   directory and the index store directory (D7).
//! - [`file_id`], [`file_id_nofollow`], [`rename_noreplace`], [`unlink`],
//!   [`set_executable`], [`canonical`], and `peak_rss` (feature `embed`).

#[cfg(all(windows, feature = "embed"))]
compile_error!("the feature `embed` does not build for Windows (add-windows-target, non-goal F-18)");

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
