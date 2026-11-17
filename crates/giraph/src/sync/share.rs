//! `giraph fetch` and `giraph push` policy (design D17, E2).
//!
//! `repo::remote` moves bytes; this module decides. Adoption is create-only:
//! a fetched tag becomes local only when no local tag exists and it passes
//! every check: the D8 acceptance rule, the chain read of
//! `GraphRepo::chain` (trees, subjects, headers, codec, fold invariants),
//! the engine fingerprint, and `FoldEqualsIndex` against a full index of
//! its source sha. A local tag that differs wins; the remote one stays in
//! the tracking namespace and is reported. Notes that a remote holds merge
//! with `-s ours`. Then the reconcile pass runs over the union of local
//! tags and notes (Codex M1): a tag without its note gets it, a note without
//! a tag goes, a note that differs is rewritten. So every note mirrors a
//! local tag (`NoteMirrorsTag`), and every tag has its note, also after a
//! crash right after an adoption batch. `push` sends tags, then a notes
//! commit that holds only notes of graph commits that the remote holds
//! after the tag push.
//!
//! Network transfers and the checks run outside the graph lock; adoption,
//! the notes merge, and the reconcile pass run under it, in sections with
//! the lock released between them (Codex M3). The bound of a section is
//! structural (Codex M2): at most [`BATCH`] tags or notes, so at most
//! 2 + 3 x [`BATCH`] = 194 git calls. The `HEAD` repair is `sync::run`.

use std::collections::{BTreeMap, BTreeSet};

use crate::graph::build::{build, fingerprint};
use crate::graph::cache::FoldCache;
use crate::repo::GraphRepo;
use crate::repo::lock::LOCK_TIMEOUT;
use crate::repo::remote::{remote_notes, tracking_ref};
use crate::repo::tree::GitTree;
use crate::repo::write::{NOTES_REF, note_body};

use super::{Result, fold_at, tag_mismatch};

/// What `fetch` did. `conflicts` holds source shas whose local tag differs
/// from the remote one.
#[derive(Debug, Default)]
pub struct Fetched {
    pub lines: Vec<String>,
    pub conflicts: Vec<String>,
    /// The remote has a source notes ref, fetched into
    /// `refs/notes/remotes/<remote>/codegraph`.
    pub have_notes: bool,
}

/// Why a fetched tag `src/<sha> -> id` is not adoptable, if it is not.
/// Checks in order: the D8 acceptance rule, the chain read (tree, subject,
/// header, codec, and fold invariants), the engine fingerprint, and
/// `FoldEqualsIndex`: the fold must equal a full index of `sha` (user
/// decision "Verify each adopted tag").
// ponytail: one full index per adopted tag; fold forward from a verified
// parent with `graph::affected` if fetch of long histories gets slow.
fn reject_reason(repo: &GraphRepo, cache: &mut FoldCache, sha: &str, id: &str) -> Option<String> {
    if let Some(why) = tag_mismatch(repo, sha, id) {
        return Some(why);
    }
    if let Err(e) = fold_at(repo, cache, id) {
        return Some(e.to_string());
    }
    cache.keep_only(id);
    let folded = cache.get(id).expect("folded above");
    if folded.fingerprint != fingerprint() {
        return Some("engine fingerprint differs from this engine".into());
    }
    match GitTree::open(&repo.source, sha)
        .map_err(|e| e.to_string())
        .and_then(|t| build(&t).map_err(|e| e.to_string()))
    {
        Ok(index) if index == folded.graph => None,
        Ok(_) => Some(format!("fold is not a full index of {sha}")),
        Err(e) => Some(e),
    }
}

/// Most tags or notes one locked section of `fetch` writes (Codex M2, M3).
pub const BATCH: usize = 64;
/// Most untagged remote tags one `fetch` checks; the rest wait for the
/// next `fetch` (budget table, D17). Each check is a fold and a full index.
pub const MAX_FETCH_TAGS: usize = 10_000;

/// D17 fetch step 5, the reconcile pass (Codex M1): over the union of local
/// tags and notes, read outside the lock. Each sha whose note is missing,
/// differs, or has no tag is decided again under the lock from the current
/// tags, in sections of at most [`BATCH`] shas: write the note of its tag,
/// or remove the note. Git calls per section: one `for-each-ref`, at most
/// three per sha (note read: `notes list` and a size-capped `cat-file`;
/// note write), one `notes remove`: at most 2 + 3 x 64. Returns
/// (written, removed).
fn reconcile_notes(repo: &GraphRepo) -> Result<(usize, usize)> {
    let tags = repo.tags()?;
    let notes: BTreeMap<String, Vec<u8>> = repo.notes()?.into_iter().collect();
    let mut todo: BTreeSet<&String> = notes
        .iter()
        .filter(|(sha, body)| tags.get(*sha).is_none_or(|c| **body != note_body(c, sha).as_bytes()))
        .map(|(s, _)| s)
        .collect();
    todo.extend(tags.keys().filter(|s| !notes.contains_key(*s)));
    let todo: Vec<&String> = todo.into_iter().collect();
    let (mut written, mut removed) = (0, 0);
    for batch in todo.chunks(BATCH) {
        let _lock = repo.lock_named(LOCK_TIMEOUT)?;
        let now = repo.tags()?;
        let mut orphans = Vec::new();
        for sha in batch {
            match now.get(*sha) {
                Some(c) => written += usize::from(repo.write_note(sha, c)?),
                None => orphans.push((*sha).clone()),
            }
        }
        removed += orphans.len();
        repo.remove_notes(&orphans)?;
    }
    Ok((written, removed))
}

