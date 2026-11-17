//! `giraph backfill [--since <rev> | --all]` (design D13, D14, D10 F4;
//! add-backfill-all D1, D2).
//!
//! Owner of target selection and lock cadence only; `sync::ensure_tag` owns
//! every computation. Targets of `--since`: the first-parent chain of `HEAD`
//! from `<rev>` (default: the root) oldest first, stopping before the first
//! tagged commit. Targets of `--all`: every untagged commit reachable from
//! `HEAD`, parents before children, so each delta has the first parent as
//! its base. Each target takes and releases the graph lock, so hooks run in
//! between. One `FoldCache` lives across targets, so each delta folds forward
//! from the previous one when they are on one line of history (D14).

use std::path::Path;

use crate::graph::cache::FoldCache;
use crate::repo::GraphRepo;
use crate::repo::lock::LOCK_TIMEOUT;
use crate::repo::read::{first_parents, source_head, topo_order};
use crate::repo::resolve_commit;
use crate::sync::{self, Result, ensure_tag, tag_mismatch};

/// Which commits `backfill` tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope<'a> {
    /// The first-parent chain of `HEAD` from `since` (default: the root).
    FirstParent { since: Option<&'a str> },
    /// Every commit reachable from `HEAD`.
    All,
}

/// Tags the untagged commits of `scope`. Returns the source shas whose tags
/// this run created, oldest first.
pub fn backfill(repo: &GraphRepo, scope: Scope<'_>) -> Result<Vec<String>> {
    let source: &Path = &repo.source;
    // F4: `--since` repairs the source HEAD first. `--all` repairs it after
    // the loop, so the loop gives an untagged HEAD its first-parent delta
    // (add-backfill-all D2, review E2).
    if scope != Scope::All {
        sync::run(repo, &[], false, &mut Vec::new())?.done()?;
    }
    let Some(head) = source_head(source)? else {
        return Ok(Vec::new());
    };
    let tags = repo.tags()?;
    let targets: Vec<String> = match scope {
        Scope::FirstParent { since } => {
            let mut chain = first_parents(source, &head)?;
            if let Some(rev) = since {
                let s = resolve_commit(source, rev)?;
                let at = chain
                    .iter()
                    .position(|c| *c == s)
                    .ok_or_else(|| format!("{rev} is not on the first-parent chain of HEAD"))?;
                chain.truncate(at + 1);
            }
            chain.reverse();
            chain.into_iter().take_while(|c| !tags.contains_key(c)).collect()
        }
        Scope::All => {
            let order = topo_order(source, &head)?;
            // A tag that fails the D8 rule is never a base (F7): the child
            // gets a farther base. Say so once per such tag, checking only
            // the tagged first parents of the targets (review R5).
            let mut checked = std::collections::BTreeSet::new();
            for (c, p) in order.iter().filter(|(c, _)| !tags.contains_key(c)) {
                if let Some(p) = p
                    .as_deref()
                    .filter(|p| tags.contains_key(*p) && checked.insert(p.to_owned()))
                    && let Some(why) = tag_mismatch(repo, p, &tags[p])
                {
                    eprintln!("giraph: src/{p}: tag rejected ({why}); {c} gets a farther base");
                }
            }
            order
                .into_iter()
                .filter(|(c, _)| !tags.contains_key(c))
                .map(|(c, _)| c)
                .collect()
        }
    };
    let mut cache = FoldCache::default();
    let mut created = Vec::new();
    let looped = targets.iter().try_for_each(|t| -> Result<()> {
        let lock = repo.lock_named(LOCK_TIMEOUT)?;
        let (c, new) = ensure_tag(repo, &mut cache, t)?;
        repo.write_note(t, &c)?;
        drop(lock);
        cache.keep_only(&c);
        if new {
            created.push(t.clone());
        }
        Ok(())
    });
    // The `--all` HEAD repair runs also after a loop error, so a commit that
    // always fails does not block the graph HEAD on every rerun; the loop
    // error wins (review F6).
    let closed = match scope {
        Scope::All => sync::run(repo, &[], false, &mut Vec::new()).and_then(sync::Synced::done),
        Scope::FirstParent { .. } => Ok(()),
    };
    looped?;
    closed?;
    repo.gc_auto();
    Ok(created)
}
