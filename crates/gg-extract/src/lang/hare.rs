//! `hare` (batch B4): upstream row `CBM_LANG_HARE` plus every `case CBM_LANG_HARE`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/hare`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the `identifier` child as type name
//! (extract_defs.c:8055), the default variable fallback (extract_defs.c:10379),
//! and `parse_hare_imports` (extract_imports.c:2466).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::helpers::walk_all;
use crate::imports::push_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    class_name: Some(|node, site| {
        (site == ClassNameSite::Def)
            .then(|| find_child_by_kind(node, "identifier"))
            .flatten()
    }),
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_hare)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::HARE
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `parse_hare_imports` (extract_imports.c:2466): each `use_statement` imports
/// its first `identifier` or `scoped_identifier` named child.
fn imports(ctx: &mut ExtractCtx) {
    let mut mods: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() != "use_statement" {
            return false;
        }
        let mut c = node.walk();
        let first = node
            .named_children(&mut c)
            .find(|k| matches!(k.kind(), "identifier" | "scoped_identifier"));
        mods.extend(first);
        true
    });
    for m in mods {
        let text = node_text(m, ctx.src);
        if !text.is_empty() {
            push_import(ctx, text);
        }
    }
}
