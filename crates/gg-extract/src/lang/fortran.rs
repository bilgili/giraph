//! `fortran` (batch B6, heavy): upstream row `CBM_LANG_FORTRAN` and its
//! branches (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/fortran`.
//!
//! - Definitions: a `subroutine` or `function` wraps an inner
//!   `subroutine_statement` or `function_statement` that carries the `name`
//!   field (`cbm_resolve_func_name` extract_defs.c:918).
//! - Calls: a `subroutine_call` is named by its `subroutine` field
//!   (`extract_callee_lang_specific` extract_calls.c:1501).
//! - Classes: upstream has no Fortran class-name branch. A
//!   `derived_type_definition` has no `name` field (its name sits in the inner
//!   `derived_type_statement`), so upstream emits no Fortran class and neither
//!   does the port (`PORTING.md`, Batch B6).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).
//! - Not ported: the value usages (the case-insensitive binding key
//!   extract_usages.c:1723; design D4) and the process-spawn table
//!   (spawn_patterns.c:373; no spawn edges in v1).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Fortran (extract_defs.c:918): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if matches!(node.kind(), "subroutine" | "function") {
        let stmt = find_child_by_kind(node, "subroutine_statement")
            .or_else(|| find_child_by_kind(node, "function_statement"))?;
        return stmt.child_by_field_name("name");
    }
    None
}

/// `extract_callee_lang_specific` Fortran branch (extract_calls.c:1501).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "subroutine_call" {
        return None;
    }
    node.child_by_field_name("subroutine").map(|s| node_text(s, ctx.src))
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    func_name: Some(func_name),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_fortran)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::FORTRAN
};

crate::plugin::register_row!(PLUGIN, SPEC);
