//! `wit` (batch B9): upstream row `CBM_LANG_WIT` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/wit`.
//!
//! - Definitions: an `export_item` or `import_item` is a function only when it
//!   holds a `func_type`; otherwise the walk descends into it
//!   (`walk_defs`, extract_defs.c:12572).
//! - Imports: `use_item` (`parse_wit_imports`, extract_imports.c:3676).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::DefWalk;
use crate::helpers::walk_all;
use crate::helpers::{DESCENDANT_MAX_DEPTH, find_descendant_by_kind, find_first_descendant_of, node_text};
use crate::imports::push_import;
use crate::spec::{Flow, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(def),
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_wit)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::WIT
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:12572: an export or import of a non-function type (an
/// interface) is not a function; descend so its body is still walked.
fn def<'t>(ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if matches!(node.kind(), "export_item" | "import_item")
        && find_descendant_by_kind(node, "func_type", DESCENDANT_MAX_DEPTH).is_none()
    {
        let enclosing = ctx.enclosing_class_qn.clone();
        s.push_children_reverse(node, &enclosing);
        return Flow::Handled;
    }
    Flow::Generic
}

/// `parse_wit_imports` (extract_imports.c:3676): the first `id` of the
/// `use_path` of each `use_item`; the walk does not enter the match.
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "use_item" {
            found.push(node);
            return true;
        }
        false
    });
    for n in found {
        let id = find_first_descendant_of(n, "use_path").and_then(|p| find_first_descendant_of(p, "id"));
        if let Some(id) = id {
            let m = node_text(id, ctx.src);
            if !m.is_empty() {
                push_import(ctx, m);
            }
        }
    }
}
