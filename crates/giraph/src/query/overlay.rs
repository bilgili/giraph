//! The working overlay (add-mcp-query-server D4): a [`GraphRead`] that
//! reads as the post-state of one `WORKING.jsonl` delta applied on a base
//! read, without writing anything. The store never holds the working delta.
//!
//! Each read is `base result − removed ∪ added rows that match`. A read with
//! a `limit` asks the base for `limit + |removed|` rows, so removed rows
//! cannot push a valid base row out of the result (the D1 order rule keeps
//! both lists in canonical order).

use std::collections::{BTreeMap, BTreeSet};

use crate::graph::fold::{touched, validate};
use crate::graph::model::{Dep, Edge, EdgeKind, Node, NodeId, Records, Target};
use crate::read::{Counts, Dir, GraphRead, LastName, NodeQuery, Result, last_name_hit, last_segment, load_prestate};

pub struct Overlay<'b, R> {
    base: &'b mut R,
    w: Records,
}

fn kind_ok(kinds: &[EdgeKind], k: EdgeKind) -> bool {
    kinds.is_empty() || kinds.contains(&k)
}

fn more(limit: Option<usize>, removed: usize) -> Option<usize> {
    limit.map(|n| n.saturating_add(removed))
}

/// Sorted union, cut to `limit`.
fn cut<T: Ord>(mut v: Vec<T>, limit: Option<usize>) -> Vec<T> {
    v.sort();
    v.dedup();
    v.truncate(limit.unwrap_or(usize::MAX));
    v
}

impl<'b, R: GraphRead> Overlay<'b, R> {
    /// Validates `w` against `base` (D4 step 5) with the shared validator,
    /// then reads as their fold. A rejected `w` gives the fold error.
    pub async fn new(base: &'b mut R, w: Records) -> Result<Overlay<'b, R>> {
        let pre = load_prestate(touched(&w), base).await?;
        validate(&w, &pre)?;
        Ok(Overlay { base, w })
    }

    fn node_gone(&self, id: &NodeId) -> bool {
        self.w.remove_nodes.contains(id)
    }

    fn added_edges<'s>(&'s self, keep: impl Fn(&Edge) -> bool + 's) -> impl Iterator<Item = Edge> + 's {
        self.w.add_edges.iter().filter(move |e| keep(e)).cloned()
    }

    fn base_edges(&self, v: Vec<Edge>) -> impl Iterator<Item = Edge> + '_ {
        v.into_iter().filter(|e| !self.w.remove_edges.contains(e))
    }
}

