//! `markdown` (batch B8): upstream row `CBM_LANG_MARKDOWN` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/markdown`.
//!
//! - Definitions: `extract_config_class_def` names an `atx_heading` or
//!   `setext_heading` after its text and emits a `Section`, not a Class
//!   (`extract_markdown_heading_name` extract_defs.c:7459, 7558). The section
//!   body (`extract_markdown_section_body`, the #518 docstring) is a dropped
//!   field (design D4). Deviation (`add-rationale-and-section-nodes` D2): the
//!   `defs_done` hook gives the headings with their ATX or setext level to
//!   `sections::outline`, so a Section QN is its heading path and its span
//!   runs to the next heading of the same or a higher level.
//! - Module variables: Markdown has the config module-parent table
//!   (helpers.c:1610); the row has no variable node types.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::line;
use crate::helpers::node_text;
use crate::sections::{Heading, outline};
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
/// `setext_heading` (extract_defs.c:7558): no def here; [`sections`] gives it.
fn class_def<'t>(_: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    if !matches!(node.kind(), "atx_heading" | "setext_heading") {
        return Flow::Generic;
    }
    Flow::Handled
}

/// The ATX level (the digit of the `atx_h<n>_marker` child) or the setext
/// level (1 for `setext_h1_underline`, else 2) of a heading node.
fn level(node: Node) -> Option<u32> {
    let mut c = node.walk();
    node.children(&mut c).find_map(|k| match k.kind() {
        "setext_h1_underline" => Some(1),
        "setext_h2_underline" => Some(2),
        m => m
            .strip_prefix("atx_h")
            .and_then(|r| r.strip_suffix("_marker"))
            .and_then(|d| d.parse().ok()),
    })
}

/// `defs_done` hook (`add-rationale-and-section-nodes` D2): every heading in
/// document order, then the outline rule.
fn sections(ctx: &mut ExtractCtx, _: usize) {
    let mut headings = Vec::new();
    let mut stack = vec![ctx.root];
    while let Some(n) = stack.pop() {
        if matches!(n.kind(), "atx_heading" | "setext_heading") {
            if let Some(level) = level(n) {
                headings.push(Heading {
                    level,
                    name: heading_name(ctx, n).unwrap_or_default(),
                    line: line(n.start_position().row),
                });
            }
            continue;
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    outline(ctx, &headings);
}

static HOOKS: LangHooks = LangHooks {
    class_def: Some(class_def),
    defs_done: Some(sections),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_markdown)),
    hooks: &HOOKS,
    version: 3,
    ..crate::rows::MARKDOWN
};

crate::plugin::register_row!(PLUGIN, SPEC);
