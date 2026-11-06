//! Graph lock (design D10 step 1, D11): `flock` on
//! `<graph common dir>/giraph.lock`. All graph worktrees share it (D16).
//! The kernel drops the lock when the file closes or the process ends, so a
//! crash leaves no stale lock.
//!
//! Git lock files (`*.lock`) are not this lock. giraph never removes one
//! (revision 6, Codex B3): a git write that meets one fails with
//! [`super::Error::Locked`], which names the file and the `rm` command.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use super::{Error, GraphRepo, Result, common_dir};

pub const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// Held graph lock. Dropping it releases the lock.
#[derive(Debug)]
pub struct GraphLock(#[allow(dead_code)] File);

impl GraphLock {
    /// Waits up to `timeout` for the lock of the graph repository at `graph`.
    pub fn acquire(graph: &Path, timeout: Duration) -> Result<GraphLock> {
        let path = common_dir(graph)?.join("giraph.lock");
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(GraphLock(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < timeout => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                Err(TryLockError::WouldBlock) => return Err(Error::LockTimeout),
                Err(TryLockError::Error(e)) => return Err(e.into()),
            }
        }
    }
}

impl GraphRepo {
    /// Takes the graph lock of this graph repository. Every writer goes
    /// through this.
    pub fn lock(&self, timeout: Duration) -> Result<GraphLock> {
        GraphLock::acquire(&self.path, timeout)
    }
}
