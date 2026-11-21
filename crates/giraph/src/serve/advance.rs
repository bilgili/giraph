//! Advance policy (add-mcp-query-server D8): brings the slot to the graph
//! commit of the view, then opens a read transaction that holds exactly that
//! commit (R1). The v1 chain read and fold run on the blocking pool; only
//! `Delta` values cross into async code, through a bounded channel (N1).

use std::sync::{Arc, Mutex};

use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::ReceiverStream;

use crate::graph::cache::FoldCache;
use crate::graph::fold::Folded;
use crate::graph::model::Delta;
use crate::read::{Error, Result};
use crate::repo::GraphRepo;
use crate::store::{Advance, IndexStore, ReadTxn, SCHEMA, SlotKey, advance, poison, reset};

/// Deltas in flight between the blocking chain walk and the store driver.
const CHANNEL: usize = 16;

fn backend(e: impl std::fmt::Display) -> Error {
    Error::Backend(e.to_string())
}

/// The deltas from `from` (exclusive) up to `to`, when `from` is a graph
/// ancestor of `to`; `None` when the walk does not stop at `from`.
async fn chain_from(repo: &Arc<GraphRepo>, from: &str, to: &str) -> Result<Option<ReceiverStream<Result<Delta>>>> {
    let (tx, rx) = mpsc::channel(CHANNEL);
    let (first_tx, first_rx) = oneshot::channel::<Result<bool>>();
    let (repo, from, to) = (repo.clone(), from.to_owned(), to.to_owned());
    tokio::task::spawn_blocking(move || {
        let chain = match repo.chain(&to, &|c| c == from) {
            Ok(c) => c,
            Err(e) => {
                let _ = first_tx.send(Err(backend(e)));
                return;
            }
        };
        let stopped = chain.stop.as_deref() == Some(from.as_str());
        let _ = first_tx.send(Ok(stopped));
        if stopped {
            for d in chain.deltas {
                let item = d.map_err(backend);
                let last = item.is_err();
                if tx.blocking_send(item).is_err() || last {
                    return;
                }
            }
        }
    });
    match first_rx.await {
        Ok(Ok(true)) => Ok(Some(ReceiverStream::new(rx))),
        Ok(Ok(false)) => Ok(None),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(backend("chain walk ended early")),
    }
}

/// The fold of `g` through the fold cache, which then keeps only `g`, so the
/// server holds at most one cached fold (N1).
async fn fold_of(repo: &Arc<GraphRepo>, folds: &Arc<Mutex<FoldCache>>, g: &str) -> Result<Folded> {
    let (repo, folds, g) = (repo.clone(), folds.clone(), g.to_owned());
    tokio::task::spawn_blocking(move || {
        // The cache holds only whole folds, so a poisoned lock is safe to use
        // (add-commit-changes-tool D7).
        let mut cache = folds.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let f = crate::sync::fold_at(&repo, &mut cache, &g).map_err(backend)?.clone();
        cache.keep_only(&g);
        Ok(f)
    })
    .await
    .map_err(backend)?
}

/// D8 steps 1 to 5: after `Ok`, the slot held `g` at some moment. A second
/// `Moved` or busy error gives `index busy; retry`.
pub async fn ensure<S: IndexStore>(
    store: &S,
    slot: &SlotKey,
    g: &str,
    repo: &Arc<GraphRepo>,
    folds: &Arc<Mutex<FoldCache>>,
) -> Result<()> {
    for _ in 0..2 {
        let cur = store.read(slot).await?.rev().cloned().filter(|r| r.schema == SCHEMA);
        if cur.as_ref().is_some_and(|r| r.graph_rev == g) {
            return Ok(());
        }
        if let Some(r) = &cur
            && let Some(deltas) = chain_from(repo, &r.graph_rev, g).await?
        {
            match advance(store, slot, &r.graph_rev, g, deltas).await {
                Ok(Advance::Done) => return Ok(()),
                Ok(Advance::Moved(_)) | Err(Error::Busy(_)) => continue,
                // A corrupt slot or a corrupt chain: poison, then a reset
                // from a fresh fold tells them apart (D8 step 5).
                Err(Error::Fold(e)) => {
                    super::log(format_args!("advance of {} failed, resetting: {e}", slot.worktree));
                    poison(store, slot).await?;
                }
                Err(e) => return Err(e),
            }
        }
        let folded = fold_of(repo, folds, g).await?;
        match reset(store, slot, g, &folded).await {
            Ok(()) => return Ok(()),
            Err(Error::Busy(_)) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::Busy("index busy; retry".into()))
}

/// A read transaction whose slot holds `g` (D8 step 6, R1). `lock` is the
/// per-slot advance mutex of the process (D15).
pub async fn read_at<'s, S: IndexStore>(
    store: &'s S,
    slot: &SlotKey,
    g: &str,
    repo: &Arc<GraphRepo>,
    folds: &Arc<Mutex<FoldCache>>,
    lock: &tokio::sync::Mutex<()>,
) -> Result<S::Read<'s>> {
    for _ in 0..2 {
        {
            let _one = lock.lock().await;
            ensure(store, slot, g, repo, folds).await?;
        }
        let r = store.read(slot).await?;
        if r.rev().is_some_and(|rev| rev.graph_rev == g) {
            return Ok(r);
        }
    }
    Err(Error::Busy("index busy; retry".into()))
}
