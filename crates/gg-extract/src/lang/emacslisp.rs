//! `emacslisp` (batch B5): upstream row `CBM_LANG_EMACSLISP` and its
//! branches (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-elisp` 1.6.1.
//!
//! - Calls: `call_node_is_definition_container` and its `function_definition`
//!   / `macro_definition` parameter branch (extract_calls.c:639, 746),
//!   `extract_lisp_callee` (extract_calls.c:1570, 855).
//! - Imports: `parse_lisp_imports` (extract_imports.c:3885).
//! - The definitions use the generic `name` field. Not ported: the value
//!   usages (`is_reference_node` extract_usages.c:161; design D4).

use super::common::{lisp_call_skip, lisp_callee, parse_lisp_imports};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_lisp_imports),
    callee: Some(lisp_callee),
    call_skip: Some(lisp_call_skip),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_elisp::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::EMACSLISP
};

crate::plugin::register_row!(PLUGIN, SPEC);
