//! `crystal` (batch B4): upstream row `CBM_LANG_CRYSTAL` plus every
//! `case CBM_LANG_CRYSTAL` branch that feeds a retained field
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Heavy, opt-in grammar: vendored
//! `third_party/grammars/crystal`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): `parse_crystal_imports`
//! (extract_imports.c:3432) and the default variable fallback
//! (extract_defs.c:10379). The binding table of `extract_usages.c:494` and the
//! spawn pattern of `spawn_patterns.c:363` feed dropped fields.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_crystal)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::CRYSTAL
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `parse_crystal_imports` (extract_imports.c:3432): `require "./path"`.
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.is_named() && node.kind() == "require" {
            found.push(node);
            return true;
        }
        false
    });
    for n in found {
        push_string_descendant_import(ctx, n);
    }
}
