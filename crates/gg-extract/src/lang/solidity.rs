//! `solidity` (batch B6): upstream row `CBM_LANG_SOLIDITY` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-solidity` 1.2.13.
//!
//! - Calls: the callee of a `call_expression` or `call` is the `function`
//!   field, else the first named child, unwrapped through `expression`
//!   nodes (at most four levels) to an `identifier`, `member_expression`, or
//!   `member_access` (`extract_solidity_callee` extract_calls.c:983, 1586).
//! - Bases: an `inheritance_specifier` child holds the base (the core
//!   fallback `find_base_from_children`, extract_defs.c:4191, 4857).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`). A state variable
//!   that `extract_class_fields` made a `Field` is not minted again (the core
//!   `extract_class_variables`, extract_defs.c:11466).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

/// `extract_solidity_callee` (extract_calls.c:983).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !matches!(node.kind(), "call_expression" | "call") {
        return None;
    }
    let mut head = node.child_by_field_name("function").or_else(|| node.named_child(0));
    for _ in 0..4 {
        let h = head?;
        match h.kind() {
            "identifier" | "member_expression" | "member_access" => return Some(node_text(h, ctx.src)),
            "expression" if h.named_child_count() > 0 => head = h.named_child(0),
            _ => break,
        }
    }
    None
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_solidity::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::SOLIDITY
};

crate::plugin::register_row!(PLUGIN, SPEC);
