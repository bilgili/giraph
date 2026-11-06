//! `dart` (batch B2): upstream row `CBM_LANG_DART` and its special cases.
//! Grammar: vendored `third_party/grammars/dart`.

use tree_sitter::Node;

use super::common::{self};
use crate::ExtractCtx;
use crate::defs::DefWalk;
use crate::helpers::find_child_by_kind;
use crate::helpers::find_first_descendant_of;
use crate::helpers::node_text;
use crate::imports::push_import;
use crate::imports::strip_quotes;
use crate::spec::{Flow, LangHooks, LangSpec};
use crate::unified::{ScopeKind, Walk, compute_func_qn};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_dart)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::DART
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    def: Some(def_hook),
    import: Some(imports),
    callee: Some(callee),
    bases: Some(common::bases),
    func_name: Some(func_name),
    members: Some(members),
    boundary: Some(boundary),
    ..LangHooks::NONE
};

/// Dart `function_signature` and `method_signature` carry the name as an
/// `identifier` child (a `method_signature` wraps a `function_signature`):
/// `compute_func_qn` (extract_unified.c:1027), which names the call scope.
fn func_name(node: Node<'_>) -> Option<Node<'_>> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    match node.kind() {
        "function_signature" => find_child_by_kind(node, "identifier"),
        "method_signature" => {
            let sig = find_child_by_kind(node, "function_signature")?;
            find_child_by_kind(sig, "identifier")
        }
        _ => None,
    }
}

/// `walk_defs` unnamed extension (`is_dart_unnamed_extension`,
/// extract_defs.c:11944; `push_dart_unnamed_extension_members`,
/// extract_defs.c:11958): `extension on T { ... }` has no name, so its members
/// are walked as file-level declarations. A `method_signature` member is
/// replaced by its `function_signature`, which has the name.
fn def_hook<'t>(_ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "extension_declaration" || node.child_by_field_name("name").is_some() {
        return Flow::Generic;
    }
    let enclosing = _ctx.enclosing_class_qn.clone();
    if let Some(body) = node.child_by_field_name("body") {
        let mut c = body.walk();
        let kids: Vec<Node<'t>> = body.named_children(&mut c).collect();
        for child in kids.into_iter().rev() {
            if child.kind() == "method_signature" {
                if let Some(sig) = find_child_by_kind(child, "function_signature") {
                    s.push(sig, enclosing.clone());
                }
                continue;
            }
            s.push(child, enclosing.clone());
        }
    }
    Flow::Handled
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}

/// `parse_dart_imports` (extract_imports.c:1796): the first `string_literal`
/// under each root `import_or_export`, without its quotes.
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids.into_iter().filter(|k| k.kind() == "import_or_export") {
        if let Some(uri) = find_first_descendant_of(node, "string_literal") {
            let path = strip_quotes(&node_text(uri, ctx.src)).to_owned();
            if !path.is_empty() {
                push_import(ctx, path);
            }
        }
    }
}

/// `extract_dart_callee` (extract_calls.c:1040): an invocation `selector` is
/// named by the identifier that precedes it; a `new_expression` by its type.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "selector" => {
            let prev = node.prev_named_sibling()?;
            (prev.kind() == "identifier").then(|| node_text(prev, ctx.src))
        }
        "new_expression" => {
            let head = node.named_child(0)?;
            matches!(head.kind(), "identifier" | "type_identifier").then(|| node_text(head, ctx.src))
        }
        _ => None,
    }
}

/// `push_boundary_scopes` Dart branch (extract_unified.c:2543): the
/// `function_signature` and its `function_body` are siblings, so a scope at the
/// signature never covers the body. Push the function scope at the body, named
/// after the preceding signature.
fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    if node.kind() != "function_body" {
        return;
    }
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if matches!(p.kind(), "function_signature" | "method_signature") {
            if let Some(qn) = compute_func_qn(ctx, walk, p) {
                walk.push(ScopeKind::Func, depth, Some(qn));
            }
            return;
        }
        prev = p.prev_sibling();
    }
}
