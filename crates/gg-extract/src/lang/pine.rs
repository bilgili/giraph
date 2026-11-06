//! `pine` (batch B10): upstream row `CBM_LANG_PINE` with its special case as a
//! `LangHook`. Grammar: vendored `third_party/grammars/pine`.
//!
//! - `cbm_resolve_func_name` (extract_defs.c:1079): `func_name`.
//!
//! Not ported (D4, value usages): extract_usages.c:498.

use tree_sitter::Node;

use crate::defs::func_name_node;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` Pine branch (extract_defs.c:1079): a
/// `function_declaration_statement` carries its name on the `function` field,
/// or on the `method` field for the method form, not on `name`.
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        if node.kind() != "function_declaration_statement" {
            return None;
        }
        node.child_by_field_name("function")
            .or_else(|| node.child_by_field_name("method"))
    })
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_pine)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::PINE
};

crate::plugin::register_row!(PLUGIN, SPEC);
