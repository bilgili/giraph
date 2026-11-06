//! `objectscript_udl` (batch B10): upstream row `CBM_LANG_OBJECTSCRIPT_UDL`
//! with its special cases as `LangHooks`. Grammar: vendored
//! `third_party/grammars/objectscript_udl`. The call, scope, and type-map hooks
//! live in `lang/objectscript.rs`.
//!
//! - `cbm_resolve_func_name` (extract_defs.c:756, 768): `func_name`.
//! - `extract_base_classes` (extract_defs.c:4579): `bases`.
//! - `find_function_params` (extract_defs.c:5501): `func_params`.
//! - `extract_class_def` and `compute_class_qn` name fallbacks
//!   (extract_defs.c:7890, 11899): `class_name`.
//! - members: `resolve_method_name` (extract_defs.c:8663, 8674), the method
//!   return type (extract_defs.c:8735), the `class_statement` wrapper
//!   (extract_defs.c:8941), and the property, parameter, index, trigger, xdata,
//!   storage, and foreignkey members (extract_defs.c:11060, 11089): `members`.
//! - `compute_func_qn` / `compute_class_qn` (extract_unified.c:948, 1138):
//!   `func_qn` and `class_qn`.
//!
//! Not ported (D4): extract_defs.c:5148 (parameter types), the `docstring`
//! JSON and `body_tokens` of Storage and Trigger members, extract_calls.c:4089,
//! 4239, 4515, 4543 (call descriptor and call arguments),
//! extract_usages.c:197, 505, 2735 (value usages and lexical bindings).

use std::ops::ControlFlow;

use tree_sitter::Node;

use super::objectscript;
use crate::ExtractCtx;
use crate::defs::{class_body, find_function_params, new_def};
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{ClassNameSite, Flow, LangHooks, LangSpec, kind_in};
use crate::unified::Walk;

/// The name node of a `method` or `classmethod`:
/// `method_definition > method_name > first named child`.
fn method_name_node(node: Node) -> Option<Node> {
    find_child_by_kind(find_child_by_kind(node, "method_definition")?, "method_name")?.named_child(0)
}

/// `cbm_resolve_func_name` ObjectScript UDL branches (extract_defs.c:756, 768):
/// a method has no generic name; a query is named by its `query_name`.
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    match node.kind() {
        "method" | "classmethod" => method_name_node(node),
        "query" => find_child_by_kind(node, "query_name"),
        _ => crate::defs::func_name_node(node),
    }
}

/// `find_function_params` ObjectScript UDL (extract_defs.c:5495, 5501): the
/// `parameter_list` field, else the `arguments` of the `method_definition`.
fn func_params<'t>(node: Node<'t>) -> Option<Node<'t>> {
    node.child_by_field_name("parameter_list")
        .or_else(|| find_child_by_kind(find_child_by_kind(node, "method_definition")?, "arguments"))
}

/// `extract_class_def` (extract_defs.c:7890) and `compute_class_qn`
/// (extract_defs.c:11899): the class name is a `class_name` child. The unified
/// walk names its scope by `class_qn`.
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    (site != ClassNameSite::WalkScope)
        .then(|| find_child_by_kind(node, "class_name"))
        .flatten()
}

/// `extract_base_classes` (extract_defs.c:4579): `Class X Extends (A, B)`: the
/// `class_name` children of `class_extends`, at most 15.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let Some(ext) = find_child_by_kind(node, "class_extends") else {
        return Vec::new();
    };
    let mut c = ext.walk();
    ext.named_children(&mut c)
        .filter(|ch| ch.kind() == "class_name")
        .map(|ch| node_text(ch, ctx.src))
        .filter(|b| !b.is_empty())
        .take(15)
        .collect()
}

/// `objectscript_get_method_qn` (extract_unified.c:877): the scope of a method,
/// classmethod, or query, in the enclosing class.
fn func_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    let name = match node.kind() {
        "query" => find_child_by_kind(node, "query_name"),
        "method" | "classmethod" => method_name_node(node),
        _ => None,
    }
    .map(|n| node_text(n, ctx.src))
    .filter(|n| !n.is_empty());
    ControlFlow::Break(name.map(|n| match &walk.enclosing_class_qn {
        Some(class) => format!("{class}.{n}"),
        None => ctx.fqn(Some(&n)),
    }))
}

/// `objectscript_get_class_name` (extract_unified.c:863): the first named
/// `class_name` child, at module level.
fn class_scope_qn(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut c = node.walk();
    let name = node
        .named_children(&mut c)
        .find(|k| k.kind() == "class_name")
        .map(|k| node_text(k, ctx.src))
        .filter(|n| !n.is_empty())?;
    Some(ctx.fqn(Some(&name)))
}

