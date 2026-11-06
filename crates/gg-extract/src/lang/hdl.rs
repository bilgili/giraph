//! Verilog and SystemVerilog branches (batch B10), and `first_leaf_identifier`,
//! which LLVM IR shares: every `CBM_LANG_VERILOG` and
//! `CBM_LANG_SYSTEMVERILOG` case of `internal/cbm/` (codebase-memory-mcp @
//! d4980ad7570b, MIT) that feeds a retained D4 field.
//!
//! Owner: this module. The two rows (`lang/{verilog,systemverilog}.rs`) pick
//! hooks from here. Upstream gates each branch on both languages, except
//! `is_nested_verilog_call_wrapper`, which is Verilog only.
//!
//! The grammars have no `name` field on declarations (`FIELD_COUNT 0`
//! upstream, extract_defs.c:1111), so a name is found by node kind.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{DESCENDANT_MAX_DEPTH, find_child_by_kind, find_descendant_by_kind, first_leaf_identifier};
use crate::spec::ClassNameSite;

/// `cbm_resolve_func_name` Verilog/SystemVerilog branch (extract_defs.c:1116):
/// after the generic name, a `function_declaration` or `task_declaration` is
/// named by its first `simple_identifier` descendant (the parameters and the
/// return type come after the name).
pub(super) fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        matches!(node.kind(), "function_declaration" | "task_declaration")
            .then(|| find_descendant_by_kind(node, "simple_identifier", DESCENDANT_MAX_DEPTH))
            .flatten()
    })
}

/// `extract_class_def` Verilog/SystemVerilog branch (extract_defs.c:8035):
/// `type_declaration` takes the DIRECT-child `simple_identifier` (member and
/// enum identifiers precede the typedef name); a module, class, interface,
/// program, or package takes the first `simple_identifier` descendant.
pub(super) fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    match node.kind() {
        "type_declaration" => find_child_by_kind(node, "simple_identifier"),
        "module_declaration"
        | "class_declaration"
        | "interface_declaration"
        | "program_declaration"
        | "package_declaration" => find_descendant_by_kind(node, "simple_identifier", DESCENDANT_MAX_DEPTH),
        _ => None,
    }
}

/// `extract_hdl_callee` (extract_calls.c:1296): the call wrappers name their
/// callee by the first identifier leaf.
pub(super) fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    matches!(
        node.kind(),
        "function_subroutine_call" | "subroutine_call" | "tf_call" | "system_tf_call"
    )
    .then(|| first_leaf_identifier(node, ctx.src))
    .flatten()
}

/// `is_nested_verilog_call_wrapper` (extract_calls.c:2199): a `subroutine_call`
/// inside a `function_subroutine_call` is no call of its own (Verilog only).
#[cfg(feature = "lang-verilog")]
pub(super) fn call_skip(_ctx: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    node.kind() == "subroutine_call" && node.parent().is_some_and(|p| p.kind() == "function_subroutine_call")
}
