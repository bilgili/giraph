//! `objectscript_routine` (batch B10): upstream row
//! `CBM_LANG_OBJECTSCRIPT_ROUTINE` with its special cases as `LangHooks`.
//! Grammar: vendored `third_party/grammars/objectscript_routine`. The call,
//! scope, and type-map hooks live in `lang/objectscript.rs`.
//!
//! - `cbm_resolve_func_name` (extract_defs.c:750): `func_name`.
//! - `find_function_params` (extract_defs.c:5495, 5498): `func_params`.
//! - `compute_func_qn` (extract_unified.c:951): `func_qn`.
//! - `push_pre_node_scope` (extract_unified.c:2300): `pre_node`.
//!
//! Not ported (D4): the call descriptor and call arguments (extract_calls.c:4089,
//! 4239, 4543), extract_usages.c:198, 507, 2735 (value usages and lexical
//! bindings).

use std::ops::ControlFlow;

use tree_sitter::Node;

use super::objectscript;
use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};
use crate::unified::Walk;

/// `cbm_resolve_func_name` routine branch (extract_defs.c:750): a `tag` is its
/// own name; a `procedure` (a parameterized routine wraps its tag and body in
/// it) is named by its direct `tag`, so the def spans the whole procedure.
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    match node.kind() {
        "tag" => Some(node),
        "procedure" => find_child_by_kind(node, "tag"),
        _ => func_name_node(node),
    }
}

/// `find_function_params` routine (extract_defs.c:5495, 5498): the
/// `parameter_list` field, else the `parameter_list` child.
fn func_params<'t>(node: Node<'t>) -> Option<Node<'t>> {
    node.child_by_field_name("parameter_list")
        .or_else(|| find_child_by_kind(node, "parameter_list"))
}

/// `compute_func_qn` routine branch (extract_unified.c:951): a `procedure` is
/// scoped by its `tag`; a `tag` of a procedure opens no nested scope (the
/// procedure owns the whole range); any other `tag` is its own scope.
fn func_qn(ctx: &ExtractCtx, _walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    let tag = match node.kind() {
        "procedure" => find_child_by_kind(node, "tag"),
        "tag" => node.parent().is_none_or(|p| p.kind() != "procedure").then_some(node),
        _ => None,
    };
    let name = tag.map(|t| node_text(t, ctx.src)).filter(|n| !n.is_empty());
    ControlFlow::Break(name.map(|n| ctx.fqn(Some(&n))))
}

fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, _depth: u32) {
    objectscript::boundary(ctx, walk, node, |_, _| false);
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    func_params: Some(func_params),
    callee: Some(objectscript::callee),
    func_qn: Some(func_qn),
    boundary: Some(boundary),
    pre_node: Some(objectscript::pre_node),
    callee_resolve: Some(objectscript::callee_resolve),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_objectscript_routine)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::OBJECTSCRIPT_ROUTINE
};

crate::plugin::register_row!(PLUGIN, SPEC);
