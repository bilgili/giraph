//! Watcher liveness probe for readers of `WORKING.jsonl` (add-mcp-query-server
//! D4, N5). Only the holder of the instance lock binds `watch.sock` (D12), so
//! a connection that succeeds proves a live watcher. The probe connects and
//! closes at once; the daemon reads end-of-file, which is not `stop`.
//!
//! A socket path is limited to 104 bytes on macOS, and the server cannot
//! `chdir` like the daemon, because it has threads. On Linux the probe
//! connects through `/proc/self/fd/<fd of the state directory>`. Elsewhere
//! it connects to the absolute path when that fits, else through a symbolic
//! link to the state directory inside a new private (0700) `mkdtemp`
//! directory under the per-user temporary directory. (`connectat` is not
//! exported by the macOS SDK; implementation finding of N5.)

use std::fs::{File, OpenOptions};
use std::io;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

use super::daemon::peer_uid;

const SOCK: &str = "watch.sock";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Live,
    NotLive,
    /// The probe itself failed; the caller reports it, never "live".
    Error(String),
}

/// Probes the watcher of the worktree whose state directory is `state_dir`.
pub fn probe(state_dir: &Path) -> Probe {
    let dir = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(state_dir)
    {
        Ok(d) => d,
        Err(e) => return Probe::Error(format!("{}: {e}", state_dir.display())),
    };
    match connect(&dir, state_dir) {
        Ok(s) => match peer_uid(&s) {
            // SAFETY: `geteuid` cannot fail.
            Ok(uid) if uid == unsafe { libc::geteuid() } => Probe::Live,
            Ok(_) => Probe::Error("watch.sock peer runs as another user".into()),
            Err(e) => Probe::Error(format!("watch.sock peer: {e}")),
        },
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ECONNREFUSED)) => Probe::NotLive,
        Err(e) => Probe::Error(format!("watch.sock: {e}")),
    }
}

#[cfg(target_os = "linux")]
fn connect(dir: &File, _state_dir: &Path) -> io::Result<UnixStream> {
    UnixStream::connect(format!("/proc/self/fd/{}/{SOCK}", dir.as_raw_fd()))
}

/// Longest socket path, with its NUL: `sun_path` holds 104 bytes on macOS.
#[cfg(not(target_os = "linux"))]
const SUN_PATH: usize = 104;

#[cfg(not(target_os = "linux"))]
fn connect(dir: &File, state_dir: &Path) -> io::Result<UnixStream> {
    let _ = dir;
    let direct = state_dir.join(SOCK);
    if direct.as_os_str().len() < SUN_PATH {
        return UnixStream::connect(direct);
    }
    let tmp = std::env::temp_dir().join("giraph-probe.XXXXXX");
    let mut template = std::ffi::CString::new(tmp.as_os_str().as_encoded_bytes())
        .map_err(io::Error::other)?
        .into_bytes_with_nul();
    // SAFETY: `template` is a writable NUL-terminated buffer; `mkdtemp`
    // replaces the X characters and creates the directory with mode 0700.
    if unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null() {
        return Err(io::Error::last_os_error());
    }
    template.pop();
    let short = std::path::PathBuf::from(std::ffi::OsString::from(
        String::from_utf8(template).map_err(io::Error::other)?,
    ));
    let link = short.join("s");
    let res = std::os::unix::fs::symlink(state_dir, &link).and_then(|()| UnixStream::connect(link.join(SOCK)));
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir(&short);
    res
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    #[test]
    fn live_only_with_a_listener_even_on_a_long_path() {
        let tmp = tempfile::tempdir().unwrap();
        // Longer than the 104-byte socket path limit of macOS.
        let dir = tmp.path().join("x".repeat(120));
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(probe(&dir), Probe::NotLive, "no socket file");
        // Bind through a short link: no `chdir` in a threaded test runner.
        let short = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(&dir, short.path().join("l")).unwrap();
        let listener = UnixListener::bind(short.path().join("l").join(SOCK)).unwrap();
        assert_eq!(probe(&dir), Probe::Live);
        drop(listener);
        // Likely cause of a late close on macOS: `std` sets close-on-exec in a second step after
        // `socket()`. A test thread of this binary that forks in between (the supervise tests)
        // leaves a child with a copy of the listener, so the socket closes when that child ends.
        let start = std::time::Instant::now();
        while probe(&dir) != Probe::NotLive && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(probe(&dir), Probe::NotLive, "stale socket file");
        assert!(matches!(probe(&tmp.path().join("missing")), Probe::Error(_)));
    }
}
