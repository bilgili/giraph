//! `giraph uninstall [--delete-graph] [--delete-notes] [--force]`
//! (add-uninstall-command D1 to D8). Reverses `init` and `install`.
//!
//! Owner of the plan, the order of the steps, the graph lock span, the graph
//! check, the notes step, the key step, and the pending record. The hook
//! files belong to [`install`], the watcher stop to [`daemon`].
//!
//! The plan reads only, so a refusal changes nothing. The act order:
//! watchers, graph lock, hooks, notes, graph check and pending record, key
//! unset, lock release, graph delete. A hook worker that waits for the lock
//! finds no key after the unset and writes nothing (`GraphRepo::lock_named`, D5). The
//! graph delete renames each path to a tombstone, then removes it. A run that
//! finds `<common dir>/giraph/uninstall-pending` finishes that delete first.

use std::fs::{self, OpenOptions};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::install;
use crate::repo::lock::LOCK_TIMEOUT;
use crate::repo::marker::{self, GRAPH_REPO_KEY, canonical_lenient, linked_root};
use crate::repo::{self, Error, common_dir, git, run_opt, run_str, valid_sha};
use crate::state;
use crate::sync::Result;
use crate::watch::daemon;

/// The record of a graph delete that has not finished, in `<common dir>/giraph/`.
pub const PENDING: &str = "uninstall-pending";
/// The suffix of a tombstone: a sibling in the same parent directory.
const TOMBSTONE: &str = ".giraph-deleting";

/// The options of the command.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flags {
    /// Also deletes the graph repository, with the index store and the
    /// document store inside it. `giraph.docExtractor` stays: it is a key
    /// of the user (add-document-ingest).
    pub delete_graph: bool,
    pub delete_notes: bool,
    /// Allows an edit of a `global` or `system` `core.hooksPath`.
    pub force: bool,
}

/// The output lines, and whether a step changed something (D7).
struct Report<'a> {
    out: &'a mut dyn FnMut(&str),
    changed: bool,
}

impl Report<'_> {
    fn change(&mut self, line: &str) {
        self.changed = true;
        (self.out)(line);
    }

    fn info(&mut self, line: &str) {
        (self.out)(line);
    }
}

