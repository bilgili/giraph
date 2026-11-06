//! `squirrel` (batch B3): upstream row `CBM_LANG_SQUIRREL` (lang_specs.c) and
//! its `case CBM_LANG_SQUIRREL` branches (codebase-memory-mcp @ d4980ad7570b,
//! MIT). Grammar: vendored `third_party/grammars/squirrel`.
//!
//! The grammar gives a function, a class, and an enum their name as a plain
//! `identifier` child, and gives a class no body node: its
//! `member_declaration` children wrap the methods. Ported: the function name
//! (extract_defs.c:809), the class name (extract_defs.c:8053), the base class
//! after `extends` (extract_defs.c:4630), the class itself as body
//! (extract_defs.c:8489), the `member_declaration` unwrap
//! (extract_defs.c:8902), the method name (extract_defs.c:8658, the same
//! lookup as the function name), and the generic keyword table
//! (helpers.c:305), and the generic spec imports (extract_imports.c:3995).
//! Dropped: the class variables and the module variables (a root of the
//! Squirrel grammar is not a module-level parent, helpers.c:1562), so
//! `local_declaration` makes no Variable.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `cbm_resolve_func_name`, Cairo / D / Odin / Squirrel branch
/// (extract_defs.c:809): the name is the `identifier` child.
fn func_name(node: Node) -> Option<Node> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    matches!(
        node.kind(),
        "function_definition" | "function_signature" | "function_declaration" | "procedure_declaration"
    )
    .then(|| find_child_by_kind(node, "identifier"))
    .flatten()
}

/// `extract_class_def`, Squirrel case (extract_defs.c:8053): `class_declaration`
/// and `enum_declaration` carry the name on an `identifier` child.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    if site != ClassNameSite::Def {
        return None;
    }
    find_child_by_kind(node, "identifier")
}

/// `find_class_body`, Squirrel branch (extract_defs.c:8489): the members are
/// direct children of the class node.
fn class_body(node: Node) -> Option<Node> {
    Some(node)
}

/// `extract_class_methods`, Squirrel branch (extract_defs.c:8902): the method
/// is the `function_declaration` inside a `member_declaration`.
fn member(node: Node) -> Node {
    if node.kind() == "member_declaration" {
        find_child_by_kind(node, "function_declaration").unwrap_or(node)
    } else {
        node
    }
}

/// `extract_base_classes`, Squirrel branch (extract_defs.c:4630): the
/// `identifier` child that follows the `extends` keyword.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut seen_extends = false;
    let mut c = node.walk();
    for child in node.children(&mut c) {
        match child.kind() {
            "extends" => seen_extends = true,
            "identifier" if seen_extends => {
                let base = node_text(child, ctx.src);
                if !base.is_empty() {
                    return vec![base];
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

static HOOKS: LangHooks = LangHooks {
    bases: Some(bases),
    func_name: Some(func_name),
    method_name: Some(func_name),
    class_name: Some(class_name),
    class_body_node: Some(class_body),
    member: Some(member),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_squirrel)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B3 (D3)
    ..crate::rows::SQUIRREL
};

crate::plugin::register_row!(PLUGIN, SPEC);
