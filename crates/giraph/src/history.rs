//! What one source commit changed (add-commit-changes-tool D1, D2, D7).
//!
//! [`resolve`] finds the accepted tag of a revision and the tag of its base
//! (the hook base rule, `sync::tagged_base`); it needs no fold cache, so a
//! caller runs it before it takes the cache lock. [`compare`] folds both
//! through the cache and compares the folds with `graph::changes::between`.
//! Read-only: it writes nothing and takes no graph lock. The base comes from
//! the source side, not from the git parent of the tag target: tags appear
//! in any order (an init snapshot root, a backfill after a skipped hook), so
//! that parent can be missing or name another commit.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};

use gg_extract::Kind;

use crate::graph::cache::FoldCache;
use crate::graph::changes::{FileChanges, Status, between};
use crate::graph::fold::Folded;
use crate::graph::model::{EdgeKind, Graph, Node, Target};
use crate::repo::GraphRepo;
use crate::repo::read::{CommitMeta, Walk, parents, walk_order};
use crate::sync::{Result, accepted_tag, accepted_tags, fold_at, tagged_base};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitChanges {
    /// The full sha of the revision.
    pub commit: String,
    pub parents: Vec<String>,
    /// The base source commit; `None` for a commit with no git parent.
    pub base: Option<String>,
    /// The two folds have different engine fingerprints (v1 G15).
    pub engine_changed: bool,
    pub files: Vec<FileChanges>,
    /// `limit` cut `files`.
    pub truncated: bool,
}

/// The graph commits of a revision and of its base (D2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub commit: String,
    pub parents: Vec<String>,
    /// The base source commit and its graph commit; `None` for a root commit.
    pub base: Option<(String, String)>,
    /// The graph commit of `commit`.
    pub graph: String,
}

/// D2 steps 1 to 5. Errors: an unknown `rev`, no accepted tag, and git
/// parents without an accepted tag on the first-parent chain.
pub fn resolve(repo: &GraphRepo, rev: &str) -> Result<Resolved> {
    let sha = crate::repo::resolve_commit(&repo.source, rev).map_err(|e| format!("unknown revision {rev}: {e}"))?;
    let tags = repo.tags()?;
    let graph =
        accepted_tag(repo, &tags, &sha).ok_or_else(|| format!("no graph commit for {sha}; run giraph backfill"))?;
    let parents = parents(&repo.source, &sha)?;
    let base = if parents.is_empty() {
        None
    } else {
        Some(
            tagged_base(repo, &tags, &sha)?
                .ok_or_else(|| format!("no graph commit on the first-parent chain of {sha}; run giraph backfill"))?,
        )
    };
    Ok(Resolved {
        commit: sha,
        parents,
        base,
        graph,
    })
}

/// One comparison (add-history-tool D1), shared by `commit_changes` and
/// `history`: the file entries from `pre` (the empty graph when `None`) to
/// `post`, and whether the two folds come from different engines.
pub fn diff(pre: Option<&Folded>, post: &Folded, path: Option<&str>) -> (Vec<FileChanges>, bool) {
    match pre {
        Some(pre) => (
            between(&pre.graph, &post.graph, path),
            pre.fingerprint != post.fingerprint,
        ),
        None => (between(&Graph::default(), &post.graph, path), false),
    }
}

