//! `cfml` (batch B10): upstream row `CBM_LANG_CFML` with its special cases as
//! `LangHooks`. Grammar: crate `tree-sitter-cfml` 0.26.30.
//!
//! - `extract_cfml_function_tag` (extract_defs.c:12521, 12063): `def`.
//! - `compute_cfml_func_qn` (extract_unified.c:978, 625): `func_qn`.
//! - `parse_embedded_imports` (extract_imports.c:3989): `import`. The
//!   `<cfscript>` bodies are parsed again with the CFScript grammar by the
//!   shared embedded walker (`crate::embedded`, row `embedded` data).
//!
//! Not ported:
//! - extract_usages.c:195, 902 (`property_identifier` value usages, tag
//!   attribute lexical bindings): D4, value usages.

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::{DefWalk, new_def};
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{Flow, LangHooks, LangSpec};
use crate::unified::Walk;

/// The `name` attribute of a `cf_function_tag` (`<cffunction name="foo">`): the
/// first `cf_attribute` child whose `cf_attribute_name` equals `name` without
/// case, read from the quoted value (`attribute_value` inside), else the plain
/// value. An attribute without a value is skipped; an empty value ends the
/// search (extract_defs.c:12063, extract_unified.c:625).
fn tag_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut c = node.walk();
    let kids: Vec<Node> = node.named_children(&mut c).collect();
    for ch in kids {
        if ch.kind() != "cf_attribute" {
            continue;
        }
        let Some(an) = find_child_by_kind(ch, "cf_attribute_name") else {
            continue;
        };
        if !node_text(an, ctx.src).eq_ignore_ascii_case("name") {
            continue;
        }
        let Some(val) = find_child_by_kind(ch, "quoted_cf_attribute_value")
            .or_else(|| find_child_by_kind(ch, "cf_attribute_value"))
        else {
            continue;
        };
        let inner = find_child_by_kind(val, "attribute_value").unwrap_or(val);
        return Some(node_text(inner, ctx.src));
    }
    None
}

/// `walk_defs` branch (extract_defs.c:12521): a `cf_function_tag` has its name
/// in an attribute, not in a `name` field. It emits an exported Function with a
/// module-level QN, then descends so nested tags are still found; the generic
/// function path must not also run on it.
fn def<'t>(ctx: &mut ExtractCtx<'t>, walk: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "cf_function_tag" {
        return Flow::Generic;
    }
    if let Some(name) = tag_name(ctx, node).filter(|n| !n.is_empty()) {
        let qn = ctx.fqn(Some(&name));
        let mut d = new_def(ctx, node, "Function", &name, qn);
        d.exported = true;
        ctx.facts.defs.push(d);
    }
    let enclosing = ctx.enclosing_class_qn.clone();
    walk.push_children_reverse(node, &enclosing);
    Flow::Handled
}

/// `compute_func_qn` CFML branch (extract_unified.c:978): the call scope of a
/// `cf_function_tag` is its attribute name at module level, so the in-body call
/// sources to the Function and not to the Module. Other CFML function nodes
/// (CFScript `function_declaration`) take the generic path.
fn func_qn(ctx: &ExtractCtx, _walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    if node.kind() != "cf_function_tag" {
        return ControlFlow::Continue(());
    }
    ControlFlow::Break(tag_name(ctx, node).filter(|n| !n.is_empty()).map(|n| ctx.fqn(Some(&n))))
}

static HOOKS: LangHooks = LangHooks {
    def: Some(def),
    func_qn: Some(func_qn),
    import: Some(crate::embedded::parse_embedded_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_cfml::LANGUAGE_CFML.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3); 3: the
    // `<cfscript>` bodies are extracted.
    version: 3,
    ..crate::rows::CFML
};

crate::plugin::register_row!(PLUGIN, SPEC);
