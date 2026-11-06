//! Port of the embedded-language walker of upstream `extract_imports.c`
//! (codebase-memory-mcp @ d4980ad7570b, MIT; extract_imports.c:2174-2410): host
//! grammars (Vue, Svelte, HTML, Astro) keep a `<script>` body as raw text, so
//! the walker parses each block again with the grammar of
//! [`EmbeddedLangSpec::language`] and runs the definition, import, and unified
//! passes over the inner tree. The facts of the block join the facts of the
//! host file, in host-file coordinates.
//!
//! Seam: a host row calls [`parse_embedded_imports`] from its `import` hook
//! (`cbm_extract_imports`, extract_imports.c:3981-3991). The walker reads the
//! host row only; the embedded row comes from the linked rows by name.

use tree_sitter::{Node, Parser, Point, Range};

use crate::ExtractCtx;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::spec::{EmbeddedLangSpec, LangSpec};

/// `MAX_EMBEDDED_BLOCKS` (extract_imports.c:2392): blocks per embedded spec.
const MAX_EMBEDDED_BLOCKS: usize = 16;
/// `EMBED_STACK_CAP` (extract_imports.c:2194).
const EMBED_STACK_CAP: usize = 1024;
/// `SCRIPT_ATTR_STACK_CAP` (extract_imports.c:2304).
const SCRIPT_ATTR_STACK_CAP: usize = 128;

/// `embedded_collect_content_nodes` (extract_imports.c:2190): pre-order search
/// for script nodes; the first content child of each is the block. A script
/// node is not searched further.
fn collect_content_nodes<'t>(root: Node<'t>, spec: &EmbeddedLangSpec) -> Vec<(Node<'t>, Node<'t>)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if out.len() >= MAX_EMBEDDED_BLOCKS {
            break;
        }
        if node.kind() == spec.script_node_type {
            let mut c = node.walk();
            let content = node.children(&mut c).find(|k| k.kind() == spec.content_node_type);
            if let Some(content) = content {
                out.push((node, content));
            }
            continue;
        }
        let mut c = node.walk();
        let kids: Vec<Node<'t>> = node.children(&mut c).collect();
        for kid in kids.into_iter().rev() {
            if stack.len() >= EMBED_STACK_CAP {
                break;
            }
            stack.push(kid);
        }
    }
    out
}

/// `ascii_trimmed_equals` (extract_imports.c:2223): ASCII-trimmed, case-folded.
fn trimmed_equals(value: &str, expected: &str) -> bool {
    value
        .trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b')
        .eq_ignore_ascii_case(expected)
}

/// `script_attribute_value` (extract_imports.c:2249): the `attribute_value`
/// text of the attribute, or empty.
fn attribute_value(ctx: &ExtractCtx, attribute: Node) -> String {
    find_first_descendant_of(attribute, "attribute_value").map_or_else(String::new, |v| node_text(v, ctx.src))
}

/// `apply_script_attribute` (extract_imports.c:2268). `false`: the attribute
/// rules the block out (`src=`, a `lang=` without parser here, a `type=` that
/// is no JavaScript form). `language` is the row name of the block.
fn apply_attribute(ctx: &ExtractCtx, attribute: Node, language: &mut &'static str) -> bool {
    let Some(first) = attribute.named_child(0) else {
        return false;
    };
    let name = node_text(first, ctx.src);
    if trimmed_equals(&name, "src") {
        return false;
    }
    if trimmed_equals(&name, "lang") {
        let value = attribute_value(ctx, attribute);
        if trimmed_equals(&value, "js") || trimmed_equals(&value, "javascript") {
            *language = "javascript";
            return true;
        }
        if trimmed_equals(&value, "ts") || trimmed_equals(&value, "typescript") {
            *language = "typescript";
            return true;
        }
        return false;
    }
    if trimmed_equals(&name, "type") {
        let value = attribute_value(ctx, attribute);
        return ["", "module", "text/javascript", "application/javascript"]
            .iter()
            .any(|ok| trimmed_equals(&value, ok));
    }
    true
}

/// `script_embedded_language` (extract_imports.c:2303): the attributes of the
/// `<script>` start tag decide whether and how the block parses. `language`
/// enters as the row default. An attribute-free block (Astro frontmatter)
/// keeps it.
fn script_language(ctx: &ExtractCtx, script: Node, language: &mut &'static str) -> bool {
    let mut stack = vec![script];
    while let Some(node) = stack.pop() {
        if node.kind() == "attribute" {
            if !apply_attribute(ctx, node, language) {
                return false;
            }
            continue;
        }
        let count = node.named_child_count();
        if count > SCRIPT_ATTR_STACK_CAP - stack.len() {
            return false;
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.named_children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    true
}

/// `markup_script_host` (extract_imports.c:2329): only the markup hosts read the
/// `<script>` start tag.
fn markup_script_host(host: &LangSpec) -> bool {
    matches!(host.name, "vue" | "svelte" | "html" | "astro")
}

/// `parse_one_embedded_block` (extract_imports.c:2334): parse the whole source
/// through the included range of the block (byte and point coordinates stay
/// those of the host file), then run the definitions (no Module def), imports,
/// and unified passes of the embedded row into the facts of the host.
fn parse_block(ctx: &mut ExtractCtx, content: Node, embedded: &'static LangSpec) {
    let Some(grammar) = embedded.grammar else {
        return;
    };
    let range = Range {
        start_byte: content.start_byte(),
        end_byte: content.end_byte(),
        start_point: Point {
            row: content.start_position().row,
            column: content.start_position().column,
        },
        end_point: Point {
            row: content.end_position().row,
            column: content.end_position().column,
        },
    };
    if range.end_byte <= range.start_byte || range.end_byte > ctx.src.len() {
        return;
    }
    // One fresh parser per block: error recovery of one script cannot change
    // the next one.
    let mut parser = Parser::new();
    if parser.set_language(&grammar()).is_err() || parser.set_included_ranges(&[range]).is_err() {
        return;
    }
    let Some(tree) = parser.parse(ctx.src, None) else {
        return;
    };
    let mut sub = ExtractCtx::new(
        ctx.src,
        ctx.path,
        ctx.qn,
        embedded,
        tree.root_node(),
        std::mem::take(&mut ctx.facts),
    );
    crate::defs::extract_definitions_without_module(&mut sub);
    // `walk_es_imports` (extract_imports.c:2383) is the import pass of the
    // JavaScript and TypeScript rows.
    match embedded.hooks.import {
        Some(h) => h(&mut sub),
        None => crate::imports::parse_spec_imports(&mut sub),
    }
    crate::unified::extract_unified(&mut sub);
    ctx.facts = sub.facts;
}

/// `parse_embedded_imports` (extract_imports.c:2390).
pub(crate) fn parse_embedded_imports(ctx: &mut ExtractCtx) {
    let host = ctx.spec;
    for e in host.embedded {
        let root = ctx.root;
        for (script, content) in collect_content_nodes(root, e) {
            let mut language = e.language;
            if markup_script_host(host) && !script_language(ctx, script, &mut language) {
                continue;
            }
            let Some(embedded) = crate::plugin::LINKED_ROWS.iter().find(|r| r.name == language) else {
                continue;
            };
            parse_block(ctx, content, embedded);
        }
    }
}