/// The change of `r` against its base, at most `limit` file entries, only
/// files under `path` when given (D3, D6, D7). Call with the cache locked
/// for the whole call. `stop` ends the call before the next fold, so a call
/// past its deadline frees the lock (add-branch-impact-tool pre-merge
/// review). It leaves one fold in `cache`: the base fold, so a retry or a
/// neighbour commit folds one delta; for a root commit, its own.
pub fn compare(
    repo: &GraphRepo,
    cache: &mut FoldCache,
    r: Resolved,
    path: Option<&str>,
    limit: usize,
    stop: &AtomicBool,
) -> Result<CommitChanges> {
    let c = r.graph;
    let mut out = CommitChanges {
        commit: r.commit,
        parents: r.parents,
        base: None,
        engine_changed: false,
        files: Vec::new(),
        truncated: false,
    };
    let mut files = match r.base {
        None => {
            // A root commit: everything it holds is new.
            check(stop)?;
            let post = fold_at(repo, cache, &c)?;
            let files = between(&Graph::default(), &post.graph, path);
            cache.keep_only(&c);
            files
        }
        Some((b, p)) => {
            out.base = Some(b);
            if p == c {
                // Empty-delta alias: no graph change.
                return Ok(out);
            }
            check(stop)?;
            fold_at(repo, cache, &p)?;
            cache.keep_only(&p);
            check(stop)?;
            fold_at(repo, cache, &c)?;
            let (Some(pre), Some(post)) = (cache.get(&p), cache.get(&c)) else {
                return Err("fold cache lost a fold".into());
            };
            let (files, engine_changed) = diff(Some(pre), post, path);
            out.engine_changed = engine_changed;
            cache.keep_only(&p);
            files
        }
    };
    out.truncated = files.len() > limit;
    files.truncate(limit);
    out.files = files;
    Ok(out)
}

/// The error `stopped` once the guard of the call set `stop`.
fn check(stop: &AtomicBool) -> Result<()> {
    match stop.load(Ordering::Relaxed) {
        true => Err("stopped".into()),
        false => Ok(()),
    }
}

/// The commits of a `branch_impact` call and their graph commits
/// (add-branch-impact-tool D2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub base: String,
    pub head: String,
    pub merge_base: String,
    pub base_graph: String,
    pub head_graph: String,
    pub merge_graph: String,
}

/// D2: `base` and `head` to commits, their merge base, and the three tags.
/// Needs no fold cache, so a caller runs it before it takes the cache lock.
pub fn branch_resolve(repo: &GraphRepo, base: &str, head: &str) -> Result<Branch> {
    let sha =
        |rev: &str| crate::repo::resolve_commit(&repo.source, rev).map_err(|e| format!("unknown revision {rev}: {e}"));
    let (b, h) = (sha(base)?, sha(head)?);
    let Some(m) = crate::repo::read::merge_base(&repo.source, &b, &h)? else {
        // The shallow check only adds text: its failure keeps the D9 error.
        let shallow = match crate::repo::read::is_shallow(&repo.source).unwrap_or(false) {
            true => "; a shallow clone can have no merge base; fetch more history",
            false => "",
        };
        return Err(format!("no merge base of {base} and {head}{shallow}").into());
    };
    let tags = repo.tags()?;
    let tag = |sha: &str| {
        accepted_tag(repo, &tags, sha).ok_or_else(|| format!("no graph commit for {sha}; run giraph backfill"))
    };
    Ok(Branch {
        base_graph: tag(&b)?,
        head_graph: tag(&h)?,
        merge_graph: tag(&m)?,
        base: b,
        head: h,
        merge_base: m,
    })
}

/// The answer of `branch_impact` (D7) before the pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchImpact {
    pub branch: Branch,
    /// The file entries from the merge base to `head`.
    pub files: Vec<FileChanges>,
    /// The dependents in the fold of `base` of what the branch changed.
    pub affected: crate::query::Impact,
    pub engine_changed: bool,
    pub base_moved: bool,
}

/// The ids of `pre` that the entries change or remove (D4): a paired change
/// has the id of `post`, so it maps back by kind, file, and qn.
fn starts_in(pre: &Graph, files: &[FileChanges]) -> BTreeSet<crate::graph::model::NodeId> {
    let key = |n: &Node| (n.kind, n.file.clone(), n.qn.clone());
    let paired: BTreeSet<_> = files
        .iter()
        .flat_map(|f| &f.changed)
        .filter(|n| !pre.nodes.contains_key(&n.id))
        .map(key)
        .collect();
    let mut out: BTreeSet<_> = files
        .iter()
        .flat_map(|f| f.removed.iter().chain(&f.changed))
        .map(|n| n.id)
        .filter(|id| pre.nodes.contains_key(id))
        .collect();
    out.extend(pre.nodes.values().filter(|n| paired.contains(&key(n))).map(|n| n.id));
    out
}

