//! `swift` (batch B2): upstream row `CBM_LANG_SWIFT` and its special cases.
//! Grammar: crate `tree-sitter-swift` 0.7.1.

use tree_sitter::Node;

use super::common::{self};
use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::imports::parse_generic_imports;
use crate::spec::{ClassNameSite, Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_swift::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 3, // 3: declared implementations (`declared-implements-edges`)
    ..crate::rows::SWIFT
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    callee: Some(callee),
    bases: Some(bases),
    implements: Some(implements),
    func_name: Some(common::simple_identifier_func_name),
    class_name: Some(class_name),
    class_label: Some(class_label),
    decorator_wrapper: "modifiers",
    members: Some(members),
    ..LangHooks::NONE
};

/// Class names: `extract_class_def` (extract_defs.c:7896) and the definitions
/// walk `compute_class_qn` (extract_defs.c:11896) read the `type_identifier`
/// child. The unified `compute_class_qn` (extract_unified.c:1137) has no Swift
/// branch, so a Swift class pushes no call scope there.
fn class_name(node: Node<'_>, site: ClassNameSite) -> Option<Node<'_>> {
    match site {
        ClassNameSite::WalkScope => None,
        ClassNameSite::Def | ClassNameSite::DefScope => common::type_identifier_class_name(node),
    }
}

/// `emit_class_def` Swift rules (extract_defs.c:8193, 8204): a `struct_declaration`
/// is a Struct; so is a `class_declaration` whose `declaration_kind` is
/// `struct` (tree-sitter-swift parses struct, class, and actor alike).
fn class_label(ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    if node.kind() == "struct_declaration" {
        return "Struct";
    }
    if node.kind() == "class_declaration"
        && let Some(dk) = node.child_by_field_name("declaration_kind")
        && node_text(dk, ctx.src) == "struct"
    {
        return "Struct";
    }
    label
}

/// `cbm_extract_imports` Swift case (extract_imports.c:3856).
fn imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "import_declaration");
}

/// `extract_swift_callee` (extract_calls.c:430): the first named child of a
/// `call_expression` or `constructor_expression` when it is a name or a
/// navigation chain.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !matches!(node.kind(), "call_expression" | "constructor_expression") {
        return None;
    }
    let head = node.named_child(0)?;
    matches!(head.kind(), "simple_identifier" | "navigation_expression").then(|| node_text(head, ctx.src))
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}

/// Swift bases (`declared-implements-edges` D3): every `inheritance_specifier`
/// whose `inherits_from` is a `user_type`, its text cut at `<`. A
/// `function_type` and a `suppressed_constraint` (`~Copyable`) are no bases.
/// Deliberate deviation: upstream keeps the text of the first entry only,
/// with its type arguments. An empty result falls to the generic path.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut c = node.walk();
    node.children(&mut c)
        .filter(|k| k.kind() == "inheritance_specifier")
        .filter_map(|k| k.child_by_field_name("inherits_from"))
        .filter(|t| t.kind() == "user_type")
        .filter_map(|t| {
            let text = node_text(t, ctx.src);
            let text = text.split('<').next().unwrap_or("").trim().to_owned();
            (!text.is_empty()).then_some(text)
        })
        .take(15)
        .collect()
}

/// `declared-implements-edges` D3: a Swift superclass must come first, and a
/// struct, enum, actor, or extension has none. Those declare every base; a
/// class every base but the first; a protocol none.
fn implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if node.kind() != "class_declaration" {
        return Vec::new();
    }
    let skip = match node.child_by_field_name("declaration_kind").map(|k| k.kind()) {
        Some("struct" | "enum" | "actor" | "extension") => 0,
        Some("class") => 1,
        _ => return Vec::new(),
    };
    bases(ctx, node).into_iter().skip(skip).collect()
}
