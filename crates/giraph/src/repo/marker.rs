//! Repository marker and the source key `giraph.graphRepo` (design D8).
//!
//! [`open`] is the single entry point that turns a source directory into a
//! [`GraphRepo`]. Every command goes through it, so the refusal rules live in
//! one place: no marker, a graph path inside the source worktree or source
//! common directory, or a `sourceRoot` that is not a source commit.

use std::path::{Path, PathBuf};

use super::{Error, Result, common_dir, git, run, run_opt, run_str, toplevel, valid_sha};
use crate::platform::canonical;

pub const ROLE_KEY: &str = "giraph.role";
pub const SOURCE_ROOT_KEY: &str = "giraph.sourceRoot";
pub const GRAPH_REPO_KEY: &str = "giraph.graphRepo";

/// A checked graph repository paired with its source repository.
///
/// The mutation primitives (graph commit, tag, note, graph `HEAD`, graph
/// worktrees, push and fetch refs) are crate-private: outside callers use the
/// command APIs (`init`, `sync`, `backfill`, `watch`, `sync::share`), which
/// keep the D8 write order and the D10 lock. Tests reach them through
/// `repo::seams` (feature `test-seams`).
///
/// ```compile_fail
/// fn f(g: &giraph::repo::GraphRepo) { let _ = g.write_commit("", None, b""); }
/// ```
/// ```compile_fail
/// fn f(g: &giraph::repo::GraphRepo) { let _ = g.create_tag("", ""); }
/// ```
/// ```compile_fail
/// fn f(g: &giraph::repo::GraphRepo) { let _ = g.write_note("", ""); }
/// ```
/// ```compile_fail
/// fn f(g: &giraph::repo::GraphRepo) { let _ = g.move_head(""); }
/// ```
#[derive(Clone, Debug)]
pub struct GraphRepo {
    /// Absolute, canonical top directory of the graph repository.
    pub path: PathBuf,
    /// A directory inside the source repository (any worktree).
    pub source: PathBuf,
    /// Graph worktree of the source worktree of `source` (D16): `path` for
    /// the main worktree, `<path>.worktrees/<id>` for a linked one.
    pub worktree: PathBuf,
}

/// D16 mapping, a pure function of the source git directory: the main
/// worktree (git dir = common dir) maps to the graph repository itself; the
/// linked worktree with git dir `<common>/worktrees/<id>` maps to
/// `<graph>.worktrees/<id>`.
pub fn graph_worktree(graph: &Path, git_dir: &Path, common: &Path) -> PathBuf {
    match git_dir.file_name() {
        Some(id) if git_dir != common => linked_root(graph).join(id),
        _ => graph.to_path_buf(),
    }
}

/// Parent directory of every linked graph worktree: `<graph>.worktrees`.
pub fn linked_root(graph: &Path) -> PathBuf {
    let mut s = graph.as_os_str().to_owned();
    s.push(".worktrees");
    PathBuf::from(s)
}

/// Reads `giraph.graphRepo` from the source common config and checks the
/// graph repository. `Ok(None)` when the key is absent (a hook is then a
/// no-op, D10).
pub fn open(source: &Path) -> Result<Option<GraphRepo>> {
    let Some(path) = graph_repo_key(source)? else {
        return Ok(None);
    };
    check(source, Path::new(&path)).map(Some)
}

/// The value of `giraph.graphRepo` in the source common config.
pub fn graph_repo_key(source: &Path) -> Result<Option<String>> {
    let config = common_dir(source)?.join("config");
    run_opt(
        git(source)
            .arg("config")
            .arg("--file")
            .arg(&config)
            .args(["--get", GRAPH_REPO_KEY]),
    )
}

/// Whether `giraph.graphRepo` still names the graph repository of `repo`
/// (add-uninstall-command D5). A hook-time writer calls it under the graph
/// lock, before its first write: `giraph uninstall` can unset the key while
/// the writer waits for the lock.
pub fn still_named(repo: &GraphRepo) -> Result<bool> {
    Ok(graph_repo_key(&repo.source)?.is_some_and(|k| canonical(Path::new(&k)).is_ok_and(|p| p == repo.path)))
}

