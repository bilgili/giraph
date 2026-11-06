//! Port of upstream `internal/cbm/extract_calls.c` (codebase-memory-mcp @
//! d4980ad7570b, MIT): call sites and their callee text.
//!
//! Kept: `handle_calls` primary-call path, `extract_callee_name` generic
//! resolution (constructor nodes, `function` / `name` / `method` fields, first
//! identifier child), the keyword filter, and the language hooks. Dropped:
//! call args, URL / topic / route extraction, loop and branch depth, call-site
//! spans, and the callable-reference descriptor (Java, Kotlin, PHP only).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::Call;
use crate::helpers::node_text;
use crate::spec::kind_in;
use crate::unified::Walk;

/// `unwrap_await_callee` (extract_calls.c:271).
fn unwrap_await(node: Node) -> Node {
    if node.kind() == "await_expression" {
        return node.named_child(0).unwrap_or(node);
    }
    node
}

/// `strip_generic_args` (extract_calls.c:199).
fn strip_generic_args(t: String) -> String {
    match t.find('<') {
        Some(i) => t[..i].to_owned(),
        None => t,
    }
}

/// `extract_constructor_callee` (extract_calls.c:221), field path.
fn constructor_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !matches!(
        node.kind(),
        "new_expression" | "object_creation_expression" | "instance_expression"
    ) {
        return None;
    }
    for f in ["constructor", "type", "name"] {
        if let Some(mut tn) = node.child_by_field_name(f) {
            if tn.kind() == "generic_type"
                && let Some(n) = tn.named_child(0)
            {
                tn = n;
            }
            let t = strip_generic_args(node_text(tn, ctx.src));
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// `extract_callee_from_fields` (extract_calls.c:279).
fn callee_from_fields(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if let Some(f) = node.child_by_field_name("function").map(unwrap_await) {
        if matches!(
            f.kind(),
            "identifier"
                | "simple_identifier"
                | "attribute"
                | "member_expression"
                | "field_expression"
                | "dot"
                | "function"
                | "dotted_identifier"
                | "member_access_expression"
                | "scoped_identifier"
                | "qualified_identifier"
                | "value_identifier"
                | "value_identifier_path"
        ) {
            return Some(node_text(f, ctx.src));
        }
        if f.kind() == "template_function"
            && let Some(n) = f.child_by_field_name("name")
        {
            return Some(node_text(n, ctx.src));
        }
        // R member call `module$fn()` (extract_calls.c:314, #219): an
        // `extract_operator` is `<lhs>.<rhs>`, else the right side alone.
        if f.kind() == "extract_operator"
            && let Some(rhs) = f.child_by_field_name("rhs")
        {
            let rt = node_text(rhs, ctx.src);
            if let Some(lhs) = f.child_by_field_name("lhs") {
                let lt = node_text(lhs, ctx.src);
                if !lt.is_empty() && !rt.is_empty() {
                    return Some(format!("{lt}.{rt}"));
                }
            }
            return Some(rt);
        }
    }
    if let Some(n) = node.child_by_field_name("name") {
        let name = node_text(n, ctx.src);
        if let Some(obj) = node.child_by_field_name("object") {
            let o = node_text(obj, ctx.src);
            if !o.is_empty() {
                return Some(format!("{o}.{name}"));
            }
        }
        return Some(name);
    }
    if let Some(m) = node.child_by_field_name("method") {
        let method = node_text(m, ctx.src);
        if let Some(recv) = node.child_by_field_name("receiver") {
            let r = node_text(recv, ctx.src);
            if !r.is_empty() {
                return Some(format!("{r}.{method}"));
            }
        }
        return Some(method);
    }
    None
}

/// `extract_callee_name` (extract_calls.c:2208), generic order.
fn extract_callee_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if let Some(c) = ctx.spec.hooks.callee_first.and_then(|h| h(ctx, node)) {
        return Some(c);
    }
    if let Some(c) = constructor_callee(ctx, node) {
        return Some(c);
    }
    if let Some(n) = callee_from_fields(ctx, node) {
        return Some(n);
    }
    if let Some(h) = ctx.spec.hooks.callee
        && let Some(n) = h(ctx, node)
    {
        return Some(n);
    }
    let first = node.child(0)?;
    (first.kind() == "identifier").then(|| node_text(first, ctx.src))
}

/// `primary_callee_name_is_allowed` (extract_calls.c:4312).
fn callee_allowed(ctx: &ExtractCtx, name: &str) -> bool {
    let h = ctx.spec.hooks;
    !name.is_empty() && (!h.keyword_table().contains(&name) || h.resolvable_builtins.contains(&name))
}

/// `handle_calls` (extract_calls.c:4421), primary-call path.
pub(crate) fn handle_calls(ctx: &mut ExtractCtx, walk: &Walk, node: Node, ancestors: &[Node]) {
    if let Some(h) = ctx.spec.hooks.node_calls {
        h(ctx, walk, node);
    }
    if let Some(h) = ctx.spec.hooks.call_reference
        && h(ctx, walk, node)
    {
        return;
    }
    if !kind_in(node, ctx.spec.call_node_types) {
        return;
    }
    if ctx.spec.hooks.call_skip.is_some_and(|h| h(ctx, node, ancestors)) {
        return;
    }
    let mut name = extract_callee_name(ctx, node);
    if let Some(h) = ctx.spec.hooks.callee_resolve {
        name = h(ctx, walk, node, name);
    }
    let Some(name) = name else {
        return;
    };
    if !callee_allowed(ctx, &name) {
        return;
    }
    let mut call = Call {
        callee_name: name,
        enclosing_func_qn: walk.enclosing_func_qn.clone(),
        is_method: false,
        callee_is_locally_bound: false,
        receiver_is_self_attribute: false,
    };
    if let Some(h) = ctx.spec.hooks.call {
        h(ctx, walk, node, &mut call);
    }
    let extra = ctx.spec.hooks.call_dispatch.and_then(|h| h(ctx, node, &call));
    ctx.facts.calls.push(call);
    ctx.facts.calls.extend(extra);
}
