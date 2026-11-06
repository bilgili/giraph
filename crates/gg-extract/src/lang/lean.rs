//! `lean` (batch B5): upstream row `CBM_LANG_LEAN` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/lean` (heavy, opt-in).
//!
//! - Definitions: the name is the `declId` identifier, else the `name`
//!   field, else the first `ident` child (`resolve_lean_func_name`,
//!   extract_defs.c:524, 380).
//! - Calls: an `apply` in a type position is no call
//!   (`lean_is_in_type_position`, extract_calls.c:2217, 117).
//! - Imports: `import` nodes of the root (extract_imports.c:3862).
//! - Not ported: the value usages (the `binder` occurrence rule
//!   extract_usages.c:490; design D4) and the enclosing function kinds and
//!   module parents (helpers.c:922, 1628; they gate test definitions and
//!   module variables, and the row has no variable node types).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::find_child_by_kind;
use crate::imports::parse_generic_imports;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Lean (extract_defs.c:524).
fn func_name(node: Node) -> Option<Node> {
    let name = node.child_by_field_name("name");
    if name.is_some() {
        return name;
    }
    // `resolve_lean_func_name` (extract_defs.c:401).
    if let Some(decl_id) = node.child_by_field_name("declId") {
        return Some(
            find_child_by_kind(decl_id, "ident")
                .or_else(|| decl_id.named_child(0))
                .unwrap_or(decl_id),
        );
    }
    find_child_by_kind(node, "ident")
}

/// `LEAN_MAX_PARENT_DEPTH` (extract_calls.c:22).
const MAX_PARENT_DEPTH: usize = 20;

/// `lean_is_in_type_position` (extract_calls.c:117): inside a binder, or at a
/// declaration before the end of its `type` field.
fn call_skip(_ctx: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    if node.kind() != "apply" {
        return false;
    }
    let mut cur = node.parent();
    for _ in 0..MAX_PARENT_DEPTH {
        let Some(c) = cur else {
            return false;
        };
        match c.kind() {
            "explicit_binder" | "implicit_binder" | "instance_binder" => return true,
            "def" | "theorem" | "instance" | "abbrev" | "structure" | "inductive" => {
                // No `type` annotation: allow the call.
                let Some(ty) = c.child_by_field_name("type") else {
                    return false;
                };
                // An apply that starts after the annotation is a value.
                return node.start_byte() <= ty.end_byte();
            }
            _ => {}
        }
        cur = c.parent();
    }
    false
}

fn parse_imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "import");
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    func_name: Some(func_name),
    call_skip: Some(call_skip),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_lean)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::LEAN
};

crate::plugin::register_row!(PLUGIN, SPEC);
