//! `cobol` (batch B6, heavy): upstream row `CBM_LANG_COBOL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/cobol`.
//!
//! - Definitions: a `program_definition` has no `name` field; the
//!   `program_name` of its `identification_division` names it
//!   (`cbm_resolve_func_name` extract_defs.c:988).
//! - Calls: a `call_statement` is named by its `x` field, else its `string`
//!   child, with one pair of quotes off and the text validated
//!   (`extract_cobol_callee` extract_calls.c:1094, 1560).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:159,
//!   the `cobol_move` occurrence rule extract_usages.c:478, the
//!   case-insensitive binding key extract_usages.c:1726; design D4).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for COBOL (extract_defs.c:988): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if node.kind() == "program_definition" {
        let division = find_child_by_kind(node, "identification_division")?;
        return find_child_by_kind(division, "program_name");
    }
    None
}

/// `strip_and_validate_string_arg` (extract_calls.c:2316): one pair of quotes
/// off (the end is not checked), 1 to 511 bytes, no control byte except tab.
fn strip_and_validate(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let inner = if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') {
        &b[1..b.len() - 1]
    } else {
        b
    };
    if inner.is_empty() || inner.len() >= 512 || inner.iter().any(|&c| c < 0x20 && c != b'\t') {
        return None;
    }
    Some(String::from_utf8_lossy(inner).into_owned())
}

/// `extract_cobol_callee` (extract_calls.c:1094).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call_statement" {
        return None;
    }
    let x = node
        .child_by_field_name("x")
        .or_else(|| find_child_by_kind(node, "string"))?;
    strip_and_validate(&node_text(x, ctx.src))
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    func_name: Some(func_name),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_COBOL)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::COBOL
};

crate::plugin::register_row!(PLUGIN, SPEC);
