//! `fsharp` (batch B2): upstream row `CBM_LANG_FSHARP` and its special cases.
//! Grammar: crate `tree-sitter-fsharp` 0.2.2.

use tree_sitter::Node;

use super::common::{self};
use crate::ExtractCtx;
use crate::helpers::DESCENDANT_MAX_DEPTH;
use crate::helpers::find_child_by_kind;
use crate::helpers::find_descendant_by_kind;
use crate::helpers::find_first_descendant_of;
use crate::helpers::node_text;
use crate::imports::push_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_fsharp::LANGUAGE_FSHARP.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::FSHARP
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    callee: Some(callee),
    bases: Some(common::bases),
    func_name: Some(func_name),
    class_name: Some(class_name),
    class_label: Some(class_label),
    ..LangHooks::NONE
};

/// `cbm_resolve_func_name` F# branch (extract_defs.c:934): the name is a bare
/// `identifier` (or `long_identifier`) child of `function_declaration_left` or
/// `value_declaration_left`.
fn func_name(node: Node<'_>) -> Option<Node<'_>> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "function_or_value_defn" {
        return None;
    }
    let lhs = find_child_by_kind(node, "function_declaration_left")
        .or_else(|| find_child_by_kind(node, "value_declaration_left"))?;
    find_child_by_kind(lhs, "identifier").or_else(|| find_child_by_kind(lhs, "long_identifier"))
}

/// `extract_class_def` F# branches (extract_defs.c:7918, 8082): a
/// `type_definition` holds a `type_name` node, whose own `type_name` field (or
/// first `identifier` child) is the name. Only `extract_class_def` has this
/// branch; neither `compute_class_qn` does.
fn class_name(node: Node<'_>, site: ClassNameSite) -> Option<Node<'_>> {
    if site != ClassNameSite::Def {
        return None;
    }
    let tn = find_descendant_by_kind(node, "type_name", DESCENDANT_MAX_DEPTH)?;
    tn.child_by_field_name("type_name")
        .or_else(|| find_child_by_kind(tn, "identifier"))
}

/// `emit_class_def` F# rule (extract_defs.c:8218): a type with a primary
/// constructor or an `inherit` clause is a Class, not a plain Type.
fn class_label(_ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    if label == "Type"
        && (find_descendant_by_kind(node, "primary_constr_args", DESCENDANT_MAX_DEPTH).is_some()
            || find_descendant_by_kind(node, "class_inherits_decl", DESCENDANT_MAX_DEPTH).is_some())
    {
        return "Class";
    }
    label
}

/// `parse_fsharp_imports` (extract_imports.c:3447): every `import_decl` or
/// `open_expression` (pre-order, whole tree); the first `long_identifier`
/// descendant, else the first `identifier`, is the module.
fn imports(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "import_decl" | "open_expression") {
            let id = find_first_descendant_of(node, "long_identifier")
                .or_else(|| find_first_descendant_of(node, "identifier"));
            if let Some(id) = id {
                let m = node_text(id, ctx.src);
                if !m.is_empty() {
                    push_import(ctx, m);
                }
            }
            continue;
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

/// `extract_fsharp_callee` (extract_calls.c:880): the head of an
/// `application_expression`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "application_expression" {
        return None;
    }
    let head = node.named_child(0)?;
    matches!(head.kind(), "long_identifier_or_op" | "long_identifier" | "identifier").then(|| node_text(head, ctx.src))
}
