//! Per-process fold cache keyed by graph commit id (design D14).
//!
//! Pure memo: a graph commit is immutable, so an entry never goes stale and
//! never needs invalidation. Nothing is stored on disk. The chain comes from a
//! caller-supplied loader (`repo` reads git), so `graph` still calls no git.
//! Only chain tips are stored, never every intermediate fold, so memory is
//! O(entries × graph), not O(chain × graph).

use std::collections::BTreeMap;

use super::fold::{FoldError, Folded, apply, fold};
use super::model::Delta;

/// The deltas from just above a cached commit (or from the root) up to the
/// tip, oldest first. `stop` names the cached commit the walk stopped at.
/// `deltas` is lazy: the fold takes one delta at a time, so a chain never
/// sits in memory whole (Codex B2). The first `Err` ends the fold.
pub struct Chain<E> {
    pub stop: Option<String>,
    pub deltas: Box<dyn Iterator<Item = Result<Delta, E>>>,
}

impl<E: 'static> Chain<E> {
    pub fn map_err<F>(self, f: impl Fn(E) -> F + 'static) -> Chain<F> {
        Chain {
            stop: self.stop,
            deltas: Box::new(self.deltas.map(move |r| r.map_err(&f))),
        }
    }
}

#[derive(Default)]
pub struct FoldCache {
    map: BTreeMap<String, Folded>,
}

impl FoldCache {
    pub fn get(&self, commit: &str) -> Option<&Folded> {
        self.map.get(commit)
    }

    pub fn insert(&mut self, commit: String, folded: Folded) {
        self.map.insert(commit, folded);
    }

    /// Drops every entry but `commit`, so a long walk (backfill, watcher)
    /// holds one graph, not one per step.
    pub fn keep_only(&mut self, commit: &str) {
        self.map.retain(|k, _| k == commit);
    }

    /// Fold of graph commit `tip`. `load(tip, is_cached)` walks the chain back
    /// from `tip` and stops at the first commit for which `is_cached` holds.
    pub fn fold<E: From<FoldError>>(
        &mut self,
        tip: &str,
        load: impl FnOnce(&str, &dyn Fn(&str) -> bool) -> Result<Chain<E>, E>,
    ) -> Result<&Folded, E> {
        if !self.map.contains_key(tip) {
            let Chain { stop, mut deltas } = load(tip, &|c| self.map.contains_key(c))?;
            let mut f = match &stop {
                Some(c) => self
                    .map
                    .get(c)
                    .cloned()
                    .ok_or_else(|| FoldError(format!("{c} not cached")))?,
                None => {
                    let root = deltas.next().ok_or_else(|| FoldError("empty chain".into()))??;
                    fold(std::iter::once(&root))?
                }
            };
            for d in deltas {
                apply(&mut f, &d?)?;
            }
            self.map.insert(tip.to_owned(), f);
        }
        Ok(&self.map[tip])
    }
}
