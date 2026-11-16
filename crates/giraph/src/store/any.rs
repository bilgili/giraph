//! The closed set of index store backends (D1, D6): static dispatch over an
//! enum, so the server holds one store type whatever the URL picks. Each
//! delegating method returns a different opaque transaction per backend, so
//! the transactions are enums too (N2).

use std::path::Path;
use std::time::SystemTime;

use super::memory::{MemRead, MemStore, MemWrite};
#[cfg(feature = "store-sqlite")]
use super::sqlite::{SqliteStore, SqliteTxn};
use super::url::{ConnectOptions, StoreUrl};
use super::{IndexStore, ReadTxn, SlotKey, SlotRev, WriteTxn};
use crate::graph::model::{Dep, Edge, EdgeKind, Node, NodeId, Records, Target};
use crate::read::{Counts, Dir, Error, GraphRead, LastName, NodeQuery, Result};

pub enum AnyStore {
    Memory(MemStore),
    #[cfg(feature = "store-sqlite")]
    Sqlite(SqliteStore),
}

pub enum AnyRead {
    Memory(MemRead),
    #[cfg(feature = "store-sqlite")]
    Sqlite(SqliteTxn),
}

pub enum AnyWrite<'a> {
    Memory(MemWrite<'a>),
    #[cfg(feature = "store-sqlite")]
    Sqlite(SqliteTxn),
}

/// Runs `$body` with `$t` bound to the transaction of whichever backend.
macro_rules! each {
    ($self:ident, $enum:ident, $t:ident => $body:expr) => {
        match $self {
            $enum::Memory($t) => $body,
            #[cfg(feature = "store-sqlite")]
            $enum::Sqlite($t) => $body,
        }
    };
}

macro_rules! graph_read_enum {
    ($ty:ty, $enum:ident) => {
        impl GraphRead for $ty {
            async fn nodes(&mut self, ids: &[NodeId]) -> Result<Vec<Node>> {
                each!(self, $enum, t => t.nodes(ids).await)
            }
            async fn find_nodes(&mut self, q: &NodeQuery) -> Result<Vec<Node>> {
                each!(self, $enum, t => t.find_nodes(q).await)
            }
            async fn count_nodes(&mut self, q: &NodeQuery) -> Result<u64> {
                each!(self, $enum, t => t.count_nodes(q).await)
            }
            async fn nodes_in_files(&mut self, files: &[String]) -> Result<Vec<Node>> {
                each!(self, $enum, t => t.nodes_in_files(files).await)
            }
            async fn edges_from(&mut self, from: &[NodeId], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
                each!(self, $enum, t => t.edges_from(from, kinds, limit).await)
            }
            async fn edges_to(&mut self, to: &[Target], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
                each!(self, $enum, t => t.edges_to(to, kinds, limit).await)
            }
            async fn edges_to_last(
                &mut self,
                names: &[LastName],
                kinds: &[EdgeKind],
                limit: Option<usize>,
            ) -> Result<Vec<Edge>> {
                each!(self, $enum, t => t.edges_to_last(names, kinds, limit).await)
            }
            async fn count_edges(
                &mut self,
                ids: &[NodeId],
                dir: Dir,
                kinds: &[EdgeKind],
            ) -> Result<Vec<(NodeId, EdgeKind, u64)>> {
                each!(self, $enum, t => t.count_edges(ids, dir, kinds).await)
            }
            async fn deps_of(&mut self, files: &[String]) -> Result<Vec<Dep>> {
                each!(self, $enum, t => t.deps_of(files).await)
            }
            async fn has_edges(&mut self, keys: &[Edge]) -> Result<Vec<Edge>> {
                each!(self, $enum, t => t.has_edges(keys).await)
            }
            async fn has_deps(&mut self, keys: &[Dep]) -> Result<Vec<Dep>> {
                each!(self, $enum, t => t.has_deps(keys).await)
            }
            async fn counts(&mut self) -> Result<Counts> {
                each!(self, $enum, t => t.counts().await)
            }
        }

        impl ReadTxn for $ty {
            fn rev(&self) -> Option<&SlotRev> {
                each!(self, $enum, t => t.rev())
            }
        }
    };
}