/// D4: the starts of `m` in the walk fold, by id, else every node with the
/// same kind, file, and qn. A start with neither has no dependents there.
fn map_starts(pre: &Graph, walk: &Graph, starts: &BTreeSet<crate::graph::model::NodeId>) -> Vec<Node> {
    let key = |n: &Node| (n.kind, n.file.clone(), n.qn.clone());
    let lost: BTreeSet<_> = starts
        .iter()
        .filter(|id| !walk.nodes.contains_key(id))
        .filter_map(|id| pre.nodes.get(id).map(key))
        .collect();
    walk.nodes
        .values()
        .filter(|n| starts.contains(&n.id) || lost.contains(&key(n)))
        .cloned()
        .collect()
}

/// The walk of D5 on a fold: the reads of `&Graph` never wait, so one poll
/// gives the answer.
fn walk_fold(g: &Graph, starts: Vec<Node>, depth: Option<usize>) -> Result<crate::query::Impact> {
    let mut kinds = crate::query::IMPACT_KINDS.to_vec();
    kinds.push(EdgeKind::Reads);
    let mut r = g;
    let seeds = starts.into_iter().map(|n| (n.id, 0)).collect();
    let fut = std::pin::pin!(crate::query::impact_seeded(&mut r, seeds, &kinds, false, false, depth));
    match fut.poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(i) => Ok(i?),
        std::task::Poll::Pending => panic!("&Graph read waited"),
    }
}

/// D3: the comparison of the merge base and `head`, and the walk in the
/// fold of `base`. Call with the cache locked for the whole call. `stop`
/// ends the call before the next fold or the walk. It leaves the fold of the
/// merge base in `cache`.
pub fn branch_impact(
    repo: &GraphRepo,
    cache: &mut FoldCache,
    b: Branch,
    depth: Option<usize>,
    stop: &AtomicBool,
) -> Result<BranchImpact> {
    let m = b.merge_graph.clone();
    let mut out = BranchImpact {
        base_moved: b.base_graph != m,
        branch: b,
        files: Vec::new(),
        affected: crate::query::Impact {
            hits: Vec::new(),
            truncated: false,
        },
        engine_changed: false,
    };
    if out.branch.head_graph == m {
        return Ok(out);
    }
    check(stop)?;
    fold_at(repo, cache, &m)?;
    cache.keep_only(&m);
    check(stop)?;
    fold_at(repo, cache, &out.branch.head_graph)?;
    let (Some(pre), Some(post)) = (cache.get(&m), cache.get(&out.branch.head_graph)) else {
        return Err("fold cache lost a fold".into());
    };
    let (files, engine_changed) = diff(Some(pre), post, None);
    let starts = starts_in(&pre.graph, &files);
    (out.files, out.engine_changed) = (files, engine_changed);
    cache.keep_only(&m);
    if starts.is_empty() {
        return Ok(out);
    }
    check(stop)?;
    let base = out.branch.base_graph.clone();
    fold_at(repo, cache, &base)?;
    let (Some(pre), Some(walk)) = (cache.get(&m), cache.get(&base)) else {
        return Err("fold cache lost a fold".into());
    };
    let starts = map_starts(&pre.graph, &walk.graph, &starts);
    check(stop)?;
    out.affected = walk_fold(&walk.graph, starts, depth)?;
    cache.keep_only(&m);
    Ok(out)
}

/// What a `history` item says happened (add-history-tool D5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Change {
    Added,
    Changed,
    Removed,
    Moved,
    Renamed,
}

impl Change {
    pub const ALL: [Change; 5] = [
        Change::Added,
        Change::Changed,
        Change::Removed,
        Change::Moved,
        Change::Renamed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Change::Added => "added",
            Change::Changed => "changed",
            Change::Removed => "removed",
            Change::Moved => "moved",
            Change::Renamed => "renamed",
        }
    }

    pub fn parse(s: &str) -> Option<Change> {
        Change::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

/// The arguments of a walk (D5, D6). `name` or `path` is present.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub name: Option<String>,
    pub path: Option<String>,
    /// Empty: every change.
    pub changes: Vec<Change>,
    pub oldest: bool,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub commit: String,
    pub change: Change,
    pub file: String,
    /// The old file of a move or a rename.
    pub from: Option<String>,
    /// The node of a `name` item.
    pub node: Option<Node>,
    /// Qualified name of the file module, for the `qn` rule.
    pub module_qn: Option<String>,
    /// The base commit, when it is not the first parent (D2).
    pub base: Option<String>,
    pub engine_changed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// In the asked order.
    pub items: Vec<Item>,
    pub truncated: bool,
    pub untagged: usize,
    /// The date and subject of each commit of `items` (query-answer-economy D8).
    pub commits: BTreeMap<String, CommitMeta>,
}

