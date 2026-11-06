//! `kconfig` (batch B7): upstream row `CBM_LANG_KCONFIG`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-kconfig` 1.3.0.
//!
//! - Imports: `parse_kconfig_imports` (extract_imports.c:3910, 3224): each
//!   named `source` node gives its quoted path.

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};

/// `parse_kconfig_imports` (extract_imports.c:3224).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.is_named() && node.kind() == "source" {
            found.push(node);
        }
        false
    });
    for n in found {
        push_string_descendant_import(ctx, n);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_kconfig::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::KCONFIG
};

crate::plugin::register_row!(PLUGIN, SPEC);
