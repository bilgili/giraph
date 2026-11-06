//! `just` (batch B7): upstream row `CBM_LANG_JUST` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-just` 0.2.0.
//!
//! - Function name: a `recipe` is named by the `name` field of its
//!   `recipe_header` (`cbm_resolve_func_name`, extract_defs.c:848).
//! - Calls: a recipe `dependency` names the referenced recipe by its `name`
//!   field or first named child (`extract_just_callee`, extract_calls.c:1469,
//!   1662). The call descriptor of a dependency (extract_calls.c:4216) is
//!   dropped (design D4).
//! - Imports: `parse_just_imports` (extract_imports.c:3916, 3252): the direct
//!   `import` children of the root.

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `cbm_resolve_func_name`, `CBM_LANG_JUST` (extract_defs.c:848).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        if node.kind() != "recipe" {
            return None;
        }
        find_child_by_kind(node, "recipe_header")?.child_by_field_name("name")
    })
}

/// `extract_just_callee` (extract_calls.c:1469).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "dependency" {
        return None;
    }
    let n = node.child_by_field_name("name").or_else(|| node.named_child(0))?;
    Some(node_text(n, ctx.src))
}

/// `parse_just_imports` (extract_imports.c:3252).
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).filter(|n| n.kind() == "import").collect();
    for n in kids {
        push_string_descendant_import(ctx, n);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    callee: Some(callee),
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_just::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::JUST
};

crate::plugin::register_row!(PLUGIN, SPEC);
