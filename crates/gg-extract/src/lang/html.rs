//! `html` (batch B8): upstream row `CBM_LANG_HTML` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-html`
//! 0.23.2.
//!
//! - Imports: `parse_html_imports` (extract_imports.c:3981, 3070): the inline
//!   `<script>` blocks first (the embedded-language walker, `crate::embedded`),
//!   then one import per `src` or `href` attribute of a `start_tag` or
//!   `self_closing_tag` (`html_extract_tag_src` extract_imports.c:3050).
//! - Module variables: HTML has a module-parent table (helpers.c:1596); the row
//!   has no variable node types.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::imports::push_import;
use crate::spec::{LangHooks, LangSpec};

/// `html_extract_tag_src` (extract_imports.c:3050): an import for each `src` or
/// `href` attribute that has a non-empty `attribute_value`.
fn tag_src(ctx: &mut ExtractCtx, tag: Node) {
    let mut c = tag.walk();
    let attrs: Vec<Node> = tag.named_children(&mut c).filter(|k| k.kind() == "attribute").collect();
    for attr in attrs {
        let name = attr.named_child(0).unwrap_or(attr);
        let name = node_text(name, ctx.src);
        if name != "src" && name != "href" {
            continue;
        }
        let Some(value) = find_first_descendant_of(attr, "attribute_value") else {
            continue;
        };
        let path = node_text(value, ctx.src);
        if !path.is_empty() {
            push_import(ctx, path);
        }
    }
}

/// `parse_html_imports` (extract_imports.c:3070).
fn parse_imports(ctx: &mut ExtractCtx) {
    crate::embedded::parse_embedded_imports(ctx);
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "start_tag" | "self_closing_tag") {
            tag_src(ctx, node);
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_html::LANGUAGE.into()),
    hooks: &HOOKS,
    // 3: the embedded TypeScript row emits type names (`signature-type-edges`); 4: the embedded
    // JavaScript and TypeScript rows give member call callees (`callee-name-chains`); 5: a `require`
    // binding of an embedded script gives no `Variable` node (`javascript-resolver` D3); 6: a function
    // overload set of an embedded TypeScript script is one definition (`node-key-collisions` D2).
    version: 6,
    ..crate::rows::HTML
};

crate::plugin::register_row!(PLUGIN, SPEC);
