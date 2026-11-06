//! `nasm` (batch B7): upstream row `CBM_LANG_NASM` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/nasm`.
//!
//! - Calls: `call_syntax_expression` is named by the first leaf of its `base`;
//!   an `actual_instruction` is a call only for `call`, `jmp`, `je`, `jne`,
//!   `jz`, and `jnz`, named by the first leaf of its first operand
//!   (`extract_nasm_callee`, extract_calls.c:1329, 1626).
//! - Call scope: labels and instructions are flat siblings. An
//!   `actual_instruction` outside any function scope opens the scope of the
//!   nearest preceding label before its own call is read
//!   (`push_pre_node_scope`, `nasm_preceding_label`, extract_unified.c:2285,
//!   2298).
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable from a `label` (helpers.c:1651).
//! - Not ported (design D4): the call descriptor of a call or instruction
//!   (extract_calls.c:4163, 4245).

use crate::ExtractCtx;
use crate::helpers::first_leaf_identifier;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};
use crate::unified::{ScopeKind, Walk, compute_func_qn};
use tree_sitter::Node;

/// `extract_nasm_callee` (extract_calls.c:1329).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "call_syntax_expression" => first_leaf_identifier(node.child_by_field_name("base")?, ctx.src),
        "actual_instruction" => {
            let m = node_text(node.child_by_field_name("instruction")?, ctx.src);
            if !matches!(m.as_str(), "call" | "jmp" | "je" | "jne" | "jz" | "jnz") {
                return None;
            }
            let first = node.child_by_field_name("operands")?.named_child(0)?;
            first_leaf_identifier(first, ctx.src)
        }
        _ => None,
    }
}

/// `nasm_wrapped_label` (extract_unified.c:2217): a label, or one inside an
/// `instruction` or `source_line` wrapper, at most two wrappers deep.
fn wrapped_label(node: Node, remaining: i32) -> Option<Node> {
    if remaining < 0 {
        return None;
    }
    if node.kind() == "label" {
        return Some(node);
    }
    if !matches!(node.kind(), "instruction" | "source_line") {
        return None;
    }
    let mut c = node.walk();
    node.named_children(&mut c)
        .find_map(|k| wrapped_label(k, remaining - 1))
}

/// `nasm_preceding_label` (extract_unified.c:2243): the nearest preceding
/// label at the first ancestor level that has one. `ancestors` are the
/// ancestors of `node`, nearest last.
fn preceding_label<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> Option<Node<'t>> {
    let mut current = node;
    let mut up = ancestors.len();
    for _ in 0..4 {
        let mut prev = current.prev_named_sibling();
        while let Some(p) = prev {
            if let Some(label) = wrapped_label(p, 2) {
                return Some(label);
            }
            prev = p.prev_named_sibling();
        }
        if up == 0 || current.kind() == "source_file" {
            break;
        }
        up -= 1;
        current = ancestors[up];
    }
    None
}

/// `push_pre_node_scope`, `CBM_LANG_NASM` (extract_unified.c:2285).
fn pre_node<'t>(ctx: &ExtractCtx<'t>, walk: &mut Walk, node: Node<'t>, ancestors: &[Node<'t>], depth: u32) {
    if node.kind() != "actual_instruction" || walk.has_func_scope() {
        return;
    }
    if let Some(label) = preceding_label(node, ancestors)
        && let Some(qn) = compute_func_qn(ctx, walk, label)
    {
        walk.push(ScopeKind::Func, depth, Some(qn));
    }
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    no_module_variables: true,
    pre_node: Some(pre_node),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_nasm)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::NASM
};

crate::plugin::register_row!(PLUGIN, SPEC);
