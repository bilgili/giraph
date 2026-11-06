//! `java` (batch B2): upstream row `CBM_LANG_JAVA` and its special cases.
//! Grammar: crate `tree-sitter-java` 0.23.5.

use tree_sitter::Node;

use super::common::{self, JAVA_KEYWORDS};
use crate::ExtractCtx;
use crate::defs::{find_class_body, push_var_def};
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::imports::push_import;
use crate::spec::{Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_java::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 3, // 3: declared implementations (`declared-implements-edges`)
    ..crate::rows::JAVA
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    vars: Some(vars),
    usage_site: Some(usage_site),
    exported: Some(common::is_exported_upper),
    keywords: JAVA_KEYWORDS,
    bases: Some(common::bases),
    implements: Some(common::jvm_interfaces),
    module_is_dir: true,
    decorator_wrapper: "modifiers",
    member_body: Some(member_body),
    members: Some(members),
    ..LangHooks::NONE
};

/// `parse_java_imports` (extract_imports.c:1298): the `scoped_identifier` (or
/// `identifier`) of each root `import_declaration`.
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids.into_iter().filter(|k| k.kind() == "import_declaration") {
        let mut c2 = node.walk();
        let path = node
            .children(&mut c2)
            .find(|k| matches!(k.kind(), "scoped_identifier" | "identifier"))
            .map(|k| node_text(k, ctx.src));
        if let Some(path) = path.filter(|p| !p.is_empty()) {
            push_import(ctx, path);
        }
    }
}

/// `find_class_member_body` (extract_defs.c:8545): an enum keeps its constants
/// in `enum_body` and its methods, fields, and nested types in the
/// `enum_body_declarations` child.
fn member_body(class: Node<'_>) -> Option<Node<'_>> {
    let body = find_class_body(class)?;
    if body.kind() == "enum_body" {
        return Some(find_child_by_kind(body, "enum_body_declarations").unwrap_or(body));
    }
    Some(body)
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}

/// `extract_vars_mainstream` Java case (extract_defs.c:9791) with
/// `extract_java_field_name` (extract_defs.c:9306).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(name) = common::java_field_name(ctx, node) {
        push_var_def(ctx, &name, node);
    }
}

/// The callee of a `method_reference` (`call_reference_candidate_site` is
/// absent for Java; the callable-reference descriptor of `handle_calls`,
/// extract_calls.c:3912, 4375, and `handle_usages`, extract_usages.c:2677).
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    common::is_callable_reference_name(true, node, ancestors)
}
