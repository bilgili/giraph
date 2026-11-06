//! `powershell` (batch B7): upstream row `CBM_LANG_POWERSHELL`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-powershell` 0.26.3.
//!
//! - Function name: `function_statement` has no `name` field; the name is its
//!   `function_name` child (`cbm_resolve_func_name`, extract_defs.c:799).
//! - Class name: `class_statement` and `enum_statement` are named by their
//!   first `simple_name` child (`extract_class_def`, extract_defs.c:7937,
//!   8060). Only the class def asks; the scope QN does not
//!   (`compute_class_qn`, extract_defs.c:11885).
//! - Bases: `class Dog : Animal` lists the `simple_name` children after the
//!   first `:` token up to the `{` (`extract_base_classes`, extract_defs.c:4710).
//! - Calls: a `command` is named by its `command_name` child
//!   (`extract_powershell_callee`, extract_calls.c:920, 1577).
//! - Imports: `using module|namespace|assembly X`: the last `generic_token`
//!   of the `using` command (`parse_powershell_imports`, extract_imports.c:2530,
//!   3880).
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).
//! - Not ported (design D4): `is_reference_node` variables
//!   (extract_usages.c:141), the case-insensitive binding key
//!   (extract_usages.c:1722), the function binding scope (extract_usages.c:2315),
//!   and process-spawn facts (spawn_patterns.c:377).

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_import;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};
use tree_sitter::Node;

/// `MAX_BASES_MINUS_1` (extract_defs.c:23).
const MAX_BASES_MINUS_1: usize = 15;

/// `cbm_resolve_func_name`, `CBM_LANG_POWERSHELL` (extract_defs.c:799).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        (node.kind() == "function_statement")
            .then(|| find_child_by_kind(node, "function_name"))
            .flatten()
    })
}

/// `extract_class_def`, `CBM_LANG_POWERSHELL` (extract_defs.c:7937).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    (site == ClassNameSite::Def)
        .then(|| find_child_by_kind(node, "simple_name"))
        .flatten()
}

/// `extract_base_classes`, `CBM_LANG_POWERSHELL` (extract_defs.c:4710).
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    if node.kind() != "class_statement" {
        return out;
    }
    let mut seen_colon = false;
    let mut c = node.walk();
    for child in node.children(&mut c) {
        if out.len() >= MAX_BASES_MINUS_1 {
            break;
        }
        match child.kind() {
            ":" => seen_colon = true,
            "{" => break,
            "simple_name" if seen_colon => {
                let t = node_text(child, ctx.src);
                if !t.is_empty() {
                    out.push(t);
                }
            }
            _ => {}
        }
    }
    out
}

/// `extract_powershell_callee` (extract_calls.c:920).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "command" {
        return None;
    }
    let mut c = node.walk();
    node.named_children(&mut c)
        .find(|n| n.kind() == "command_name")
        .map(|n| node_text(n, ctx.src))
}

/// `parse_powershell_imports` (extract_imports.c:2530).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() != "command" {
            return false;
        }
        let is_using = node
            .child_by_field_name("command_name")
            .is_some_and(|n| node_text(n, ctx.src) == "using");
        if is_using {
            // The last `generic_token` under the command is the module,
            // namespace, or assembly.
            let mut last: Option<(usize, String)> = None;
            walk_all(node, |c| {
                if c.kind() == "generic_token" {
                    let t = node_text(c, ctx.src);
                    let sb = c.start_byte();
                    if !t.is_empty()
                        && !matches!(t.as_str(), "module" | "namespace" | "assembly")
                        && last.as_ref().is_none_or(|(s, _)| sb > *s)
                    {
                        last = Some((sb, t));
                    }
                }
                false
            });
            found.extend(last.map(|(_, t)| t));
        }
        true // commands do not nest imports
    });
    for t in found {
        push_import(ctx, t);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    callee: Some(callee),
    bases: Some(bases),
    class_name: Some(class_name),
    func_name: Some(func_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_powershell::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::POWERSHELL
};

crate::plugin::register_row!(PLUGIN, SPEC);
