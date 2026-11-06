//! `protobuf` (batch B9): upstream row `CBM_LANG_PROTOBUF` and its branch
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/protobuf`.
//!
//! - Function name: the `rpc_name` child when the node has no `name` field
//!   (`func_name_node`, extract_defs.c:241: upstream's generic name path, which
//!   only a Protobuf `rpc` reaches). The same fallback names a class member
//!   function (`resolve_method_name`, extract_defs.c:8613).
//! - Class name: `service_name`, `message_name`, or `enum_name` child
//!   (`extract_class_def`, extract_defs.c:7900). The scope functions
//!   (`compute_class_qn`) have no Protobuf branch, so a nested message does
//!   not extend the scope.

use tree_sitter::Node;

use super::common::def_site_child;
use crate::helpers::find_child_by_kind;
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    method_name: Some(rpc_name),
    class_name: Some(class_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_proto)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::PROTOBUF
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `func_name_node` (extract_defs.c:238): the generic name, then `rpc_name`.
fn func_name(node: Node) -> Option<Node> {
    crate::defs::func_name_node(node).or_else(|| rpc_name(node))
}

/// extract_defs.c:241.
fn rpc_name(node: Node) -> Option<Node> {
    find_child_by_kind(node, "rpc_name")
}

/// extract_defs.c:7900.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    def_site_child(node, site, &["service_name", "message_name", "enum_name"])
}
