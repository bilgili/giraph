//! `scss` (batch B8): upstream row `CBM_LANG_SCSS` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/scss`.
//!
//! - Definitions: a `function_statement` or `mixin_statement` has no `name`
//!   field; the name is a `name` child (extract_defs.c:1013). The scope of a
//!   mixin or function in the unified walk uses the same name
//!   (extract_unified.c:1084).
//! - Variables: `extract_scss_var` (extract_defs.c:10316, 10119).
//! - Imports: `parse_css_imports` (extract_imports.c:3847, 3028).
//! - Calls: `@include foo;` names `foo` (its `identifier` child), and a
//!   `call_expression` names its `function_name` child
//!   (`extract_scss_callee` extract_calls.c:1544, 1060).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:134,
//!   the parameter binding extract_usages.c:870; design D4) and the `@include`
//!   import-context rule of the usage pass (extract_unified.c:2206).

use tree_sitter::Node;

use super::b8_common::{function_name_callee, parse_css_imports};
use crate::ExtractCtx;
use crate::defs::{func_name_node, push_var_def};
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` branch (extract_defs.c:1013).
fn func_name(node: Node) -> Option<Node> {
    func_name_node(node).or_else(|| {
        matches!(node.kind(), "function_statement" | "mixin_statement")
            .then(|| find_child_by_kind(node, "name"))
            .flatten()
    })
}

/// `extract_scss_callee` (extract_calls.c:1060): the `identifier` child of an
/// `include_statement`, else the `function_name` of a `call_expression`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() == "include_statement" {
        return find_child_by_kind(node, "identifier").map(|id| node_text(id, ctx.src));
    }
    function_name_callee(ctx, node)
}

/// `extract_scss_var` (extract_defs.c:10119): the `property` field, the `name`
/// field, then a `property_name` or `variable_name` child.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let prop = node
        .child_by_field_name("property")
        .or_else(|| node.child_by_field_name("name"))
        .or_else(|| find_child_by_kind(node, "property_name"))
        .or_else(|| find_child_by_kind(node, "variable_name"));
    if let Some(p) = prop {
        let name = node_text(p, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_css_imports),
    callee: Some(callee),
    func_name: Some(func_name),
    vars: Some(vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_scss)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::SCSS
};

crate::plugin::register_row!(PLUGIN, SPEC);
