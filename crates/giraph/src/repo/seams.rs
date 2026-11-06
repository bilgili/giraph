//! Test-only access to the crate-private graph-repo mutation primitives
//! (feature `test-seams`, which `cargo test` enables). Production callers go
//! through the command APIs.

use super::{GraphRepo, Result};

pub fn write_commit(g: &GraphRepo, source_sha: &str, parent: Option<&str>, delta: &[u8]) -> Result<String> {
    g.write_commit(source_sha, parent, delta)
}

pub fn create_tag(g: &GraphRepo, source_sha: &str, graph_commit: &str) -> Result<bool> {
    g.create_tag(source_sha, graph_commit)
}

pub fn write_note(g: &GraphRepo, source_sha: &str, graph_commit: &str) -> Result<bool> {
    g.write_note(source_sha, graph_commit)
}

pub fn move_head(g: &GraphRepo, graph_commit: &str) -> Result<bool> {
    g.move_head(graph_commit)
}
