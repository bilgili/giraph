//! `markdown` (batch B8): upstream row `CBM_LANG_MARKDOWN` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/markdown`.
//!
//! - Definitions: `extract_config_class_def` names an `atx_heading` or
//!   `setext_heading` after its text and emits a `Section`, not a Class
//!   (`extract_markdown_heading_name` extract_defs.c:7459, 7558). The section
//!   body (`extract_markdown_section_body`, the #518 docstring) is a dropped
//!   field (design D4).
//! - Module variables: Markdown has the config module-parent table
//!   (helpers.c:1610); the row has no variable node types.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_simple_class_def;
use crate::helpers::node_text;
use crate::spec::{Flow, LangHooks, LangSpec};

/// `extract_atx_heading_text` (extract_defs.c:7417): the `heading_content` or
/// `inline` child, else the node text without its leading `#` and spaces.
fn atx_heading_text(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut c = node.walk();
    let found = node
        .children(&mut c)
        .find(|k| matches!(k.kind(), "heading_content" | "inline"));
    if let Some(child) = found {
        return Some(node_text(child, ctx.src));
    }
    let full = node_text(node, ctx.src);
    let rest = full.trim_start_matches('#').trim_start_matches(' ');
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// `extract_markdown_heading_name` (extract_defs.c:7459) with `trim_heading_name`
/// (extract_defs.c:7443): the text without trailing newlines and spaces; empty
/// is no name.
fn heading_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let name = if node.kind() == "atx_heading" {
        atx_heading_text(ctx, node)
    } else {
        node.child(0).map(|c| node_text(c, ctx.src))
    }?;
    let name = name.trim_end_matches(['\n', '\r', ' ']);
    (!name.is_empty()).then(|| name.to_owned())
}

/// `walk_defs` branch for the class node types `atx_heading` and
/// `setext_heading` (extract_defs.c:7558).
fn class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    if !matches!(node.kind(), "atx_heading" | "setext_heading") {
        return Flow::Generic;
    }
    let name = heading_name(ctx, node).unwrap_or_default();
    push_simple_class_def(ctx, node, &name, "Section");
    Flow::Handled
}

static HOOKS: LangHooks = LangHooks {
    class_def: Some(class_def),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_markdown)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::MARKDOWN
};

crate::plugin::register_row!(PLUGIN, SPEC);
