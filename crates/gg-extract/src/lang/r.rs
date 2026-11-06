//! `r` (batch B6): upstream row `CBM_LANG_R` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-r`
//! 1.2.0.
//!
//! - Definitions: a `function_definition` is named by the left side of the
//!   `binary_operator` it is the value of; a bare function value has no name
//!   (`cbm_resolve_func_name` extract_defs.c:774, `resolve_r_func_name`
//!   extract_defs.c:596).
//! - Variables: `extract_r_vars` (extract_defs.c:9901, 10298): the left side
//!   of an assignment whose value is not a function.
//! - Calls: `module$fn(x)` is the callee `module.fn`
//!   (`extract_callee_from_fields` extract_calls.c:314).
//! - Imports: `parse_r_imports` (extract_imports.c:1668, 1611, 1581):
//!   `library`, `require`, `requireNamespace`, `loadNamespace`, `source`, and
//!   `box::use`.
//! - Not ported: the `inside_import` boundary of the unified walk
//!   (extract_unified.c:2191; it only silences ordinary usages, design D4)
//!   and the process-spawn table (spawn_patterns.c:351; no spawn edges in v1).
//!   The module-parent table (helpers.c:1620, `program`) is the generic root
//!   walk of the core.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::walk_named;
use crate::helpers::{node_text, path_last};
use crate::imports::{push_import_as, strip_quotes};
use crate::spec::{LangHooks, LangSpec};

/// The left side of an R binary operator: `left`, `lhs`, then the first named
/// child (extract_defs.c:596, 9901).
fn left_side(node: Node) -> Option<Node> {
    node.child_by_field_name("left")
        .or_else(|| node.child_by_field_name("lhs"))
        .or_else(|| node.named_child(0))
}

/// `cbm_resolve_func_name` for R (extract_defs.c:774): the generic name runs
/// first; for a `function_definition` the result is `resolve_r_func_name`
/// alone, so the `function` keyword that the grammar tags as `name` is never
/// the name.
fn func_name(node: Node) -> Option<Node> {
    if node.kind() == "function_definition" {
        let parent = node.parent()?;
        return if parent.kind() == "binary_operator" {
            left_side(parent)
        } else {
            None
        };
    }
    crate::defs::func_name_node(node)
}

/// `extract_r_vars` (extract_defs.c:9901).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut c = node.walk();
    if node.named_children(&mut c).any(|k| k.kind() == "function_definition") {
        return;
    }
    if let Some(left) = left_side(node)
        && matches!(left.kind(), "identifier" | "constant" | "string")
    {
        let name = node_text(left, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

/// `r_push_import` (extract_imports.c:1581): the module text without quotes,
/// a trailing `[symbols]` list, and trailing blanks.
fn push_module(ctx: &mut ExtractCtx, raw: &str) {
    if raw.is_empty() {
        return;
    }
    let mut module = strip_quotes(raw);
    if let Some(i) = module.find('[') {
        module = &module[..i];
    }
    let module = module.trim_end_matches([' ', '\t', '\n']);
    if !module.is_empty() {
        push_import_as(ctx, path_last(module), module.to_owned());
    }
}

/// `r_collect_imports` (extract_imports.c:1611).
fn parse_imports(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    let mut found: Vec<String> = Vec::new();
    walk_named(ctx.root, |node| {
        if node.kind() != "call" {
            return;
        }
        let (Some(f), Some(args)) = (
            node.child_by_field_name("function"),
            node.child_by_field_name("arguments"),
        ) else {
            return;
        };
        let mut c = args.walk();
        let arguments: Vec<Node> = args.named_children(&mut c).filter(|a| a.kind() == "argument").collect();
        match f.kind() {
            "namespace_operator" => {
                // `box::use(mod[syms], pkg/path[syms], ...)`: one import per argument.
                let is_box_use = match (f.child_by_field_name("lhs"), f.child_by_field_name("rhs")) {
                    (Some(l), Some(r)) => node_text(l, src) == "box" && node_text(r, src) == "use",
                    _ => false,
                };
                if is_box_use {
                    found.extend(
                        arguments
                            .iter()
                            .filter_map(|a| a.child_by_field_name("value"))
                            .map(|v| node_text(v, src)),
                    );
                }
            }
            "identifier" => {
                let name = node_text(f, src);
                if matches!(
                    name.as_str(),
                    "library" | "require" | "requireNamespace" | "loadNamespace" | "source"
                ) {
                    // The first positional argument only.
                    found.extend(
                        arguments
                            .first()
                            .and_then(|a| a.child_by_field_name("value"))
                            .map(|v| node_text(v, src)),
                    );
                }
            }
            _ => {}
        }
    });
    for raw in found {
        push_module(ctx, &raw);
    }
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    import: Some(parse_imports),
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_r::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::R
};

crate::plugin::register_row!(PLUGIN, SPEC);
