//! `capnp` (batch B9): upstream row `CBM_LANG_CAPNP` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/capnp`.
//!
//! - Function name: the aliased `*_identifier` child by node kind
//!   (`cbm_resolve_func_name`, extract_defs.c:1155).
//! - Class name: `enum_identifier` for an enum, else `type_identifier`
//!   (`extract_class_def`, extract_defs.c:7968).
//! - Imports: `import_using` and `import_path` (`parse_capnp_imports`,
//!   extract_imports.c:3375).
//! - Variables: `const` has no module-parent table (helpers.c:1556).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::helpers::walk_all;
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
    grammar: Some(|| vendored!(tree_sitter_capnp)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::CAPNP
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// extract_defs.c:1155.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    let name_kind = match node.kind() {
        "struct" | "interface" => "type_identifier",
        "enum" => "enum_identifier",
        "method" => "method_identifier",
        _ => return None,
    };
    find_child_by_kind(node, name_kind)
}

/// extract_defs.c:7968. The scope functions have no Cap'n Proto branch.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    if site != ClassNameSite::Def {
        return None;
    }
    let kind = if node.kind() == "enum" {
        "enum_identifier"
    } else {
        "type_identifier"
    };
    find_child_by_kind(node, kind)
}

/// `parse_capnp_imports` (extract_imports.c:3375): the first `import_using` or
/// `import_path` of each branch; the walk does not enter the match.
fn imports(ctx: &mut ExtractCtx) {
    let mut found: Vec<Node> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.is_named() && matches!(node.kind(), "import_using" | "import_path") {
            found.push(node);
            return true;
        }
        false
    });
    for n in found {
        push_string_descendant_import(ctx, n);
    }
}
