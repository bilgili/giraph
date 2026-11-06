//! `groovy` (batch B2): upstream row `CBM_LANG_GROOVY` and its special cases.
//! Grammar: vendored `third_party/grammars/groovy`.

use tree_sitter::Node;

use super::common::{self};
use crate::ExtractCtx;
use crate::defs::c_declarator_name;
use crate::defs::push_var_def;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::imports::parse_generic_imports;
use crate::spec::{Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_groovy)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::GROOVY
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    vars: Some(vars),
    callee: Some(callee),
    bases: Some(common::bases),
    func_name: Some(func_name),
    members: Some(members),
    ..LangHooks::NONE
};

/// `cbm_resolve_func_name` Groovy branch (extract_defs.c:952): a
/// `function_definition` names itself in the `function` field, else its first
/// `identifier` child.
fn func_name(node: Node<'_>) -> Option<Node<'_>> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "function_definition" {
        return None;
    }
    node.child_by_field_name("function")
        .or_else(|| find_child_by_kind(node, "identifier"))
}

/// `cbm_extract_imports` Groovy case (extract_imports.c:3853).
fn imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "groovy_import");
}

/// `extract_vars_jvm` Groovy case (extract_defs.c:10022): the `name` field,
/// else the C declarator name, else the first `identifier` child.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut name = node.child_by_field_name("name");
    if name.is_none() {
        if let Some(cname) = c_declarator_name(ctx, node) {
            push_var_def(ctx, &cname, node);
            return;
        }
        name = find_child_by_kind(node, "identifier");
    }
    if let Some(n) = name {
        push_var_def(ctx, &node_text(n, ctx.src), node);
    }
}

/// `extract_groovy_callee` (extract_calls.c:1009): the first named child of a
/// `function_call` or `juxt_function_call` when it is an identifier.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !matches!(node.kind(), "function_call" | "juxt_function_call") {
        return None;
    }
    let head = node.named_child(0)?;
    (head.kind() == "identifier").then(|| node_text(head, ctx.src))
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}