/// Runs the command in the source repository at `cwd`. `out` gets each
/// output line when its step is done, so the lines before an error name the
/// done steps.
pub fn run(cwd: &Path, flags: Flags, out: &mut dyn FnMut(&str)) -> Result<()> {
    let mut r = Report { out, changed: false };
    let common = canonical_lenient(&common_dir(cwd)?);
    if let Some(pairs) = read_pending(&common)? {
        finish_delete(&common, &pairs, &mut r)?;
    }

    // Plan (D2): reads only.
    let key = marker::graph_repo_key(cwd)?;
    let graph = key.as_deref().map(|k| marker::check(cwd, Path::new(k)));
    let tops = worktrees(cwd)?;
    let mut stops = Vec::new();
    for top in &tops {
        let lock = PathBuf::from(run_str(git(top).args([
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "giraph/watch.lock",
        ]))?);
        if fs::symlink_metadata(&lock).is_err() {
            continue;
        }
        match marker::open(top) {
            Ok(Some(repo)) => stops.push((top, repo)),
            _ => {
                let dir = lock.parent().unwrap_or(top);
                if let Some(pid) = daemon::running(dir)? {
                    return Err(Error::Refused(format!(
                        "the watcher of {} runs (pid {pid}), but its graph repository does not open; stop it by hand",
                        top.display()
                    ))
                    .into());
                }
            }
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    for top in &tops {
        let d = install::hooks_dir(top, flags.force, &mut Vec::new())?;
        if !dirs.iter().any(|x| canonical_lenient(x) == canonical_lenient(&d)) {
            dirs.push(d);
        }
    }
    let hooks = install::plan_removal(&dirs, &common)?;
    let target = match (&graph, flags.delete_graph) {
        (Some(Ok(g)), true) => {
            check_graph(cwd, &g.path)?;
            let pairs = pairs_for(&g.path);
            if let Some((_, t)) = pairs.iter().find(|(_, t)| fs::symlink_metadata(t).is_ok()) {
                return Err(Error::Refused(format!(
                    "{} exists and no uninstall-pending record names it; remove it by hand",
                    t.display()
                ))
                .into());
            }
            let text = pending_text(&pairs)?;
            Some((pairs, text))
        }
        (Some(Err(e)), true) => {
            return Err(Error::Refused(format!(
                "graph repository {}: {e}; nothing deleted",
                key.as_deref().unwrap_or_default()
            ))
            .into());
        }
        _ => None,
    };

    // Act (D2).
    for (top, repo) in &stops {
        let m = daemon::stop(repo)?;
        if let Some(pid) = m.strip_prefix("stopped watcher ") {
            r.change(&format!("watcher {}: stopped {pid}", top.display()));
        }
    }
    let lock = match &graph {
        Some(Ok(g)) => Some(g.lock(LOCK_TIMEOUT)?),
        _ => None,
    };
    if lock.is_some() {
        pause_locked()?;
    }
    if !hooks.is_empty() {
        r.changed = true;
    }
    for line in install::remove_hooks(hooks)? {
        r.info(&line);
    }
    if flags.delete_notes {
        let refs = notes_refs(cwd)?;
        for name in &refs {
            repo::run(git(cwd).args(["update-ref", "-d", name]), None)?;
        }
        if refs.is_empty() {
            r.info("notes: none");
        } else {
            r.change(&format!("notes: deleted {} refs", refs.len()));
        }
    }
    let pending = match target {
        Some((pairs, text)) => {
            // Again under the lock: a worker before the lock wrote into it.
            check_graph(cwd, &pairs[0].0)?;
            write_pending(&common, &text)?;
            Some(pairs)
        }
        None => None,
    };
    unset_key(&common, &mut r)?;
    // The lock file is inside the graph repository: release before the rename (D5).
    drop(lock);
    match (pending, &graph) {
        (Some(pairs), _) => finish_delete(&common, &pairs, &mut r)?,
        (None, None) if flags.delete_graph => r.info("graph repository: unknown (giraph.graphRepo is not set)"),
        (None, Some(Ok(g))) => r.info(&format!(
            "graph repository {}: kept (delete it with --delete-graph)",
            g.path.display()
        )),
        (None, Some(Err(e))) => r.info(&format!(
            "graph repository {}: does not open ({e})",
            key.as_deref().unwrap_or_default()
        )),
        (None, None) => {}
    }
    if !r.changed {
        r.info("nothing left to uninstall");
    }
    Ok(())
}

/// The worktree paths of the repository at `dir`, from `git worktree list
/// --porcelain`. No `-z`: git 2.31 does not have it.
fn worktree_list(dir: &Path) -> Result<Vec<PathBuf>> {
    let list = run_str(git(dir).args(["worktree", "list", "--porcelain"]))?;
    Ok(list
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect())
}

/// The existing worktree directories of the source repository.
fn worktrees(cwd: &Path) -> Result<Vec<PathBuf>> {
    Ok(worktree_list(cwd)?.into_iter().filter(|p| p.is_dir()).collect())
}

/// `refs/notes/codegraph` and each `refs/notes/remotes/<remote>/codegraph` (D6).
fn notes_refs(cwd: &Path) -> Result<Vec<String>> {
    let refs = run_str(git(cwd).args(["for-each-ref", "--format=%(refname)", "refs/notes/"]))?;
    Ok(refs
        .lines()
        .filter(|r| {
            *r == "refs/notes/codegraph"
                || r.strip_prefix("refs/notes/remotes/")
                    .and_then(|r| r.strip_suffix("/codegraph"))
                    .is_some_and(|remote| !remote.is_empty() && !remote.contains('/'))
        })
        .map(str::to_owned)
        .collect())
}

/// `git config --unset-all giraph.graphRepo` in the common config (D6).
/// Status 5 of git means no key.
fn unset_key(common: &Path, r: &mut Report) -> Result<()> {
    let out = git(common)
        .arg("config")
        .arg("--file")
        .arg(common.join("config"))
        .args(["--unset-all", GRAPH_REPO_KEY])
        .stdin(std::process::Stdio::null())
        .output()?;
    match out.status.code() {
        Some(0) => r.change("giraph.graphRepo: unset"),
        Some(5) => r.info("giraph.graphRepo: not set"),
        _ => {
            return Err(Error::Git(format!(
                "config --unset-all {GRAPH_REPO_KEY}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
            .into());
        }
    }
    Ok(())
}

/// A ref that only giraph writes in a graph repository (D5 step 2).
fn graph_ref(name: &str) -> bool {
    let sha = |s: Option<&str>| s.is_some_and(valid_sha);
    sha(name.strip_prefix("refs/tags/src/"))
        || name
            .strip_prefix("refs/giraph/remotes/")
            .and_then(|r| r.split_once("/src/"))
            .is_some_and(|(remote, s)| !remote.is_empty() && valid_sha(s))
}

/// The graph check of `--delete-graph` (D5): the directory at `graph`
/// holds only what giraph wrote. A failure is a refusal.
fn check_graph(source: &Path, graph: &Path) -> Result<()> {
    let g = marker::check(source, graph)?;
    let refuse = |why: String| -> crate::sync::Error {
        Error::Refused(format!("graph repository {}: {why}; nothing deleted", g.path.display())).into()
    };
    let refs = run_str(git(&g.path).args(["for-each-ref", "--format=%(refname)"]))?;
    if let Some(bad) = refs.lines().find(|r| !graph_ref(r)) {
        return Err(refuse(format!("the ref {bad} is not a giraph ref")));
    }
    if run_opt(git(&g.path).args(["rev-parse", "-q", "--verify", "HEAD^{tree}"]))?.is_some() {
        let tree = repo::run(git(&g.path).args(["ls-tree", "-z", "HEAD"]), None)?;
        for entry in tree.split(|b| *b == 0).filter(|e| !e.is_empty()) {
            let entry = String::from_utf8_lossy(entry);
            if !is_deltas_tree(&entry) {
                return Err(refuse(format!("HEAD holds {entry:?}, not only the tree deltas")));
            }
        }
    }
    let linked = canonical_lenient(&linked_root(&g.path));
    let worktrees: Vec<PathBuf> = worktree_list(&g.path)?.iter().map(|p| canonical_lenient(p)).collect();
    for w in worktrees.iter().filter(|w| **w != g.path) {
        if !w.starts_with(&linked) {
            return Err(refuse(format!(
                "the graph worktree {} is outside {}",
                w.display(),
                linked.display()
            )));
        }
    }
    if let Ok(entries) = fs::read_dir(&linked) {
        for e in entries {
            let p = canonical_lenient(&e?.path());
            if !worktrees.contains(&p) {
                return Err(refuse(format!("{} is not a graph worktree", p.display())));
            }
        }
    }
    for w in worktrees.iter().filter(|w| w.is_dir()) {
        let status = repo::run(
            git(w).args(["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored"]),
            None,
        )?;
        for rec in status.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let path = String::from_utf8_lossy(rec.get(3..).unwrap_or(rec));
            if path != "deltas/WORKING.jsonl" && path != "deltas/WORKING.jsonl.tmp" {
                return Err(refuse(format!("{} has the file {path} outside git", w.display())));
            }
        }
    }
    Ok(())
}

/// Whether the `git ls-tree` entry `<mode> <type> <oid>\t<name>` is the
/// tree `deltas`.
fn is_deltas_tree(entry: &str) -> bool {
    entry
        .split_once('\t')
        .is_some_and(|(meta, name)| name == "deltas" && meta.split(' ').nth(1) == Some("tree"))
}

/// The two paths of a graph delete and their tombstones (D5).
fn pairs_for(graph: &Path) -> Vec<(PathBuf, PathBuf)> {
    [graph.to_path_buf(), linked_root(graph)]
        .into_iter()
        .map(|p| (p.clone(), tombstone(&p)))
        .collect()
}

fn tombstone(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(TOMBSTONE);
    PathBuf::from(s)
}

fn pending_path(common: &Path) -> PathBuf {
    common.join("giraph").join(PENDING)
}

/// The text of the pending record: one `<path>\t<tombstone>` line for each
/// pair. The plan calls it, so a path that the record cannot hold (not
/// UTF-8, or a tab or a line break) is a refusal before any change.
fn pending_text(pairs: &[(PathBuf, PathBuf)]) -> Result<String> {
    let mut text = String::new();
    for (p, t) in pairs {
        match (p.to_str(), t.to_str()) {
            (Some(p), Some(t)) if !p.contains(['\n', '\r', '\t']) => text.push_str(&format!("{p}\t{t}\n")),
            _ => {
                return Err(Error::Refused(format!(
                    "graph path {} is not UTF-8 or has a tab or a line break; delete it by hand",
                    p.display()
                ))
                .into());
            }
        }
    }
    Ok(text)
}

/// Writes the pending record, so a crash leaves no record or the whole record.
fn write_pending(common: &Path, text: &str) -> Result<()> {
    state::private_dir(&common.join("giraph"))?;
    crate::platform::write_atomic(&pending_path(common), |w| w.write_all(text.as_bytes()))?;
    Ok(())
}

/// Test seam (feature `test-seams`, add-uninstall-command D12): under the
/// graph lock, creates the file `GIRAPH_UNINSTALL_LOCKED_FILE` and waits
/// until the test removes it (at most 30 s).
fn pause_locked() -> Result<()> {
    if !cfg!(feature = "test-seams") {
        return Ok(());
    }
    let Some(f) = std::env::var_os("GIRAPH_UNINSTALL_LOCKED_FILE").map(PathBuf::from) else {
        return Ok(());
    };
    fs::write(&f, b"")?;
    let start = std::time::Instant::now();
    while f.exists() && start.elapsed() < std::time::Duration::from_secs(30) {
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    Ok(())
}

/// The pairs of the pending record; `None` when there is no record. A line
/// whose tombstone is not its path with the suffix is an error: the record
/// never names another path to delete.
fn read_pending(common: &Path) -> Result<Option<Vec<(PathBuf, PathBuf)>>> {
    let path = pending_path(common);
    let mut text = String::new();
    match state::open(&path, OpenOptions::new().read(true)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        f => f?.read_to_string(&mut text)?,
    };
    let mut pairs = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let (p, t) = line.split_once('\t').unwrap_or((line, ""));
        let p = PathBuf::from(p);
        if !p.is_absolute() || tombstone(&p) != Path::new(t) {
            return Err(Error::Refused(format!(
                "{} is not a giraph record (line {line:?}); delete it by hand",
                path.display()
            ))
            .into());
        }
        pairs.push((p, PathBuf::from(t)));
    }
    Ok(Some(pairs))
}

/// Act step 8 (D5): renames each path to its tombstone, removes each
/// tombstone, then deletes the record. A pair whose tombstone exists is
/// renamed already: a `<path>` beside it is new, the record does not vouch
/// for it, and it stays.
fn finish_delete(common: &Path, pairs: &[(PathBuf, PathBuf)], r: &mut Report) -> Result<()> {
    let exists = |p: &Path| fs::symlink_metadata(p).is_ok();
    for (p, t) in pairs.iter().filter(|(p, _)| exists(p)) {
        if exists(t) {
            r.info(&format!(
                "kept {}: it is newer than the delete that {} records; delete it by hand",
                p.display(),
                PENDING
            ));
            continue;
        }
        fs::rename(p, t).map_err(|e| {
            format!(
                "rename {} to {}: {e}; stop `giraph mcp` and run `giraph uninstall` again",
                p.display(),
                t.display()
            )
        })?;
    }
    for (_, t) in pairs.iter().filter(|(_, t)| exists(t)) {
        remove(t)?;
    }
    fs::remove_file(pending_path(common))?;
    if let Some((graph, _)) = pairs.first() {
        r.change(&format!(
            "graph repository {}: deleted (with its document store and index)",
            graph.display()
        ));
    }
    Ok(())
}

fn remove(tomb: &Path) -> Result<()> {
    fs::remove_dir_all(tomb).map_err(|e| {
        format!(
            "delete {}: {e}; fix the cause and run `giraph uninstall` again",
            tomb.display()
        )
        .into()
    })
}

#[cfg(test)]
mod tests {
    use super::{graph_ref, is_deltas_tree, pending_text, tombstone};
    use std::path::Path;

    #[test]
    fn only_giraph_refs_pass() {
        let sha = "a".repeat(40);
        assert!(graph_ref(&format!("refs/tags/src/{sha}")));
        assert!(graph_ref(&format!("refs/giraph/remotes/origin/src/{sha}")));
        assert!(!graph_ref("refs/heads/main"));
        assert!(!graph_ref("refs/tags/src/abc"));
        assert!(!graph_ref(&format!("refs/giraph/remotes//src/{sha}")));
        assert!(!graph_ref(&format!("refs/tags/v1/{sha}")));
    }

    #[test]
    fn only_the_tree_deltas_passes() {
        let oid = "b".repeat(40);
        assert!(is_deltas_tree(&format!("040000 tree {oid}\tdeltas")));
        assert!(!is_deltas_tree(&format!("100644 blob {oid}\tx tree y\tdeltas")));
        assert!(!is_deltas_tree(&format!("100644 blob {oid}\tdeltas")));
        assert!(!is_deltas_tree(&format!("040000 tree {oid}\tdeltas2")));
    }

    #[test]
    fn the_record_refuses_a_path_it_cannot_hold() {
        let pair = |p: &str| (Path::new(p).to_path_buf(), tombstone(Path::new(p)));
        assert_eq!(pending_text(&[pair("/r/g")]).unwrap(), "/r/g\t/r/g.giraph-deleting\n");
        for bad in ["/r/a\tb", "/r/a\nb", "/r/a\r"] {
            assert!(pending_text(&[pair(bad)]).is_err(), "{bad:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let p = Path::new(std::ffi::OsStr::from_bytes(b"/r/\xff"));
            assert!(pending_text(&[(p.to_path_buf(), tombstone(p))]).is_err());
        }
    }

    #[test]
    fn a_tombstone_is_a_sibling() {
        assert_eq!(
            tombstone(Path::new("/r/g.worktrees")),
            Path::new("/r/g.worktrees.giraph-deleting")
        );
    }
}
