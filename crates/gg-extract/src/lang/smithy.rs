//! `smithy` (batch B9): upstream row `CBM_LANG_SMITHY` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/smithy`.
//!
//! - Function name: the first `identifier` child, after the generic name
//!   (`cbm_resolve_func_name`, extract_defs.c:1147).
//! - Class name: the first `identifier` child (`extract_class_def`,
//!   extract_defs.c:7912).
//! - Imports: `use_statement` (`parse_smithy_imports`, extract_imports.c:3706).

use tree_sitter::Node;

use super::common::def_site_child;
use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, find_first_descendant_of, node_text};
use crate::imports::push_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    class_name: Some(class_name),
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_smithy)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::SMITHY
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:1147.
fn func_name(node: Node) -> Option<Node> {
    crate::defs::func_name_node(node).or_else(|| find_child_by_kind(node, "identifier"))
}

/// extract_defs.c:7912.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    def_site_child(node, site, &["identifier"])
}

/// `parse_smithy_imports` (extract_imports.c:3706): the shape id of a
/// `use_statement`, `com.example#Shape` as `com.example.Shape`.
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "use_statement" {
            found.push(node);
            return true;
        }
        false
    });
    for n in found {
        let sid =
            find_first_descendant_of(n, "absolute_root_shape_id").or_else(|| find_first_descendant_of(n, "shape_id"));
        if let Some(sid) = sid {
            let m = node_text(sid, ctx.src).replace('#', ".");
            if !m.is_empty() {
                push_import(ctx, m);
            }
        }
    }
}
