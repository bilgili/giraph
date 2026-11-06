//! `vimscript` (batch B8): upstream row `CBM_LANG_VIMSCRIPT` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/vimscript`.
//!
//! - Definitions: the name of a `function_definition` is the first named child
//!   of its `function_declaration`, else its own first named child
//!   (`resolve_vimscript_func_name` extract_defs.c:351, 377).
//! - Module variables: VimScript has no module-parent table (helpers.c:1556),
//!   so the row mints no module variable (`no_module_variables`).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:86,
//!   155, the `a:` parameter binding extract_usages.c:2231; design D4).

use tree_sitter::Node;

use crate::defs::func_name_node;
use crate::helpers::find_child_by_kind;
use crate::spec::{LangHooks, LangSpec};

/// `resolve_vimscript_func_name` (extract_defs.c:351), after the generic name.
fn func_name(node: Node) -> Option<Node> {
    func_name_node(node).or_else(|| {
        if node.kind() != "function_definition" {
            return None;
        }
        if let Some(decl) = find_child_by_kind(node, "function_declaration")
            && let Some(first) = decl.named_child(0)
        {
            return Some(first);
        }
        node.named_child(0)
    })
}

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_vim)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::VIMSCRIPT
};

crate::plugin::register_row!(PLUGIN, SPEC);
