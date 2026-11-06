//! `gleam` (batch B4): upstream row `CBM_LANG_GLEAM` plus every `case CBM_LANG_GLEAM`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/gleam`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the type name, the first
//! `type_identifier` below `type_definition` (extract_defs.c:8068), the default
//! variable fallback (extract_defs.c:10379), and the spec-driven imports
//! (extract_imports.c:3995).

use crate::helpers::{DESCENDANT_MAX_DEPTH, find_descendant_by_kind};
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    class_name: Some(|node, site| {
        (site == ClassNameSite::Def)
            .then(|| find_descendant_by_kind(node, "type_identifier", DESCENDANT_MAX_DEPTH))
            .flatten()
    }),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_gleam)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::GLEAM
};

crate::plugin::register_row!(PLUGIN, SPEC);
