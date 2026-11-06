//! `cairo` (batch B6): upstream row `CBM_LANG_CAIRO` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/cairo`.
//!
//! - Definitions: `function_definition` and `function_signature` have no
//!   `name` field; the first `identifier` child names them
//!   (`cbm_resolve_func_name` extract_defs.c:808).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).

use tree_sitter::Node;

use crate::defs::func_name_node;
use crate::helpers::find_child_by_kind;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Cairo (extract_defs.c:808): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if matches!(node.kind(), "function_definition" | "function_signature") {
        return find_child_by_kind(node, "identifier");
    }
    None
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_cairo)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::CAIRO
};

crate::plugin::register_row!(PLUGIN, SPEC);
