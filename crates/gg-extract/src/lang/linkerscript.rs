//! `linkerscript` (batch B10): upstream row `CBM_LANG_LINKERSCRIPT` with its
//! special case as a `LangHook`. Grammar: vendored
//! `third_party/grammars/linkerscript`.
//!
//! - `extract_linkerscript_callee` (extract_calls.c:1552, 907): `callee`.
//!
//! Not ported (D4, value usages): extract_usages.c:166, 504, 1272 (`symbol`
//! occurrences and the assignment-target write rule).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

/// `extract_linkerscript_callee` (extract_calls.c:907): a linker script exposes
/// a builtin (`ALIGN(4)`) in the `function` field of a `call_expression`, as a
/// `symbol`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let function = node.child_by_field_name("function")?;
    (function.kind() == "symbol").then(|| node_text(function, ctx.src))
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_linkerscript)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::LINKERSCRIPT
};

crate::plugin::register_row!(PLUGIN, SPEC);
