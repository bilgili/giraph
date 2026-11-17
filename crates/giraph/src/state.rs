//! Per-worktree runtime state (design D12, D16, revision 6, Codex B1, B2):
//! the watcher lock, socket, and log, and the hook log, in
//! `<git dir>/giraph/`. The git dir is per worktree, outside the worktree,
//! and git never tracks it. The directory has mode 0700, and every file in
//! it opens with `O_NOFOLLOW`, so no file of the worktree content and no
//! symbolic link can redirect a giraph write. [`crate::platform`] owns
//! both rules ([`private_dir`], [`open`]).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub use crate::platform::{open_private as open, private_dir};

/// `<git dir>/giraph` of the worktree whose top is `top`, created when
/// missing. The git dir is `<top>/.git`, or the `gitdir:` path in the
/// `<top>/.git` file of a linked worktree. That is the path of
/// `git rev-parse --git-path giraph`, read without a git process, so the
/// hook supervisor can use it. Refuses a directory that is a symbolic link,
/// that another user owns, or that others can open.
pub fn dir(top: &Path) -> io::Result<PathBuf> {
    private_dir(&git_dir(top)?.join("giraph"))
}

/// The git dir of the worktree whose top is `top`, with no create
/// (add-work-memory D1): `<top>/.git`, or the `gitdir:` path in the
/// `<top>/.git` file of a linked worktree.
pub fn git_dir(top: &Path) -> io::Result<PathBuf> {
    let dot = top.join(".git");
    if fs::metadata(&dot)?.is_dir() {
        return Ok(dot);
    }
    let mut text = String::new();
    File::open(&dot)?.take(4096).read_to_string(&mut text)?;
    let path = text.strip_prefix("gitdir:").map(str::trim).filter(|p| !p.is_empty());
    Ok(top.join(path.ok_or_else(|| io::Error::other(format!("{} has no gitdir line", dot.display())))?))
}

/// Appends `<unix secs> <line>` to the log `name` of the worktree at `top`.
/// Returns the log path. The log is diagnostics; the caller reports a failure.
pub fn log(top: &Path, name: &str, line: &str) -> io::Result<PathBuf> {
    let path = dir(top)?.join(name);
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    open(&path, OpenOptions::new().create(true).append(true))?.write_all(format!("{secs} {line}\n").as_bytes())?;
    Ok(path)
}
