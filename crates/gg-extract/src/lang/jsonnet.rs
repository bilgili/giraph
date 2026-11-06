//! `jsonnet` (batch B9): upstream row `CBM_LANG_JSONNET` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/jsonnet`.
//!
//! - Function name: a `bind` with a `params` field is named by its `function`
//!   field (`cbm_resolve_func_name`, extract_defs.c:1025); a plain value bind
//!   has no name and is skipped.
//! - Callee: the first `id` child of a `functioncall` (`extract_jsonnet_callee`,
//!   extract_calls.c:1142, 1527). The scripting fallback has no Jsonnet case.
//! - Imports: `import`, `importstr`, and `importbin` nodes
//!   (`parse_jsonnet_imports`, extract_imports.c:3296).
//! - Variables: `local_bind` has no module-parent table (helpers.c:1556).
//! - Not ported: the reference kind and binding table of value usages
//!   (extract_usages.c:193, 484; design D4).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    callee: Some(callee),
    import: Some(imports),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_jsonnet)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::JSONNET
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:1025 (after the generic name).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "bind" {
        return None;
    }
    node.child_by_field_name("params")?;
    node.child_by_field_name("function")
}

/// `extract_jsonnet_callee` (extract_calls.c:1142).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "functioncall" {
        return None;
    }
    find_child_by_kind(node, "id").map(|id| node_text(id, ctx.src))
}

/// `parse_jsonnet_imports` (extract_imports.c:3296): named import nodes.
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.is_named() && matches!(node.kind(), "import" | "importstr" | "importbin") {
            found.push(node);
        }
        false
    });
    for n in found {
        push_string_descendant_import(ctx, n);
    }
}
