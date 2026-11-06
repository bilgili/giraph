//! `pony` (batch B4): upstream row `CBM_LANG_PONY` plus every `case CBM_LANG_PONY`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/pony`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the `identifier` child as method name
//! (extract_defs.c:977, 8646) and as class name (extract_defs.c:7913), the
//! promotion of a function inside a class to a Method (extract_defs.c:7049), the
//! default variable fallback (extract_defs.c:10379), and the spec-driven imports
//! (extract_imports.c:3995).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::Def;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::spec::{ClassNameSite, LangHooks, LangSpec, kind_in};

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    func_name: Some(func_name),
    method_name: Some(func_name),
    func_def: Some(func_def),
    class_name: Some(|node, site| {
        (site == ClassNameSite::Def)
            .then(|| find_child_by_kind(node, "identifier"))
            .flatten()
    }),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_pony)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::PONY
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `cbm_resolve_func_name` (extract_defs.c:977): `fun`, `new`, and FFI methods
/// have no `name` field; the name is the first `identifier` child.
fn func_name(node: Node) -> Option<Node> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    matches!(node.kind(), "method" | "constructor" | "ffi_method")
        .then(|| find_child_by_kind(node, "identifier"))
        .flatten()
}

/// `extract_func_def` Pony branch (extract_defs.c:7049): a function declared
/// inside a class-like node is a Method whose `parent_class` is that class.
fn func_def(ctx: &ExtractCtx, node: Node, def: &mut Def) {
    if def.label != "Function" {
        return;
    }
    let mut cur = node.parent();
    while let Some(p) = cur {
        if kind_in(p, ctx.spec.class_node_types) {
            "Method".clone_into(&mut def.label);
            if let Some(cn) = find_child_by_kind(p, "identifier") {
                let cname = node_text(cn, ctx.src);
                if !cname.is_empty() {
                    def.parent = Some(ctx.fqn(Some(&cname)));
                }
            }
            return;
        }
        cur = p.parent();
    }
}
