//! Port of the generic helpers of upstream `internal/cbm/extract_imports.c`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). `parse_spec_imports` is the
//! `default` case of `cbm_extract_imports` (extract_imports.c:3995): the core
//! runs it for every row without an `import` hook. Language parsers reuse the
//! rest.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::Import;
use crate::helpers::{node_text, path_last};
use crate::spec::kind_in;

/// `strip_quotes` (extract_imports.c:82): one pair of matching `"` or `'`.
pub(crate) fn strip_quotes(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        return &s[1..s.len() - 1];
    }
    s
}

/// `cbm_imports_push` of a `{local_name, module_path}` import.
pub(crate) fn push_import_as(ctx: &mut ExtractCtx, local_name: String, module_path: String) {
    ctx.facts.imports.push(Import {
        local_name,
        module_path,
        member: None,
        is_default: false,
        type_checking_only: false,
    });
}

/// The `{path_last(path), path}` import that most upstream parsers push.
pub(crate) fn push_import(ctx: &mut ExtractCtx, module_path: String) {
    push_import_as(ctx, path_last(&module_path), module_path);
}

/// `push_path_import` (extract_imports.c:3095): the text of the node without
/// one pair of quotes, leading blanks, and trailing blanks and newlines.
pub(crate) fn push_path_import(ctx: &mut ExtractCtx, node: Node) {
    let text = node_text(node, ctx.src);
    let path = strip_quotes(&text)
        .trim_start_matches([' ', '\t'])
        .trim_end_matches([' ', '\t', '\n']);
    if !path.is_empty() {
        push_import(ctx, path.to_owned());
    }
}

/// `push_string_descendant_import` (extract_imports.c:3120): the clean path
/// of a node: an inner unquoted content node, else an inner quoted string,
/// else the node text.
pub(crate) fn push_string_descendant_import(ctx: &mut ExtractCtx, node: Node) {
    const CONTENT: &[&str] = &[
        "string_content",
        "str_literal",
        "slStringLiteralPart",
        "include_path",
        "attribute_value",
        "path_fragment",
        "string_fragment",
        "literal_content",
    ];
    const STRING: &[&str] = &[
        "string",
        "string_value",
        "string_literal",
        "static_string",
        "stringConstant",
    ];
    for k in CONTENT.iter().chain(STRING) {
        if let Some(hit) = crate::helpers::find_first_descendant_of(node, k) {
            push_path_import(ctx, hit);
            return;
        }
    }
    push_path_import(ctx, node);
}

/// `try_generic_path_fields` (extract_imports.c:1675): the first of the fields
/// `path`, `source`, `module`, `name` that the node has gives the import path.
/// Returns `true` when a field exists, even if its text is empty.
pub(crate) fn try_generic_path_fields(ctx: &mut ExtractCtx, node: Node) -> bool {
    for f in ["path", "source", "module", "name"] {
        if let Some(p) = node.child_by_field_name(f) {
            let text = node_text(p, ctx.src);
            let path = strip_quotes(&text);
            if !path.is_empty() {
                push_import(ctx, path.to_owned());
            }
            return true;
        }
    }
    false
}

/// `generic_import_from_text` (extract_imports.c:1693): the node text without
/// its leading keyword (up to the first space), one trailing `;`, and quotes.
pub(crate) fn generic_import_from_text(ctx: &mut ExtractCtx, node: Node) {
    let text = node_text(node, ctx.src);
    if text.is_empty() {
        return;
    }
    let mut t = match text.find(' ') {
        Some(i) => &text[i + 1..],
        None => text.as_str(),
    };
    if let Some(x) = t.strip_suffix(';') {
        t = x;
    }
    let path = strip_quotes(t);
    if !path.is_empty() {
        push_import(ctx, path.to_owned());
    }
}

/// One import node: its path fields, else its text.
pub(crate) fn generic_import(ctx: &mut ExtractCtx, node: Node) {
    if !try_generic_path_fields(ctx, node) {
        generic_import_from_text(ctx, node);
    }
}

/// `parse_generic_imports` (extract_imports.c:1716): the direct children of the
/// root of this node kind.
pub(crate) fn parse_generic_imports(ctx: &mut ExtractCtx, kind: &str) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids {
        if node.kind() == kind {
            generic_import(ctx, node);
        }
    }
}

/// `parse_spec_imports` (extract_imports.c:2149): the direct children of the
/// root whose kind is in `import_node_types` of the row.
pub(crate) fn parse_spec_imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids {
        if kind_in(node, ctx.spec.import_node_types) {
            generic_import(ctx, node);
        }
    }
}
