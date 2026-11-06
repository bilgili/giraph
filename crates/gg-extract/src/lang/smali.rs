//! `smali` (batch B2): upstream row `CBM_LANG_SMALI` and its special cases.
//! Grammar: vendored `third_party/grammars/smali`.

use tree_sitter::Node;

use super::common::{self};
use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::helpers::find_first_descendant_of;
use crate::helpers::node_text;
use crate::imports::push_import;
use crate::spec::{ClassNameSite, Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_smali)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::SMALI
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    bases: Some(common::bases),
    func_name: Some(func_name),
    class_name: Some(class_name),
    // `push_class_body_children` (extract_defs.c:11986) never takes a body for
    // Smali: the walk still visits the direct `method_definition` children, so
    // methods stay file-level Functions. `member_body` is therefore `None`;
    // `common::class_member_body` returns the class node for the member passes.
    members: Some(members),
    ..LangHooks::NONE
};

/// `cbm_resolve_func_name` Smali branch (extract_defs.c:1103):
/// `method_definition` > `method_signature` > `method_identifier`.
fn func_name(node: Node<'_>) -> Option<Node<'_>> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "method_definition" {
        return None;
    }
    let sig = find_child_by_kind(node, "method_signature")?;
    find_child_by_kind(sig, "method_identifier")
}

/// `extract_class_def` Smali branch (extract_defs.c:8000):
/// `class_definition` > `class_directive` > `class_identifier`. The
/// `compute_class_qn` functions have no Smali branch.
fn class_name(node: Node<'_>, site: ClassNameSite) -> Option<Node<'_>> {
    if site != ClassNameSite::Def {
        return None;
    }
    let dir = find_child_by_kind(node, "class_directive")?;
    find_child_by_kind(dir, "class_identifier")
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}

/// `smali_demangle_descriptor` (extract_imports.c:3562): drop a leading `L`
/// and a trailing `;`, turn `/` into `.`.
fn demangle_descriptor(desc: &str) -> String {
    let d = desc.strip_prefix('L').unwrap_or(desc);
    let d = d.strip_suffix(';').unwrap_or(d);
    d.replace('/', ".")
}

/// `parse_smali_imports` (extract_imports.c:3589): the `class_identifier` of
/// each `super_directive` and `implements_directive`.
fn imports(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "super_directive" | "implements_directive") {
            if let Some(cid) = find_first_descendant_of(node, "class_identifier") {
                let m = demangle_descriptor(&node_text(cid, ctx.src));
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
