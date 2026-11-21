//! `rustai` (batch B4): the first-party RustAI row (design D2 of
//! `add-rustai-language`). Not an upstream language: its row is in
//! `rows_first_party.rs`.
//! Grammar: vendored `third_party/grammars/rustai` (giraph-grammars, a
//! first-party grammar derived from tree-sitter-rust e2bee853694a).
//!
//! The grammar keeps every Rust node name and adds `spec_block` and
//! `invariant_block` as siblings before an item. The row reuses the Rust hooks
//! (`lang/rust.rs`). No node-type table names a block, so the generic walk
//! descends into it and a call in a clause belongs to the enclosing scope (the
//! module, `impl`, or `trait`), not to the fn that the block precedes.

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_rustai)),
    hooks: &super::rust::HOOKS,
    version: 4, // 2, 3: the Rust hooks changed (`rust-qualified-calls-and-impls`, `signature-type-edges`, `rust-method-chain-callees`); 4: `row-fixes-from-probe`
    ..crate::rows_first_party::RUSTAI
};

crate::plugin::register_row!(PLUGIN, SPEC);
