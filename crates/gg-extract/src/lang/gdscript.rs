//! `gdscript` (batch B3): upstream row `CBM_LANG_GDSCRIPT` (lang_specs.c)
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/gdscript`.
//!
//! The extractor has no `case CBM_LANG_GDSCRIPT` branch. The row takes the
//! generic paths and the generic keyword table (helpers.c:305), and the
//! spec-driven imports (`extends`, `class_name`; extract_imports.c:3995). The
//! row lists `variable_statement` as a field kind, so a typed class member is
//! a `Field` (extract_defs.c:11040) and an untyped one a class `Variable`
//! (extract_defs.c:10382, the default name lookup of `extract_var_names`).
//! A script root is not a module-level parent (helpers.c:1562), so
//! module-level `var` and `const` make no Variable.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec, kind_in};

/// `extract_var_names` default fallback (extract_defs.c:10382): the `name`
/// field, else the first `identifier` child. A member that
/// `extract_class_fields` made a `Field` (same line) is not minted again
/// (`extract_class_variables`, extract_defs.c:11459). Nothing at module level.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if node.parent() == Some(ctx.root) {
        return;
    }
    let line = u32::try_from(node.start_position().row + 1).expect("line number exceeds u32");
    if kind_in(node, ctx.spec.field_node_types)
        && ctx
            .facts
            .defs
            .iter()
            .any(|d| d.label == "Field" && d.start_line == line)
    {
        return;
    }
    let name_node = node.child_by_field_name("name").or_else(|| {
        let mut c = node.walk();
        node.named_children(&mut c).find(|k| k.kind() == "identifier")
    });
    if let Some(n) = name_node {
        let name = node_text(n, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_gdscript)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B3 (D3)
    ..crate::rows::GDSCRIPT
};

crate::plugin::register_row!(PLUGIN, SPEC);
