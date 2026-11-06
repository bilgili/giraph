//! `toml` (batch B9): upstream row `CBM_LANG_TOML` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-toml-ng` 0.7.0 (MATCH).
//!
//! - Classes: a `table` or `table_array_element` is a Class named by its first
//!   `bare_key`, `dotted_key`, `quoted_key`, or `key` child
//!   (`extract_config_class_def`, extract_defs.c:7551, `find_toml_key_name`,
//!   extract_defs.c:7378). The QN is the module-level QN of the name.
//! - Variables: every `pair` whose parent is a `document`, `table`, or
//!   `table_array_element` (`extract_vars_config`, extract_defs.c:10144;
//!   `walk_variables_iter`, extract_defs.c:10700; helpers.c:1535, 1603).

use tree_sitter::Node;

use super::common::{first_child_text, walk_config_variables};
use crate::ExtractCtx;
use crate::defs::{push_simple_class_def, push_var_def};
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
    grammar: Some(|| tree_sitter_toml_ng::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::TOML
};

crate::plugin::register_row!(PLUGIN, SPEC);

const KEY_KINDS: &[&str] = &["bare_key", "dotted_key", "quoted_key", "key"];

/// `find_toml_key_name` (extract_defs.c:7378).
fn key_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    first_child_text(ctx, node, KEY_KINDS)
}

/// `extract_config_class_def` (extract_defs.c:7551).
fn class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    if !matches!(node.kind(), "table" | "table_array_element") {
        return Flow::Generic;
    }
    if let Some(name) = key_name(ctx, node) {
        push_simple_class_def(ctx, node, &name, "Class");
    }
    Flow::Handled
}

/// `module_parents_toml` (helpers.c:1535).
fn module_level(kind: &str) -> bool {
    matches!(kind, "document" | "table" | "table_array_element")
}

fn variables(ctx: &mut ExtractCtx, _first_def: usize) {
    walk_config_variables(ctx, module_level);
}

/// `extract_vars_config`, TOML case (extract_defs.c:10144).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(name) = key_name(ctx, node) {
        push_var_def(ctx, &name, node);
    }
}