/// D17 fetch steps 1–6 from `remote`. The chain checks and the full index
/// run outside the lock, because they can take seconds per tag. Adoption
/// runs in locked sections of at most [`BATCH`] tags (Codex M3): re-read
/// the local tags (create-only revalidation, so a tag that a hook wrote
/// since the check wins), then one atomic `update-ref --stdin`
/// transaction. Adoption writes no note; the reconcile pass writes them.
/// The lock is released between sections, so a hook waits for at most one
/// section.
pub fn fetch(repo: &GraphRepo, remote: &str) -> Result<Fetched> {
    let tracked = repo.fetch_tracking(remote)?;
    let have_notes = repo.fetch_notes(remote)?;
    let mut out = Fetched {
        have_notes,
        ..Fetched::default()
    };
    let conflict = |out: &mut Fetched, sha: &str, local: &str, id: &str| {
        out.lines.push(format!(
            "conflict src/{sha}: local {local} kept, remote {id} at {}",
            tracking_ref(remote, sha)
        ));
        out.conflicts.push(sha.to_owned());
    };
    let local = repo.tags()?;
    let mut cache = FoldCache::default();
    let mut verified = Vec::new();
    let mut checked = 0;
    for (sha, id) in &tracked {
        match local.get(sha) {
            Some(l) if l == id => {}
            Some(l) => conflict(&mut out, sha, l, id),
            None if checked >= MAX_FETCH_TAGS => {}
            None => {
                checked += 1;
                match reject_reason(repo, &mut cache, sha, id) {
                    Some(why) => out.lines.push(format!("rejected src/{sha} -> {id}: {why}")),
                    None => verified.push((sha.clone(), id.clone())),
                }
            }
        }
    }
    let deferred = tracked.iter().filter(|(s, _)| !local.contains_key(s)).count() - checked;
    if deferred > 0 {
        out.lines.push(format!(
            "{deferred} remote tags not checked (budget {MAX_FETCH_TAGS} per fetch); run fetch again"
        ));
    }
    let mut adopted = 0;
    for batch in verified.chunks(BATCH) {
        let _lock = repo.lock_named(LOCK_TIMEOUT)?;
        let now = repo.tags()?;
        let mut create = Vec::new();
        for (sha, id) in batch {
            match now.get(sha) {
                Some(c) if c == id => {}
                Some(c) => conflict(&mut out, sha, c, id),
                None => create.push((sha.clone(), id.clone())),
            }
        }
        repo.create_tags(&create)?;
        super::crash_point("adopt");
        adopted += create.len();
    }
    if have_notes {
        let _lock = repo.lock_named(LOCK_TIMEOUT)?;
        repo.merge_notes_ours(remote)?;
    }
    let (written, removed) = reconcile_notes(repo)?;
    out.lines.push(format!(
        "fetched {} tags: {adopted} adopted, {} conflicts; notes: {written} written, {removed} removed",
        tracked.len(),
        out.conflicts.len()
    ));
    super::run(repo, &[], false, &mut Vec::new())?.done()?;
    // `sync::run` no longer runs `gc --auto`; its callers do (task 5.3).
    repo.gc_auto();
    Ok(out)
}

/// D17 push: fetch, then push tags without force (skipping known
/// conflicts), then notes. The notes commit holds one note per remote tag,
/// with the D8 body of that remote tag, taken from the local notes or the
/// fetched remote notes. So no pushed note names a graph commit that the
/// graph remote lacks, a local conflict note stays home, and a remote note
/// of another machine survives. Its parent is the fetched remote notes
/// commit; if the remote ref moved since, the push is rejected. A rejected
/// push is an error, so the command exits non-zero and the user runs it again.
pub fn push(repo: &GraphRepo, remote: &str) -> Result<Vec<String>> {
    let mut f = fetch(repo, remote)?;
    repo.push_tags(remote, &f.conflicts)?;
    f.lines.push(format!("pushed tags to {remote}"));
    let remote_tags = repo.remote_tags(remote)?;
    let parent = if f.have_notes {
        repo.fetched_notes_commit(remote)?
    } else {
        None
    };
    let mut notes = BTreeMap::new();
    let mut sources = vec![repo.notes_in(NOTES_REF)?];
    if parent.is_some() {
        sources.push(repo.notes_in(&remote_notes(remote))?);
    }
    for (sha, blob, body) in sources.into_iter().flatten() {
        if remote_tags
            .get(&sha)
            .is_some_and(|t| body == note_body(t, &sha).as_bytes())
        {
            notes.insert(sha, blob);
        }
    }
    if (parent.is_some() || !notes.is_empty()) && repo.push_notes(remote, &notes, parent.as_deref())? {
        f.lines.push(format!("pushed {} notes to {remote}", notes.len()));
    }
    Ok(f.lines)
}
