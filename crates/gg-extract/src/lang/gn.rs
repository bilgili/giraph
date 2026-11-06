//! `gn` (batch B7): upstream row `CBM_LANG_GN` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/gn`.
//!
//! - Imports: `parse_gn_imports` (extract_imports.c:3913, 3238): the path of an
//!   `import_statement`, such as `import("//build/x.gni")`.
//! - Not ported (design D4): the write-site table (`gn_write_nodes`,
//!   extract_usages.c:503).

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};

/// `parse_gn_imports` (extract_imports.c:3238).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "import_statement" {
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
    grammar: Some(|| vendored!(tree_sitter_gn)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::GN
};

crate::plugin::register_row!(PLUGIN, SPEC);
