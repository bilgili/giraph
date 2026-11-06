//! Helpers that several batch B9 languages share (codebase-memory-mcp @
//! d4980ad7570b, MIT): the config-language variable walk, the config class
//! def, and the child-kind name fallbacks of the IDL languages. The generic
//! upstream defaults live in the core (`defs`, `imports`, `helpers`).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::{extract_var_names, new_def};
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{ClassNameSite, Flow, kind_in};

/// The name node of a class-type node that has no `name` field, for the
/// definition site only: `extract_class_def` (extract_defs.c:7863) has the
/// branch; neither `compute_class_qn` (extract_defs.c:11885,
/// extract_unified.c:1137) does. The first of `kinds` that the node has as a
/// direct child names it.
pub(super) fn def_site_child<'t>(node: Node<'t>, site: ClassNameSite, kinds: &[&str]) -> Option<Node<'t>> {
    if site != ClassNameSite::Def {
        return None;
    }
    kinds.iter().find_map(|k| find_child_by_kind(node, k))
}

/// Node kinds that `walk_variables_iter` (extract_defs.c:10700) descends into.
const CONFIG_CONTAINERS: &[&str] = &[
    "document",
    "block_node",
    "block_mapping",
    "stream",
    "table",
    "table_array_element",
    "section",
    "object",
    "array",
    "pair",
    "element",
    "content",
];

/// `walk_variables_iter` (extract_defs.c:10700): the variable walk of the
/// config languages with nested structure (YAML, TOML, INI, JSON). A child of
/// a variable kind is a variable when its parent is a module-level node
/// (`cbm_is_module_level_p`, helpers.c:1651; the row passes `module_level`).
/// The walk reads the children of a node last to first, so the variables of
/// one node come out in reverse source order, as upstream's.
pub(super) fn walk_config_variables(ctx: &mut ExtractCtx, module_level: fn(&str) -> bool) {
    let spec = ctx.spec;
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        let parent_is_module = module_level(node.kind());
        for child in kids.into_iter().rev() {
            if parent_is_module && kind_in(child, spec.variable_node_types) {
                extract_var_names(ctx, child);
            }
            if CONFIG_CONTAINERS.contains(&child.kind()) {
                stack.push(child);
            }
        }
    }
}

/// The text of the first direct child of one of `kinds`
/// (`find_toml_key_name`, extract_defs.c:7378).
pub(super) fn first_child_text(ctx: &ExtractCtx, node: Node, kinds: &[&str]) -> Option<String> {
    let mut c = node.walk();
    node.children(&mut c)
        .find(|k| kinds.contains(&k.kind()))
        .map(|k| node_text(k, ctx.src))
}

/// `extract_class_fields` (extract_defs.c:11040) for a schema language
/// (`extract_schema_field`, extract_defs.c:10994): every member of the class
/// body whose kind is a field kind carries its name on a plain child, so the
/// generic typed-member path would skip it. One `Field` def per member with a
/// name; `type_of` gives the optional return type. The class has no methods
/// and no class variables, so this is the whole member pass.
pub(super) fn schema_members<'t>(
    ctx: &mut ExtractCtx<'t>,
    class: Node<'t>,
    class_qn: &str,
    name_of: fn(Node<'t>) -> Option<Node<'t>>,
    type_of: fn(Node<'t>) -> Option<Node<'t>>,
) -> Flow {
    let spec = ctx.spec;
    if spec.field_node_types.is_empty() {
        return Flow::Handled;
    }
    let Some(body) = crate::defs::class_body(spec, class) else {
        return Flow::Handled;
    };
    let mut c = body.walk();
    let members: Vec<Node<'t>> = body.named_children(&mut c).collect();
    for child in members {
        if !kind_in(child, spec.field_node_types) {
            continue;
        }
        let Some(name_node) = name_of(child) else { continue };
        let name = node_text(name_node, ctx.src);
        if name.is_empty() {
            continue;
        }
        let mut def = new_def(ctx, child, "Field", &name, format!("{class_qn}.{name}"));
        def.parent = Some(class_qn.to_owned());
        def.return_type = type_of(child).map(|t| node_text(t, ctx.src));
        ctx.facts.defs.push(def);
    }
    Flow::Handled
}
