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
//! - [`write_atomic`]: a file write that a reader never sees half done
//!   (add-graph-exports D6, add-agent-install D6).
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

/// Writes `bytes` to `path` so a reader never sees a partial file
/// (add-agent-install D6). A symbolic link at `path` is followed, so a link
/// that a dotfile manager owns stays a link; a caller that must not follow
/// links checks first. Missing parent directories are created. The bytes go
/// to a new file `<file>.giraph-tmp.<pid>.<n>` in the same directory, which
/// `create_new` opens (O_CREAT|O_EXCL), so a link or a file that already has
/// that name is never followed or reused. On Unix the new file starts with
/// the mode of the old file, so a private file is never readable by others.
/// A rename puts the bytes in place. Each error path removes the new file.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::AtomicU32;
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let target = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = target.clone().into_os_string();
    tmp.push(format!(
        ".giraph-tmp.{}.{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = std::path::PathBuf::from(tmp);
    let perms = std::fs::metadata(&target).ok().map(|m| m.permissions());
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        open.mode(perms.as_ref().map_or(0o666, |p| p.mode() & 0o7777));
    }
    let put = || -> io::Result<()> {
        let mut f = open.open(&tmp)?;
        f.write_all(bytes)?;
        if let Some(p) = perms {
            // The umask may clear mode bits at open; this sets them all.
            f.set_permissions(p)?;
        }
        drop(f);
        std::fs::rename(&tmp, &target)
    };
    put().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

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

/// Write `dest` so a reader never sees a partial file (add-graph-exports D6,
/// add-agent-install D6). A symbolic link at `dest` is resolved first, so a
/// link that a dotfile manager owns stays a link; a caller that must not
/// follow links checks first. `fill` writes to a unique
/// `<file>.giraph-tmp.<pid>.<n>` in the same directory, which `create_new`
/// (O_CREAT|O_EXCL) opens, so a planted link is never followed and two runs
/// never share an inode. On Unix the new file starts with the mode of the
/// old file, so a private file is never readable by others. A rename puts
/// the bytes in place; a failed write removes the temporary file and leaves
/// `dest` as it was.
pub fn write_atomic(dest: &std::path::Path, fill: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let target = match std::fs::canonicalize(dest) {
        Ok(p) => p,
        Err(e) if e.kind() == io::ErrorKind::NotFound => dest.to_path_buf(),
        Err(e) => return Err(e),
    };
    let perms = std::fs::metadata(&target).ok().map(|m| m.permissions());
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        open.mode(perms.as_ref().map_or(0o666, |p| p.mode() & 0o7777));
    }
    let (tmp, file) = loop {
        let mut name = target.as_os_str().to_owned();
        name.push(format!(
            ".giraph-tmp.{}.{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let tmp = std::path::PathBuf::from(name);
        match open.open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let res = (|| {
        let mut f = std::io::BufWriter::new(file);
        fill(&mut f)?;
        let f = f.into_inner().map_err(|e| e.into_error())?;
        if let Some(p) = perms {
            // The umask may clear mode bits at open; this sets them all.
            f.set_permissions(p)?;
        }
        f.sync_all()?;
        std::fs::rename(&tmp, &target)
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

    #[cfg(unix)]
    #[test]
    fn a_link_at_dest_stays_a_link() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        std::fs::write(&real, "old").unwrap();
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, |w| w.write_all(b"new")).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_a_temporary_name_is_never_followed() {
        let d = tempfile::tempdir().unwrap();
        let outside = d.path().join("outside");
        std::fs::write(&outside, "keep").unwrap();
        let f = d.path().join("f");
        std::fs::write(&f, "old").unwrap();
        // The names of the first version and of a counter guess.
        for name in ["f.giraph-tmp", "f.giraph-tmp.0", "f.giraph-tmp.1.0"] {
            std::os::unix::fs::symlink(&outside, d.path().join(name)).unwrap();
        }
        write_atomic(&f, |w| w.write_all(b"new")).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_stays_private_and_no_temporary_file_stays() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        std::fs::write(&f, "secret").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(&f, |w| w.write_all(b"new")).unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
