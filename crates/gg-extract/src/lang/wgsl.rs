//! `wgsl` (batch B10): upstream row `CBM_LANG_WGSL` with its two special
//! cases as `LangHooks`. Grammar: vendored `third_party/grammars/wgsl`.
//!
//! - `extract_wgsl_callee` (extract_calls.c:1592, 1024): `callee`.
//! - `emit_class_def` Sway/WGSL label (extract_defs.c:8177): `class_label`.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

/// `extract_wgsl_callee` (extract_calls.c:1024): the callee sits in
/// `type_constructor_or_function_call_expression > type_declaration >
/// identifier`; descend left-most until an `identifier`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "type_constructor_or_function_call_expression" {
        return None;
    }
    let mut head = node;
    while head.kind() != "identifier"
        && let Some(first) = head.named_child(0)
    {
        head = first;
    }
    (head.kind() == "identifier").then(|| node_text(head, ctx.src))
}

/// `emit_class_def` (extract_defs.c:8177): a `struct_declaration` is a Struct.
fn class_label(_ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    if node.kind() == "struct_declaration" {
        "Struct"
    } else {
        label
    }
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    class_label: Some(class_label),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_wgsl)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::WGSL
};

crate::plugin::register_row!(PLUGIN, SPEC);
