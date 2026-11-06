//! `gotemplate` (batch B4): upstream row `CBM_LANG_GOTEMPLATE` plus every
//! `case CBM_LANG_GOTEMPLATE` branch that feeds a retained field
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/gotemplate`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): `extract_gotemplate_define`
//! (extract_defs.c:12110, 12533), its scope QN (extract_unified.c:666, 984), and
//! `gotemplate_callee` (extract_calls.c:2351, 2234).

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::{DefWalk, new_def};
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::spec::{Flow, LangHooks, LangSpec};
use crate::unified::Walk;

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    def: Some(def),
    callee_first: Some(callee_first),
    func_qn: Some(scope_func_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_gotmpl)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::GOTEMPLATE
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// The name of a `define_action`: its `interpreted_string_literal` child without
/// the surrounding quote or backtick (extract_defs.c:12110).
fn define_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let s = find_child_by_kind(node, "interpreted_string_literal")?;
    let raw = node_text(s, ctx.src);
    let b = raw.as_bytes();
    // The C code cuts the first and the last byte; a lossy decode keeps a cut inside a character safe.
    let name = if b.len() >= 2 && (b[0] == b'"' || b[0] == b'`') {
        String::from_utf8_lossy(&b[1..b.len() - 1]).into_owned()
    } else {
        raw
    };
    (!name.is_empty()).then_some(name)
}

/// `walk_defs` branch (extract_defs.c:12533): a `define_action` is a Function
/// named by its string; the walk descends into its children.
fn def<'t>(ctx: &mut ExtractCtx<'t>, walk: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "define_action" {
        return Flow::Generic;
    }
    if let Some(name) = define_name(ctx, node) {
        let qn = ctx.fqn(Some(&name));
        let mut def = new_def(ctx, node, "Function", &name, qn);
        def.exported = true;
        ctx.facts.defs.push(def);
    }
    let enclosing = ctx.enclosing_class_qn.clone();
    walk.push_children_reverse(node, &enclosing);
    Flow::Handled
}

/// `compute_gotemplate_func_qn` (extract_unified.c:666).
fn scope_func_qn(ctx: &ExtractCtx, _walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    if node.kind() != "define_action" {
        return ControlFlow::Break(None);
    }
    ControlFlow::Break(define_name(ctx, node).map(|n| ctx.fqn(Some(&n))))
}

/// `strip_and_validate_string_arg` (extract_calls.c:2316): one pair of quotes off,
/// 1 to 511 bytes, no control byte except tab.
fn validated_string(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let b = text.as_bytes();
    let inner = if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') {
        &b[1..b.len() - 1]
    } else {
        b
    };
    if inner.is_empty() || inner.len() >= 512 || inner.iter().any(|&c| c < 0x20 && c != b'\t') {
        return None;
    }
    Some(String::from_utf8_lossy(inner).into_owned())
}

fn string_child(ctx: &ExtractCtx, parent: Node) -> Option<String> {
    let s = find_child_by_kind(parent, "interpreted_string_literal")?;
    validated_string(&node_text(s, ctx.src))
}

/// `gotemplate_callee` (extract_calls.c:2351): `{{ template "x" . }}` and
/// `{{ include "x" . }}` call the named template.
fn callee_first(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "template_action" => string_child(ctx, node),
        "function_call" => {
            let f = find_child_by_kind(node, "identifier")?;
            if !matches!(node_text(f, ctx.src).as_str(), "include" | "template" | "tpl") {
                return None;
            }
            let args = node
                .child_by_field_name("arguments")
                .or_else(|| find_child_by_kind(node, "argument_list"))?;
            string_child(ctx, args)
        }
        _ => None,
    }
}
