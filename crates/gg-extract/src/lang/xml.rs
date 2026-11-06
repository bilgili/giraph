//! `xml` (batch B8): upstream row `CBM_LANG_XML` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-xml`
//! 0.7.0.
//!
//! - Definitions: `extract_config_class_def` names an `element` after its start
//!   tag (`find_xml_element_name` extract_defs.c:7392, 7556) and emits a Class
//!   with no enclosing scope (`push_simple_class_def_doc` extract_defs.c:7357).
//! - Module variables: XML has the config module-parent table
//!   (helpers.c:1609); the row has no variable node types.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_simple_class_def;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{Flow, LangHooks, LangSpec};

/// `find_xml_element_name` (extract_defs.c:7392): the `tag_name` or `Name` of
/// the start tag or empty-element tag, else a `Name` child of the element.
fn element_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    for child in kids {
        if matches!(child.kind(), "start_tag" | "self_closing_tag" | "STag" | "EmptyElemTag") {
            let mut c2 = child.walk();
            let found = child
                .children(&mut c2)
                .find(|t| matches!(t.kind(), "tag_name" | "Name"));
            if let Some(tag) = found {
                return Some(node_text(tag, ctx.src));
            }
        }
    }
    find_child_by_kind(node, "Name").map(|n| node_text(n, ctx.src))
}

/// `walk_defs` branch for the class node type `element` (extract_defs.c:7857).
fn class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "element" {
        return Flow::Generic;
    }
    let name = element_name(ctx, node).unwrap_or_default();
    push_simple_class_def(ctx, node, &name, "Class");
    Flow::Handled
}

static HOOKS: LangHooks = LangHooks {
    class_def: Some(class_def),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_xml::LANGUAGE_XML.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::XML
};

crate::plugin::register_row!(PLUGIN, SPEC);
