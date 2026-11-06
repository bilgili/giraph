//! ObjectScript branches (batch B10): every `CBM_LANG_OBJECTSCRIPT_UDL` and
//! `CBM_LANG_OBJECTSCRIPT_ROUTINE` case of `internal/cbm/` (codebase-memory-mcp
//! @ d4980ad7570b, MIT) that feeds a retained D4 field.
//!
//! # Design note
//!
//! Owner: this module. The two rows (`lang/objectscript_{udl,routine}.rs`) pick
//! hooks from here. Upstream gates the call and type-map branches on both
//! languages, and the class and member branches on UDL only.
//!
//! Seams into the generic core:
//! - `callee` (late language branch) and `callee_resolve` (B10, new): the
//!   callee spellings of `class_method_call`, `routine_tag_call`, `macro`, and
//!   the instance and `..Method` calls that the variable type map names.
//! - `pre_node` (B10, new): the flat routine tag scope and the type map update,
//!   both before the call handler of the node.
//! - `boundary`: the type map reset on a method or class scope.
//! - `Walk::type_map` (B10, new): `WalkState.os_type_map`.
//!
//! Not ported: the macro table of `resolve_objectscript_callee`
//! (extract_calls.c:3856, `ctx->macro_table`), a cross-file input of the index
//! pipeline like `return_type_table` (D4). A `$$$Name` callee stays raw.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::kind_in;
use crate::unified::{ScopeKind, Walk, compute_func_qn};

fn text(ctx: &ExtractCtx, node: Node) -> String {
    node_text(node, ctx.src)
}

/// The first named child of `method_name` (the name identifier).
fn method_ident(name: Node) -> Option<Node> {
    name.named_child(0)
}

/// `extract_callee_lang_specific` ObjectScript branch (extract_calls.c:1674):
/// `##class(Pkg.Class).Method()` is `Pkg.Class.Method`; a routine tag call and
/// an extrinsic function are their `line_ref` text; `$$$Macro(...)` is the raw
/// `$$$Macro`.
pub(super) fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "class_method_call" => {
            let class_ref = find_child_by_kind(node, "class_ref")?;
            let method_name = find_child_by_kind(node, "method_name")?;
            let cls = text(ctx, find_child_by_kind(class_ref, "class_name")?);
            if cls.is_empty() {
                return None;
            }
            let meth = method_ident(method_name).map(|m| text(ctx, m)).unwrap_or_default();
            Some(if meth.is_empty() { cls } else { format!("{cls}.{meth}") })
        }
        "extrinsic_function" | "routine_tag_call" => find_child_by_kind(node, "line_ref").map(|l| text(ctx, l)),
        "macro" => {
            let raw = text(ctx, node);
            let name = raw.strip_prefix("$$$")?;
            let name = name.split('(').next().unwrap_or(name);
            (!name.is_empty()).then(|| format!("$$${name}"))
        }
        _ => None,
    }
}

/// `resolve_objectscript_instance_call` (extract_calls.c:3635): `var.Method()`
/// and `..Prop.Method()` are `Class.Method` when the type map knows the
/// receiver.
fn instance_call(ctx: &ExtractCtx, walk: &Walk, node: Node) -> Option<String> {
    let mut receiver = None;
    let mut oref = None;
    let mut dot_property = false;
    let mut c = node.walk();
    for child in node.named_children(&mut c) {
        match child.kind() {
            "lvn" | "variable" => receiver = Some(child),
            "relative_dot_property" => {
                receiver = Some(child);
                dot_property = true;
            }
            "oref_method" => oref = Some(child),
            _ => {}
        }
    }
    let method = text(ctx, method_ident(find_child_by_kind(oref?, "method_name")?)?);
    if method.is_empty() {
        return None;
    }
    let receiver = receiver?;
    let var = if dot_property {
        find_child_by_kind(receiver, "member_name")
            .map(|p| text(ctx, p))
            .filter(|p| !p.is_empty())
            .map_or_else(|| text(ctx, receiver), |p| format!("..{p}"))
    } else {
        text(ctx, receiver)
    };
    if var.is_empty() {
        return None;
    }
    walk.type_map.get(&var).map(|class| format!("{class}.{method}"))
}