/// Bases by the recurrence of D2: the first parent when it has an accepted
/// tag, else the base of the first parent. Equals `sync::tagged_base`.
fn bases(order: &[(String, Vec<String>)], tagged: &BTreeMap<String, String>) -> BTreeMap<String, Option<String>> {
    let mut base: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (s, parents) in order {
        let b = parents.first().and_then(|p| match tagged.contains_key(p) {
            true => Some(p.clone()),
            false => base.get(p).cloned().flatten(),
        });
        base.insert(s.clone(), b);
    }
    base
}

/// The items of one commit (D5) from its file entries.
fn items_of(
    commit: &str,
    files: Vec<FileChanges>,
    pre: Option<&Folded>,
    post: &Folded,
    name: Option<&str>,
    path: Option<&str>,
) -> Vec<Item> {
    let item = |change, file: &str, node: Option<&Node>, module: &Option<String>| Item {
        commit: commit.to_owned(),
        change,
        file: file.to_owned(),
        from: None,
        node: node.cloned(),
        module_qn: module.clone(),
        base: None,
        engine_changed: false,
    };
    let mut out = Vec::new();
    match name {
        Some(name) => {
            for f in &files {
                for (change, list) in [
                    (Change::Added, &f.added),
                    (Change::Changed, &f.changed),
                    (Change::Removed, &f.removed),
                ] {
                    out.extend(
                        list.iter()
                            .filter(|n| n.name == name)
                            .map(|n| item(change, &f.file, Some(n), &f.module_qn)),
                    );
                }
            }
            // A move: one removed and one added node with one (kind, qn) in two files.
            let key = |i: &Item| {
                let n = i.node.as_ref().expect("name items have a node");
                (n.kind, n.short_qn(i.module_qn.as_deref()).to_owned())
            };
            let mut count: BTreeMap<(Kind, String), [usize; 2]> = BTreeMap::new();
            for i in &out {
                match i.change {
                    Change::Removed => count.entry(key(i)).or_default()[0] += 1,
                    Change::Added => count.entry(key(i)).or_default()[1] += 1,
                    _ => {}
                }
            }
            let olds: BTreeMap<(Kind, String), String> = out
                .iter()
                .filter(|i| i.change == Change::Removed && count[&key(i)] == [1, 1])
                .map(|i| (key(i), i.file.clone()))
                .collect();
            let mut moved = BTreeSet::new();
            for i in &mut out {
                if i.change == Change::Added
                    && let Some(old) = olds.get(&key(i)).filter(|old| **old != i.file)
                {
                    moved.insert(key(i));
                    i.change = Change::Moved;
                    i.from = Some(old.clone());
                }
            }
            out.retain(|i| !(i.change == Change::Removed && moved.contains(&key(i))));
        }
        None => {
            // A rename: a RENAMED_FROM edge of this commit from a new File
            // node to a File node of the base that the commit removed.
            let mut renamed: BTreeMap<String, String> = BTreeMap::new();
            if let Some(pre) = pre
                && post.lineage.starts_with(&pre.lineage)
            {
                for e in &post.lineage[pre.lineage.len()..] {
                    let (EdgeKind::RenamedFrom, Target::Node(old)) = (e.kind, &e.to) else {
                        continue;
                    };
                    let new = post.graph.nodes.get(&e.from).filter(|n| n.kind == Kind::File);
                    let gone = pre
                        .graph
                        .nodes
                        .get(old)
                        .filter(|n| n.kind == Kind::File && !post.graph.nodes.contains_key(old));
                    if let (Some(n), Some(o)) = (new, gone) {
                        renamed.insert(n.file.clone(), o.file.clone());
                    }
                }
            }
            let olds: BTreeSet<&String> = renamed.values().collect();
            // A file renamed out of `path`: `between` kept only its old side.
            let under = |p: &str| path.is_none_or(|q| p.starts_with(q));
            for (new, old) in &renamed {
                if under(old) && !under(new) {
                    let mut i = item(Change::Renamed, new, None, &None);
                    i.from = Some(old.clone());
                    out.push(i);
                }
            }
            for f in &files {
                let change = match f.status {
                    Some(Status::Added) if renamed.contains_key(&f.file) => Change::Renamed,
                    Some(Status::Added) => Change::Added,
                    Some(Status::Removed) if olds.contains(&f.file) => continue,
                    Some(Status::Removed) => Change::Removed,
                    None => Change::Changed,
                };
                let mut i = item(change, &f.file, None, &f.module_qn);
                i.from = renamed.get(&f.file).cloned();
                out.push(i);
            }
        }
    }
    out
}

