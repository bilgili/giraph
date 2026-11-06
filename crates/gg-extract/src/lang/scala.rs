//! `scala` (batch B2): upstream row `CBM_LANG_SCALA` and its special cases.
//! Grammar: crate `tree-sitter-scala` 0.25.0.

use tree_sitter::Node;

use super::common::{self, JAVA_KEYWORDS};
use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::node_text;
use crate::imports::parse_generic_imports;
use crate::spec::{Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_scala::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 4, // 3: declared implementations (`declared-implements-edges`); 4: `callee-type-arguments`
    ..crate::rows::SCALA
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    vars: Some(vars),
    callee: Some(callee),
    keywords: JAVA_KEYWORDS,
    bases: Some(bases),
    implements: Some(implements),
    callee_first: Some(callee_first),
    members: Some(members),
    ..LangHooks::NONE
};

/// `cbm_extract_imports` Scala case (extract_imports.c:3796):
/// `parse_generic_imports(ctx, "import_declaration")`.
fn imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "import_declaration");
}

/// `extract_vars_jvm` Scala case (extract_defs.c:10003): the `pattern` field,
/// else the `name` field.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let n = node
        .child_by_field_name("pattern")
        .or_else(|| node.child_by_field_name("name"));
    if let Some(n) = n {
        push_var_def(ctx, &node_text(n, ctx.src), node);
    }
}

/// The constructed type of `new T(..)` (`extract_constructor_callee`,
/// extract_calls.c:221), then `extract_fp_callee` for Scala
/// (`extract_callee_lang_specific`, extract_calls.c:1605).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    common::constructor_child_callee(ctx, node).or_else(|| common::fp_callee(ctx, node))
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}

/// Scala bases (`declared-implements-edges` D3): one base per parent of the
/// `extends_clause`, under both parses of `extends A with B` (a flat clause or
/// one `compound_type`). Deliberate deviation: upstream keeps the raw clause
/// text as one base. An empty result falls to the generic path.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(ext) = node.child_by_field_name("extend") {
        let mut c = ext.walk();
        for t in ext.named_children(&mut c) {
            push_parent(ctx, t, &mut out);
        }
    }
    out.truncate(15);
    out
}

fn push_parent(ctx: &ExtractCtx, t: Node, out: &mut Vec<String>) {
    match t.kind() {
        "arguments" | "comment" | "annotation" | "type_arguments" => {}
        "compound_type" => {
            let mut c = t.walk();
            let parts: Vec<Node> = t
                .children_by_field_name("base", &mut c)
                .chain(t.children_by_field_name("extra", &mut t.walk()))
                .collect();
            for p in parts {
                push_parent(ctx, p, out);
            }
        }
        "generic_type" => {
            if let Some(inner) = t.child_by_field_name("type") {
                push_parent(ctx, inner, out);
            }
        }
        "annotated_type" | "applied_constructor_type" => {
            let mut c = t.walk();
            let inner: Vec<Node> = t.named_children(&mut c).collect();
            for i in inner {
                if !matches!(i.kind(), "annotation" | "arguments") {
                    push_parent(ctx, i, out);
                    break;
                }
            }
        }
        _ => {
            let text = node_text(t, ctx.src);
            let text = text.split('[').next().unwrap_or("").trim().to_owned();
            if !text.is_empty() {
                out.push(text);
            }
        }
    }
}

/// `declared-implements-edges` D3: every parent after the first of a class,
/// object, or enum is a mixed-in trait. A trait declares none: its parents
/// stay inheritance, as an interface's do.
fn implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if !matches!(
        node.kind(),
        "class_definition" | "object_definition" | "enum_definition"
    ) {
        return Vec::new();
    }
    bases(ctx, node).into_iter().skip(1).collect()
}

/// Callee of a call with type arguments (`callee-type-arguments` D2): a
/// `generic_function` whose `function` is an `identifier` or a
/// `field_expression` gives that text (`foo[Int]` is `foo`, `Mem.make[Int]`
/// is `Mem.make`). Upstream records nothing for these calls.
fn callee_first(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let g = node
        .child_by_field_name("function")
        .filter(|f| f.kind() == "generic_function")?;
    let f = g
        .child_by_field_name("function")
        .filter(|f| matches!(f.kind(), "identifier" | "field_expression"))?;
    Some(node_text(f, ctx.src))
}
