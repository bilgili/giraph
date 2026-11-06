//! Per-worktree runtime state (design D12, D16, revision 6, Codex B1, B2):
//! the watcher lock, socket, and log, and the hook log, in
//! `<git dir>/giraph/`. The git dir is per worktree, outside the worktree,
//! and git never tracks it. The directory has mode 0700, and every file in
//! it opens with `O_NOFOLLOW`, so no file of the worktree content and no
//! symbolic link can redirect a giraph write.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// `<git dir>/giraph` of the worktree whose top is `top`, created when
/// missing. The git dir is `<top>/.git`, or the `gitdir:` path in the
/// `<top>/.git` file of a linked worktree. That is the path of
/// `git rev-parse --git-path giraph`, read without a git process, so the
/// hook supervisor can use it. Refuses a directory that is a symbolic link,
/// that another user owns, or that others can open.
pub fn dir(top: &Path) -> io::Result<PathBuf> {
    let dot = top.join(".git");
    let git_dir = if fs::metadata(&dot)?.is_dir() {
        dot
    } else {
        let mut text = String::new();
        File::open(&dot)?.take(4096).read_to_string(&mut text)?;
        let path = text.strip_prefix("gitdir:").map(str::trim).filter(|p| !p.is_empty());
        top.join(path.ok_or_else(|| io::Error::other(format!("{} has no gitdir line", dot.display())))?)
    };
    private_dir(&git_dir.join("giraph"))
}

/// `d`, created with mode 0700 when missing (its parent must exist).
/// Refuses a directory that is a symbolic link, that another user owns, or
/// that others can open. The one owner of this rule: the state directory
/// and the index store directory (add-mcp-query-server D7) both use it.
pub fn private_dir(d: &Path) -> io::Result<PathBuf> {
    let d = d.to_path_buf();
    match DirBuilder::new().mode(0o700).create(&d) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let m = fs::symlink_metadata(&d)?;
    // SAFETY: `geteuid` cannot fail.
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err(io::Error::other(format!(
            "{} is not a private directory of this user (mode 0700)",
            d.display()
        )));
    }
    Ok(d)
}

/// Opens `path` with `opts` and `O_NOFOLLOW`; new files get mode 0600.
pub fn open(path: &Path, opts: &mut OpenOptions) -> io::Result<File> {
    opts.mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)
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