/// The id in a delta line `{"op":"...","id":"<32 hex>",...}`.
fn line_id(line: &[u8]) -> Option<&[u8]> {
    let at = line.windows(6).position(|w| w == b"\"id\":\"")? + 6;
    line.get(at..at + 32)
}

fn has(line: &[u8], needle: &[u8]) -> bool {
    line.windows(needle.len()).any(|w| w == needle)
}

/// A commit with a delta blob of its own (D7).
struct Own<'a> {
    commit: &'a str,
    /// A non-merge commit with a base or no parent: it can give items.
    report: bool,
    /// The blob is the step from the base tag to the tag of `commit`: its
    /// header names `commit` and the base tag as its parent.
    trusted: bool,
    blob: Option<Vec<u8>>,
}

/// D7: the commits that can give an item. A trusted delta counts when it
/// adds or removes a node that the filter names; any other delta counts.
/// The ids come from the `add_node` records of every blob.
fn relevant<'a>(own: &[Own<'a>], f: &Filter) -> BTreeSet<&'a str> {
    let key = match (&f.name, &f.path) {
        (Some(n), _) => format!("\"name\":{}", serde_json::Value::from(n.as_str())),
        (None, p) => {
            let p = serde_json::Value::from(p.as_deref().unwrap_or("")).to_string();
            format!("\"file\":{}", &p[..p.len() - 1])
        }
    };
    fn lines(b: &[u8]) -> impl Iterator<Item = &[u8]> {
        b.split(|c| *c == b'\n')
    }
    let node_line = |l: &[u8]| has(l, b"\"op\":\"add_node\"") || has(l, b"\"op\":\"remove_node\"");
    let ids: BTreeSet<&[u8]> = own
        .iter()
        .filter_map(|o| o.blob.as_deref())
        .flat_map(lines)
        .filter(|l| has(l, b"\"op\":\"add_node\"") && has(l, key.as_bytes()))
        .filter_map(line_id)
        .collect();
    own.iter()
        .filter(|o| o.report)
        .filter(|o| match (&o.blob, o.trusted) {
            (Some(b), true) => lines(b).any(|l| node_line(l) && line_id(l).is_some_and(|i| ids.contains(i))),
            _ => true,
        })
        .map(|o| o.commit)
        .collect()
}

/// Whether the header line of `blob` names `sha` and the parent graph
/// commit `parent`.
fn step_of(blob: &[u8], sha: &str, parent: Option<&str>) -> bool {
    let head = blob.split(|c| *c == b'\n').next().unwrap_or_default();
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(head) else {
        return false;
    };
    v["source_sha"].as_str() == Some(sha) && v["parent_graph_rev"].as_str() == parent
}

