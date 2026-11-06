//! `hyprlang` (batch B9): upstream row `CBM_LANG_HYPRLANG` and its import
//! branch (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/hyprlang`.
//!
//! - Imports: `source = path` (`parse_hyprlang_imports`,
//!   extract_imports.c:3739). The `string` child keeps the blank after `=`
//!   (the grammar puts it in the string); upstream does not trim it.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::imports::{push_import, strip_quotes};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_hyprlang)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::HYPRLANG
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `parse_hyprlang_imports` (extract_imports.c:3739): each `source` node; the
/// walk does not enter it.
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "source" {
            found.push(node);
            return true;
        }
        false
    });
    for n in found {
        let text = node_text(find_first_descendant_of(n, "string").unwrap_or(n), ctx.src);
        let path = strip_quotes(&text);
        if !path.is_empty() {
            push_import(ctx, path.to_owned());
        }
    }
}
