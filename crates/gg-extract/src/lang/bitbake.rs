//! `bitbake` (batch B7): upstream row `CBM_LANG_BITBAKE`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/bitbake`.
//!
//! - Function name: a shell task `do_foo() {...}` (`function_definition`) and
//!   a python task (`anonymous_python_function`) carry the task name on a
//!   direct `identifier` child (`cbm_resolve_func_name`, extract_defs.c:1217).
//! - Imports: `parse_bitbake_imports` (extract_imports.c:3907, 3172): the
//!   `require`, `include`, and `inherit` directives.
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::find_child_by_kind;
use crate::helpers::walk_all;
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `cbm_resolve_func_name`, `CBM_LANG_BITBAKE` (extract_defs.c:1217).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        matches!(node.kind(), "function_definition" | "anonymous_python_function")
            .then(|| find_child_by_kind(node, "identifier"))
            .flatten()
    })
}

/// `parse_bitbake_imports` (extract_imports.c:3172).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if matches!(
            node.kind(),
            "require_directive" | "include_directive" | "inherit_directive"
        ) {
            found.push(node);
        }
        false
    });
    for n in found {
        push_string_descendant_import(ctx, n);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    func_name: Some(func_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_bitbake)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::BITBAKE
};

crate::plugin::register_row!(PLUGIN, SPEC);
