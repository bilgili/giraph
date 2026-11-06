//! `janet` (batch B5): upstream row `CBM_LANG_JANET` and its branch
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/janet`.
//!
//! The row has no function or class node types. A definition is a
//! `par_tup_lit` form whose head `sym_lit` is a def keyword
//! (`extract_janet_def`, extract_defs.c:12160; walk branch
//! extract_defs.c:12562). The walk descends into the form afterwards. The row
//! has no import node types, so the `default` import parser
//! (`parse_spec_imports`, extract_imports.c:3995) finds nothing.

use super::common::janet_def;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(janet_def),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_janet_simple)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::JANET
};

crate::plugin::register_row!(PLUGIN, SPEC);
