//! `zig` (batch B4): upstream row `CBM_LANG_ZIG` plus every `case CBM_LANG_ZIG`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/zig`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the `test_declaration` name
//! (extract_defs.c:374, 338), the struct, enum, and union name of the
//! enclosing `variable_declaration` (extract_defs.c:8125), the default variable
//! fallback (extract_defs.c:10379), and `parse_zig_imports`
//! (extract_imports.c:1855).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, find_first_descendant_of};
use crate::imports::{push_import, strip_quotes};
use crate::spec::{ClassNameSite, LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    func_name: Some(func_name),
    method_name: Some(func_name),
    class_name: Some(class_name),
    import: Some(imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_zig)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::ZIG
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `resolve_zig_test_name` (extract_defs.c:338): `test "name"` is named by the
/// `string_content` of its `string`.
fn func_name(node: Node) -> Option<Node> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if node.kind() != "test_declaration" {
        return None;
    }
    find_child_by_kind(find_child_by_kind(node, "string")?, "string_content")
}

/// `extract_class_def` Zig branch (extract_defs.c:8125): `const Foo = struct {...}`
/// names the container by the `identifier` of its parent `variable_declaration`.
fn class_name(node: Node, site: ClassNameSite) -> Option<Node> {
    if site != ClassNameSite::Def {
        return None;
    }
    let parent = node.parent().filter(|p| p.kind() == "variable_declaration")?;
    find_child_by_kind(parent, "identifier")
}

/// `parse_zig_imports` (extract_imports.c:1855): every `builtin_function` whose
/// text starts with `@import` or `@cImport` imports its first `string`.
fn imports(ctx: &mut ExtractCtx) {
    let mut paths = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "builtin_function" {
            let bf = node_text(node, ctx.src);
            if (bf.starts_with("@import") || bf.starts_with("@cImport"))
                && let Some(s) = find_first_descendant_of(node, "string")
            {
                let text = node_text(s, ctx.src);
                let path = strip_quotes(&text);
                if !path.is_empty() {
                    paths.push(path.to_owned());
                }
            }
        }
        false
    });
    for p in paths {
        push_import(ctx, p);
    }
}
