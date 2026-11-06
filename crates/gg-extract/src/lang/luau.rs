//! `luau` (batch B3): upstream row `CBM_LANG_LUAU` (lang_specs.c)
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-luau`
//! 1.2.0.
//!
//! The extractor has no `case CBM_LANG_LUAU` branch. The row takes the generic
//! keyword table (helpers.c:305), because `cbm_is_keyword` falls to it for
//! every language without its own table. The only other upstream reference is
//! the spawn table (spawn_patterns.c:348), which feeds a dropped field (D4).

use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks { ..LangHooks::NONE };

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_luau::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B3 (D3)
    ..crate::rows::LUAU
};

crate::plugin::register_row!(PLUGIN, SPEC);
