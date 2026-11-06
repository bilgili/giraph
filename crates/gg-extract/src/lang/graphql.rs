//! `graphql` (batch B9): upstream row `CBM_LANG_GRAPHQL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-graphql` 0.2.0 (NODE-COMPAT: the grammar has no fields, so
//! every name is a child kind).
//!
//! - Class name: the plain `name` child (`extract_class_def`,
//!   extract_defs.c:7985). The wrapper `type_definition` has no `name` child;
//!   its `*_type_definition` child names the class.
//! - Class body: the `fields_definition` child (`find_class_body`,
//!   extract_defs.c:8498).
//! - Fields: one `Field` def per `field_definition` of the body, named by the
//!   `name` field or child, typed by the `type` field (`extract_schema_field`,
//!   extract_defs.c:10999).

use tree_sitter::Node;

use super::common::{def_site_child, schema_members};
use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::spec::{ClassNameSite, Flow, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    class_name: Some(class_name),
    class_body_node: Some(class_body_node),
    members: Some(members),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_graphql::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::GRAPHQL
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:7985.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    def_site_child(node, site, &["name"])
}

/// extract_defs.c:8498.
fn class_body_node(node: Node) -> Option<Node> {
    find_child_by_kind(node, "fields_definition")
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    schema_members(
        ctx,
        class,
        class_qn,
        |f| f.child_by_field_name("name").or_else(|| find_child_by_kind(f, "name")),
        |f| f.child_by_field_name("type"),
    )
}
