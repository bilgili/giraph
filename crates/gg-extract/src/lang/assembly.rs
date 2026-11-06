//! `assembly` (batch B7): upstream row `CBM_LANG_ASSEMBLY` (codebase-memory-mcp
//! @ d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/assembly`.
//!
//! - Function name: a GAS `label` has no `name` field; its name is the `ident`
//!   child (`cbm_resolve_func_name`, extract_defs.c:1206).
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable from a `label` (helpers.c:1651).

use crate::defs::func_name_node;
use crate::helpers::find_child_by_kind;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `cbm_resolve_func_name`, `CBM_LANG_ASSEMBLY` (extract_defs.c:1206).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        (node.kind() == "label")
            .then(|| find_child_by_kind(node, "ident"))
            .flatten()
    })
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_asm)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::ASSEMBLY
};

crate::plugin::register_row!(PLUGIN, SPEC);
