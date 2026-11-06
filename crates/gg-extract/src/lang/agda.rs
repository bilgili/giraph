//! `agda` (batch B5): upstream row `CBM_LANG_AGDA` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-agda` 1.3.3.
//!
//! Agda has no fields. A definition is two `function` nodes: the type
//! signature, whose `lhs` has a `function_name` child that names it, and the
//! body clause, whose `lhs` has none.
//!
//! - Definitions: `cbm_resolve_func_name` (extract_defs.c:965) and the class
//!   names of `data` and `record` (extract_defs.c:7976).
//! - Scope: the body clause names the call scope from the head of its `lhs`
//!   (extract_unified.c:1056).
//! - Calls: an `expr` of two or more adjacent atoms is an application whose
//!   head is the first `qid`; an `expr` in a definition role is no call
//!   (`agda_expr_is_definition_role` extract_calls.c:757, 1644, 1414).
//! - Imports: the `default` import parser reads the root children of the
//!   row's import node types (`parse_spec_imports`, extract_imports.c:3995).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:184,
//!   the `function` occurrence rule extract_usages.c:476; design D4) and the
//!   callee descriptor (extract_calls.c:4179, 4249; dropped call site data).

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::helpers::{fqn_compute, node_text};
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Agda (extract_defs.c:965): the `function_name`
/// of the `lhs`; the body clause resolves to nothing.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = node.child_by_field_name("name") {
        return Some(n);
    }
    if node.kind() != "function" {
        return None;
    }
    find_child_by_kind(find_child_by_kind(node, "lhs")?, "function_name")
}

/// `extract_class_def` name fallback (extract_defs.c:7976).
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    if site != ClassNameSite::Def {
        return None;
    }
    match node.kind() {
        "data" => find_child_by_kind(node, "data_name"),
        "record" => find_child_by_kind(node, "record_name"),
        _ => None,
    }
}

/// `compute_func_qn` for Agda (extract_unified.c:1056): the call scope of a
/// body clause is named from the first leaf of its `lhs`.
fn func_qn(ctx: &ExtractCtx, _walk: &crate::unified::Walk, node: Node) -> ControlFlow<Option<String>> {
    if node.kind() != "function" {
        return ControlFlow::Continue(());
    }
    let Some(lhs) = find_child_by_kind(node, "lhs") else {
        return ControlFlow::Continue(());
    };
    let nm = find_child_by_kind(lhs, "function_name").unwrap_or_else(|| {
        let mut cur = lhs;
        for _ in 0..8 {
            match cur.named_child(0) {
                Some(c) => cur = c,
                None => break,
            }
        }
        cur
    });
    let name = node_text(nm, ctx.src);
    if name.is_empty() {
        return ControlFlow::Continue(());
    }
    ControlFlow::Break(Some(fqn_compute(ctx.qn, ctx.path, Some(&name))))
}

/// `agda_application_head_atom` (extract_calls.c:1414): the head atom of the
/// exact adjacency shape `expr(atom, atom, ...)`. An operator or type
/// expression has an anonymous operator token and is no application.
fn application_head_atom(node: Node) -> Option<Node> {
    if node.kind() != "expr" || node.named_child_count() < 2 || node.child_count() != node.named_child_count() {
        return None;
    }
    for i in 0..node.named_child_count() {
        if node.named_child(i)?.kind() != "atom" {
            return None;
        }
    }
    node.named_child(0)
}

/// `agda_head_qid` (extract_calls.c:1428).
fn head_qid(head: Node) -> Option<Node> {
    let mut current = head;
    for _ in 0..8 {
        if current.kind() == "qid" {
            return Some(current);
        }
        current = current.named_child(0)?;
    }
    None
}

/// `extract_agda_callee` (extract_calls.c:1442).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "expr" {
        return None;
    }
    let qid = head_qid(application_head_atom(node)?)?;
    Some(node_text(qid, ctx.src))
}

/// `agda_expr_is_definition_role` (extract_calls.c:689): an `expr` under a
/// binding or signature is a name or a type. A `function` line is a type
/// signature when it has a direct `:` token.
fn call_skip(_ctx: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    if node.kind() != "expr" {
        return false;
    }
    let mut cur = node.parent();
    while let Some(parent) = cur {
        match parent.kind() {
            "lhs" | "typed_binding" | "signature" | "type_signature" | "data_signature" | "record_signature" => {
                return true;
            }
            "function" => return super::common::children(parent).iter().any(|c| c.kind() == ":"),
            _ => {}
        }
        cur = parent.parent();
    }
    false
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    func_name: Some(func_name),
    class_name: Some(class_name),
    call_skip: Some(call_skip),
    func_qn: Some(func_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_agda::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::AGDA
};

crate::plugin::register_row!(PLUGIN, SPEC);