/// Applies every refusal rule of D8 to `graph` and returns the checked pair.
pub fn check(source: &Path, graph: &Path) -> Result<GraphRepo> {
    refuse_inside_source(source, graph)?;
    let path = canonical(graph).map_err(|e| Error::Refused(format!("graph repository {}: {e}", graph.display())))?;
    // `-C <graph>` walks up to a parent repository when `graph` is not one, so
    // the top directory must be the graph path itself.
    if toplevel(&path)?.and_then(|t| canonical(&t).ok()).as_deref() != Some(path.as_path()) {
        return Err(Error::Refused(format!(
            "{} is not a git repository top directory",
            path.display()
        )));
    }
    if run_opt(git(&path).args(["config", "--get", ROLE_KEY]))?.as_deref() != Some("graph") {
        return Err(Error::Refused(format!(
            "{} has no giraph marker ({ROLE_KEY}=graph)",
            path.display()
        )));
    }
    let root = run_opt(git(&path).args(["config", "--get", SOURCE_ROOT_KEY]))?.unwrap_or_default();
    let is_commit = valid_sha(&root)
        && run(
            git(source).args(["cat-file", "-e", &format!("{root}^{{commit}}")]),
            None,
        )
        .is_ok();
    if !is_commit {
        return Err(Error::Refused(format!(
            "{SOURCE_ROOT_KEY}={root:?} is not a commit of the source repository"
        )));
    }
    let dirs = run_str(git(source).args(["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir"]))?;
    let (git_dir, common) = dirs
        .split_once('\n')
        .ok_or_else(|| Error::Git(format!("rev-parse: {dirs:?}")))?;
    let canon = |p: &str| canonical(Path::new(p)).map_err(Error::from);
    let worktree = graph_worktree(&path, &canon(git_dir)?, &canon(common)?);
    Ok(GraphRepo {
        path,
        source: source.to_path_buf(),
        worktree,
    })
}

/// Refuses a graph path inside the source worktree or the source common
/// directory. `graph` need not exist yet (init checks before it creates).
pub fn refuse_inside_source(source: &Path, graph: &Path) -> Result<()> {
    let graph = canonical_lenient(&std::path::absolute(graph)?);
    let mut owned = vec![common_dir(source)?];
    owned.extend(toplevel(source)?);
    for dir in owned {
        let dir = canonical_lenient(&dir);
        if graph.starts_with(&dir) {
            return Err(Error::Refused(format!(
                "graph repository {} is inside the source repository {}",
                graph.display(),
                dir.display()
            )));
        }
    }
    Ok(())
}

/// Canonicalizes the longest existing prefix of `p`, then appends the rest.
pub(crate) fn canonical_lenient(p: &Path) -> PathBuf {
    if let Ok(c) = canonical(p) {
        return c;
    }
    match (p.parent(), p.file_name()) {
        (Some(parent), Some(name)) => canonical_lenient(parent).join(name),
        _ => p.to_path_buf(),
    }
}

/// Writes the marker into the graph repository config (D8).
pub fn write_marker(graph: &Path, source_root: &str) -> Result<()> {
    super::check_sha(source_root)?;
    run(git(graph).args(["config", ROLE_KEY, "graph"]), None)?;
    run(git(graph).args(["config", SOURCE_ROOT_KEY, source_root]), None)?;
    Ok(())
}

/// Writes `giraph.graphRepo=<absolute graph path>` into the source common config.
pub fn write_graph_repo_key(source: &Path, graph: &Path) -> Result<()> {
    let config = common_dir(source)?.join("config");
    let graph = std::path::absolute(graph)?;
    run(
        git(source)
            .arg("config")
            .arg("--file")
            .arg(config)
            .arg(GRAPH_REPO_KEY)
            .arg(graph),
        None,
    )?;
    Ok(())
}

/// Root commit of the first-parent chain of `rev` in the source repository.
pub fn first_parent_root(source: &Path, rev: &str) -> Result<String> {
    let out = run_str(git(source).args(["rev-list", "--first-parent", "--max-parents=0", rev, "--"]))?;
    out.lines()
        .last()
        .map(str::to_string)
        .ok_or_else(|| Error::Git(format!("no root commit for {rev}")))
}

#[cfg(test)]
mod tests {
    use super::graph_worktree;
    use std::path::Path;

    #[test]
    fn worktree_mapping() {
        let g = Path::new("/r/src-graph");
        assert_eq!(graph_worktree(g, Path::new("/r/src/.git"), Path::new("/r/src/.git")), g);
        assert_eq!(
            graph_worktree(g, Path::new("/r/src/.git/worktrees/wt2"), Path::new("/r/src/.git")),
            Path::new("/r/src-graph.worktrees/wt2")
        );
    }
}
