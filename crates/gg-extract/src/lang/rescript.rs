//! `rescript` (batch B5): upstream row `CBM_LANG_RESCRIPT` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/rescript`.
//!
//! - Definitions: the `function` (arrow) node has no name; the name is the
//!   `pattern` of the enclosing `let_binding` (`cbm_resolve_func_name`
//!   extract_defs.c:861). A `type_declaration` is named by the `name` of its
//!   `type_binding` (`extract_class_def` extract_defs.c:8072). A
//!   `module_declaration` has no name branch.
//! - Imports: the `default` import parser reads the root children of the
//!   row's import node types (`parse_spec_imports`, extract_imports.c:3995).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:187,
//!   `rescript_binding_nodes` extract_usages.c:481; design D4).

use tree_sitter::Node;

use crate::helpers::find_child_by_kind;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `cbm_resolve_func_name` for ReScript (extract_defs.c:861).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = node.child_by_field_name("name") {
        return Some(n);
    }
    if node.kind() != "function" {
        return None;
    }
    let parent = node.parent().filter(|p| p.kind() == "let_binding")?;
    parent.child_by_field_name("pattern")
}

/// `extract_class_def` name fallback (extract_defs.c:8072).
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    if site != ClassNameSite::Def {
        return None;
    }
    let binding = find_child_by_kind(node, "type_binding")?;
    binding
        .child_by_field_name("name")
        .or_else(|| find_child_by_kind(binding, "type_identifier"))
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    class_name: Some(class_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_rescript)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::RESCRIPT
};

crate::plugin::register_row!(PLUGIN, SPEC);
