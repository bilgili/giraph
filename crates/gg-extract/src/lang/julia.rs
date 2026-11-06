//! `julia` (batch B6): upstream row `CBM_LANG_JULIA` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/julia`.
//!
//! - Definitions: a `function_definition` is named by the first identifier
//!   under its first named children, and the short form `name(args) = body`
//!   (an `assignment` whose left side is a `call_expression`) by that call
//!   (`resolve_func_name_scripting` extract_defs.c:380, 387;
//!   `resolve_julia_func_name` extract_defs.c:277).
//! - Classes: a `struct_definition` or `abstract_definition` is named by its
//!   `type_head` (`extract_class_def` extract_defs.c:7952, 8092); the base of
//!   `Foo <: Bar` is the right side (`extract_julia_base_classes`
//!   extract_defs.c:4551, 4655).
//! - Calls: a call in the head of a definition is no call
//!   (`julia_call_is_definition_head` extract_calls.c:665, 750).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).
//! - Not ported: the value usages (`is_reference_node`, the `julia_function`
//!   occurrence rule extract_usages.c:473; design D4) and the process-spawn
//!   table (spawn_patterns.c:375; no spawn edges in v1).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{DESCENDANT_MAX_DEPTH, find_child_by_kind, find_descendant_by_kind, node_text};
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `TEMPLATE_DEPTH_LIMIT` (extract_defs.c:36).
const TEMPLATE_DEPTH_LIMIT: usize = 4;

/// `resolve_julia_func_name` (extract_defs.c:277): walk the first named
/// children to the first identifier.
fn resolve_name(node: Node) -> Option<Node> {
    let mut current = node;
    for _ in 0..TEMPLATE_DEPTH_LIMIT {
        let first = current.named_child(0)?;
        if matches!(first.kind(), "identifier" | "operator_identifier") {
            return Some(first);
        }
        current = first;
    }
    None
}

/// `cbm_resolve_func_name` for Julia (extract_defs.c:380, 387): the generic
/// name first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    match node.kind() {
        "function_definition" => resolve_name(node),
        // `name(args) = body`: a plain `x = 5` is no function.
        "assignment" => {
            let lhs = node.named_child(0)?;
            (lhs.kind() == "call_expression").then(|| resolve_name(lhs)).flatten()
        }
        _ => None,
    }
}

/// `extract_class_def` Julia branches (extract_defs.c:7952, 8092): the
/// `Def` site only; the scope walks read the `name` field alone.
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    let head = find_child_by_kind(node, "type_head")?;
    let inner = head.named_child(0).unwrap_or(head);
    let first = if inner.kind() == "binary_expression" && inner.named_child_count() > 0 {
        inner.named_child(0) // the left side of `<:`
    } else if inner.kind() == "identifier" {
        Some(inner)
    } else {
        find_child_by_kind(head, "identifier")
    };
    first.or_else(|| find_descendant_by_kind(head, "identifier", DESCENDANT_MAX_DEPTH))
}

/// `extract_julia_base_classes` (extract_defs.c:4551): the right side of a
/// `<:` in the `type_head`.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let Some(head) = find_child_by_kind(node, "type_head") else {
        return Vec::new();
    };
    let inner = head.named_child(0).unwrap_or(head);
    if inner.kind() != "binary_expression" || inner.named_child_count() < 2 {
        return Vec::new();
    }
    let base = inner
        .named_child(inner.named_child_count() - 1)
        .map(|b| node_text(b, ctx.src));
    base.filter(|b| !b.is_empty()).into_iter().collect()
}

/// `julia_call_is_definition_head` (extract_calls.c:665): the call sits in the
/// first named child of the nearest assignment or function definition.
fn call_skip<'t>(_: &ExtractCtx, node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if !matches!(node.kind(), "call_expression" | "broadcast_call_expression") {
        return false;
    }
    for parent in ancestors.iter().rev() {
        if matches!(
            parent.kind(),
            "assignment" | "function_definition" | "short_function_definition"
        ) {
            return parent
                .named_child(0)
                .is_some_and(|h| h.start_byte() <= node.start_byte() && h.end_byte() >= node.end_byte());
        }
    }
    false
}

static HOOKS: LangHooks = LangHooks {
    bases: Some(bases),
    func_name: Some(func_name),
    class_name: Some(class_name),
    call_skip: Some(call_skip),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_julia)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::JULIA
};

crate::plugin::register_row!(PLUGIN, SPEC);
