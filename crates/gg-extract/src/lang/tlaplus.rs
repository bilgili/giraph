//! `tlaplus` (batch B10): upstream row `CBM_LANG_TLAPLUS` with its special case
//! as a `LangHook`. Grammar: crate `tree-sitter-tlaplus` 1.5.0.
//!
//! - `parse_tlaplus_imports` (extract_imports.c:3964, 3615): `import`.
//!
//! Not ported (D4, value usages): extract_usages.c:180, 477 (`identifier_ref`
//! occurrences).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::{node_text, path_last};
use crate::imports::push_import_as;
use crate::spec::{LangHooks, LangSpec};

/// `parse_tlaplus_imports` (extract_imports.c:3615): `EXTENDS Foo, Bar` and
/// `INSTANCE Foo` import each named `identifier_ref` or `identifier` child; each
/// module maps to a sibling `Foo.tla`. The walk does not descend into the node.
fn import(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "extends" | "instance") {
            let mut c = node.walk();
            let kids: Vec<Node> = node.named_children(&mut c).collect();
            for k in kids
                .into_iter()
                .filter(|k| matches!(k.kind(), "identifier_ref" | "identifier"))
            {
                let module = node_text(k, ctx.src);
                if !module.is_empty() {
                    push_import_as(ctx, path_last(&module), module);
                }
            }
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
    grammar: Some(|| tree_sitter_tlaplus::LANGUAGE.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::TLAPLUS
};

crate::plugin::register_row!(PLUGIN, SPEC);
