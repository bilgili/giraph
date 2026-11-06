//! `elixir` (batch B4): upstream row `CBM_LANG_ELIXIR` plus every
//! `case CBM_LANG_ELIXIR` branch that feeds a retained field
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-elixir`
//! 0.3.5.
//!
//! Ported (see `PORTING.md`, "Batch B4"): `extract_elixir_call` with its
//! `defmodule`, `def`, `defp`, `defmacro`, `if`, and `unless` handling
//! (extract_defs.c:9096-9230, 12506), the call that is a definition role
//! (extract_calls.c:721-760), the operator and target callee
//! (extract_calls.c:481-505), the def scope QN (extract_unified.c:586, 1000), the
//! default variable fallback (extract_defs.c:10379), and the imports of the
//! root `call` nodes (extract_imports.c:3824).

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::{DefWalk, new_def};
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::imports::parse_generic_imports;
use crate::spec::{Flow, LangHooks, LangSpec};
use crate::unified::Walk;

pub(super) static HOOKS: LangHooks = LangHooks {
    def: Some(def),
    call_skip: Some(not_call),
    callee: Some(callee),
    func_qn: Some(scope_func_qn),
    import: Some(|ctx| parse_generic_imports(ctx, "call")),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_elixir::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::ELIXIR
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `elixir_call_args` (extract_defs.c:9096) and `elixir_call_arguments`
/// (extract_calls.c:708): tree-sitter-elixir gives the arguments no field name
/// on every call, so the second child stands in.
fn call_args(node: Node) -> Option<Node> {
    node.child_by_field_name("arguments")
        .or_else(|| if node.child_count() > 1 { node.child(1) } else { None })
}

/// `walk_defs` branch (extract_defs.c:12506): a `call` is read by
/// `extract_elixir_call`, which walks the module bodies itself.
fn def<'t>(ctx: &mut ExtractCtx<'t>, _walk: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "call" {
        return Flow::Generic;
    }
    extract_elixir_call(ctx, node);
    Flow::Handled
}

/// `extract_elixir_call` (extract_defs.c:9171): an explicit stack over the
/// `defmodule`, `def`, `defp`, `defmacro`, and compile-time `if` and `unless`
/// calls.
fn extract_elixir_call<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        let Some(callee) = cur.child(0) else {
            continue;
        };
        let macro_name = node_text(callee, ctx.src);
        match macro_name.as_str() {
            "def" | "defp" | "defmacro" => extract_elixir_func_def(ctx, cur, &macro_name),
            "if" | "unless" => {
                // The do and the else branch hold variants of the same definitions;
                // the grammar nests the else_block inside the do_block.
                let mut branch = find_child_by_kind(cur, "do_block");
                for _ in 0..2 {
                    let Some(b) = branch else { break };
                    push_call_children(b, &mut stack);
                    branch = find_child_by_kind(b, "else_block");
                }
            }
            "defmodule" => {
                if let Some(do_block) = emit_elixir_module_class(ctx, cur) {
                    push_call_children(do_block, &mut stack);
                }
            }
            _ => {}
        }
    }
}

/// The `call` children of a block, pushed so the first pops first.
fn push_call_children<'t>(block: Node<'t>, stack: &mut Vec<Node<'t>>) {
    let mut c = block.walk();
    let kids: Vec<Node<'t>> = block.children(&mut c).collect();
    stack.extend(kids.into_iter().rev().filter(|k| k.kind() == "call"));
}

/// `extract_elixir_func_def` (extract_defs.c:9105): the head is a `call` (the
/// name is its target) or a bare `identifier`.
fn extract_elixir_func_def(ctx: &mut ExtractCtx, node: Node, macro_name: &str) {
    let Some(first_arg) = call_args(node).and_then(|a| a.child(0)) else {
        return;
    };
    let name = match first_arg.kind() {
        "call" => first_arg.child(0).map(|n| node_text(n, ctx.src)),
        "identifier" => Some(node_text(first_arg, ctx.src)),
        _ => None,
    };
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        return;
    };
    let qn = ctx.fqn(Some(&name));
    let mut def = new_def(ctx, node, "Function", &name, qn);
    def.exported = macro_name == "def" || macro_name == "defmacro";
    ctx.facts.defs.push(def);
}

/// `emit_elixir_module_class` (extract_defs.c:9141): the `defmodule` Class def;
/// returns its `do_block`.
fn emit_elixir_module_class<'t>(ctx: &mut ExtractCtx<'t>, cur: Node<'t>) -> Option<Node<'t>> {
    let name_node = call_args(cur)?.child(0)?;
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return None;
    }
    let qn = ctx.fqn(Some(&name));
    let mut def = new_def(ctx, cur, "Class", &name, qn);
    def.exported = true;
    ctx.facts.defs.push(def);
    find_child_by_kind(cur, "do_block")
}

fn head_in(ctx: &ExtractCtx, call: Node, heads: &[&str]) -> bool {
    call.child(0)
        .is_some_and(|h| heads.contains(&node_text(h, ctx.src).as_str()))
}

/// `call_node_is_definition_container` Elixir case (extract_calls.c:721): a
/// `defmodule`, `def`, `defp`, or `defmacro` call, or the head signature of one,
/// names a definition and is no invocation.
fn not_call(ctx: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    if node.kind() != "call" {
        return false;
    }
    if head_in(ctx, node, &["def", "defp", "defmacro", "defmodule"]) {
        return true;
    }
    let mut cur = node.parent();
    while let Some(p) = cur {
        if p.kind() == "call" && head_in(ctx, p, &["def", "defp", "defmacro"]) {
            let Some(args) = call_args(p) else {
                return false;
            };
            return args.named_child(0).unwrap_or(args) == node;
        }
        cur = p.parent();
    }
    false
}

/// `extract_scripting_callee` Elixir cases (extract_calls.c:481-505): a binary
/// operator is named by its operator unless it binds; a call by its identifier or
/// dotted target.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "binary_operator" => {
            let op = node_text(node.child_by_field_name("operator")?, ctx.src);
            (!matches!(op.as_str(), "=" | "<-" | "->" | "\\\\" | "::" | "when")).then_some(op)
        }
        "call" => {
            let first = node.child(0)?;
            matches!(first.kind(), "identifier" | "dot").then(|| node_text(first, ctx.src))
        }
        _ => None,
    }
}

/// `compute_elixir_func_qn` (extract_unified.c:586): only a `def`, `defp`, or
/// `defmacro` call opens a function scope, named as `extract_elixir_func_def`
/// names it. The language decides for every function node.
fn scope_func_qn(ctx: &ExtractCtx, _walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    ControlFlow::Break(elixir_func_qn(ctx, node))
}

fn elixir_func_qn(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let macro_name = node_text(node.child(0)?, ctx.src);
    if !matches!(macro_name.as_str(), "def" | "defp" | "defmacro") {
        return None;
    }
    let args = call_args(node).filter(|a| a.child_count() > 0)?;
    let first_arg = args.child(0)?;
    let name = match first_arg.kind() {
        "call" => first_arg.child(0).map(|n| node_text(n, ctx.src)),
        "identifier" => Some(node_text(first_arg, ctx.src)),
        _ => None,
    };
    name.filter(|n| !n.is_empty()).map(|n| ctx.fqn(Some(&n)))
}
