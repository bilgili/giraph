//! `func` (batch B6): upstream row `CBM_LANG_FUNC` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/func`.
//!
//! - Calls: a `function_application` is named by its `function` field,
//!   whatever the kind of that node (`extract_func_callee`
//!   extract_calls.c:1374, 1638).
//! - Not ported: the value usages (the parameter binding, extract_usages.c:885;
//!   design D4).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

/// `extract_func_callee` (extract_calls.c:1374).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "function_application" {
        return None;
    }
    node.child_by_field_name("function").map(|f| node_text(f, ctx.src))
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_func)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::FUNC
};

crate::plugin::register_row!(PLUGIN, SPEC);
