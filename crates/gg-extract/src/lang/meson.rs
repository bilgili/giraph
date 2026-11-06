//! `meson` (batch B7): upstream row `CBM_LANG_MESON` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/meson`.
//!
//! - Calls: a builtin call is a `normal_command` whose `command` field is the
//!   called identifier (`extract_meson_callee`, extract_calls.c:1264, 1539).
//! - Imports: `parse_meson_imports` (extract_imports.c:3919, 3192): the first
//!   string of a `subdir(...)` command.
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).
//! - No Function: the row lists `function_expression` as its function node,
//!   but the grammar has no such node, so upstream also yields no Function
//!   def (PORTING.md, Batch B7).
//! - Not ported (design D4): the write-site table (`meson_write_nodes`,
//!   extract_usages.c:502).

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::imports::push_import;
use crate::imports::strip_quotes;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `extract_meson_callee` (extract_calls.c:1264).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "normal_command" {
        return None;
    }
    node.child_by_field_name("command").map(|c| node_text(c, ctx.src))
}

/// `parse_meson_imports` (extract_imports.c:3192).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "normal_command"
            && let Some(f) = node.named_child(0)
            && node_text(f, ctx.src) == "subdir"
            && let Some(string) = find_first_descendant_of(node, "string")
        {
            let text = node_text(string, ctx.src);
            let path = strip_quotes(&text);
            if !path.is_empty() {
                found.push(path.to_owned());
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
    callee: Some(callee),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_meson)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::MESON
};

crate::plugin::register_row!(PLUGIN, SPEC);
