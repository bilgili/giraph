//! Watcher liveness probe for readers of `WORKING.jsonl` (add-mcp-query-server
//! D4, N5). Only the holder of the instance lock binds the stop channel
//! (D12), so a connection that succeeds proves a live watcher. The probe
//! connects ([`StopClient::connect`], which also checks the peer user) and
//! closes at once; the daemon reads end-of-file, which is not `stop`.

use std::path::Path;

use crate::platform::StopClient;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Live,
    NotLive,
    /// The probe itself failed; the caller reports it, never "live".
    Error(String),
}

/// Probes the watcher of the worktree whose state directory is `state_dir`.
pub fn probe(state_dir: &Path) -> Probe {
    match StopClient::connect(state_dir) {
        StopClient::Live(_) => Probe::Live,
        StopClient::NotLive => Probe::NotLive,
        StopClient::OtherUser => Probe::Error("the stop channel is served by another user".into()),
        StopClient::Error(e) => Probe::Error(e),
    }
}

// A Unix domain socket test; the Windows stop channel gets its own (task 4.2).
#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    const SOCK: &str = "watch.sock";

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
