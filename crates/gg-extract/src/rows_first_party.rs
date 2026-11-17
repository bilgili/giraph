//! The rows of the first-party languages (design D3 of `add-rustai-language`)
//! and the patched upstream rows (`slang-first-class` D2).
//!
//! Hand-written. `rows.rs` is generated from the upstream table and stays
//! upstream-only; a first-party row lives here, so a regeneration cannot
//! delete it. A language module (`src/lang/<name>.rs`) builds its row from the
//! const here with struct update syntax, as for an upstream row.
//!
//! A first-party change to the data of an upstream row is a patched row in
//! [`PATCHED_ROWS`]: it replaces the upstream row of the same name. Owner of
//! the full data table: [`data_rows`], which the row tests and
//! `Registry::known_extension` read.

use crate::rows::{ALL_ROWS, RUST};
use crate::spec::LangSpec;

/// RustAI: every node-type table equals the Rust table. The grammar adds
/// `spec_block` and `invariant_block`, which no table names.
pub const RUSTAI: LangSpec = LangSpec {
    name: "rustai",
    extensions: &["rai"],
    ..RUST
};

/// Slang (`slang-first-class` D2): the header extension `slangh`, and an
/// `interface` is a class node (label `Interface`, `defs::class_label_for_kind`).
pub const SLANG: LangSpec = LangSpec {
    extensions: &["slang", "slangh"],
    class_node_types: &[
        "class_specifier",
        "enum_specifier",
        "module_declaration",
        "struct_specifier",
        "type_definition",
        "union_specifier",
        "interface_specifier",
    ],
    ..crate::rows::SLANG
};

/// Every first-party row.
pub static FIRST_PARTY_ROWS: &[&LangSpec] = &[&RUSTAI];

/// Rows that replace the upstream row of the same name.
pub static PATCHED_ROWS: &[&LangSpec] = &[&SLANG];

/// The full data table: `ALL_ROWS` with each patched row in place of its
/// upstream row, then `FIRST_PARTY_ROWS`.
pub fn data_rows() -> impl Iterator<Item = &'static LangSpec> {
    ALL_ROWS
        .iter()
        .map(|r| PATCHED_ROWS.iter().find(|p| p.name == r.name).unwrap_or(r))
        .chain(FIRST_PARTY_ROWS)
        .copied()
}
