//! `properties` (batch B9): upstream row `CBM_LANG_PROPERTIES` and its branch
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-properties` 0.3.0 (NODE-COMPAT).
//!
//! - Variables: a `property` is a variable named by its `key` child
//!   (`extract_var_names`, extract_defs.c:10350). The root `file` is the module
//!   parent (helpers.c:1634), so the generic variable loop applies.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_properties::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::PROPERTIES
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:10350.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if node.kind() != "property" {
        return;
    }
    if let Some(key) = find_child_by_kind(node, "key") {
        let name = node_text(key, ctx.src);
        push_var_def(ctx, &name, node);
    }
}
