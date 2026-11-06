//! `llvm_ir` (batch B10): upstream row `CBM_LANG_LLVM_IR` with its special
//! cases as `LangHooks`. Grammar: crate `tree-sitter-llvm` 1.1.0.
//!
//! - `extract_llvm_callee` (extract_calls.c:1632, 1355): `callee`.
//! - `push_boundary_scopes` `function_body` branch (extract_unified.c:2572):
//!   `boundary`.
//!
//! Not ported (D4): extract_calls.c:4175, 4235 (callee occurrence of the call
//! descriptor), extract_usages.c:138, 500 (`local_var` and `global_var` value
//! usages), and extract_unified.c:2454 (the split-signature lexical scope id,
//! which only feeds the dropped lexical-binding table).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::first_leaf_identifier;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};
use crate::unified::{ScopeKind, Walk};

/// `extract_llvm_callee` (extract_calls.c:1355): a `call` is an
/// `instruction_call` whose `callee` field is a `value > var > global_var`
/// chain (`@inner`). The sigil is stripped.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "instruction_call" {
        return None;
    }
    let callee = node.child_by_field_name("callee")?;
    let t = first_leaf_identifier(callee, ctx.src).unwrap_or_else(|| node_text(callee, ctx.src));
    Some(t.strip_prefix(['@', '%']).map_or_else(|| t.clone(), str::to_owned))
}

/// `push_boundary_scopes` (extract_unified.c:2572): `function_header` and
/// `function_body` are siblings under `fn_define`. Re-anchor the header
/// definition across its body, so the `instruction_call` nodes of the body
/// inherit that routine.
fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    if node.kind() != "function_body" {
        return;
    }
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if p.kind() == "function_header" {
            if let Some(qn) = crate::unified::compute_func_qn(ctx, walk, p) {
                walk.push(ScopeKind::Func, depth, Some(qn));
            }
            return;
        }
        prev = p.prev_sibling();
    }
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    boundary: Some(boundary),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_llvm::LANGUAGE.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::LLVM_IR
};

crate::plugin::register_row!(PLUGIN, SPEC);
