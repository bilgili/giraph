//! `odin` (batch B4): upstream row `CBM_LANG_ODIN` plus every `case CBM_LANG_ODIN`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/odin`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the `identifier` child as procedure
//! name (extract_defs.c:808) and as declaration name (extract_defs.c:8056), the
//! default variable fallback (extract_defs.c:10379), and the spec-driven imports
//! (extract_imports.c:3995, the default branch).

use tree_sitter::Node;

use crate::helpers::find_child_by_kind;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    func_name: Some(func_name),
    method_name: Some(func_name),
    class_name: Some(class_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_odin)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::ODIN
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `cbm_resolve_func_name` (extract_defs.c:808): the def node has no `name` field;
/// the name is a plain `identifier` child.
fn func_name(node: Node) -> Option<Node> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    matches!(
        node.kind(),
        "function_definition" | "function_signature" | "function_declaration" | "procedure_declaration"
    )
    .then(|| find_child_by_kind(node, "identifier"))
    .flatten()
}

/// `extract_class_def` (extract_defs.c:8056): `struct_declaration > identifier`.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    if site != ClassNameSite::Def {
        return None;
    }
    find_child_by_kind(node, "identifier")
}
