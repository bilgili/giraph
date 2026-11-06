//! `scheme` (batch B5): upstream row `CBM_LANG_SCHEME` and its Lisp-family
//! branches (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-scheme` 0.24.7.
//!
//! - Definitions: `extract_lisp_def` (extract_defs.c:12292), walk branch
//!   (extract_defs.c:12544).
//! - Calls: `call_node_is_definition_container` (extract_calls.c:745),
//!   `extract_lisp_callee` (extract_calls.c:1569, 855).
//! - Scope: `compute_lisp_func_qn` (extract_unified.c:520, 993).
//! - Imports: `parse_lisp_imports` (extract_imports.c:3883).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:162,
//!   `is_lisp_def_binding` extract_usages.c:574; design D4).

use super::common::{lisp_call_skip, lisp_callee, lisp_func_qn, lisp_walk_def, parse_lisp_imports};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(lisp_walk_def),
    import: Some(parse_lisp_imports),
    callee: Some(lisp_callee),
    call_skip: Some(lisp_call_skip),
    func_qn: Some(lisp_func_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_scheme::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::SCHEME
};

crate::plugin::register_row!(PLUGIN, SPEC);
