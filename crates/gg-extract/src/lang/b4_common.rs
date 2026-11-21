//! Helpers that several batch B4 languages share (codebase-memory-mcp @
//! d4980ad7570b, MIT): the Go receiver promotion and the `type_spec` label.
//! The generic upstream defaults (keyword table, import parsers, pre-order
//! walks, string-path import pushers, variable-name fallback, typed fields)
//! live in the core (`helpers`, `imports`, `defs`).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;

/// `go_receiver_type_name` (extract_defs.c:5775): the `type_identifier` of the
/// first `parameter_declaration` of a receiver, through pointer and generic types.
/// The port also reads through parentheses (`(w (*T))`, `node-key-collisions`
/// D1; upstream stops there), so the bound is 8 steps, not 4.
fn go_receiver_type_name(recv: Node, src: &[u8]) -> Option<String> {
    let mut c = recv.walk();
    let decls: Vec<Node> = recv.children(&mut c).collect();
    for child in decls {
        if child.kind() != "parameter_declaration" {
            continue;
        }
        let Some(mut tn) = child.child_by_field_name("type") else {
            continue;
        };
        for _ in 0..8 {
            match tn.kind() {
                "type_identifier" => return Some(node_text(tn, src)),
                "pointer_type" | "generic_type" | "parenthesized_type" => {
                    let Some(inner) = tn.child_by_field_name("type").or_else(|| tn.named_child(0)) else {
                        break;
                    };
                    tn = inner;
                }
                _ => break,
            }
        }
    }
    None
}

/// `node-key-collisions` D1: the QN of a method with a receiver type name,
/// `<QN of the receiver type>.<name>`. `None` (no receiver, or a receiver
/// type the name helper does not read): the caller keeps `<scope>.<name>`.
/// The one source of the QN for the definition (`receiver_method`) and the
/// unified walk (`method_scope_qn`), so the two cannot drift.
fn go_method_qn(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let t = go_receiver_type_name(node.child_by_field_name("receiver")?, ctx.src).filter(|t| !t.is_empty())?;
    let name = node_text(crate::defs::resolve_func_name(ctx.spec, node)?, ctx.src);
    Some(format!("{}.{name}", ctx.fqn(Some(&t))))
}

/// The `receiver` branch of `extract_func_def` (extract_defs.c:6998): a function
/// with a receiver is a Method whose `parent_class` is the receiver type. Its
/// QN holds the receiver type (`go_method_qn`; upstream keeps `<scope>.<name>`).
pub(super) fn receiver_method(ctx: &ExtractCtx, node: Node, def: &mut crate::facts::Def) {
    if node.child_by_field_name("receiver").is_none() {
        return;
    }
    "Method".clone_into(&mut def.label);
    if let Some(qn) = go_method_qn(ctx, node) {
        def.parent = qn.rsplit_once('.').map(|(t, _)| t.to_owned());
        def.qn = qn;
    }
}

/// The `func_qn` hook of the Go and templ rows: the scope of a method is
/// `go_method_qn`, else the generic scope.
pub(super) fn method_scope_qn(
    ctx: &ExtractCtx,
    _walk: &crate::unified::Walk,
    node: Node,
) -> std::ops::ControlFlow<Option<String>> {
    match go_method_qn(ctx, node) {
        Some(qn) => std::ops::ControlFlow::Break(Some(qn)),
        None => std::ops::ControlFlow::Continue(()),
    }
}

/// `emit_class_def` (extract_defs.c:8189, not gated by language): a `type_spec` is
/// an Interface or a Struct by the kind of its `type`. Go and templ reach it.
pub(super) fn type_spec_label(_ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    if node.kind() == "type_spec"
        && let Some(inner) = node.child_by_field_name("type")
    {
        match inner.kind() {
            "interface_type" => return "Interface",
            "struct_type" => return "Struct",
            _ => {}
        }
    }
    label
}
