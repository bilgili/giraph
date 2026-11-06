//! `move` (batch B6): upstream row `CBM_LANG_MOVE` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/move`.
//!
//! - Imports: every `use_declaration` of the tree; the module is the
//!   `argument` field, else the first `identifier` below the node
//!   (`parse_move_imports` extract_imports.c:3537, 3958). The leading hex
//!   address parses as an error node, so only the module name is read.
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_first_descendant_of, node_text};
use crate::imports::push_import;
use crate::spec::{LangHooks, LangSpec};

/// `parse_move_imports` (extract_imports.c:3537).
fn parse_imports(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    let mut found: Vec<String> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() != "use_declaration" {
            return false;
        }
        let arg = node
            .child_by_field_name("argument")
            .or_else(|| find_first_descendant_of(node, "identifier"));
        found.extend(arg.map(|a| node_text(a, src)));
        true
    });
    for module in found {
        if !module.is_empty() {
            push_import(ctx, module);
        }
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_move)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::MOVE
};

crate::plugin::register_row!(PLUGIN, SPEC);
