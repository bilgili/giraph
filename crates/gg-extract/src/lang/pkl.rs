//! `pkl` (batch B9): upstream row `CBM_LANG_PKL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/pkl`.
//!
//! - Function name: the `identifier` of the `methodHeader` of a `classMethod`
//!   or `objectMethod` (`cbm_resolve_func_name`, extract_defs.c:1228).
//! - Class name: the `identifier` child (`extract_class_def`,
//!   extract_defs.c:7913).
//! - Calls: `extract_pkl_callee` (extract_calls.c:1203), resolved first and
//!   unconditionally (extract_calls.c:2228): a node without a callee is no
//!   call, so `call_skip` and `callee_first` use one resolver.
//! - Imports: `parse_pkl_imports` (extract_imports.c:3312).
//! - Variables: `classProperty` and `objectProperty` have no module-parent
//!   table (helpers.c:1556).
//! - Not ported: the value-usage occurrence rule (extract_usages.c:501;
//!   value usages are dropped, design D4).

use tree_sitter::Node;

use super::common::def_site_child;
use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_string_descendant_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    class_name: Some(class_name),
    call_skip: Some(call_skip),
    callee_first: Some(callee),
    import: Some(imports),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_pkl)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::PKL
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:1228 (after the generic name).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if !matches!(node.kind(), "classMethod" | "objectMethod") {
        return None;
    }
    let header = find_child_by_kind(node, "methodHeader")?;
    find_child_by_kind(header, "identifier")
}

/// extract_defs.c:7913.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    def_site_child(node, site, &["identifier"])
}

/// `extract_pkl_callee` (extract_calls.c:1203). The access nodes are calls
/// only with an `argumentList`; a qualified call keeps a plain-name receiver
/// (`utils.fallback`), a receiver that is itself a call is dropped.
fn pkl_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let nk = node.kind();
    if nk == "newExpr" {
        // `new { ... }` with an inferred type has no declaredType child.
        return find_child_by_kind(node, "declaredType").map(|d| node_text(d, ctx.src));
    }
    let qualified = nk == "qualifiedAccessExpr";
    if !qualified && nk != "unqualifiedAccessExpr" {
        return None;
    }
    find_child_by_kind(node, "argumentList")?;
    let recv = node.child_by_field_name("receiver");
    let mut c = node.walk();
    let name = node
        .named_children(&mut c)
        .filter(|k| Some(*k) != recv)
        .find(|k| k.kind() == "identifier")?;
    let mn = node_text(name, ctx.src);
    if mn.is_empty() {
        return None;
    }
    let Some(recv) = recv.filter(|_| qualified) else {
        return Some(mn);
    };
    if recv.kind() == "unqualifiedAccessExpr" && find_child_by_kind(recv, "argumentList").is_none() {
        let rt = node_text(recv, ctx.src);
        if !rt.is_empty() {
            return Some(format!("{rt}.{mn}"));
        }
    }
    Some(mn)
}

fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    pkl_callee(ctx, node)
}

/// extract_calls.c:2228: `NULL` means "not a call", with no fall-through to the
/// generic field and first-identifier paths.
fn call_skip(ctx: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    pkl_callee(ctx, node).is_none()
}

/// `parse_pkl_imports` (extract_imports.c:3312).
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if matches!(node.kind(), "extendsOrAmendsClause" | "importClause" | "importExpr") {
            found.push(node);
        }
        false
    });
    for n in found {
        push_string_descendant_import(ctx, n);
    }
}
