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
//! - [`write_atomic`]: a file write that leaves no partial file (add-graph-exports D6).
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

use std::io::{self, Write};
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

/// Write `dest` through a unique `<dest>.giraph-tmp.<pid>.<n>` in the same
/// directory, then rename it over `dest`. The temporary file is created with
/// `create_new` (O_EXCL), so a planted symlink is never followed and two runs
/// never share an inode. A failed write removes the temporary file and leaves
/// `dest` as it was (add-graph-exports D6; shared with add-agent-install D6).
pub fn write_atomic(dest: &std::path::Path, fill: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let (tmp, file) = loop {
        let mut name = dest.as_os_str().to_owned();
        name.push(format!(
            ".giraph-tmp.{}.{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let tmp = std::path::PathBuf::from(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let res = (|| {
        let mut f = std::io::BufWriter::new(file);
        fill(&mut f)?;
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&tmp, dest)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
mod write_atomic_tests {
    use super::*;

    #[test]
    fn replaces_whole_or_not_at_all() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("out.txt");
        write_atomic(&f, |w| w.write_all(b"one")).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"one");
        let err = write_atomic(&f, |w| {
            w.write_all(b"par")?;
            Err(io::Error::other("boom"))
        });
        assert!(err.is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"one");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "no temporary file");
    }

    #[cfg(unix)]
    #[test]
    fn planted_symlink_at_a_temp_name_is_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let victim = d.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        let f = d.path().join("out.txt");
        // The old fixed name; a unique name must not collide with it.
        std::os::unix::fs::symlink(&victim, d.path().join("out.txt.giraph-tmp")).unwrap();
        write_atomic(&f, |w| w.write_all(b"new")).unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
    }

    #[test]
    fn two_fills_to_one_dest_leave_one_whole_output() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("out.txt");
        let (a, b) = (vec![b'a'; 1 << 20], vec![b'b'; 1 << 20]);
        std::thread::scope(|s| {
            s.spawn(|| write_atomic(&f, |w| w.write_all(&a)).unwrap());
            s.spawn(|| write_atomic(&f, |w| w.write_all(&b)).unwrap());
        });
        let got = std::fs::read(&f).unwrap();
        assert!(got == a || got == b, "mixed output");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "no temporary file");
    }
}
