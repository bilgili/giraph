//! Document ingest (add-document-ingest): concepts of the documents of a
//! commit, from an external extractor command, in a store apart from the
//! graph. The graph, the deltas, the tags, and the engine fingerprint do
//! not change.
//!
//! # Design note
//!
//! - `domain`: the document filter over a committed tree (D2). Pure.
//! - `entry`: the entry format and the concept limits (D5). Pure.
//! - `extract`: the extractor client, the base64 encoder, and the
//!   fingerprint (D3, D4). The process tree belongs to `platform`.
//! - `store`: the store files (D1, D4, D7). The only writer of
//!   `giraph/docs/v1/`.
//! - `links`: the link rule from a mention to code nodes (D8), through
//!   `GraphRead` only.
//! - `run`: `giraph docs` and the queue step (D7, D12). It takes the graph
//!   lock around each store write and reads `giraph.graphRepo` again
//!   (the uninstall key rule).
//!
//! Data flow: hook or watcher cycle → [`enqueue`] → `docs.queue` → watcher
//! drain loop → `giraph docs --queue` → `queue::drain(DOCS)` → `run` →
//! extractor → `store`. MCP: `serve::docs` reads `current` and entries, and
//! `links` matches mentions on the fold of the view.

pub mod domain;
pub mod entry;
pub mod extract;
pub mod links;
pub mod run;
pub mod store;

use std::path::Path;

use crate::embed::source_config;
use crate::repo::read::source_head;
use crate::repo::tree::GitTree;
use crate::repo::{self, GraphRepo};
use crate::{queue, state};

/// The tree of the source commit `sha` and its documents: the one place
/// that applies the document domain to a commit (`giraph docs`, the drain,
/// and the MCP tools). The `.giraphignore` of the same tree
/// (`graph::domain::Exclude`) removes excluded paths.
pub fn tree_documents(source: &Path, sha: &str) -> repo::Result<(GitTree, Vec<domain::Doc>)> {
    let tree = GitTree::open(source, sha)?;
    let exclude = crate::graph::domain::Exclude::load(&tree)?;
    let docs = domain::documents(tree.blobs(), &exclude);
    Ok((tree, docs))
}

/// The git config key of the extractor command line (D3). Only the common
/// config of the source repository can set it.
pub const EXTRACTOR_KEY: &str = "giraph.docExtractor";

/// The extractor command line of `giraph.docExtractor`. `None` when the key
/// is missing or blank. The one "extractor configured" rule: the hooks, the
/// watcher, `giraph docs`, and the drain all call it.
pub fn extractor_line(repo: &GraphRepo) -> Result<Option<String>, String> {
    source_config(&repo.source, EXTRACTOR_KEY)
        .map(|v| v.filter(|l| !l.trim().is_empty()))
        .map_err(|e| format!("cannot read {EXTRACTOR_KEY}: {e}"))
}

/// The D7 gate and append: one trigger line, the source commit id of
/// `HEAD`, to the document queue of the worktree at `top`, only when
/// [`extractor_line`] gives a command. The command is not parsed. Returns a
/// message for the log of the caller when a line was due and not queued.
pub fn enqueue(repo: &GraphRepo, top: &Path) -> Option<String> {
    match extractor_line(repo) {
        Ok(Some(_)) => {}
        Ok(None) => return None,
        Err(e) => return Some(format!("docs queue: {e}; no line queued")),
    }
    let head = match source_head(&repo.source) {
        Ok(Some(h)) => h,
        Ok(None) => return None,
        Err(e) => return Some(format!("docs queue: no HEAD: {e}")),
    };
    let dir = match state::dir(top) {
        Ok(d) => d,
        Err(e) => return Some(format!("docs queue: {e}")),
    };
    queue::append(&queue::DOCS, &dir, &head)
        .err()
        .map(|e| format!("docs queue: {e}"))
}
