//! `ocaml` (batch B5): upstream row `CBM_LANG_OCAML` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-ocaml` 0.24.2 (`LANGUAGE_OCAML`).
//!
//! - Definitions: a `value_definition` is named by the `pattern` field of its
//!   `let_binding` (`resolve_ocaml_func_name`, extract_defs.c:368, 346).
//!   The row's class node types carry no `name` field and upstream has no OCaml
//!   class-name branch, so OCaml yields no class definition.
//! - Calls: `extract_fp_callee` (extract_calls.c:1604, 368).
//! - Imports: only `open_module` (extract_imports.c:3843); the row's `include`
//!   node type is not read.
//! - Scope: only the outermost `value_definition` pushes a function scope; a
//!   nested `let ... in` has no definition (extract_unified.c:2439).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:126,
//!   `is_exact_language_binding` extract_usages.c:862), the parameter types
//!   (extract_defs.c:5130, 5165; dropped field), the enclosing function kinds
//!   and module parents (helpers.c:910, 1592; they gate test definitions, and
//!   a `value_definition` has no variable name), and the process-spawn table
//!   (spawn_patterns.c:367; no spawn edges in v1).

use tree_sitter::Node;

use super::common::fp_callee;
use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::imports::parse_generic_imports;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for OCaml (extract_defs.c:368).
fn func_name(node: Node) -> Option<Node> {
    if let Some(n) = node.child_by_field_name("name") {
        return Some(n);
    }
    if node.kind() != "value_definition" {
        return None;
    }
    find_child_by_kind(node, "let_binding")?.child_by_field_name("pattern")
}

fn parse_imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "open_module");
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    callee: Some(fp_callee),
    func_name: Some(func_name),
    outer_func_only: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_ocaml::LANGUAGE_OCAML.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::OCAML
};

crate::plugin::register_row!(PLUGIN, SPEC);
