//! `ini` (batch B9): upstream row `CBM_LANG_INI` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-ini` 1.4.0 (NODE-COMPAT).
//!
//! - Classes: a `section` is a Class named by the inner `text` of its
//!   `section_name` child, else the child text (`extract_config_class_def`,
//!   extract_defs.c:7554, `find_ini_section_name`, extract_defs.c:7494). The QN
//!   is the module-level QN of the name.
//! - Variables: every `setting` whose parent is a module-level node, named by
//!   its `setting_name` or `name` child, else by its first child
//!   (`extract_ini_vars`, extract_defs.c:10059; `walk_variables_iter`,
//!   extract_defs.c:10700; helpers.c:1536, 1608).

use tree_sitter::Node;

use super::common::walk_config_variables;
use crate::ExtractCtx;
use crate::defs::{push_simple_class_def, push_var_def};
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{Flow, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    class_def: Some(class_def),
    vars: Some(vars),
    // The variable walk runs in `defs_done`, between the definitions walk and
    // where `extract_variables` would run (extract_defs.c:12790).
    defs_done: Some(variables),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_ini::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::INI
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `find_ini_section_name` (extract_defs.c:7494). The `section_name` node spans
/// the brackets and the newline; its `text` child holds the bare name.
fn section_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let sn = find_child_by_kind(node, "section_name")?;
    let inner = find_child_by_kind(sn, "text").unwrap_or(sn);
    Some(node_text(inner, ctx.src))
}

/// `extract_config_class_def` (extract_defs.c:7554).
fn class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "section" {
        return Flow::Generic;
    }
    if let Some(name) = section_name(ctx, node) {
        push_simple_class_def(ctx, node, &name, "Class");
    }
    Flow::Handled
}

fn variables(ctx: &mut ExtractCtx, _first_def: usize) {
    walk_config_variables(ctx, super::json::module_level);
}

/// `trim_whitespace` (extract_defs.c:10029): blanks and tabs at both ends.
fn trim_blanks(s: &str) -> &str {
    s.trim_matches([' ', '\t'])
}

/// `extract_ini_vars` (extract_defs.c:10059).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    let named = kids.iter().find(|k| matches!(k.kind(), "setting_name" | "name"));
    // With no name child, the first child of any kind names the setting.
    if let Some(n) = named.or(kids.first()) {
        let text = node_text(*n, ctx.src);
        push_var_def(ctx, trim_blanks(&text), node);
    }
}