/// `resolve_objectscript_callee` (extract_calls.c:3821): when no callee was
/// found, a `method_call` resolves through the type map, and a
/// `relative_dot_method` (`..Method()`) is a method of the enclosing class.
pub(super) fn callee_resolve(ctx: &ExtractCtx, walk: &Walk, node: Node, callee: Option<String>) -> Option<String> {
    let mut callee = callee;
    if callee.as_deref().is_none_or(str::is_empty) && node.kind() == "method_call" {
        callee = instance_call(ctx, walk, node);
    }
    if callee.as_deref().is_none_or(str::is_empty)
        && node.kind() == "relative_dot_method"
        && let Some(class_qn) = walk.enclosing_class_qn.as_deref().filter(|q| !q.is_empty())
    {
        let method = find_child_by_kind(node, "oref_method")
            .and_then(|o| find_child_by_kind(o, "method_name"))
            .and_then(method_ident)
            .map(|m| text(ctx, m))
            .filter(|m| !m.is_empty());
        if let Some(method) = method {
            callee = Some(format!("{class_qn}.{method}"));
        }
    }
    callee
}

/// `objectscript_routine_statement_tag` (extract_unified.c:2263).
fn statement_tag(statement: Node) -> Option<Node> {
    find_child_by_kind(find_child_by_kind(statement, "tag_statement")?, "tag")
}

/// `objectscript_routine_preceding_tag` (extract_unified.c:2269): a flat
/// top-level command statement belongs to the nearest preceding tag.
fn preceding_tag<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> Option<Node<'t>> {
    if node.kind() != "statement"
        || ancestors.last().is_none_or(|p| p.kind() != "source_file")
        || find_child_by_kind(node, "tag_statement").is_some()
        || find_child_by_kind(node, "procedure").is_some()
    {
        return None;
    }
    let mut prev = node.prev_named_sibling();
    while let Some(p) = prev {
        if let Some(tag) = statement_tag(p) {
            return Some(tag);
        }
        prev = p.prev_named_sibling();
    }
    None
}

/// `push_pre_node_scope` (extract_unified.c:2300, ObjectScript routine only):
/// traditional routines are flat, a tag statement is followed by sibling
/// command statements until the next tag. Each top-level statement is
/// re-anchored to its tag, so the calls in it name that tag's Function.
/// Braced `procedure` nodes have a real scope and bypass this. No scope is
/// pushed inside a function scope.
fn push_pre_node_scope<'t>(ctx: &ExtractCtx, walk: &mut Walk, node: Node<'t>, ancestors: &[Node<'t>], depth: u32) {
    if walk.has_func_scope() {
        return;
    }
    let label = if node.kind() == "tag_statement" {
        find_child_by_kind(node, "tag")
    } else {
        preceding_tag(node, ancestors)
    };
    if let Some(qn) = label.and_then(|l| compute_func_qn(ctx, walk, l)) {
        walk.push(ScopeKind::Func, depth, Some(qn));
    }
}

/// `find_class_method_call` (extract_unified.c:703): the `class_method_call`
/// of an expression, through `expression` and `expr_atom` wrappers.
fn find_class_method_call(root: Node) -> Option<Node> {
    if root.kind() == "class_method_call" {
        return Some(root);
    }
    for container in ["expression", "expr_atom"] {
        if let Some(inner) = find_child_by_kind(root, container) {
            if let Some(hit) = find_child_by_kind(inner, "class_method_call") {
                return Some(hit);
            }
            if let Some(hit) =
                find_child_by_kind(inner, "expr_atom").and_then(|i2| find_child_by_kind(i2, "class_method_call"))
            {
                return Some(hit);
            }
        }
    }
    find_child_by_kind(root, "class_method_call")
}