impl<R: GraphRead> GraphRead for Overlay<'_, R> {
    async fn nodes(&mut self, ids: &[NodeId]) -> Result<Vec<Node>> {
        let base = self.base.nodes(ids).await?;
        let mut out: BTreeMap<NodeId, Node> = base
            .into_iter()
            .filter(|n| !self.node_gone(&n.id))
            .map(|n| (n.id, n))
            .collect();
        for id in ids {
            if let Some(n) = self.w.add_nodes.get(id) {
                out.insert(*id, n.clone());
            }
        }
        Ok(out.into_values().collect())
    }

    async fn find_nodes(&mut self, q: &NodeQuery) -> Result<Vec<Node>> {
        let wide = NodeQuery {
            limit: q.limit.saturating_add(self.w.remove_nodes.len()),
            ..q.clone()
        };
        let mut hits: Vec<Node> = self.base.find_nodes(&wide).await?;
        hits.retain(|n| !self.node_gone(&n.id));
        hits.extend(self.w.add_nodes.values().filter(|n| q.matches(n)).cloned());
        hits.sort_by(|a, b| q.order_key(a).cmp(&q.order_key(b)));
        hits.truncate(q.limit);
        Ok(hits)
    }

    /// The base count widened by `|removed|` like `find_nodes`, so a base
    /// count that stopped still reaches `q.limit` after the removes; then
    /// `− removed matches + added matches`. The validator proved each
    /// removed node present in the base.
    async fn count_nodes(&mut self, q: &NodeQuery) -> Result<u64> {
        let removed: Vec<NodeId> = self.w.remove_nodes.iter().copied().collect();
        let wide = NodeQuery {
            limit: q.limit.saturating_add(removed.len()),
            ..q.clone()
        };
        let base = self.base.count_nodes(&wide).await?;
        let gone = self.base.nodes(&removed).await?.iter().filter(|n| q.matches(n)).count() as u64;
        let added = self.w.add_nodes.values().filter(|n| q.matches(n)).count() as u64;
        // `saturating_sub`: a base whose rows disagree with `q.matches` (a
        // store bug) must not wrap the count.
        Ok((base.saturating_sub(gone) + added).min(q.limit as u64))
    }

    async fn nodes_in_files(&mut self, files: &[String]) -> Result<Vec<Node>> {
        let base = self.base.nodes_in_files(files).await?;
        let mut out: BTreeMap<NodeId, Node> = base
            .into_iter()
            .filter(|n| !self.node_gone(&n.id))
            .map(|n| (n.id, n))
            .collect();
        for n in self.w.add_nodes.values().filter(|n| files.contains(&n.partition_key())) {
            out.insert(n.id, n.clone());
        }
        Ok(out.into_values().collect())
    }

    async fn edges_from(&mut self, from: &[NodeId], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
        let base = self
            .base
            .edges_from(from, kinds, more(limit, self.w.remove_edges.len()))
            .await?;
        let from: BTreeSet<&NodeId> = from.iter().collect();
        let mut v: Vec<Edge> = self.base_edges(base).collect();
        v.extend(self.added_edges(|e| from.contains(&e.from) && kind_ok(kinds, e.kind)));
        Ok(cut(v, limit))
    }

    async fn edges_to(&mut self, to: &[Target], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
        let base = self
            .base
            .edges_to(to, kinds, more(limit, self.w.remove_edges.len()))
            .await?;
        let to: BTreeSet<&Target> = to.iter().collect();
        let mut v: Vec<Edge> = self.base_edges(base).collect();
        v.extend(self.added_edges(|e| to.contains(&e.to) && kind_ok(kinds, e.kind)));
        Ok(cut(v, limit))
    }

    /// A working edge takes the language of its source node from the working
    /// node, else from the base: a node id fixes its path, so both agree.
    async fn edges_to_last(
        &mut self,
        names: &[LastName],
        kinds: &[EdgeKind],
        limit: Option<usize>,
    ) -> Result<Vec<Edge>> {
        let base = self
            .base
            .edges_to_last(names, kinds, more(limit, self.w.remove_edges.len()))
            .await?;
        let mut v: Vec<Edge> = self.base_edges(base).collect();
        // The sources of the working edges that a language set asks about.
        let named = |e: &Edge| {
            kind_ok(kinds, e.kind)
                && matches!(&e.to, Target::Name(n) if names.iter().any(|(m, l)| l.is_some() && m == last_segment(n)))
        };
        let sources: BTreeSet<NodeId> = self.added_edges(named).map(|e| e.from).collect();
        let ask: Vec<NodeId> = sources
            .iter()
            .filter(|id| !self.w.add_nodes.contains_key(id))
            .copied()
            .collect();
        let mut langs: BTreeMap<NodeId, &'static str> = BTreeMap::new();
        if !ask.is_empty() {
            langs.extend(self.base.nodes(&ask).await?.iter().map(|n| (n.id, n.lang())));
        }
        for id in &sources {
            if let Some(n) = self.w.add_nodes.get(id) {
                langs.insert(*id, n.lang());
            }
        }
        v.extend(
            self.added_edges(|e| kind_ok(kinds, e.kind) && last_name_hit(names, &e.to, || langs.get(&e.from).copied())),
        );
        Ok(cut(v, limit))
    }

    async fn count_edges(
        &mut self,
        ids: &[NodeId],
        dir: Dir,
        kinds: &[EdgeKind],
    ) -> Result<Vec<(NodeId, EdgeKind, u64)>> {
        let ids_set: BTreeSet<&NodeId> = ids.iter().collect();
        let key = |e: &Edge| -> Option<(NodeId, EdgeKind)> {
            let id = match (dir, &e.to) {
                (Dir::Out, _) => e.from,
                (Dir::In, Target::Node(t)) => *t,
                (Dir::In, Target::Name(_)) => return None,
            };
            (ids_set.contains(&id) && kind_ok(kinds, e.kind)).then_some((id, e.kind))
        };
        let mut counts: BTreeMap<(NodeId, EdgeKind), i64> = BTreeMap::new();
        for (id, k, n) in self.base.count_edges(ids, dir, kinds).await? {
            *counts.entry((id, k)).or_default() += n as i64;
        }
        for k in self.w.remove_edges.iter().filter_map(key) {
            *counts.entry(k).or_default() -= 1;
        }
        for k in self.w.add_edges.iter().filter_map(key) {
            *counts.entry(k).or_default() += 1;
        }
        Ok(counts
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|((id, k), n)| (id, k, n as u64))
            .collect())
    }

    async fn deps_of(&mut self, files: &[String]) -> Result<Vec<Dep>> {
        let base = self.base.deps_of(files).await?;
        let mut v: Vec<Dep> = base.into_iter().filter(|d| !self.w.remove_deps.contains(d)).collect();
        v.extend(self.w.add_deps.iter().filter(|d| files.contains(&d.file)).cloned());
        Ok(cut(v, None))
    }

    async fn has_edges(&mut self, keys: &[Edge]) -> Result<Vec<Edge>> {
        let base = self.base.has_edges(keys).await?;
        let mut v: Vec<Edge> = self.base_edges(base).collect();
        v.extend(keys.iter().filter(|e| self.w.add_edges.contains(*e)).cloned());
        Ok(cut(v, None))
    }

    async fn has_deps(&mut self, keys: &[Dep]) -> Result<Vec<Dep>> {
        let base = self.base.has_deps(keys).await?;
        let mut v: Vec<Dep> = base.into_iter().filter(|d| !self.w.remove_deps.contains(d)).collect();
        v.extend(keys.iter().filter(|d| self.w.add_deps.contains(*d)).cloned());
        Ok(cut(v, None))
    }

    async fn counts(&mut self) -> Result<Counts> {
        let c = self.base.counts().await?;
        let w = &self.w;
        // The validator proved every remove present and every add absent
        // after the removes, so the counts move by exactly these amounts.
        Ok(Counts {
            nodes: c.nodes - w.remove_nodes.len() as u64 + w.add_nodes.len() as u64,
            edges: c.edges - w.remove_edges.len() as u64 + w.add_edges.len() as u64,
            deps: c.deps - w.remove_deps.len() as u64 + w.add_deps.len() as u64,
        })
    }
}
