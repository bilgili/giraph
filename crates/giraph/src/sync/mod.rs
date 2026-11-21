//! Hook policy (design D1 `sync`, D3, D7, D10, D11, D14).
//!
//! # Design note (slices 8–9)
//!
//! `sync` is the single owner of the hook state machine. It decides; `graph`
//! computes (pure) and `repo` writes. Data flow for a target `s`:
//! `repo` tags + first-parent list → nearest tagged ancestor `b` →
//! `FoldCache` (loader: `repo::GraphRepo::chain`) → `repo::read::changes` +
//! `GitTree` at `s` → `graph::affected::incremental` → empty-delta alias, or
//! object, tag (the commit point), and the caller writes the note.
//!
//! [`run`] is D10 steps 1–6: lock, stale `WORKING` delete, best-effort
//! graph worktree cleanup, targets, `HEAD` repair (F4, F5) under the E3
//! gate, final re-read of `HEAD` with a second stale delete (F6) and the
//! graph `HEAD` move, unlock. It returns the graph commits of the tags it
//! created, in creation order; each caller queues them for embedding, then
//! runs `gc --auto` (add-embedding-store D6, finding E5).
//! Slice 12 (D16): every step acts on the graph worktree of the calling
//! source worktree (`GraphRepo::worktree`). `sync` decides which graph
//! worktrees to remove and when to create one; `repo` reports worktree
//! states and runs the primitive create and remove.
//! Write order: object, tag, note, graph `HEAD` (D11). The test seam
//! `GIRAPH_CRASH_AT=object|tag|note|adopt` exits the process after that
//! write (`adopt`: after one fetch adoption batch; feature `test-seams` only).

pub mod share;

use std::path::Path;

use crate::graph::affected::incremental;
use crate::graph::build::{engine, fingerprint, root_delta};
use crate::graph::cache::FoldCache;
use crate::graph::codec::encode;
use crate::graph::fold::{Folded, apply, fold};
use crate::graph::model::{Delta, DeltaKind, Header};
use crate::repo::lock::LOCK_TIMEOUT;
use crate::repo::read::{changes, first_parents, in_bisect_or_rebase, source_head};
use crate::repo::remote::is_ancestor;
use crate::repo::tree::GitTree;
use crate::repo::{self, GraphRepo};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// Crash-injection test seam (task 9.4): exit at the named write point.
/// Live only with the `test-seams` feature.
fn crash_point(point: &str) {
    if cfg!(feature = "test-seams") && std::env::var("GIRAPH_CRASH_AT").as_deref() == Ok(point) {
        std::process::exit(86);
    }
}

/// Fold of graph commit `commit`, through the cache (D14).
pub fn fold_at<'c>(repo: &GraphRepo, cache: &'c mut FoldCache, commit: &str) -> Result<&'c Folded> {
    cache.fold(commit, |tip, stop| {
        repo.chain(tip, stop)
            .map(|c| c.map_err(Error::from))
            .map_err(Error::from)
    })
}

/// The one owner of the rev steps of `export`, `report`, and `history`
/// (add-orientation-report D6): resolve `rev` to a source sha, then find its
/// accepted tag. Returns `(source sha, graph commit)`.
pub fn graph_of_rev(repo: &GraphRepo, rev: &str) -> std::result::Result<(String, String), String> {
    graph_of_rev_tags(repo, rev).map(|(sha, commit, _)| (sha, commit))
}

/// [`graph_of_rev`] that also returns the tag map it read, for a caller that
/// needs the tags again.
pub fn graph_of_rev_tags(
    repo: &GraphRepo,
    rev: &str,
) -> std::result::Result<(String, String, std::collections::BTreeMap<String, String>), String> {
    let sha = repo::resolve_commit(&repo.source, rev).map_err(|e| format!("unknown revision {rev}: {e}"))?;
    let tags = repo.tags().map_err(|e| e.to_string())?;
    let commit =
        accepted_tag(repo, &tags, &sha).ok_or_else(|| format!("no graph commit for {sha}; run giraph backfill"))?;
    Ok((sha, commit, tags))
}

/// Why graph commit `commit` cannot be the target of `refs/tags/src/<sha>`,
/// if it cannot (D8 acceptance rule). Its subject must be `src <sha>`, or
/// `src <b>` with `b` an ancestor of `sha` (empty-delta alias, AC-11).
pub(crate) fn tag_mismatch(repo: &GraphRepo, sha: &str, commit: &str) -> Option<String> {
    match repo.graph_commit_source(commit) {
        Ok(src) => source_mismatch(repo, sha, src.as_deref()),
        Err(e) => Some(e.to_string()),
    }
}

/// The D8 rule on the source sha `src` that a graph commit names.
fn source_mismatch(repo: &GraphRepo, sha: &str, src: Option<&str>) -> Option<String> {
    match src {
        Some(src) if src == sha || is_ancestor(&repo.source, src, sha).unwrap_or(false) => None,
        Some(src) => Some(format!(
            "graph commit names {src}, which is not an ancestor of {sha} here"
        )),
        None => Some("not a graph commit".into()),
    }
}

