//! `commonlisp` (batch B5): upstream row `CBM_LANG_COMMONLISP` and its
//! branches (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-commonlisp` 0.4.1.
//!
//! - Definitions: the `defun` name is the `function_name` field, or the
//!   `sym_lit` of the `defun_header` (`resolve_commonlisp_func_name`,
//!   extract_defs.c:501).
//! - Calls: `call_node_is_definition_container` with the Common Lisp heads and
//!   the `defun_header` / `lambda_list` ancestors (extract_calls.c:622, 635,
//!   746), `extract_lisp_callee` (extract_calls.c:1569).
//! - Imports: `parse_lisp_imports` with `defpackage` and `in-package`
//!   (extract_imports.c:3887, 2705). The declared package is a dropped field
//!   (design D4).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:153,
//!   the `defun` occurrence rule extract_usages.c:470; design D4) and
//!   `module_parents_commonlisp` (helpers.c:1624), which gates module
//!   variables; the row has no variable node types.

use tree_sitter::Node;

use super::common::{lisp_call_skip, lisp_callee, parse_lisp_imports};
use crate::helpers::find_child_by_kind;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for `defun` (extract_defs.c:501).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = node.child_by_field_name("name") {
        return Some(n);
    }
    if node.kind() != "defun" {
        return None;
    }
    // `resolve_commonlisp_func_name` (extract_defs.c:440).
    node.child_by_field_name("function_name")
        .or_else(|| find_child_by_kind(find_child_by_kind(node, "defun_header")?, "sym_lit"))
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_lisp_imports),
    callee: Some(lisp_callee),
    func_name: Some(func_name),
    call_skip: Some(lisp_call_skip),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_commonlisp::LANGUAGE_COMMONLISP.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::COMMONLISP
};

crate::plugin::register_row!(PLUGIN, SPEC);
