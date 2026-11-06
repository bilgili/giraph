//! Helpers that several batch B8 languages share (codebase-memory-mcp @
//! d4980ad7570b, MIT): the stylesheet import parser of CSS and SCSS.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::imports::{push_import, strip_quotes};

/// `css_push_import_from_stmt` (extract_imports.c:3000): the path of an import
/// statement is the `string_value` (else the first `string_content`), unquoted
/// through its inner `string_content` when it has one. A statement with no
/// string (`@include foo;`, `@import url(x)` without a quoted path) adds no import.
fn push_import_from_stmt(ctx: &mut ExtractCtx, stmt: Node) {
    let Some(sv) =
        find_first_descendant_of(stmt, "string_value").or_else(|| find_first_descendant_of(stmt, "string_content"))
    else {
        return;
    };
    let path = match find_first_descendant_of(sv, "string_content") {
        Some(content) => node_text(content, ctx.src),
        None => strip_quotes(&node_text(sv, ctx.src)).to_owned(),
    };
    if !path.is_empty() {
        push_import(ctx, path);
    }
}

/// `parse_css_imports` (extract_imports.c:3028): the root children that are
/// `import_statement`, `use_statement`, `forward_statement`, or `include_statement`.
pub(super) fn parse_css_imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids {
        if matches!(
            node.kind(),
            "import_statement" | "use_statement" | "forward_statement" | "include_statement"
        ) {
            push_import_from_stmt(ctx, node);
        }
    }
}

/// `find_child_by_kind` text of a `function_name` child of a call node
/// (`extract_css_callee` extract_calls.c:896, `extract_scss_callee`
/// extract_calls.c:1060): CSS and SCSS calls carry no `function` field.
pub(super) fn function_name_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    (node.kind() == "call_expression")
        .then(|| crate::helpers::find_child_by_kind(node, "function_name"))
        .flatten()
        .map(|f| node_text(f, ctx.src))
}
