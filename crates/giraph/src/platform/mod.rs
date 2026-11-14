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
//!   with the check that the peer runs as this user inside them. Dropping
//!   the server closes the channel; [`remove_stale_stop_channel`] clears what
//!   a killed watcher left.
//! - [`spawn_housekeeping`]: `git gc --auto` outside the worker tree (D15).
//! - [`GRACE`], [`GIT_ARGS`], [`LINK_ENV`]: constants of the tree and of the
//!   git runner.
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

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Time between the first and the last end signal to a worker tree (Unix:
/// SIGTERM, then SIGKILL; Codex M2). Windows has no grace (D2, F-03).
pub const GRACE: Duration = Duration::from_secs(2);

/// The accept loop of a stop channel, on the thread of the server, until
/// `closed`. Each verified peer goes to `on_peer`. A failed `accept` waits
/// with a backoff that doubles from 10 ms to 1 s, so a lasting error cannot
/// spin; a success resets it.
fn serve_stop(
    closed: &AtomicBool,
    mut accept: impl FnMut() -> io::Result<VerifiedPeer>,
    mut on_peer: impl FnMut(VerifiedPeer),
) {
    let mut backoff = Duration::ZERO;
    while !closed.load(Ordering::SeqCst) {
        match accept() {
            Ok(p) if !closed.load(Ordering::SeqCst) => {
                backoff = Duration::ZERO;
                on_peer(p);
            }
            Ok(_) => return,
            Err(_) if closed.load(Ordering::SeqCst) => return,
            Err(_) => {
                backoff = (backoff * 2).clamp(Duration::from_millis(10), Duration::from_secs(1));
                std::thread::sleep(backoff);
            }
        }
    }
}
