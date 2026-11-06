//! `erlang` (batch B4): upstream row `CBM_LANG_ERLANG` plus every
//! `case CBM_LANG_ERLANG` branch that feeds a retained field
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-erlang`
//! 0.15.0.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the macro and record names
//! (extract_defs.c:10157), `extract_erlang_callee` (extract_calls.c:563), and the
//! `module_attribute` imports (extract_imports.c:3837). The `atom` and `var`
//! reference kinds of `extract_usages.c:128` feed value usages, which the port drops.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::node_text;
use crate::imports::parse_generic_imports;
use crate::spec::{LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    vars: Some(vars),
    import: Some(|ctx| parse_generic_imports(ctx, "module_attribute")),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_erlang::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::ERLANG
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `extract_erlang_callee` (extract_calls.c:563): the text of the first child of
/// a `call`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call" {
        return None;
    }
    Some(node_text(node.child(0)?, ctx.src))
}

/// `extract_vars_config` Erlang case (extract_defs.c:10157): a `pp_define` or
/// `record_decl` is named by its first `atom`, `var`, or `macro_lhs` child.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if !matches!(node.kind(), "pp_define" | "record_decl") {
        return;
    }
    let mut c = node.walk();
    let first = node
        .named_children(&mut c)
        .find(|k| matches!(k.kind(), "atom" | "var" | "macro_lhs"));
    if let Some(k) = first {
        let name = node_text(k, ctx.src);
        push_var_def(ctx, &name, node);
    }
}
