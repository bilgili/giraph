//! `giraph init` (design D13, D8, D16 location). Composes `repo`
//! primitives; computes nothing itself. The root delta comes from an injected
//! function so the engine (`graph::build` over a `TreeView`) plugs in without
//! `init` knowing it.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::graph::codec::encode;
use crate::graph::model::{Delta, DeltaKind};
use crate::repo::lock::LOCK_TIMEOUT;
use crate::repo::{Error, Result, common_dir, git, marker, run, run_opt, run_str, toplevel, write};

/// Computes the root delta of source commit `sha` in the repository at `source`.
/// Wire `graph::build` over a `TreeView` at `sha` here.
pub type RootDelta<'a> = &'a dyn Fn(&Path, &str) -> std::result::Result<Delta, String>;

#[derive(Debug)]
pub struct InitReport {
    pub graph: PathBuf,
    /// Where the graph path came from: `--graph-repo`, `giraph.graphRepo`,
    /// `.giraph.toml`, or `default`.
    pub graph_from: &'static str,
    pub head: String,
    pub graph_commit: String,
    /// Lines from `install`.
    pub notes: Vec<String>,
}

/// Graph path and its source (D13, D16): the existing `giraph.graphRepo`
/// key, else `.giraph.toml` key `graph_repo`, else the sibling
/// `<repo>-graph`. `.giraph.toml` is repository content, so it is not
/// trusted: an absolute value, or one that resolves outside the parent
/// directory of the source top, is refused (pass `--graph-repo` instead).
pub fn graph_path(source: &Path) -> Result<(PathBuf, &'static str)> {
    let common = common_dir(source)?;
    let config = common.join("config");
    if let Some(p) = run_opt(
        git(source)
            .arg("config")
            .arg("--file")
            .arg(&config)
            .args(["--get", marker::GRAPH_REPO_KEY]),
    )? {
        return Ok((PathBuf::from(p), "giraph.graphRepo"));
    }
    let top = toplevel(source)?;
    if let Some(top) = &top
        && let Ok(text) = fs::read_to_string(top.join(".giraph.toml"))
        && let Some(p) = toml_graph_repo(&text)
    {
        return toml_path(top, &p).map(|g| (g, ".giraph.toml"));
    }
    // `<dirname(common)>-graph` for `.git`, else `<common without .git>-graph`.
    let base = if common.file_name().is_some_and(|n| n == ".git") {
        common.parent().unwrap_or(&common).to_path_buf()
    } else {
        let s = common.to_string_lossy();
        PathBuf::from(s.strip_suffix(".git").unwrap_or(&s))
    };
    let mut name = base.as_os_str().to_owned();
    name.push("-graph");
    Ok((PathBuf::from(name), "default"))
}

/// `top/<value>` when it stays inside the parent directory of `top`.
fn toml_path(top: &Path, value: &str) -> Result<PathBuf> {
    let refuse = |why: &str| {
        Error::Refused(format!(
            ".giraph.toml graph_repo = {value:?} {why}; pass --graph-repo <path> to use it"
        ))
    };
    if Path::new(value).is_absolute() {
        return Err(refuse("is absolute"));
    }
    let joined = top.join(value);
    // Lexical `..` first, then symbolic links of the existing prefix.
    let mut lexical = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                lexical.pop();
            }
            Component::CurDir => {}
            c => lexical.push(c),
        }
    }
    let parent = top.parent().map(marker::canonical_lenient).unwrap_or_default();
    if !marker::canonical_lenient(&lexical).starts_with(&parent) {
        return Err(refuse(&format!("resolves outside {}", parent.display())));
    }
    Ok(joined)
}

/// `graph_repo = "<path>"` from `.giraph.toml`.
// ponytail: one-key line parser, use the `toml` crate when the file grows more keys.
fn toml_graph_repo(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "graph_repo").then(|| v.trim().trim_matches('"').to_string())
    })
}

/// Runs `giraph init` for the source repository at `source`.
/// `graph_repo` is an explicit `--graph-repo <path>`; it wins over every
/// other source of the graph path.
pub fn init(source: &Path, graph_repo: Option<&Path>, gg_bin: &Path, root_delta: RootDelta) -> Result<InitReport> {
    let head = run_str(git(source).args(["rev-parse", "--verify", "HEAD^{commit}"]))?;
    let (graph, graph_from) = match graph_repo {
        Some(p) => (p.to_path_buf(), "--graph-repo"),
        None => graph_path(source)?,
    };
    let graph = std::path::absolute(graph)?;
    marker::refuse_inside_source(source, &graph)?;

    let source_root = marker::first_parent_root(source, &head)?;
    if marker::check(source, &graph).is_err() {
        if graph.exists() && fs::read_dir(&graph)?.next().is_some() {
            return Err(Error::Refused(format!(
                "{} exists and is not a giraph repository",
                graph.display()
            )));
        }
        fs::create_dir_all(&graph)?;
        run(git(&graph).args(["init", "-q"]), None)?;
        let hooks = write::empty_hooks_dir(&graph)?;
        run(git(&graph).arg("config").arg("core.hooksPath").arg(hooks), None)?;
        marker::write_marker(&graph, &source_root)?;
    }
    marker::write_graph_repo_key(source, &graph)?;
    let repo = marker::open(source)?.ok_or_else(|| Error::Git("graphRepo key not readable".into()))?;

    // Compute outside the lock; the tag check under the lock decides.
    let delta = match repo.tag_target(&head)? {
        Some(_) => None,
        None => {
            let d = root_delta(source, &head).map_err(Error::Git)?;
            if d.header.kind != DeltaKind::Root || d.header.source_sha.as_deref() != Some(head.as_str()) {
                return Err(Error::Git(format!("root delta header does not name root {head}")));
            }
            Some(encode(&d))
        }
    };
    let lock = repo.lock(LOCK_TIMEOUT)?;
    let graph_commit = match (repo.tag_target(&head)?, delta) {
        (Some(c), _) => c,
        (None, Some(bytes)) => {
            let c = repo.write_commit(&head, None, &bytes)?;
            repo.create_tag(&head, &c)?;
            c
        }
        (None, None) => return Err(Error::Git(format!("tag src/{head} vanished"))),
    };
    repo.write_note(&head, &graph_commit)?;
    crate::sync::move_graph_head(&repo, &graph_commit)?;
    drop(lock);
    repo.gc_auto();

    let notes = crate::install::install(source, gg_bin, false)?;
    Ok(InitReport {
        graph: repo.path,
        graph_from,
        head,
        graph_commit,
        notes,
    })
}
