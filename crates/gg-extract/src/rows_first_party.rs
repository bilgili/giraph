//! The rows of the first-party languages (design D3 of `add-rustai-language`).
//!
//! Hand-written. `rows.rs` is generated from the upstream table and stays
//! upstream-only; a first-party row lives here, so a regeneration cannot
//! delete it. A language module (`src/lang/<name>.rs`) builds its row from the
//! const here with struct update syntax, as for an upstream row.

use crate::rows::RUST;
use crate::spec::LangSpec;

/// RustAI: every node-type table equals the Rust table. The grammar adds
/// `spec_block` and `invariant_block`, which no table names.
pub const RUSTAI: LangSpec = LangSpec {
    name: "rustai",
    extensions: &["rai"],
    ..RUST
};

/// Every first-party row.
pub static FIRST_PARTY_ROWS: &[&LangSpec] = &[&RUSTAI];