/// `handle_objectscript_type_map` (extract_unified.c:736): `Set var =
/// ##class(X).%New()` (or `%OpenId`, `%Open`) maps `var` to `X`; a class
/// `Property` or `Relationship` with a declared type maps `..Name` to it and
/// survives the method-scope reset. The cross-file return type table of
/// upstream is not ported, so another method name maps nothing.
fn type_map(ctx: &ExtractCtx, walk: &mut Walk, node: Node) {
    match node.kind() {
        "command_set" => {
            let mut c = node.walk();
            let args: Vec<Node> = node.named_children(&mut c).collect();
            for set_arg in args {
                if !matches!(set_arg.kind(), "set_argument" | "assignment") {
                    continue;
                }
                let (mut lhs, mut rhs) = (None, None);
                let mut c2 = set_arg.walk();
                for a in set_arg.named_children(&mut c2) {
                    match a.kind() {
                        "set_target" | "lvn" | "variable" | "glvn" => lhs = Some(a),
                        "expression" | "expr_atom" | "class_method_call" => rhs = Some(a),
                        _ => {}
                    }
                }
                let (Some(lhs), Some(rhs)) = (lhs, rhs) else { continue };
                let Some(call) = find_class_method_call(rhs) else {
                    continue;
                };
                let Some(method) = find_child_by_kind(call, "method_name")
                    .and_then(method_ident)
                    .map(|m| text(ctx, m))
                else {
                    continue;
                };
                let Some(cls) = find_child_by_kind(call, "class_ref")
                    .and_then(|r| find_child_by_kind(r, "class_name"))
                    .map(|n| text(ctx, n))
                    .filter(|n| !n.is_empty())
                else {
                    continue;
                };
                if !["%New", "%OpenId", "%Open"]
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(&method))
                {
                    continue;
                }
                let var_node = find_child_by_kind(lhs, "glvn").unwrap_or(lhs);
                let var_node = find_child_by_kind(var_node, "lvn").unwrap_or(var_node);
                let var = text(ctx, var_node);
                if !var.is_empty() {
                    walk.type_map.add(&var, &cls);
                }
            }
        }
        "property" | "relationship" => {
            let name =
                find_child_by_kind(node, "property_name").or_else(|| find_child_by_kind(node, "relationship_name"));
            let ty = find_child_by_kind(node, "return_type").and_then(|r| find_child_by_kind(r, "typename"));
            if let (Some(name), Some(ty)) = (name, ty) {
                let (pname, ptype) = (text(ctx, name), text(ctx, ty));
                if !pname.is_empty() && !ptype.is_empty() {
                    walk.type_map.add(&format!("..{pname}"), &ptype);
                    walk.type_map.set_class_base();
                }
            }
        }
        _ => {}
    }
}

/// The per-node work before the call handler: the flat routine scope (routine
/// only), then the type map update.
pub(super) fn pre_node<'t>(ctx: &ExtractCtx, walk: &mut Walk, node: Node<'t>, ancestors: &[Node<'t>], depth: u32) {
    if ctx.spec.name == "objectscript_routine" {
        push_pre_node_scope(ctx, walk, node, ancestors, depth);
    }
    type_map(ctx, walk, node);
}

/// `push_boundary_scopes` ObjectScript branches (extract_unified.c:2465, 2517):
/// entering a method resets the local variable types (class-level property
/// types stay) and seeds the declared parameter types; entering a class clears
/// the map. `class_scope` says whether the class node opens a scope.
pub(super) fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, class_scope: fn(&ExtractCtx, Node) -> bool) {
    if kind_in(node, ctx.spec.function_node_types) {
        if compute_func_qn(ctx, walk, node).is_none() {
            return;
        }
        walk.type_map.reset_to_class_base();
        let mdef = find_child_by_kind(node, "method_definition").unwrap_or(node);
        let Some(args) = find_child_by_kind(mdef, "arguments") else {
            return;
        };
        let mut c = args.walk();
        for arg in args.named_children(&mut c).filter(|a| a.kind() == "argument") {
            let (mut name, mut ty) = (None, None);
            let mut c2 = arg.walk();
            for p in arg.named_children(&mut c2) {
                match p.kind() {
                    "method_arg" => name = Some(p),
                    "return_type" => ty = find_child_by_kind(p, "typename"),
                    _ => {}
                }
            }
            if let (Some(name), Some(ty)) = (name, ty) {
                let lvn = find_child_by_kind(name, "expr_atom").unwrap_or(name);
                let (pname, ptype) = (text(ctx, lvn), text(ctx, ty));
                if !pname.is_empty() && !ptype.is_empty() {
                    walk.type_map.add(&pname, &ptype);
                }
            }
        }
    } else if kind_in(node, ctx.spec.class_node_types) && class_scope(ctx, node) {
        walk.type_map.clear();
    }
}