/// [`accepted_tag`] for many commits (add-history-tool D7): the tag target
/// and the source sha that it names, for each accepted tag. One read of the
/// graph commit subjects, then the same D8 rule per commit; a target that
/// the batch read misses goes through [`GraphRepo::graph_commit_source`].
pub fn accepted_tags(
    repo: &GraphRepo,
    tags: &std::collections::BTreeMap<String, String>,
    shas: &[String],
) -> std::collections::BTreeMap<String, (String, String)> {
    let targets: Vec<String> = shas
        .iter()
        .filter_map(|s| tags.get(s).cloned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let batch = repo.graph_commit_sources(&targets).unwrap_or_default();
    shas.iter()
        .filter_map(|s| {
            let c = tags.get(s)?;
            let src = match batch.get(c) {
                Some(src) => src.clone(),
                None => repo.graph_commit_source(c).ok()?,
            };
            match source_mismatch(repo, s, src.as_deref()) {
                None => Some((s.clone(), (c.clone(), src?))),
                Some(_) => None,
            }
        })
        .collect()
}

/// The target of `refs/tags/src/<sha>` in `tags` when it passes the D8
/// acceptance rule (add-mcp-query-server D3). Read-only: for a reader that
/// takes no lock, such as the MCP server.
pub fn accepted_tag(repo: &GraphRepo, tags: &std::collections::BTreeMap<String, String>, sha: &str) -> Option<String> {
    tags.get(sha).filter(|c| tag_mismatch(repo, sha, c).is_none()).cloned()
}

/// The base rule of the hook (D10, F7 `BaseCheck`): the nearest first-parent
/// ancestor of `s` whose tag in `tags` passes the D8 rule, and that tag
/// target. A tag that fails the rule is never a base; the walk goes on to
/// the next tagged ancestor. `None`: no such ancestor (a root delta).
/// `ensure_tag` and `history::commit_changes` share it (add-commit-changes-tool D1).
pub fn tagged_base(
    repo: &GraphRepo,
    tags: &std::collections::BTreeMap<String, String>,
    s: &str,
) -> Result<Option<(String, String)>> {
    Ok(first_parents(&repo.source, s)?
        .into_iter()
        .skip(1)
        .find_map(|p| accepted_tag(repo, tags, &p).map(|c| (p, c))))
}

/// Accepts an existing tag `src/<sha> -> existing` only under the D8 rule.
/// Otherwise the tag keeps its value (create-only) and the run fails with a
/// conflict line, which the hook writes to `hook.log`.
fn accept_tag(repo: &GraphRepo, sha: &str, existing: String) -> Result<String> {
    match tag_mismatch(repo, sha, &existing) {
        None => Ok(existing),
        Some(why) => Err(format!("conflict src/{sha} -> {existing}: {why}; tag kept").into()),
    }
}

/// Create-only tag; an existing tag counts as done when [`accept_tag`]
/// accepts it (D8). Returns the tag target and whether this call created it.
fn tag(repo: &GraphRepo, sha: &str, commit: &str) -> Result<(String, bool)> {
    let out = match repo.create_tag(sha, commit) {
        Ok(created) => (commit.to_owned(), created),
        Err(repo::Error::TagExists { existing, .. }) => (accept_tag(repo, sha, existing)?, false),
        Err(e) => return Err(e.into()),
    };
    crash_point("tag");
    Ok(out)
}

/// Makes sure `refs/tags/src/<s>` exists and returns its target (D10), and
/// whether this call created the tag. Call under the graph lock.
pub fn ensure_tag(repo: &GraphRepo, cache: &mut FoldCache, s: &str) -> Result<(String, bool)> {
    if let Some(c) = repo.tag_target(s)? {
        return Ok((accept_tag(repo, s, c)?, false));
    }
    let base = tagged_base(repo, &repo.tags()?, s)?;
    let tree = GitTree::open(&repo.source, s)?;
    let fp = fingerprint();
    let (delta, folded, parent) = match base {
        // G11: no tagged ancestor → root delta.
        None => {
            let d = root_delta(&tree, s)?;
            let f = fold(std::iter::once(&d))?;
            (d, f, None)
        }
        Some((b, gb)) => {
            let mut f = fold_at(repo, cache, &gb)?.clone();
            let records = incremental(&f, fp, &changes(&repo.source, &b, s)?, &tree)?;
            if records.is_empty() && f.fingerprint == fp {
                // Empty-delta alias (AC-11, G3).
                return tag(repo, s, &gb);
            }
            // Non-empty, or header-only after an engine change (G15).
            let d = Delta {
                header: Header {
                    kind: DeltaKind::Commit,
                    source_sha: Some(s.to_owned()),
                    base_source_sha: Some(b),
                    parent_graph_rev: Some(gb.clone()),
                    engine: engine(),
                    fingerprint: fp,
                },
                records,
            };
            apply(&mut f, &d)?;
            (d, f, Some(gb))
        }
    };
    let c = repo.write_commit(s, parent.as_deref(), &encode(&delta))?;
    crash_point("object");
    let (c, created) = tag(repo, s, &c)?;
    cache.insert(c.clone(), folded);
    Ok((c, created))
}

/// Deletes `WORKING.jsonl` when its header base is not `head` (F1, F6).
fn delete_stale_working(repo: &GraphRepo, head: Option<&str>) -> Result<()> {
    let w = repo.working();
    match w.base() {
        Some(b) if Some(b.as_str()) == head => Ok(()),
        _ => Ok(w.remove()?),
    }
}

/// Step 3 of [`run`] (D16): removes each graph worktree whose source
/// worktree is gone, then prunes the registrations. Best effort: a failed
/// entry (for example a directory that is not a graph worktree) is logged
/// and skipped, so it never stops the run.
fn prune_worktrees(repo: &GraphRepo) {
    let list = match repo.linked_worktrees() {
        Ok(l) => l,
        Err(e) => return eprintln!("giraph: graph worktree cleanup skipped: {e}"),
    };
    let mut removed = false;
    for (path, live) in list {
        if live || path == repo.worktree {
            continue;
        }
        match repo.remove_worktree(&path) {
            Ok(()) => removed = true,
            Err(e) => eprintln!("giraph: graph worktree {} skipped: {e}", path.display()),
        }
    }
    if removed && let Err(e) = repo.prune_worktree_registrations() {
        eprintln!("giraph: graph worktree prune skipped: {e}");
    }
}

/// Moves the graph `HEAD` of the current graph worktree to `commit`, and
/// creates that graph worktree first when it is missing (lazy creation, D16).
/// Call under the graph lock.
pub fn move_graph_head(repo: &GraphRepo, commit: &str) -> repo::Result<()> {
    if repo.worktree_missing() {
        repo.add_worktree(commit)
    } else {
        repo.move_head(commit).map(drop)
    }
}

/// What [`run`] did.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Synced {
    Done,
    /// `giraph.graphRepo` no longer names the graph repository
    /// (add-uninstall-command D5): the run wrote nothing, and the caller
    /// writes nothing more (no queue append, no `gc --auto`).
    KeyGone,
}

