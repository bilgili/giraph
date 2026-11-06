//! `ada` (batch B6): upstream row `CBM_LANG_ADA` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/ada`.
//!
//! - Definitions: a `subprogram_body` or `subprogram_declaration` carries the
//!   `name` field on its `procedure_specification` or `function_specification`
//!   child (`cbm_resolve_func_name` extract_defs.c:821). The walk descends
//!   into a subprogram, so nested subprograms are found (extract_defs.c:12617).
//! - Calls: a `procedure_call_statement` or `function_call` is named by its
//!   `name` field, else by its first named child of kind `name` or
//!   `identifier` (`extract_ada_callee` extract_calls.c:936, 1580).
//! - Imports: the `identifier`, `selected_component`, and `name` children of
//!   every `with_clause` of the tree (`parse_ada_imports`
//!   extract_imports.c:3472, 3952).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).
//! - Not ported: the value usages (the case-insensitive binding key
//!   extract_usages.c:1724; design D4) and the callee descriptor
//!   (extract_calls.c:4183, 4264; dropped call site data).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_import;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Ada (extract_defs.c:821): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if matches!(node.kind(), "subprogram_body" | "subprogram_declaration") {
        let spec = find_child_by_kind(node, "procedure_specification")
            .or_else(|| find_child_by_kind(node, "function_specification"))?;
        return spec.child_by_field_name("name");
    }
    None
}

/// `extract_ada_callee` (extract_calls.c:936).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !matches!(node.kind(), "procedure_call_statement" | "function_call") {
        return None;
    }
    if let Some(n) = node.child_by_field_name("name") {
        return Some(node_text(n, ctx.src));
    }
    let head = node.named_child(0)?;
    matches!(head.kind(), "name" | "identifier").then(|| node_text(head, ctx.src))
}

/// `parse_ada_imports` (extract_imports.c:3472).
fn parse_imports(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    let mut found: Vec<String> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() != "with_clause" {
            return false;
        }
        let mut c = node.walk();
        found.extend(
            node.named_children(&mut c)
                .filter(|k| matches!(k.kind(), "identifier" | "selected_component" | "name"))
                .map(|k| node_text(k, src)),
        );
        true
    });
    for module in found {
        if !module.is_empty() {
            push_import(ctx, module);
        }
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    callee: Some(callee),
    descend_func: true,
    func_name: Some(func_name),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_ada)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::ADA
};

crate::plugin::register_row!(PLUGIN, SPEC);
