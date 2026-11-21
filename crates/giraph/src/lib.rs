//! giraph: a code graph versioned beside a git repository.
//!
//! # Design note (slice 1)
//!
//! Modules and the seams they cross (design D1 table):
//!
//! - `graph` — pure engine. Calls no git, writes no files.
//!   - `graph::model`: `NodeId` (`NodeId::of(&gg_extract::NodeKey)`, the only
//!     place ids are hashed, D2), `Node`, `EdgeKind`, `Target`, `Edge`, `Dep`,
//!     `Graph` (+ `partitions()`, D2 partition rule), `Header`, `Records`,
//!     `Delta`. Consumes `gg_extract::{Kind, NodeKey}` across the
//!     `gg-extract → graph` seam.
//!   - `graph::codec`: `encode(&Delta) -> Vec<u8>`, `decode(&[u8]) ->
//!     Result<Delta>` (D3). Seam to `repo`: delta bytes. Decode
//!     accepts only canonical bytes, so a chain has one byte form.
//!   - `graph::diff`: `diff(&Graph, &Graph) -> Records`,
//!     `diff_partitions(&Graph, &BTreeMap<String, Graph>) -> Records` (D7 step 7).
//!   - `graph::fold`: `fold(chain) -> Folded`, `apply(&mut Folded, &Delta)`
//!     (D14 cache step). `Folded` keeps lineage apart from `Graph` (G1).
//!
//! Every decision iterates `BTreeMap`/`BTreeSet` whose `Ord` is the D3
//! canonical order (D2 order rule).
//!
//! Slice 2: `graph::build` (`TreeView`, `build`, `root_delta`) and
//! `repo::tree::GitTree` (`TreeView` over `git ls-tree` + `cat-file --batch`).
//!
//! Slices 8–9: `graph::{affected, lineage, cache}` (pure), `repo::read`
//! (chain, tags, changed paths, E3 state), `sync` (hook policy, `ensure_tag`,
//! `run`), and `hook` (argv → targets, failure policy). The CLI is `main.rs`.
//!
//! Slices 10–11: `backfill` (targets and lock cadence over `sync::ensure_tag`)
//! and `watch` (loop, overlay `TreeView`, daemon lifecycle; design D12).
//!
//! Slice 12 (D16): `GraphRepo::worktree` maps each source worktree to its
//! graph worktree. `sync` decides to create it on the `HEAD` move and which
//! orphans to remove; `repo` reports worktree states and runs the
//! primitives. `repo::working` is the one owner of `WORKING.jsonl`.
//!
//! Slice 13 (D17): `repo::remote` (push and fetch plumbing) and
//! `sync::share` (adoption, conflict report, notes verify).

pub mod agent;
pub mod backfill;
pub mod docs;
pub mod embed;
pub mod export;
pub mod findings;
pub mod graph;
pub mod history;
pub mod hook;
pub mod init;
pub mod install;
pub mod platform;
pub mod query;
pub mod queue;
pub mod read;
pub mod repo;
pub mod report;
pub mod serve;
pub mod state;
pub mod store;
pub mod supervise;
pub mod sync;
pub mod uninstall;
pub mod view;
pub mod watch;
pub mod workspace;

/// One line on standard error. A failed write (a closed pipe) is ignored:
/// a diagnostic never fails or panics the work that logs it, also under an
/// MCP client that closed standard error.
pub(crate) fn log_line(line: std::fmt::Arguments) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
}
