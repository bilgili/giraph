//! View resolution (add-mcp-query-server D3) and the `WORKING.jsonl`
//! acceptance (D4 steps 1 to 4). Synchronous and read-only: it takes no
//! lock and writes nothing (D2). `serve` calls it on the blocking pool; the
//! later `giraph search` reuses it (N12).
//!
//! A view is `(h, G, exact)`: the source `HEAD`, the accepted tag target of
//! `h` (or of its nearest tagged first-parent ancestor, `exact` false). The
//! fold is chosen by the tag, never by the graph worktree `HEAD`.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::graph::codec::decode;
use crate::graph::model::{DeltaKind, Records};
use crate::repo::GraphRepo;
use crate::repo::read::{first_parents, source_head};
use crate::sync::accepted_tag;
use crate::watch::probe::{Probe, probe};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub source_head: String,
    pub graph_rev: String,
    /// The source sha in the subject of `graph_rev`.
    pub graph_source: String,
    pub exact: bool,
}

#[derive(Debug)]
pub enum Error {
    NoHead,
    NoGraph,
    Repo(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoHead => f.write_str("no source HEAD"),
            Error::NoGraph => f.write_str("no graph for this worktree; run giraph init or giraph backfill"),
            Error::Repo(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

fn repo_err(e: impl fmt::Display) -> Error {
    Error::Repo(e.to_string())
}

/// Exact views by source sha. A tag never moves and its acceptance never
/// changes, so an exact view is valid for ever. A fallback view is not
/// cached: a hook can create the tag of `h` at any time (N12).
#[derive(Debug, Default)]
pub struct ViewCache {
    exact: BTreeMap<String, Base>,
}

/// Resolves the view of the source worktree of `repo` (D3).
pub fn resolve(repo: &GraphRepo, cache: &mut ViewCache) -> Result<Base, Error> {
    let h = source_head(&repo.source).map_err(repo_err)?.ok_or(Error::NoHead)?;
    if let Some(b) = cache.exact.get(&h) {
        return Ok(b.clone());
    }
    let tags = repo.tags().map_err(repo_err)?;
    let base = |c: &str, g: String, exact: bool| -> Result<Base, Error> {
        let graph_source = repo
            .graph_commit_source(&g)
            .map_err(repo_err)?
            .unwrap_or_else(|| c.to_owned());
        Ok(Base {
            source_head: h.clone(),
            graph_rev: g,
            graph_source,
            exact,
        })
    };
    if let Some(g) = accepted_tag(repo, &tags, &h) {
        let b = base(&h, g, true)?;
        cache.exact.insert(h.clone(), b.clone());
        return Ok(b);
    }
    for c in first_parents(&repo.source, &h).map_err(repo_err)?.iter().skip(1) {
        if let Some(g) = accepted_tag(repo, &tags, c) {
            return base(c, g, false);
        }
    }
    Err(Error::NoGraph)
}

/// The `view.working` value when no working delta is applied (D4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    Absent,
    NoWatcher,
    ProbeError(String),
    StaleBase,
    Invalid(String),
}

impl Skip {
    pub fn as_str(&self) -> &'static str {
        match self {
            Skip::Absent => "absent",
            Skip::NoWatcher => "no_watcher",
            Skip::ProbeError(_) => "probe_error",
            Skip::StaleBase => "stale_base",
            Skip::Invalid(_) => "invalid",
        }
    }
}

/// The last decoded `WORKING.jsonl`, by the blake3 hash of its bytes (R3):
/// the file is read on each request and decoded again only on a new hash.
#[derive(Debug, Default)]
pub struct WorkingCache {
    last: Option<([u8; 32], Decoded)>,
}

#[derive(Clone, Debug)]
enum Decoded {
    Ok {
        base: Option<String>,
        parent: Option<String>,
        records: Arc<Records>,
    },
    Bad(String),
}

/// D4 steps 1 to 4: the records of the working delta when the view is
/// exact, the file exists, a live watcher holds the instance lock, and the
/// header names `h` and `G`. Step 5 (the validator) runs on the store read.
pub fn working(repo: &GraphRepo, base: &Base, cache: &mut WorkingCache) -> Result<Arc<Records>, Skip> {
    if !base.exact {
        return Err(Skip::Absent);
    }
    let (bytes, hash) = match repo.working().read() {
        Ok(Some(x)) => x,
        Ok(None) => return Err(Skip::Absent),
        Err(e) => return Err(Skip::Invalid(e.to_string())),
    };
    let top = crate::watch::worktree_top(repo).map_err(|e| Skip::ProbeError(e.to_string()))?;
    let dir = crate::state::dir(&top).map_err(|e| Skip::ProbeError(e.to_string()))?;
    match probe(&dir) {
        Probe::Live => {}
        Probe::NotLive => return Err(Skip::NoWatcher),
        Probe::Error(e) => return Err(Skip::ProbeError(e)),
    }
    let decoded = match &cache.last {
        Some((h, d)) if *h == hash => d.clone(),
        _ => {
            let d = match decode(&bytes) {
                Ok(d) if d.header.kind == DeltaKind::Working => Decoded::Ok {
                    base: d.header.base_source_sha,
                    parent: d.header.parent_graph_rev,
                    records: Arc::new(d.records),
                },
                Ok(_) => Decoded::Bad("WORKING.jsonl is not a working delta".into()),
                Err(e) => Decoded::Bad(e.to_string()),
            };
            cache.last = Some((hash, d.clone()));
            d
        }
    };
    match decoded {
        Decoded::Bad(e) => Err(Skip::Invalid(e)),
        Decoded::Ok {
            base: b,
            parent,
            records,
        } => {
            // Base and parent (R4): the pair that the overlay combines.
            if b.as_deref() == Some(base.source_head.as_str()) && parent.as_deref() == Some(base.graph_rev.as_str()) {
                Ok(records)
            } else {
                Err(Skip::StaleBase)
            }
        }
    }
}
