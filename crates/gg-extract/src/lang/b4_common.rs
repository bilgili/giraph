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
        for _ in 0..4 {
            match tn.kind() {
                "type_identifier" => return Some(node_text(tn, src)),
                "pointer_type" | "generic_type" => {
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

/// The `receiver` branch of `extract_func_def` (extract_defs.c:6998): a function
/// with a receiver is a Method whose `parent_class` is the receiver type.
pub(super) fn receiver_method(ctx: &ExtractCtx, node: Node, def: &mut crate::facts::Def) {
    let Some(recv) = node.child_by_field_name("receiver") else {
        return;
    };
    "Method".clone_into(&mut def.label);
    if let Some(t) = go_receiver_type_name(recv, ctx.src).filter(|t| !t.is_empty()) {
        def.parent = Some(ctx.fqn(Some(&t)));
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
