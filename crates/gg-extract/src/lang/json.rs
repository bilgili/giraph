//! `json` (batch B9): upstream row `CBM_LANG_JSON` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-json` 0.24.8 (MATCH).
//!
//! - Variables: every `pair` whose parent is a module-level node is a
//!   variable, named by its `key` field without the quotes
//!   (`extract_variables`, extract_defs.c:10654 → `walk_variables_iter`,
//!   extract_defs.c:10700; `extract_json_var`, extract_defs.c:10101). The module
//!   parents are the config list (helpers.c:1536, 1607).
//! - Not ported: the top-level `description` promoted onto the Module
//!   (extract_defs.c:10581, docstring, design D4) and the infra-binding scan
//!   (extract_unified.c:2070, dropped field).

use tree_sitter::Node;

use super::common::walk_config_variables;
use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    // The variable walk runs in `defs_done`, between the definitions walk and
    // where `extract_variables` would run (extract_defs.c:12790).
    defs_done: Some(variables),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_json::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::JSON
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `module_parents_config` (helpers.c:1536).
pub(super) fn module_level(kind: &str) -> bool {
    matches!(
        kind,
        "document" | "table" | "table_array_element" | "section" | "object" | "element" | "array"
    )
}

fn variables(ctx: &mut ExtractCtx, _first_def: usize) {
    walk_config_variables(ctx, module_level);
}

/// `extract_json_var` (extract_defs.c:10101): the key without one pair of quotes.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let Some(key) = node.child_by_field_name("key") else {
        return;
    };
    let raw = node_text(key, ctx.src);
    let name = if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        &raw[1..raw.len() - 1]
    } else {
        &raw
    };
    push_var_def(ctx, name, node);
}
