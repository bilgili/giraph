//! `starlark` (batch B7): upstream row `CBM_LANG_STARLARK`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-starlark` 1.3.0.
//!
//! - Imports: `parse_starlark_imports` (extract_imports.c:3892, 2812): the
//!   first string argument of a `load(...)` call.
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::imports::push_import;
use crate::imports::strip_quotes;
use crate::spec::{LangHooks, LangSpec};

/// `parse_starlark_imports` (extract_imports.c:2812).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "call"
            && node
                .child_by_field_name("function")
                .is_some_and(|f| node_text(f, ctx.src) == "load")
            && let Some(args) = node.child_by_field_name("arguments")
            && let Some(string) = find_first_descendant_of(args, "string")
        {
            let text = node_text(string, ctx.src);
            let mut path = strip_quotes(&text).to_owned();
            // A string node that keeps its quotes (a triple-quoted string):
            // fall back to its content.
            if path.starts_with(['"', '\''])
                && let Some(content) = find_first_descendant_of(string, "string_content")
            {
                path = node_text(content, ctx.src);
            }
            if !path.is_empty() {
                found.push(path);
            }
        }
        false
    });
    for p in found {
        push_import(ctx, p);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_starlark::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::STARLARK
};

crate::plugin::register_row!(PLUGIN, SPEC);
