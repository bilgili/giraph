//! `bicep` (batch B7): upstream row `CBM_LANG_BICEP` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-bicep` 1.1.0.
//!
//! - Class name: `resource_declaration`, `module_declaration`, and
//!   `type_declaration` have no `name` field; the name is the `identifier`
//!   child (`extract_class_def`, extract_defs.c:8057). Only the class def
//!   asks; the scope QN does not (`compute_class_qn`, extract_defs.c:11885).
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).

use crate::helpers::find_child_by_kind;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};
use tree_sitter::Node;

/// `extract_class_def`, `CBM_LANG_BICEP` (extract_defs.c:8057).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    (site == ClassNameSite::Def)
        .then(|| find_child_by_kind(node, "identifier"))
        .flatten()
}

static HOOKS: LangHooks = LangHooks {
    class_name: Some(class_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_bicep::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::BICEP
};

crate::plugin::register_row!(PLUGIN, SPEC);
