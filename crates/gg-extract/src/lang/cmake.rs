//! `cmake` (batch B7): upstream row `CBM_LANG_CMAKE` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-cmake` 0.7.2.
//!
//! - Function name: `function(foo)` and `macro(foo)` have no `name` field; the
//!   name is nested as `*_command` > `argument_list` > `argument` >
//!   `unquoted_argument` (`cbm_resolve_func_name`, extract_defs.c:1174).
//! - Imports: `parse_cmake_imports` (extract_imports.c:3904, 3145): the first
//!   argument of `include(...)` and `add_subdirectory(...)`.
//! - Not ported (design D4): `is_reference_node` variables
//!   (extract_usages.c:170) and the function-parameter binding
//!   (extract_usages.c:896).

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `cbm_resolve_func_name`, `CBM_LANG_CMAKE` (extract_defs.c:1174).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        let cmd_kind = match node.kind() {
            "function_def" => "function_command",
            "macro_def" => "macro_command",
            _ => return None,
        };
        let cmd = find_child_by_kind(node, cmd_kind)?;
        let alist = find_child_by_kind(cmd, "argument_list")?;
        let arg = find_child_by_kind(alist, "argument")?;
        Some(find_child_by_kind(arg, "unquoted_argument").unwrap_or(arg))
    })
}

/// `parse_cmake_imports` (extract_imports.c:3145).
fn imports(ctx: &mut ExtractCtx) {
    let mut args = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "normal_command" {
            let id = node.named_child(0).unwrap_or(node);
            let cmd = node_text(id, ctx.src);
            if (cmd == "include" || cmd == "add_subdirectory")
                && let Some(list) = find_child_by_kind(node, "argument_list")
                && let Some(arg) = list.named_child(0)
            {
                args.push(arg);
            }
        }
        false
    });
    for a in args {
        push_string_descendant_import(ctx, a);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_cmake::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::CMAKE
};

crate::plugin::register_row!(PLUGIN, SPEC);
