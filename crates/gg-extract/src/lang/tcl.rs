//! `tcl` (batch B7): upstream row `CBM_LANG_TCL` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/tcl`.
//!
//! - Class name: `namespace eval Name {...}` has no `name` field; the name is
//!   the simple word after `eval` in its `word_list` (`extract_class_def`,
//!   extract_defs.c:8100). Only the class def asks; the scope QN does not
//!   (`compute_class_qn`, extract_defs.c:11885).
//! - Imports: `parse_tcl_imports` (extract_imports.c:3895, 2852): the first
//!   argument of a `source` command.
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).
//! - Not ported (design D4): `is_reference_node` substitutions
//!   (extract_usages.c:177), the procedure-parameter binding
//!   (extract_usages.c:900), the substitution key (extract_usages.c:1741),
//!   process-spawn facts (spawn_patterns.c:371, 668).

use crate::ExtractCtx;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_import;
use crate::imports::strip_quotes;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};
use tree_sitter::Node;

/// `extract_class_def`, `CBM_LANG_TCL` (extract_defs.c:8100): the second
/// `simple_word` of the `word_list` ("eval" first).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    let wl = find_child_by_kind(node, "word_list")?;
    let mut c = wl.walk();
    wl.children(&mut c).filter(|w| w.kind() == "simple_word").nth(1)
}

/// `parse_tcl_imports` (extract_imports.c:2852).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "command"
            && node
                .child_by_field_name("name")
                .is_some_and(|n| node_text(n, ctx.src) == "source")
            && let Some(args) = node.child_by_field_name("arguments")
        {
            let mut c = args.walk();
            for arg in args.named_children(&mut c) {
                let text = node_text(arg, ctx.src);
                let module = strip_quotes(&text);
                if !module.is_empty() {
                    found.push(module.to_owned());
                    break;
                }
            }
        }
        false
    });
    for m in found {
        push_import(ctx, m);
    }
}

static HOOKS: LangHooks = LangHooks {
    class_name: Some(class_name),
    import: Some(imports),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_tcl)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::TCL
};

crate::plugin::register_row!(PLUGIN, SPEC);