/// The `history` walk (add-history-tool D2 to D7): every commit that `rev`
/// reaches, oldest first. Only the commits whose delta can hold an item
/// fold, through a private cache that keeps the last fold. `stop` ends the
/// walk with an error.
pub fn walk(repo: &GraphRepo, rev: &str, f: &Filter, stop: &AtomicBool) -> Result<History> {
    let tip = crate::repo::resolve_commit(&repo.source, rev).map_err(|e| format!("unknown revision {rev}: {e}"))?;
    let Walk { order, mut meta } = walk_order(&repo.source, &tip)?;
    let tags = repo.tags()?;
    let shas: Vec<String> = order.iter().map(|(s, _)| s.clone()).collect();
    let accepted = accepted_tags(repo, &tags, &shas);
    let tagged: BTreeMap<String, String> = accepted.iter().map(|(s, (c, _))| (s.clone(), c.clone())).collect();
    let base = bases(&order, &tagged);
    // A commit with a graph commit of its own: tagged, and not an alias of
    // its base. Merges and gap commits count for the ids, not for the items.
    let mut untagged = 0;
    let mut own: Vec<Own> = Vec::new();
    let mut blobs: Vec<(String, String)> = Vec::new();
    for (s, parents) in &order {
        let merge = parents.len() > 1;
        let b = &base[s];
        let gap = b.is_none() && !parents.is_empty();
        untagged += usize::from(!merge && (gap || !tagged.contains_key(s)));
        let Some((c, src)) = accepted.get(s) else { continue };
        let p = b.as_ref().map(|b| tagged[b].as_str());
        if p != Some(c.as_str()) {
            own.push(Own {
                commit: s,
                report: !merge && !gap,
                trusted: false,
                blob: None,
            });
            blobs.push((c.clone(), src.clone()));
        }
    }
    if stop.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    for (o, blob) in own.iter_mut().zip(repo.delta_blobs(&blobs)?) {
        let p = base[o.commit].as_ref().map(|b| tagged[b].as_str());
        o.trusted = blob.as_deref().is_some_and(|b| step_of(b, o.commit, p));
        o.blob = blob;
    }
    let relevant = relevant(&own, f);
    drop(own);
    let mut cache = FoldCache::default();
    let mut h = History {
        untagged,
        ..History::default()
    };
    for (s, parents) in &order {
        if stop.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        if !relevant.contains(s.as_str()) {
            continue;
        }
        let (b, c) = (&base[s], &tagged[s]);
        let p = b.as_ref().map(|b| &tagged[b]);
        if let Some(p) = p {
            fold_at(repo, &mut cache, p)?;
        }
        fold_at(repo, &mut cache, c)?;
        let pre = p.and_then(|p| cache.get(p));
        let post = cache.get(c).ok_or("fold cache lost a fold")?;
        let (files, engine_changed) = diff(pre, post, f.path.as_deref());
        let mut items = items_of(s, files, pre, post, f.name.as_deref(), f.path.as_deref());
        for i in &mut items {
            i.engine_changed = engine_changed;
            i.base = b.clone().filter(|b| Some(b) != parents.first());
        }
        cache.keep_only(c);
        h.items.extend(
            items
                .into_iter()
                .filter(|i| f.changes.is_empty() || f.changes.contains(&i.change)),
        );
        if f.oldest && h.items.len() > f.limit {
            break;
        }
    }
    h.truncated = h.items.len() > f.limit;
    if f.oldest {
        h.items.truncate(f.limit);
    } else {
        let skip = h.items.len().saturating_sub(f.limit);
        h.items.drain(..skip);
        h.items.reverse();
    }
    for i in &h.items {
        if let Some(m) = meta.remove(&i.commit) {
            h.commits.insert(i.commit.clone(), m);
        }
    }
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// add-history-tool D2, D8: the base of a commit is its first parent when
    /// that is tagged, else the base of its first parent; a merge and an
    /// untagged commit pass the base on.
    #[test]
    fn base_recurrence() {
        let c = |s: &str, p: &[&str]| (s.to_owned(), p.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>());
        // r - a - (b untagged) - m(merge of a, s) - d ; s branches from a.
        let order = vec![
            c("r", &[]),
            c("a", &["r"]),
            c("s", &["a"]),
            c("b", &["a"]),
            c("m", &["b", "s"]),
            c("d", &["m"]),
        ];
        let tagged: BTreeMap<String, String> = ["r", "a", "s", "m", "d"]
            .into_iter()
            .map(|s| (s.to_owned(), format!("g{s}")))
            .collect();
        let base = bases(&order, &tagged);
        let get = |s: &str| base[s].as_deref();
        assert_eq!(
            [get("r"), get("a"), get("s"), get("b"), get("m"), get("d")],
            [None, Some("r"), Some("a"), Some("a"), Some("a"), Some("m")]
        );
    }
}
