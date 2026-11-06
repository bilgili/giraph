//! `lua` (batch B3): upstream row `CBM_LANG_LUA` (lang_specs.c) and its
//! `case CBM_LANG_LUA` branches (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: crate `tree-sitter-lua` 0.5.0.
//!
//! Ported: the name of a function value bound by assignment
//! (`resolve_lua_func_name`, extract_defs.c:365), the variable branch
//! (extract_defs.c:9823), `parse_lua_imports` (extract_imports.c:1522), and the
//! generic keyword table (helpers.c:305).
//! Dropped with D4: the `inside_import` boundary (extract_unified.c:2183,
//! ordinary usages only) and the module-level and function-kind tables
//! (helpers.c:900, helpers.c:1665).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::imports::push_import;
use crate::spec::{LangHooks, LangSpec};

/// `resolve_lua_func_name` (extract_defs.c:248, called at 365): an anonymous
/// `function_definition` is named by the first variable of the assignment it
/// is the value of.
fn func_name(node: Node) -> Option<Node> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "function_definition" {
        return None;
    }
    let mut parent = node.parent()?;
    if parent.kind() == "expression_list" {
        parent = parent.parent()?;
    }
    if parent.kind() != "assignment_statement" {
        return None;
    }
    let vars = parent
        .child_by_field_name("variables")
        .or_else(|| find_child_by_kind(parent, "variable_list"))?;
    vars.child(0)
}

/// `extract_lua_vars` (extract_defs.c:9823): the first variable of each
/// assignment of a declaration, unless the assigned value is a function.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut c = node.walk();
    let assignments: Vec<Node> = node
        .named_children(&mut c)
        .filter(|k| k.kind() == "assignment_statement")
        .collect();
    for child in assignments {
        if let Some(list) = find_child_by_kind(child, "expression_list")
            && list.named_child(0).is_some_and(|v| v.kind() == "function_definition")
        {
            continue;
        }
        let vars = child
            .child_by_field_name("variables")
            .or_else(|| find_child_by_kind(child, "variable_list"));
        if let Some(first) = vars.and_then(|v| v.named_child(0)) {
            let name = node_text(first, ctx.src);
            push_var_def(ctx, &name, node);
        }
    }
}

/// `parse_lua_imports` (extract_imports.c:1522): a text scan of each child of
/// the root that mentions `require`. The module is the first quoted string
/// after the first `(` (else the first quote) that follows `require`.
fn parse_imports(ctx: &mut ExtractCtx) {
    let mut c = ctx.root.walk();
    let kids: Vec<Node> = ctx.root.children(&mut c).collect();
    for node in kids {
        let text = node_text(node, ctx.src);
        let Some(req) = text.find("require") else { continue };
        let rest = &text[req..];
        let Some(open) = rest.find('(').or_else(|| rest.find('"')).or_else(|| rest.find('\'')) else {
            continue;
        };
        let after = &rest[open..];
        let start = match (after.find('"'), after.find('\'')) {
            (None, None) => continue,
            (Some(q1), Some(q2)) => q1.min(q2),
            (Some(q), None) | (None, Some(q)) => q,
        };
        let delim = after.as_bytes()[start] as char;
        let body = &after[start + 1..];
        let Some(end) = body.find(delim) else { continue };
        push_import(ctx, body[..end].to_owned());
    }
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    import: Some(parse_imports),
    func_name: Some(func_name),
    method_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_lua::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B3 (D3)
    ..crate::rows::LUA
};

crate::plugin::register_row!(PLUGIN, SPEC);
