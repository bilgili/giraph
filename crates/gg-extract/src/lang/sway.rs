//! `sway` (batch B6): upstream row `CBM_LANG_SWAY` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/sway`.
//!
//! - Classes: an `impl_item` has no `name` field; the implemented type (the
//!   `type` field) names it (`extract_class_def` extract_defs.c:8063; the
//!   `Def` site only, as no scope walk has the branch).
//! - Labels: a `struct_item` is a `Struct`, an `abi_item` an `Interface`
//!   (`emit_class_def` extract_defs.c:8177).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `extract_class_def` Sway branch (extract_defs.c:8063).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site == ClassNameSite::Def && node.kind() == "impl_item" {
        return node.child_by_field_name("type");
    }
    None
}

/// `emit_class_def` Sway labels (extract_defs.c:8177).
fn class_label(_ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    match node.kind() {
        "struct_item" | "struct_declaration" => "Struct",
        "abi_item" => "Interface",
        _ => label,
    }
}

static HOOKS: LangHooks = LangHooks {
    class_name: Some(class_name),
    class_label: Some(class_label),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_sway)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::SWAY
};

crate::plugin::register_row!(PLUGIN, SPEC);
