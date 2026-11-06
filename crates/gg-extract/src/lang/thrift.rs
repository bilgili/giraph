//! `thrift` (batch B9): upstream row `CBM_LANG_THRIFT` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/thrift`.
//!
//! - Function name: the first `identifier` child, after the generic name
//!   (`cbm_resolve_func_name`, extract_defs.c:1147). `service_definition` is a
//!   function kind and a class kind; the function branch runs first.
//! - Class name: the first `identifier` child (`extract_class_def`,
//!   extract_defs.c:7912).
//! - Imports: `include_statement` and `cpp_include_statement` children of the
//!   root (`parse_thrift_imports`, extract_imports.c:3358).
//! - Variables: `const_definition` has no module-parent table
//!   (helpers.c:1556), so no module variable.

use tree_sitter::Node;

use super::common::def_site_child;
use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::imports::push_string_descendant_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    class_name: Some(class_name),
    import: Some(imports),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_thrift)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::THRIFT
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:1147 (shared with Smithy).
fn func_name(node: Node) -> Option<Node> {
    crate::defs::func_name_node(node).or_else(|| find_child_by_kind(node, "identifier"))
}

/// extract_defs.c:7912.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    def_site_child(node, site, &["identifier"])
}

/// `parse_thrift_imports` (extract_imports.c:3358): direct children of the root.
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids {
        if matches!(node.kind(), "include_statement" | "cpp_include_statement") {
            push_string_descendant_import(ctx, node);
        }
    }
}
