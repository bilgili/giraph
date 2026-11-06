//! `plsql` (batch B6): upstream row `CBM_LANG_PLSQL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/plsql`.
//!
//! - Definitions: a function or procedure node names itself with the
//!   `fnc_name` or `prc_name` field (`cbm_resolve_func_name`
//!   extract_defs.c:1091).
//! - Classes: a package, type, or trigger names itself with the
//!   `package_name`, `type_name`, or `trigger_name` field (`extract_class_def`
//!   extract_defs.c:8022; the `Def` site only, as no scope walk has the
//!   branch).
//! - Calls: a `ref_call` is named by its `referenced_element`:
//!   `<ref_name_parent>.<ref_name>`, else the `ref_name`, else the whole
//!   element (`extract_plsql_callee` extract_calls.c:957, 1583).
//! - Variables: the language has no module-parent table (helpers.c:1556),
//!   and the row lists no variable kind.
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:201,
//!   the call-argument `parameter` skip extract_usages.c:1176; design D4).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `cbm_resolve_func_name` for PL/SQL (extract_defs.c:1091): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    func_name_node(node)
        .or_else(|| node.child_by_field_name("fnc_name"))
        .or_else(|| node.child_by_field_name("prc_name"))
}

/// `extract_class_def` PL/SQL branch (extract_defs.c:8022).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    ["package_name", "type_name", "trigger_name"]
        .iter()
        .find_map(|f| node.child_by_field_name(f))
}

/// `extract_plsql_callee` (extract_calls.c:957).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "ref_call" {
        return None;
    }
    let reference = find_child_by_kind(node, "referenced_element")?;
    let parent = reference.child_by_field_name("ref_name_parent");
    let name = reference.child_by_field_name("ref_name");
    if let (Some(p), Some(n)) = (parent, name) {
        let (p, n) = (node_text(p, ctx.src), node_text(n, ctx.src));
        if !p.is_empty() && !n.is_empty() {
            return Some(format!("{p}.{n}"));
        }
    }
    Some(node_text(name.unwrap_or(reference), ctx.src))
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    func_name: Some(func_name),
    class_name: Some(class_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_plsql)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::PLSQL
};

crate::plugin::register_row!(PLUGIN, SPEC);
