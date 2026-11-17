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
//! - [`write_atomic`]: a file write that a crash cannot leave half done.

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

use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Replaces the bytes of the file at `path` with `bytes`, so a crash leaves
/// the old bytes or the new bytes (add-agent-install D6 steps 1 and 4,
/// add-graph-exports D6, add-uninstall-command D4). A symbolic link resolves
/// to its target, so the link stays a link. The new file gets the permission
/// bits of the old file from its creation on, so no other user can read a
/// private file's bytes. It is written as `<file>.giraph-tmp` in the same
/// directory (created new: a stale entry there, also a symbolic link, is
/// removed first and never followed) and renamed over the file; on Unix the
/// parent directory is synced after the rename. A dangling symbolic link
/// resolves to the path that it names. The parent directory must exist.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = match std::fs::canonicalize(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => match std::fs::read_link(path) {
            // ponytail: one level of a dangling link; a dangling chain writes the first hop's name.
            Ok(dest) => path.parent().unwrap_or(Path::new("")).join(dest),
            Err(_) => path.to_path_buf(),
        },
        Err(e) => return Err(e),
    };
    let mut tmp = target.clone().into_os_string();
    tmp.push(".giraph-tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let old = std::fs::metadata(&target).ok().map(|m| m.permissions());
    match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let res = (|| {
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        if let Some(p) = &old {
            use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
            open.mode(p.mode() & 0o7777);
        }
        let mut f = open.open(&tmp)?;
        f.write_all(bytes)?;
        if let Some(p) = old {
            // The umask may have cleared bits of the creation mode; it never adds one.
            f.set_permissions(p)?;
        }
        f.sync_all()?;
        std::fs::rename(&tmp, &target)?;
        #[cfg(unix)]
        if let Some(dir) = target.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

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

#[cfg(test)]
mod write_atomic_tests {
    use super::write_atomic;

    #[test]
    fn replaces_the_bytes_keeps_the_mode_and_the_link() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("f");
        write_atomic(&file, b"one\n").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"one\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o751)).unwrap();
            let link = d.path().join("l");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            write_atomic(&link, b"two\n").unwrap();
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o751);
        }
        #[cfg(not(unix))]
        write_atomic(&file, b"two\n").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two\n");
        assert!(!d.path().join("f.giraph-tmp").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_stale_tmp_link_is_not_followed_and_a_private_file_stays_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("f");
        std::fs::write(&file, b"old\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let victim = d.path().join("victim");
        std::fs::write(&victim, b"keep\n").unwrap();
        std::os::unix::fs::symlink(&victim, d.path().join("f.giraph-tmp")).unwrap();
        write_atomic(&file, b"new\n").unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep\n");
        assert_eq!(std::fs::read(&file).unwrap(), b"new\n");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(std::fs::symlink_metadata(d.path().join("f.giraph-tmp")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_stays_a_link() {
        let d = tempfile::tempdir().unwrap();
        let link = d.path().join("l");
        std::os::unix::fs::symlink("target", &link).unwrap();
        write_atomic(&link, b"x\n").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(d.path().join("target")).unwrap(), b"x\n");
    }
}
