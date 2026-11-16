//! `go` (batch B4): upstream row `CBM_LANG_GO` plus every `case CBM_LANG_GO`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: crate `tree-sitter-go` 0.25.0.
//!
//! Ported (see `PORTING.md`, "Batch B4"): the directory module QN
//! (`cbm_lang_module_is_dir`, helpers.c:1841), the keyword table (helpers.c:70),
//! `cbm_is_exported` (helpers.c:347), the `receiver` Method promotion of
//! `extract_func_def` (extract_defs.c:6998), the `type_spec` label
//! (extract_defs.c:8189), the struct `Field` defs (extract_defs.c:8571, 11047,
//! 11347), package variables (extract_defs.c:9771), `parse_go_imports`
//! (extract_imports.c:175), the chained selector callee (extract_calls.c:157),
//! and the call-reference candidate site (extract_usages.c:1653).

use tree_sitter::Node;

use super::b4_common::{method_scope_qn, receiver_method, type_spec_label};
use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::{node_text, path_last};
use crate::imports::{push_import_as, strip_quotes};
use crate::spec::{LangHooks, LangSpec};
use crate::usages::{is_direct_argument_value, paren_wrapped_direct_argument};

/// `go_keywords` (helpers.c:70).
const GO_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
    "true",
    "false",
    "nil",
    "iota",
    "append",
    "cap",
    "close",
    "complex",
    "copy",
    "delete",
    "imag",
    "len",
    "make",
    "new",
    "panic",
    "print",
    "println",
    "real",
    "recover",
];

pub(super) static HOOKS: LangHooks = LangHooks {
    module_is_dir: true,
    exported: Some(exported),
    keywords: GO_KEYWORDS,
    func_def: Some(receiver_method),
    func_qn: Some(method_scope_qn),
    class_label: Some(type_spec_label),
    vars: Some(vars),
    import: Some(imports),
    callee: Some(callee),
    usage_site: Some(usage_site),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_go::LANGUAGE.into()),
    hooks: &HOOKS,
    // 2: the output changed from the generic table path (D3); 3: the QN of a method holds its
    // receiver type (`node-key-collisions` D1).
    version: 3,
    ..crate::rows::GO
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `cbm_is_exported` (helpers.c:347): an upper-case first byte.
fn exported(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
}

/// `extract_vars_mainstream` Go case (extract_defs.c:9771): each direct
/// `var_spec` or `const_spec` of the declaration, named by its first `name`.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut c = node.walk();
    let specs: Vec<Node> = node.named_children(&mut c).collect();
    for spec in specs {
        if matches!(spec.kind(), "var_spec" | "const_spec")
            && let Some(n) = spec.child_by_field_name("name")
        {
            let name = node_text(n, ctx.src);
            push_var_def(ctx, &name, spec);
        }
    }
}

/// `parse_go_import_spec` (extract_imports.c:117): the `path` without quotes,
/// the alias or the last path segment as the local name. The cgo pseudo-package
/// `"C"` is no import.
fn import_spec(ctx: &mut ExtractCtx, spec: Node) {
    let Some(p) = spec.child_by_field_name("path") else {
        return;
    };
    let text = node_text(p, ctx.src);
    let path = strip_quotes(&text);
    if path.is_empty() || path == "C" {
        return;
    }
    let local = match spec.child_by_field_name("name") {
        Some(n) => node_text(n, ctx.src),
        None => path_last(path),
    };
    push_import_as(ctx, local, path.to_owned());
}

/// `parse_go_imports` (extract_imports.c:175): the `import_declaration` children
/// of the root, each with direct specs or a spec list.
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let decls: Vec<Node> = root
        .children(&mut c)
        .filter(|d| d.kind() == "import_declaration")
        .collect();
    for decl in decls {
        let mut c2 = decl.walk();
        let kids: Vec<Node> = decl.children(&mut c2).collect();
        for child in kids {
            match child.kind() {
                "import_spec" => import_spec(ctx, child),
                "import_spec_list" => {
                    let mut c3 = child.walk();
                    let specs: Vec<Node> = child.children(&mut c3).filter(|s| s.kind() == "import_spec").collect();
                    for s in specs {
                        import_spec(ctx, s);
                    }
                }
                _ => {}
            }
        }
    }
}

/// `resolve_chained_selector` (extract_calls.c:157): `pb.NewFooClient(conn).GetBar`
/// is `pb.NewFooClient.GetBar`.
fn chained_selector(ctx: &ExtractCtx, sel: Node) -> String {
    let (operand, field) = (sel.child_by_field_name("operand"), sel.child_by_field_name("field"));
    let (Some(operand), Some(field)) = (operand, field) else {
        return node_text(sel, ctx.src);
    };
    if operand.kind() != "call_expression" {
        return node_text(sel, ctx.src);
    }
    let method = node_text(field, ctx.src);
    let mut inner = operand;
    for _ in 0..4 {
        let Some(f) = inner.child_by_field_name("function") else {
            break;
        };
        if f.kind() == "selector_expression"
            && let Some(inner_op) = f.child_by_field_name("operand")
            && inner_op.kind() == "call_expression"
        {
            inner = inner_op;
            continue;
        }
        return format!("{}.{method}", node_text(f, ctx.src));
    }
    method
}

/// `extract_callee_from_fields` selector branch (extract_calls.c:286).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let f = node.child_by_field_name("function")?;
    (f.kind() == "selector_expression").then(|| chained_selector(ctx, f))
}

/// `call_reference_candidate_site` Go cases (extract_usages.c:1653, 1737).
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    match node.kind() {
        "field_identifier" => ancestors.split_last().is_some_and(|(&p, rest)| {
            p.kind() == "selector_expression"
                && p.child_by_field_name("field") == Some(node)
                && is_direct_argument_value(p, rest)
        }),
        "identifier" => is_direct_argument_value(node, ancestors) || paren_wrapped_direct_argument(node, ancestors),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    /// `node-key-collisions` D1: `extract_func_def` returns the QN after the
    /// `func_def` hook rewrote it, not the flat `<scope>.<name>`.
    #[test]
    fn extract_func_def_returns_the_hooked_qn() {
        let src = b"package util\n\nfunc (w *Widget) Bump() int { return 1 }\n";
        let mut p = tree_sitter::Parser::new();
        p.set_language(&(super::SPEC.grammar.unwrap())()).unwrap();
        let tree = p.parse(src, None).unwrap();
        let qn = crate::QnCtx { project: "" };
        let root = tree.root_node();
        let mut ctx = crate::ExtractCtx::new(
            src,
            "util/util.go",
            &qn,
            &super::SPEC,
            root,
            crate::FileFacts::default(),
        );
        let m = root
            .named_child(1)
            .filter(|m| m.kind() == "method_declaration")
            .unwrap();
        assert_eq!(
            crate::defs::extract_func_def(&mut ctx, m).as_deref(),
            Some("util.Widget.Bump")
        );
    }
}
