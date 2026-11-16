//! Index store (add-mcp-query-server D5–D9): a cache of the fold of one graph
//! commit per slot, which the server can rebuild from the graph repository at
//! any time. The graph repository stays the only source of truth.
//!
//! Backends own rows only. The generic driver here owns every rule: the
//! compare-and-set on the slot revision, and the validation of each delta
//! with `graph::fold::validate` before the backend writes it (D5).

use std::future::Future;
use std::time::SystemTime;

use tokio_stream::{Stream, StreamExt};

use crate::graph::diff::diff;
use crate::graph::fold::{Folded, touched, validate};
use crate::graph::model::{Delta, DeltaKind, Graph, Hash16, Records};
use crate::read::{Error, GraphRead, Result, load_prestate};

pub mod any;
#[cfg(feature = "test-seams")]
pub mod conformance;
pub mod memory;
#[cfg(feature = "store-sqlite")]
pub mod sqlite;
pub mod url;
pub mod vector;

pub use any::{AnyStore, connect};

/// Marker at the start of a backend error for a corrupt store file (codex
/// finding 5). The server marks the slot corrupt and retries the request
/// once; the store rebuilds the slot from the graph repository.
pub const CORRUPT: &str = "index store corrupt: ";

/// Whether `e` reports a corrupt store file.
pub fn is_corrupt(e: &crate::read::Error) -> bool {
    matches!(e, crate::read::Error::Backend(m) if m.starts_with(CORRUPT))
}

/// Version of the row layout. Part of every table name of a SQL backend (D6).
/// 2: a node row carries its language (query-answer-economy D7).
pub const SCHEMA: u32 = 2;

/// One slot per graph worktree and namespace (D7).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotKey {
    pub ns: String,
    pub worktree: String,
}

/// The graph commit a slot holds, the engine fingerprint of its fold, and
/// the row layout version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotRev {
    pub graph_rev: String,
    pub fingerprint: Hash16,
    pub schema: u32,
}

/// A snapshot of one slot: it sees one committed state.
pub trait ReadTxn: GraphRead {
    /// `None`: an empty or poisoned slot.
    fn rev(&self) -> Option<&SlotRev>;
}

/// Exclusive for its slot; its reads see its own writes. Dropping it
/// without `commit` rolls it back.
pub trait WriteTxn: ReadTxn {
    fn clear(&mut self) -> impl Future<Output = Result<()>> + Send;
    /// Raw rows, no checks: the driver validated them.
    fn put(&mut self, records: &Records) -> impl Future<Output = Result<()>> + Send;
    /// `None` poisons the slot. Also sets the last use of the slot.
    fn set_rev(&mut self, rev: Option<SlotRev>) -> impl Future<Output = Result<()>> + Send;
    fn commit(self) -> impl Future<Output = Result<()>> + Send;
}

pub trait IndexStore: Send + Sync {
    type Read<'a>: ReadTxn
    where
        Self: 'a;
    type Write<'a>: WriteTxn
    where
        Self: 'a;

    fn backend(&self) -> &'static str;
    fn read(&self, slot: &SlotKey) -> impl Future<Output = Result<Self::Read<'_>>> + Send;
    fn write(&self, slot: &SlotKey) -> impl Future<Output = Result<Self::Write<'_>>> + Send;
    /// Every slot with its last use (D7 pruning).
    fn slots(&self) -> impl Future<Output = Result<Vec<(SlotKey, SystemTime)>>> + Send;
    fn drop_slot(&self, slot: &SlotKey) -> impl Future<Output = Result<()>> + Send;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Advance {
    Done,
    /// The slot did not hold `from`; nothing changed.
    Moved(Option<SlotRev>),
}

/// Moves `slot` from graph commit `from` to `to` by the commit deltas of the
/// chain between them, oldest first. Compare-and-set on `from`; each delta is
/// validated against the transaction before it is written; any error rolls
/// the whole transaction back (D5, D8 step 2).
pub async fn advance<S, D>(store: &S, slot: &SlotKey, from: &str, to: &str, mut deltas: D) -> Result<Advance>
where
    S: IndexStore,
    D: Stream<Item = Result<Delta>> + Send + Unpin,
{
    let mut txn = store.write(slot).await?;
    let mut fingerprint = match txn.rev() {
        Some(r) if r.graph_rev == from && r.schema == SCHEMA => r.fingerprint,
        other => return Ok(Advance::Moved(other.cloned())),
    };
    while let Some(d) = deltas.next().await {
        let d = d?;
        if d.header.kind == DeltaKind::Root {
            return Err(Error::Backend("root delta inside an advance".into()));
        }
        let pre = load_prestate(touched(&d.records), &mut txn).await?;
        validate(&d.records, &pre)?;
        txn.put(&d.records).await?;
        fingerprint = d.header.fingerprint;
    }
    txn.set_rev(Some(SlotRev {
        graph_rev: to.to_owned(),
        fingerprint,
        schema: SCHEMA,
    }))
    .await?;
    txn.commit().await?;
    Ok(Advance::Done)
}

/// Replaces the whole slot with the fold of graph commit `to` (D8 step 3).
pub async fn reset<S: IndexStore>(store: &S, slot: &SlotKey, to: &str, folded: &Folded) -> Result<()> {
    let mut txn = store.write(slot).await?;
    txn.clear().await?;
    txn.put(&diff(&Graph::default(), &folded.graph)).await?;
    txn.set_rev(Some(SlotRev {
        graph_rev: to.to_owned(),
        fingerprint: folded.fingerprint,
        schema: SCHEMA,
    }))
    .await?;
    txn.commit().await
}

/// Marks `slot` poisoned, so the next request resets it (D8 step 5).
pub async fn poison<S: IndexStore>(store: &S, slot: &SlotKey) -> Result<()> {
    let mut txn = store.write(slot).await?;
    txn.set_rev(None).await?;
    txn.commit().await
}

#[cfg(test)]
mod tests {
    use super::memory::MemStore;
    use super::*;
    use crate::read::NodeQuery;

    fn assert_send<T: Send>(_: T) {}

    /// N2: `rmcp` spawns each request, so every store future must be `Send`.
    /// A compile-time check; the futures are never polled.
    #[test]
    fn store_futures_are_send() {
        let store = MemStore::default();
        let slot = SlotKey {
            ns: "local".into(),
            worktree: "main".into(),
        };
        let folded = Folded::default();
        let none = tokio_stream::iter(Vec::<Result<Delta>>::new());
        assert_send(store.read(&slot));
        assert_send(store.write(&slot));
        assert_send(store.slots());
        assert_send(advance(&store, &slot, "a", "b", none));
        assert_send(reset(&store, &slot, "b", &folded));
        assert_send(poison(&store, &slot));
        assert_send(async {
            let mut r = store.read(&slot).await.unwrap();
            r.find_nodes(&NodeQuery {
                text: String::new(),
                field: crate::read::Field::Qn,
                mode: crate::read::Match::Prefix,
                kinds: vec![],
                file_prefix: None,
                exclude_langs: vec![],
                limit: 1,
            })
            .await
        });
    }
}
