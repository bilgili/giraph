//! Embedding store (add-embedding-store).
//!
//! # Design note
//!
//! - `key`: pure. `emb_key(&Node)` and the embeddable kinds (D1, D2, D10).
//! - `model`: the model resolver (D12), `model_fp` (D9), the embed text
//!   (D10), and, with the feature `embed`, the `fastembed` loader (D14).
//! - [`crate::queue`]: the queue files, the append, the drain protocol, and
//!   `pending` (D6, D7), instance [`crate::queue::EMBED`].
//! - `config`: the vector store URL resolver (D12).
//! - `run` (feature `embed`): the embed step and `giraph embed`.
//!
//! Data flow: `sync::run` returns the graph commits of the tags it created →
//! the hook worker and the watcher cycle call [`enqueue`] (the D6 gate), then
//! `gc --auto` → `embed.queue` → the watcher drain loop starts
//! `giraph embed --queue` (`run::main`) → `queue::drain` →
//! [`crate::queue::Step`] for each line → the embed step. The hook and cycle
//! paths import nothing from `model`, `run`, or `store::vector`.

pub mod config;
pub mod key;
pub mod model;
#[cfg(feature = "embed")]
pub mod run;

use std::path::Path;

use crate::repo::{self, GraphRepo, common_dir, git, run_opt};
use crate::{queue, state};

pub const URL_ENV: &str = "GIRAPH_VECTOR_URL";
pub const URL_KEY: &str = "giraph.vectorUrl";

/// `key` of the source common config, like `giraph.graphRepo`: a
/// per-worktree config cannot set it, and it never enters a commit (D12).
pub(crate) fn source_config(source: &Path, key: &str) -> repo::Result<Option<String>> {
    let config = common_dir(source)?.join("config");
    run_opt(git(source).arg("config").arg("--file").arg(config).args(["--get", key]))
}

/// The D6 gate and append for a caller of `sync::run` (the hook worker and
/// the watcher cycle). Appends one line per graph commit of `created` to the
/// queue of the worktree at `top`, only with the feature `embed` and a
/// configured vector URL; the URL is not parsed or opened. Returns one
/// message per line not queued, for the log of the caller.
pub fn enqueue(repo: &GraphRepo, top: &Path, created: &[String]) -> Vec<String> {
    if !cfg!(feature = "embed") || created.is_empty() {
        return Vec::new();
    }
    if !std::env::var_os(URL_ENV).is_some_and(|v| !v.is_empty()) {
        match source_config(&repo.source, URL_KEY) {
            Ok(Some(_)) => {}
            Ok(None) => return Vec::new(),
            // The caller logs it: a silent skip would hide the lost lines.
            Err(e) => {
                return vec![format!(
                    "embed queue: cannot read {URL_KEY}: {e}; {} lines not queued",
                    created.len()
                )];
            }
        }
    }
    let dir = match state::dir(top) {
        Ok(d) => d,
        Err(e) => return vec![format!("embed queue: {e}")],
    };
    created
        .iter()
        .filter_map(|c| {
            queue::append(&queue::EMBED, &dir, c)
                .err()
                .map(|e| format!("embed queue: {e}"))
        })
        .collect()
}