impl Synced {
    /// For a command that the user runs: a gone key is an error.
    pub fn done(self) -> Result<()> {
        match self {
            Synced::Done => Ok(()),
            Synced::KeyGone => Err(repo::Error::KeyGone.into()),
        }
    }
}

/// D10 steps 1–6 for `targets`. `checkout` marks a `post-checkout` run, whose
/// targets the E3 gate drops during a bisect or a rebase. Pushes the graph
/// commit of each tag it creates to `created`, in creation order, also when
/// a later step fails: a created tag is durable, and a rerun finds it and
/// reports nothing. It runs no `gc --auto`: the caller runs it after its
/// queue append (D6).
pub fn run(repo: &GraphRepo, targets: &[String], checkout: bool, created: &mut Vec<String>) -> Result<Synced> {
    let source: &Path = &repo.source;
    // Test seam (feature `test-seams`): a hook worker in flight during
    // `giraph uninstall` (add-uninstall-command D12).
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_SYNC_PAUSE_BEFORE_LOCK_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    let lock = match repo.lock_named(LOCK_TIMEOUT) {
        Err(repo::Error::KeyGone) => return Ok(Synced::KeyGone),
        l => l?,
    };
    // Step 2 (F1): the first step under the lock, before any slow or
    // crash-prone step.
    delete_stale_working(repo, source_head(source)?.as_deref())?;
    // Step 3 (D16): drop graph worktrees of removed source worktrees. The
    // graph worktree of this source worktree is created by the `HEAD` move.
    prune_worktrees(repo);
    let gated = in_bisect_or_rebase(source)?;
    let targets = if gated && checkout { &[][..] } else { targets };
    let mut cache = FoldCache::default();
    for t in targets {
        let (c, new) = ensure_tag(repo, &mut cache, t)?;
        if new {
            created.push(c.clone());
        }
        repo.write_note(t, &c)?;
        crash_point("note");
    }
    // HEAD repair (F4, F5). Under the E3 gate it computes nothing.
    if !gated && let Some(h) = source_head(source)? {
        let (c, new) = ensure_tag(repo, &mut cache, &h)?;
        if new {
            created.push(c.clone());
        }
        repo.write_note(&h, &c)?;
    }
    // Last locked step (F6): read HEAD again.
    let head = source_head(source)?;
    delete_stale_working(repo, head.as_deref())?;
    if let Some(h) = head
        && let Some(c) = repo.tag_target(&h)?
    {
        // F7: a tag that fails the D8 rule never moves the graph `HEAD`.
        match tag_mismatch(repo, &h, &c) {
            None => move_graph_head(repo, &c)?,
            Some(why) => eprintln!("giraph: graph HEAD not moved: src/{h} -> {c}: {why}"),
        }
    }
    drop(lock);
    Ok(Synced::Done)
}
