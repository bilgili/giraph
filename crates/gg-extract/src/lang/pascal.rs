//! `pascal` (batch B6): upstream row `CBM_LANG_PASCAL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/pascal`.
//!
//! - Definitions: a `defProc` carries its name on the `name` field of its
//!   `header` (`cbm_resolve_func_name` extract_defs.c:836).
//! - Classes: a `declClass` or `declIntf` has no name of its own; the `name`
//!   field of the enclosing `declType` names it (`extract_class_def`
//!   extract_defs.c:7943, 8118; the `Def` site only, as no scope walk has the
//!   branch).
//! - Bases: the named `parent` children of a `declClass`
//!   (`extract_base_classes` extract_defs.c:4746).
//! - Imports: the `moduleName` children of every `declUses` of the tree
//!   (`parse_pascal_imports` extract_imports.c:2498, 3877).
//! - Variables: the language has no module-parent table (helpers.c:1556), so
//!   no module variable is minted (`no_module_variables`).
//! - Not ported: the value usages (the `pascal_proc` occurrence rule
//!   extract_usages.c:491, the case-insensitive binding key
//!   extract_usages.c:1723; design D4).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::node_text;
use crate::helpers::walk_all;
use crate::imports::push_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Pascal (extract_defs.c:836): the generic name
/// first.
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = func_name_node(node) {
        return Some(n);
    }
    if node.kind() == "defProc" {
        return node.child_by_field_name("header")?.child_by_field_name("name");
    }
    None
}

/// `extract_class_def` Pascal branch (extract_defs.c:7943).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    let parent = node.parent()?;
    if parent.kind() == "declType" {
        return parent.child_by_field_name("name");
    }
    None
}

/// `extract_base_classes` Pascal branch (extract_defs.c:4746): every named
/// child tagged `parent` (the parentheses carry the tag as well).
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if node.kind() != "declClass" {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut c = node.walk();
    if c.goto_first_child() {
        loop {
            if c.field_name() == Some("parent") && c.node().is_named() {
                let text = node_text(c.node(), ctx.src);
                if !text.is_empty() {
                    out.push(text);
                }
            }
            if !c.goto_next_sibling() {
                break;
            }
        }
    }
    out
}

/// `parse_pascal_imports` (extract_imports.c:2498).
fn parse_imports(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    let mut found: Vec<String> = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() != "declUses" {
            return false;
        }
        let mut c = node.walk();
        found.extend(
            node.named_children(&mut c)
                .filter(|k| k.kind() == "moduleName")
                .map(|k| node_text(k, src)),
        );
        true
    });
    for module in found {
        if !module.is_empty() {
            push_import(ctx, module);
        }
    }
}

static HOOKS: LangHooks = LangHooks {
    bases: Some(bases),
    import: Some(parse_imports),
    func_name: Some(func_name),
    class_name: Some(class_name),
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_pascal)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::PASCAL
};

crate::plugin::register_row!(PLUGIN, SPEC);
