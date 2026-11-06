//! `prisma` (batch B9): upstream row `CBM_LANG_PRISMA` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-prisma-io` 1.6.0 (MATCH).
//!
//! - Class name: the `identifier` child (`extract_class_def`,
//!   extract_defs.c:7988).
//! - Class body: the `statement_block` child (`find_class_body`,
//!   extract_defs.c:8507).
//! - Fields: one `Field` def per `column_declaration` of the body, named by its
//!   `identifier` child, typed by its `column_type` child
//!   (`extract_schema_field`, extract_defs.c:11005).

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
    grammar: Some(|| tree_sitter_prisma_io::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::PRISMA
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:7988.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    def_site_child(node, site, &["identifier"])
}

/// extract_defs.c:8507.
fn class_body_node(node: Node) -> Option<Node> {
    find_child_by_kind(node, "statement_block")
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    schema_members(
        ctx,
        class,
        class_qn,
        |f| find_child_by_kind(f, "identifier"),
        |f| find_child_by_kind(f, "column_type"),
    )
}
