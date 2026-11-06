//! `wolfram` (batch B6): upstream row `CBM_LANG_WOLFRAM` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/wolfram`.
//!
//! - Definitions: a set node (`set_delayed_top`, `set_top`, `set_delayed`,
//!   `set`) is named by the head of its left `apply`, or by a left symbol
//!   (`resolve_wolfram_func_name` extract_defs.c:481, 528). The walk descends
//!   into the definition (extract_defs.c:12617).
//! - Scopes: the call scope QN is the module QN of the head symbol
//!   (`compute_wolfram_func_qn` extract_unified.c:456, 945).
//! - Calls: an `apply` is named by its head symbol, and the left side of a
//!   set node is no call (`extract_wolfram_callee` extract_calls.c:407,
//!   1608).
//! - Imports: `<< "file"` and `Needs["Package`"]` anywhere in the tree
//!   (`parse_wolfram_imports` extract_imports.c:1945, 3871).
//! - Not ported: the value usages (`is_reference_node`, the `wolfram_set`
//!   occurrence rule extract_usages.c:173, 474; design D4), the
//!   enclosing-function table (helpers.c:928, 1380; it gates test
//!   definitions).

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::walk_all;
use crate::helpers::{node_text, path_last};
use crate::imports::{push_import_as, strip_quotes};
use crate::spec::{LangHooks, LangSpec};
use crate::unified::Walk;

fn is_set(kind: &str) -> bool {
    matches!(kind, "set_delayed_top" | "set_top" | "set_delayed" | "set")
}

/// `resolve_wolfram_func_name` (extract_defs.c:481), after the generic name
/// (extract_defs.c:528).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if !is_set(node.kind()) {
        return None;
    }
    let lhs = node.named_child(0)?;
    match lhs.kind() {
        "apply" => {
            let head = lhs.named_child(0)?;
            matches!(head.kind(), "user_symbol" | "builtin_symbol").then_some(head)
        }
        "user_symbol" | "builtin_symbol" => Some(lhs),
        _ => None,
    }
}

/// `compute_wolfram_func_qn` (extract_unified.c:456): a user symbol heading
/// the left `apply`; no other scope. The branch always ends the search.
fn func_qn(ctx: &ExtractCtx, _walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    if !is_set(node.kind()) {
        return ControlFlow::Break(None);
    }
    let name = node
        .named_child(0)
        .filter(|lhs| lhs.kind() == "apply")
        .and_then(|lhs| lhs.named_child(0))
        .filter(|head| head.kind() == "user_symbol")
        .map(|head| node_text(head, ctx.src))
        .filter(|n| !n.is_empty());
    ControlFlow::Break(name.map(|n| ctx.fqn(Some(&n))))
}

/// `extract_wolfram_callee` (extract_calls.c:407): the head symbol of an
/// `apply`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "apply" {
        return None;
    }
    let head = node.named_child(0)?;
    matches!(head.kind(), "user_symbol" | "builtin_symbol").then(|| node_text(head, ctx.src))
}

/// `extract_wolfram_callee` (extract_calls.c:408): the `apply` that is the
/// left side of a set node defines; it is no call. The ancestors come from the
/// walk.
fn call_skip<'t>(_: &ExtractCtx, node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    node.kind() == "apply"
        && ancestors
            .last()
            .is_some_and(|p| is_set(p.kind()) && p.named_child(0) == Some(node))
}

/// `parse_wolfram_imports` (extract_imports.c:1945): `get_top` and `Needs`.
fn parse_imports(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    let mut found: Vec<String> = Vec::new();
    walk_all(ctx.root, |node| {
        match node.kind() {
            // `process_wolfram_get_top` (extract_imports.c:1885).
            "get_top" => {
                let mut c = node.walk();
                let first = node
                    .named_children(&mut c)
                    .find(|k| matches!(k.kind(), "string" | "user_symbol"));
                if let Some(k) = first {
                    found.push(node_text(k, src));
                }
            }
            // `process_wolfram_needs` (extract_imports.c:1909).
            "apply" if node.named_child_count() >= 2 => {
                let head = node.named_child(0).expect("two named children");
                if head.kind() == "builtin_symbol" && node_text(head, src) == "Needs" {
                    found.push(node_text(node.named_child(1).expect("two named children"), src));
                }
            }
            _ => {}
        }
        false
    });
    for text in found {
        if !text.is_empty() {
            let path = strip_quotes(&text).to_owned();
            push_import_as(ctx, path_last(&path), path);
        }
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    callee: Some(callee),
    descend_func: true,
    func_name: Some(func_name),
    func_qn: Some(func_qn),
    call_skip: Some(call_skip),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_wolfram)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::WOLFRAM
};

crate::plugin::register_row!(PLUGIN, SPEC);
