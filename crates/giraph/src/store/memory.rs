//! `memory:` backend (D9): the reference backend and the fallback store.
//!
//! A slot is one `Arc<MemSlot>`. A read clones the `Arc`, so it keeps its
//! snapshot. A write takes the per-slot writer lock, works on a copy, and
//! swaps the `Arc` at commit; dropping it discards the copy (rollback).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use tokio::sync::OwnedMutexGuard;

use super::{IndexStore, ReadTxn, SlotKey, SlotRev, WriteTxn};
use crate::graph::model::{Dep, Edge, EdgeKind, Graph, Node, NodeId, Records, Target};
use crate::read::{Counts, Dir, Error, GraphRead, LastName, NodeQuery, Result};

#[derive(Clone, Debug)]
pub struct MemSlot {
    rev: Option<SlotRev>,
    graph: Graph,
    last_used: SystemTime,
}

impl Default for MemSlot {
    fn default() -> MemSlot {
        MemSlot {
            rev: None,
            graph: Graph::default(),
            last_used: SystemTime::UNIX_EPOCH,
        }
    }
}

struct Entry {
    data: Arc<MemSlot>,
    writer: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
pub struct MemStore {
    slots: Mutex<BTreeMap<SlotKey, Entry>>,
}

impl MemStore {
    fn entry<T>(&self, slot: &SlotKey, f: impl FnOnce(&mut Entry) -> T) -> Result<T> {
        let mut map = self
            .slots
            .lock()
            .map_err(|_| Error::Backend("memory store lock poisoned".into()))?;
        let e = map.entry(slot.clone()).or_insert_with(|| Entry {
            data: Arc::default(),
            writer: Arc::default(),
        });
        Ok(f(e))
    }
}

pub struct MemRead {
    slot: Arc<MemSlot>,
}

pub struct MemWrite<'a> {
    store: &'a MemStore,
    key: SlotKey,
    work: MemSlot,
    _writer: OwnedMutexGuard<()>,
}

/// Each primitive of a transaction is the scan over its `Graph` (`read`).
macro_rules! graph_read_via {
    ($ty:ty, $s:ident => $graph:expr) => {
        impl GraphRead for $ty {
            async fn nodes(&mut self, ids: &[NodeId]) -> Result<Vec<Node>> {
                let $s = self;
                let mut g = &$graph;
                g.nodes(ids).await
            }
            async fn find_nodes(&mut self, q: &NodeQuery) -> Result<Vec<Node>> {
                let $s = self;
                let mut g = &$graph;
                g.find_nodes(q).await
            }
            async fn count_nodes(&mut self, q: &NodeQuery) -> Result<u64> {
                let $s = self;
                let mut g = &$graph;
                g.count_nodes(q).await
            }
            async fn nodes_in_files(&mut self, files: &[String]) -> Result<Vec<Node>> {
                let $s = self;
                let mut g = &$graph;
                g.nodes_in_files(files).await
            }
            async fn edges_from(
                &mut self,
                from: &[NodeId],
                kinds: &[EdgeKind],
                limit: Option<usize>,
            ) -> Result<Vec<Edge>> {
                let $s = self;
                let mut g = &$graph;
                g.edges_from(from, kinds, limit).await
            }
            async fn edges_to(&mut self, to: &[Target], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
                let $s = self;
                let mut g = &$graph;
                g.edges_to(to, kinds, limit).await
            }
            async fn edges_to_last(
                &mut self,
                names: &[LastName],
                kinds: &[EdgeKind],
                limit: Option<usize>,
            ) -> Result<Vec<Edge>> {
                let $s = self;
                let mut g = &$graph;
                g.edges_to_last(names, kinds, limit).await
            }
            async fn count_edges(
                &mut self,
                ids: &[NodeId],
                dir: Dir,
                kinds: &[EdgeKind],
            ) -> Result<Vec<(NodeId, EdgeKind, u64)>> {
                let $s = self;
                let mut g = &$graph;
                g.count_edges(ids, dir, kinds).await
            }
            async fn deps_of(&mut self, files: &[String]) -> Result<Vec<Dep>> {
                let $s = self;
                let mut g = &$graph;
                g.deps_of(files).await
            }
            async fn has_edges(&mut self, keys: &[Edge]) -> Result<Vec<Edge>> {
                let $s = self;
                let mut g = &$graph;
                g.has_edges(keys).await
            }
            async fn has_deps(&mut self, keys: &[Dep]) -> Result<Vec<Dep>> {
                let $s = self;
                let mut g = &$graph;
                g.has_deps(keys).await
            }
            async fn counts(&mut self) -> Result<Counts> {
                let $s = self;
                let mut g = &$graph;
                g.counts().await
            }
        }
    };
}

graph_read_via!(MemRead, s => s.slot.graph);
graph_read_via!(MemWrite<'_>, s => s.work.graph);

impl ReadTxn for MemRead {
    fn rev(&self) -> Option<&SlotRev> {
        self.slot.rev.as_ref()
    }
}

impl ReadTxn for MemWrite<'_> {
    fn rev(&self) -> Option<&SlotRev> {
        self.work.rev.as_ref()
    }
}

impl WriteTxn for MemWrite<'_> {
    async fn clear(&mut self) -> Result<()> {
        self.work.graph = Graph::default();
        Ok(())
    }

    async fn put(&mut self, r: &Records) -> Result<()> {
        let g = &mut self.work.graph;
        for e in &r.remove_edges {
            g.edges.remove(e);
        }
        for id in &r.remove_nodes {
            g.nodes.remove(id);
        }
        for d in &r.remove_deps {
            g.deps.remove(d);
        }
        g.nodes.extend(r.add_nodes.iter().map(|(id, n)| (*id, n.clone())));
        g.edges.extend(r.add_edges.iter().cloned());
        g.deps.extend(r.add_deps.iter().cloned());
        Ok(())
    }

    async fn set_rev(&mut self, rev: Option<SlotRev>) -> Result<()> {
        self.work.rev = rev;
        self.work.last_used = SystemTime::now();
        Ok(())
    }

    async fn commit(self) -> Result<()> {
        let MemWrite { store, key, work, .. } = self;
        store.entry(&key, |e| e.data = Arc::new(work))
    }
}

impl IndexStore for MemStore {
    type Read<'a> = MemRead;
    type Write<'a> = MemWrite<'a>;

    fn backend(&self) -> &'static str {
        "memory"
    }

    async fn read(&self, slot: &SlotKey) -> Result<MemRead> {
        Ok(MemRead {
            slot: self.entry(slot, |e| e.data.clone())?,
        })
    }

    async fn write(&self, slot: &SlotKey) -> Result<MemWrite<'_>> {
        let writer = self.entry(slot, |e| e.writer.clone())?.lock_owned().await;
        // Read the slot only after the writer lock, so the copy is the
        // latest commit.
        let work = (*self.entry(slot, |e| e.data.clone())?).clone();
        Ok(MemWrite {
            store: self,
            key: slot.clone(),
            work,
            _writer: writer,
        })
    }

    async fn slots(&self) -> Result<Vec<(SlotKey, SystemTime)>> {
        let map = self
            .slots
            .lock()
            .map_err(|_| Error::Backend("memory store lock poisoned".into()))?;
        Ok(map.iter().map(|(k, e)| (k.clone(), e.data.last_used)).collect())
    }

    async fn drop_slot(&self, slot: &SlotKey) -> Result<()> {
        let mut map = self
            .slots
            .lock()
            .map_err(|_| Error::Backend("memory store lock poisoned".into()))?;
        map.remove(slot);
        Ok(())
    }
}
