//! `vhdl` (batch B10): upstream row `CBM_LANG_VHDL` with its special cases as
//! `LangHooks`. Grammar: crate `tree-sitter-vhdl` 1.4.0.
//!
//! - `cbm_resolve_func_name` (extract_defs.c:1128): `func_name`.
//! - `extract_class_def` (extract_defs.c:8008): `class_name`.
//! - `extract_vhdl_callee` (extract_calls.c:1620, 1308): `callee`.
//! - `parse_vhdl_imports` (extract_imports.c:3967, 3647): `import`.
//!
//! Not ported (D4, value usages): extract_calls.c:4146, 4271 (callee occurrence
//! of the call descriptor), extract_usages.c:249, 496, 1727 (forward-sibling
//! callee, interface occurrences, case-insensitive lexical bindings).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, find_first_descendant_of, node_text, path_last};
use crate::imports::push_import_as;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `cbm_resolve_func_name` VHDL branch (extract_defs.c:1128): after the generic
/// name, a `subprogram_declaration` or `subprogram_definition` is named through
/// its `function_specification` or `procedure_specification`, by the `function`
/// or `procedure` field.
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        if !matches!(node.kind(), "subprogram_declaration" | "subprogram_definition") {
            return None;
        }
        let spec = find_child_by_kind(node, "function_specification")
            .or_else(|| find_child_by_kind(node, "procedure_specification"))?;
        spec.child_by_field_name("function")
            .or_else(|| spec.child_by_field_name("procedure"))
    })
}

/// `extract_class_def` VHDL branch (extract_defs.c:8008): the name sits on a
/// field named after the declaration keyword.
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    let field = match node.kind() {
        "entity_declaration" => "entity",
        "architecture_definition" => "architecture",
        "package_declaration" => "package",
        "component_declaration" => "component",
        "type_declaration" => "type",
        _ => return None,
    };
    node.child_by_field_name(field)
}

/// `extract_vhdl_callee` (extract_calls.c:1308): `add(x, 1)` parses as a name
/// followed by a `parenthesis_group`; the callee is the preceding named
/// sibling.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "parenthesis_group" {
        return None;
    }
    let prev = node.prev_named_sibling()?;
    if !matches!(prev.kind(), "library_function" | "identifier" | "name" | "simple_name") {
        return None;
    }
    let t = node_text(prev, ctx.src);
    (!t.is_empty()).then_some(t)
}

/// `parse_vhdl_imports` (extract_imports.c:3647): `use work.pkg.all;` imports
/// the `package` field of its first `selected_name`. A `library_clause` names
/// no file and is skipped.
fn import(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if node.kind() == "use_clause" {
            if let Some(pkg) =
                find_first_descendant_of(node, "selected_name").and_then(|s| s.child_by_field_name("package"))
            {
                let module = node_text(pkg, ctx.src);
                if !module.is_empty() {
                    push_import_as(ctx, path_last(&module), module);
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
    func_name: Some(func_name),
    class_name: Some(class_name),
    callee: Some(callee),
    import: Some(import),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_vhdl::LANGUAGE.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::VHDL
};

crate::plugin::register_row!(PLUGIN, SPEC);
