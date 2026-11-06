//! `typst` (batch B8): upstream row `CBM_LANG_TYPST` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `codebook-tree-sitter-typst` 0.12.1.
//!
//! - Definitions: `#let greet(name) = ...` is a `let` whose `pattern` field is a
//!   `call`; the name is the `item` field of that call. A plain `#let x = 1`
//!   has no name and no def (extract_defs.c:1039).
//! - Calls: a `call` is no call when it lies in the `pattern` of a `let`
//!   (`typst_call_is_let_pattern` extract_calls.c:678, 754); its callee is the
//!   `item` field (`extract_typst_callee` extract_calls.c:1254, 1535).
//! - Module variables: Typst has no module-parent table (helpers.c:1556), so the
//!   row mints no module variable (`no_module_variables`).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:175,
//!   the `let` occurrence rule extract_usages.c:475; design D4).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` branch (extract_defs.c:1039).
fn func_name(node: Node) -> Option<Node> {
    func_name_node(node).or_else(|| {
        if node.kind() != "let" {
            return None;
        }
        let pattern = node.child_by_field_name("pattern")?;
        (pattern.kind() == "call")
            .then(|| pattern.child_by_field_name("item"))
            .flatten()
    })
}

/// `typst_call_is_let_pattern` (extract_calls.c:678): the nearest `let` above
/// the call holds it in its `pattern` (`call_node_contains`).
fn call_skip(_: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    if node.kind() != "call" {
        return false;
    }
    let mut cur = node.parent();
    while let Some(p) = cur {
        if p.kind() == "let" {
            return p
                .child_by_field_name("pattern")
                .is_some_and(|pat| pat.start_byte() <= node.start_byte() && node.end_byte() <= pat.end_byte());
        }
        cur = p.parent();
    }
    false
}

/// `extract_typst_callee` (extract_calls.c:1254): the `item` field of a `call`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    (node.kind() == "call")
        .then(|| node.child_by_field_name("item"))
        .flatten()
        .map(|i| node_text(i, ctx.src))
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    call_skip: Some(call_skip),
    callee: Some(callee),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| codebook_tree_sitter_typst::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::TYPST
};

crate::plugin::register_row!(PLUGIN, SPEC);