graph_read_enum!(AnyRead, AnyRead);
graph_read_enum!(AnyWrite<'_>, AnyWrite);

impl WriteTxn for AnyWrite<'_> {
    async fn clear(&mut self) -> Result<()> {
        each!(self, AnyWrite, t => t.clear().await)
    }
    async fn put(&mut self, records: &Records) -> Result<()> {
        each!(self, AnyWrite, t => t.put(records).await)
    }
    async fn set_rev(&mut self, rev: Option<SlotRev>) -> Result<()> {
        each!(self, AnyWrite, t => t.set_rev(rev).await)
    }
    async fn commit(self) -> Result<()> {
        each!(self, AnyWrite, t => t.commit().await)
    }
}

impl IndexStore for AnyStore {
    type Read<'a> = AnyRead;
    type Write<'a> = AnyWrite<'a>;

    fn backend(&self) -> &'static str {
        each!(self, AnyStore, s => s.backend())
    }
    async fn read(&self, slot: &SlotKey) -> Result<AnyRead> {
        match self {
            AnyStore::Memory(s) => s.read(slot).await.map(AnyRead::Memory),
            #[cfg(feature = "store-sqlite")]
            AnyStore::Sqlite(s) => s.read(slot).await.map(AnyRead::Sqlite),
        }
    }
    async fn write(&self, slot: &SlotKey) -> Result<AnyWrite<'_>> {
        match self {
            AnyStore::Memory(s) => s.write(slot).await.map(AnyWrite::Memory),
            #[cfg(feature = "store-sqlite")]
            AnyStore::Sqlite(s) => s.write(slot).await.map(AnyWrite::Sqlite),
        }
    }
    async fn slots(&self) -> Result<Vec<(SlotKey, SystemTime)>> {
        each!(self, AnyStore, s => s.slots().await)
    }
    async fn drop_slot(&self, slot: &SlotKey) -> Result<()> {
        each!(self, AnyStore, s => s.drop_slot(slot).await)
    }
}

impl AnyStore {
    /// Marks the slot file corrupt, so the next read rebuilds it (codex
    /// finding 5). The `memory` backend cannot be corrupt.
    pub async fn mark_corrupt(&self, slot: &SlotKey) {
        #[cfg(feature = "store-sqlite")]
        if let AnyStore::Sqlite(s) = self {
            s.mark_corrupt(slot).await;
        }
        let _ = slot;
    }

    /// Closes the connection pools, if any.
    pub async fn close(&self) {
        #[cfg(feature = "store-sqlite")]
        if let AnyStore::Sqlite(s) = self {
            s.close().await;
        }
    }
}

/// Opens the store that `url` names (D6). `default_dir` is the directory of
/// `sqlite:` with no path: `<graph common dir>/giraph/index`; its parent
/// is made private too.
pub async fn connect(url: &StoreUrl, opts: &ConnectOptions, default_dir: &Path) -> Result<AnyStore> {
    match url {
        StoreUrl::Memory => Ok(AnyStore::Memory(MemStore::default())),
        #[cfg(feature = "store-sqlite")]
        StoreUrl::Sqlite { dir } => {
            let dir = match dir {
                Some(d) => d.clone(),
                None => {
                    if let Some(parent) = default_dir.parent() {
                        crate::state::private_dir(parent).map_err(|e| Error::Backend(e.to_string()))?;
                    }
                    default_dir.to_path_buf()
                }
            };
            Ok(AnyStore::Sqlite(SqliteStore::open(&dir, opts)?))
        }
        #[cfg(not(feature = "store-sqlite"))]
        StoreUrl::Sqlite { .. } => {
            let _ = (opts, default_dir);
            Err(Error::Backend("sqlite index backend not built".into()))
        }
        StoreUrl::Postgres { .. } => Err(Error::Backend("postgres index backend not built".into())),
    }
}
