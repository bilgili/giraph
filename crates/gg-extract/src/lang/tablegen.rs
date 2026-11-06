//! `tablegen` (batch B10): upstream row `CBM_LANG_TABLEGEN` with its special
//! case as a `LangHook`. Grammar: vendored `third_party/grammars/tablegen`.
//!
//! - `parse_tablegen_imports` (extract_imports.c:3943, 3415): `import`.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};

/// `parse_tablegen_imports` (extract_imports.c:3415): `include "path.td"` at
/// any depth. The walk does not descend into an include.
fn import(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if node.is_named() && matches!(node.kind(), "include_directive" | "include") {
            push_string_descendant_import(ctx, node);
            continue;
        }
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(import),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_tablegen)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::TABLEGEN
};

crate::plugin::register_row!(PLUGIN, SPEC);
