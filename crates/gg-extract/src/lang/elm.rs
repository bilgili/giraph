//! `elm` (batch B5): upstream row `CBM_LANG_ELM` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-elm` 5.9.4.
//!
//! - Definitions: a `value_declaration` is named by the first
//!   `lower_case_identifier` of its `functionDeclarationLeft`, else by the
//!   first named child of that node (`cbm_resolve_func_name`
//!   extract_defs.c:1064, `resolve_elm_func_name` extract_defs.c:513, 463).
//! - Calls: `extract_elm_callee` (extract_calls.c:1564, 1111).
//! - Imports: `parse_elm_imports` (extract_imports.c:3955, 3503): dots of the
//!   module name become `/`.
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:157,
//!   the `value` occurrence rule extract_usages.c:480; design D4) and the
//!   callee leaf of the call descriptor (extract_calls.c:4252; dropped call
//!   site data).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::helpers::find_first_descendant_of;
use crate::helpers::node_text;
use crate::imports::push_import;
use crate::spec::{LangHooks, LangSpec};

/// The `function_declaration_left` of a `value_declaration`.
fn declaration_left(node: Node) -> Option<Node> {
    node.child_by_field_name("functionDeclarationLeft")
        .or_else(|| find_child_by_kind(node, "function_declaration_left"))
}

/// `cbm_resolve_func_name` for Elm (extract_defs.c:1064, 513).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = node.child_by_field_name("name") {
        return Some(n);
    }
    if node.kind() != "value_declaration" {
        return None;
    }
    let lhs = declaration_left(node)?;
    find_child_by_kind(lhs, "lower_case_identifier").or_else(|| lhs.named_child(0))
}

/// `extract_elm_callee` (extract_calls.c:1111): a `function_call_expr` has a
/// `target` field; the callee is target > value_expr > `name` (value_qid) >
/// lower_case_identifier, else the whole qualified id.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "function_call_expr" {
        return None;
    }
    let target = node.child_by_field_name("target")?;
    let ve = if target.kind() == "value_expr" {
        target
    } else {
        find_child_by_kind(target, "value_expr")?
    };
    let qid = ve
        .child_by_field_name("name")
        .or_else(|| find_child_by_kind(ve, "value_qid"))?;
    let id = find_child_by_kind(qid, "lower_case_identifier").unwrap_or(qid);
    Some(node_text(id, ctx.src))
}

/// `parse_elm_imports` (extract_imports.c:3503): `import_clause` nodes, found
/// anywhere in the tree.
fn parse_imports(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if node.kind() == "import_clause" {
            if let Some(name) = find_first_descendant_of(node, "upper_case_qid") {
                let module = node_text(name, ctx.src).replace('.', "/");
                if !module.is_empty() {
                    push_import(ctx, module);
                }
            }
            continue;
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    callee: Some(callee),
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_elm::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::ELM
};

crate::plugin::register_row!(PLUGIN, SPEC);