fn class_qn(ctx: &ExtractCtx, _walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    ControlFlow::Break(class_scope_qn(ctx, node))
}

fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, _depth: u32) {
    objectscript::boundary(ctx, walk, node, |ctx, n| class_scope_qn(ctx, n).is_some());
}

/// The members of a class: methods first (`extract_class_methods`,
/// extract_defs.c:8882), then fields (`extract_class_fields`,
/// extract_defs.c:11040). Each member sits in a `class_statement`.
fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    let Some(body) = class_body(ctx.spec, class) else {
        return Flow::Handled;
    };
    let mut c = body.walk();
    let kids: Vec<Node<'t>> = body.children(&mut c).collect();
    for child in &kids {
        if let Some(method) = member_inner(*child).filter(|m| kind_in(*m, ctx.spec.function_node_types)) {
            push_method(ctx, method, class_qn);
        }
    }
    for child in kids.iter().filter(|k| k.is_named()) {
        if let Some(field) = member_inner(*child).filter(|f| kind_in(*f, ctx.spec.field_node_types)) {
            push_field(ctx, field, class_qn);
        }
    }
    Flow::Handled
}

/// A `class_statement` wraps its member (extract_defs.c:8941, 11056); any other
/// child stands for itself.
fn member_inner(child: Node) -> Option<Node> {
    if child.kind() == "class_statement" {
        child.named_child(0)
    } else {
        Some(child)
    }
}

/// `push_method_def` (extract_defs.c:8687) with the ObjectScript return type
/// (extract_defs.c:8735): `method_definition > return_type > typename`, or the
/// `return_type` of a query.
fn push_method(ctx: &mut ExtractCtx, method: Node, class_qn: &str) {
    let Some(name) = func_name(method)
        .map(|n| node_text(n, ctx.src))
        .filter(|n| !n.is_empty())
    else {
        return;
    };
    let mut def = new_def(ctx, method, "Method", &name, format!("{class_qn}.{name}"));
    def.parent = Some(class_qn.to_owned());
    if let Some(p) = find_function_params(ctx.spec, method) {
        def.signature = node_text(p, ctx.src);
    }
    let holder = find_child_by_kind(method, "method_definition").unwrap_or(method);
    def.return_type = find_child_by_kind(holder, "return_type")
        .and_then(|r| find_child_by_kind(r, "typename"))
        .map(|t| node_text(t, ctx.src));
    ctx.facts.defs.push(def);
}

/// `extract_class_fields` ObjectScript branch (extract_defs.c:11089): a
/// property or parameter is a Variable named by `property_name` or
/// `parameter_name`; an index, trigger, xdata, storage, or foreignkey is a
/// labelled member named by its `*_name` child. Upstream leaves `is_exported`
/// unset on these defs.
fn push_field(ctx: &mut ExtractCtx, field: Node, class_qn: &str) {
    let (label, name) = match field.kind() {
        "property" | "parameter" => {
            let name =
                find_child_by_kind(field, "property_name").or_else(|| find_child_by_kind(field, "parameter_name"));
            ("Variable", name.and_then(|n| n.named_child(0)))
        }
        "index" => ("Index", find_child_by_kind(field, "index_name")),
        "trigger" => ("Trigger", find_child_by_kind(field, "trigger_name")),
        "xdata" => ("XData", find_child_by_kind(field, "xdata_name")),
        "storage" => ("Storage", find_child_by_kind(field, "storage_name")),
        "foreignkey" => ("Variable", find_child_by_kind(field, "foreignkey_name")),
        _ => return,
    };
    let Some(name) = name.map(|n| node_text(n, ctx.src)).filter(|n| !n.is_empty()) else {
        return;
    };
    let mut def = new_def(ctx, field, label, &name, format!("{class_qn}.{name}"));
    def.parent = Some(class_qn.to_owned());
    def.exported = false;
    ctx.facts.defs.push(def);
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    class_name: Some(class_name),
    bases: Some(bases),
    func_params: Some(func_params),
    members: Some(members),
    callee: Some(objectscript::callee),
    func_qn: Some(func_qn),
    class_qn: Some(class_qn),
    boundary: Some(boundary),
    pre_node: Some(objectscript::pre_node),
    callee_resolve: Some(objectscript::callee_resolve),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_objectscript_udl)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::OBJECTSCRIPT_UDL
};

crate::plugin::register_row!(PLUGIN, SPEC);
