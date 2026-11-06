//! `purescript` (batch B5): upstream row `CBM_LANG_PURESCRIPT` and its
//! branches (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/purescript`.
//!
//! - Calls: `extract_fp_callee`, with the PureScript `exp_name` head
//!   (extract_calls.c:1604, 368).
//! - Imports: the `default` import parser reads the root children of the
//!   row's import node types (`parse_spec_imports`, extract_imports.c:3995).
//! - The functions and `data` / `newtype` / `type_alias` classes use the
//!   generic `name` field; a `class_declaration` has none and upstream has no
//!   PureScript class-name branch.
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:189,
//!   `purescript_binding_nodes` extract_usages.c:482; design D4) and the
//!   callee leaf of the call descriptor (extract_calls.c:4256; dropped call
//!   site data).

use super::common::fp_callee;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    callee: Some(fp_callee),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_purescript)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::PURESCRIPT
};

crate::plugin::register_row!(PLUGIN, SPEC);
