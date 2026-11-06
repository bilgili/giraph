//! `teal` (batch B3): upstream row `CBM_LANG_TEAL` (lang_specs.c) and its
//! `case CBM_LANG_TEAL` branches (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/teal`.
//!
//! Ported: the `function_name` child of a function statement
//! (extract_defs.c:1003), `parse_teal_imports` (extract_imports.c:2886), and
//! the generic keyword table (helpers.c:305).
//! Dropped with D4: the lexical binding table of the usage pass
//! (extract_usages.c:495, feeds the dropped semantic pass) and the spawn table
//! (spawn_patterns.c:349).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::helpers::{find_child_by_kind, find_first_descendant_of};
use crate::imports::{push_import, strip_quotes};
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name`, Teal branch (extract_defs.c:1003): a function
/// statement or signature without a `name` field carries the name on a
/// `function_name` child (`function a.b()`).
fn func_name(node: Node) -> Option<Node> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    matches!(node.kind(), "function_statement" | "function_signature")
        .then(|| find_child_by_kind(node, "function_name"))
        .flatten()
}

/// `parse_teal_imports` (extract_imports.c:2886): every `require(...)` call
/// of the tree (pre-order), by the first string of its arguments.
fn parse_imports(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if node.kind() == "function_call"
            && node
                .child_by_field_name("called_object")
                .is_some_and(|c| node_text(c, ctx.src) == "require")
            && let Some(args) = node.child_by_field_name("arguments")
            && let Some(string) = find_first_descendant_of(args, "string")
        {
            let mut module = strip_quotes(&node_text(string, ctx.src)).to_owned();
            if module.starts_with(['"', '\''])
                && let Some(content) = find_first_descendant_of(string, "string_content")
            {
                module = node_text(content, ctx.src);
            }
            if !module.is_empty() {
                push_import(ctx, module);
            }
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    func_name: Some(func_name),
    method_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_teal)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B3 (D3)
    ..crate::rows::TEAL
};

crate::plugin::register_row!(PLUGIN, SPEC);
