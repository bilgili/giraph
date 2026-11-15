//! `slang` (batch B10): upstream row `CBM_LANG_SLANG` with its special
//! cases as `LangHooks`. Grammar: crate `tree-sitter-slang` 0.3.1`.
//! The C declarator rules live in `lang/c_family.rs`; this row reuses them
//! (extract_defs.c:724, 5579 and helpers.c:1156; see `docs/port-status.md`).
//!
//! First-party divergence (`slang-first-class`): the data row is the patched
//! row `rows_first_party::SLANG` (D2); a namespace and an `extension` open a
//! scope (D1, D3); `slang_imports` records the module imports (D4) that the
//! resolver `slang_resolve` reads (D5).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::imports::{generic_import, push_import};
use crate::lang::b1::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    defs_done: Some(c_family::defs_done),
    import: Some(slang_imports),
    namespace_kinds: &["namespace_definition", "extension_specifier"],
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    ..LangHooks::NONE
};

/// Slang imports (D4): `#include` through `c_family::c_imports`; each
/// top-level `import a.b;` and `__exported import a.b;` as the module text
/// `a.b`, also recorded in `FileFacts::slang_modules`; a string import
/// (`import "p.slang";`, an `import_declaration`) keeps the generic import.
fn slang_imports(ctx: &mut ExtractCtx) {
    c_family::c_imports(ctx);
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids {
        match node.kind() {
            "import_statement" => {
                let mut c = node.walk();
                let text = node
                    .named_children(&mut c)
                    .filter(|k| k.kind() == "identifier")
                    .map(|k| node_text(k, ctx.src))
                    .collect::<Vec<_>>()
                    .join(".");
                if !text.is_empty() {
                    ctx.facts.slang_modules.push(text.clone());
                    push_import(ctx, text);
                }
            }
            "import" | "import_declaration" => generic_import(ctx, node),
            _ => {}
        }
    }
}

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_slang::LANGUAGE_SLANG.into()),
    hooks: &HOOKS,
    resolver: Some(&crate::slang_resolve::SLANG_RESOLVER),
    // The hooks change the output of the generic table path (D3); 3:
    // qualified bases (`cpp-qualified-calls-and-bases` D3); 4: the
    // first-party rules of `slang-first-class`.
    version: 4,
    ..crate::rows_first_party::SLANG
};

crate::plugin::register_row!(PLUGIN, SPEC);
