//! `matlab` (batch B6): upstream row `CBM_LANG_MATLAB` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-matlab` 1.3.1.
//!
//! - Definitions: a `function_definition` without a `name` field is named by
//!   its first `identifier` child (`cbm_resolve_func_name`
//!   extract_defs.c:517).
//! - Calls: a command-syntax call (`hold on`) is named by its first child
//!   (`extract_scripting_callee` extract_calls.c:536, reached from the last
//!   line of `extract_callee_lang_specific`, extract_calls.c:1731).
//! - Not ported: the value usages (`matlab_arguments` occurrence rule,
//!   extract_usages.c:489; design D4), the test-file and enclosing-function
//!   tables (helpers.c:451, 920; they gate test definitions).
//!   The module-parent table (helpers.c:1626, `source_file`) is the generic
//!   root walk of the core.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for MATLAB (extract_defs.c:517): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if node.kind() == "function_definition" {
        return find_child_by_kind(node, "identifier");
    }
    None
}

/// `extract_scripting_callee` MATLAB branch (extract_calls.c:536).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() == "command" {
        return node.child(0).map(|c| node_text(c, ctx.src));
    }
    None
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_matlab::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::MATLAB
};

crate::plugin::register_row!(PLUGIN, SPEC);
