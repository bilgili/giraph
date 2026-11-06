//! `apex` (batch B2): upstream row `CBM_LANG_APEX`. The extractor has no
//! `CBM_LANG_APEX` branch; the language takes the `default` paths of the
//! shared functions: generic keywords (helpers.c:305), the spec-driven import
//! scan (extract_imports.c:3992), and the default variable-name fallback
//! (extract_defs.c:10386), and the generic member path (`extract_class_fields`). Grammar: crate `tree-sitter-sfapex` 2.4.0.

use super::common::{self};
use tree_sitter::Node;

use crate::ExtractCtx;
use crate::spec::{Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_sfapex::apex::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 3, // 3: declared implementations (`declared-implements-edges`)
    ..crate::rows::APEX
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    bases: Some(common::bases),
    implements: Some(common::jvm_interfaces),
    members: Some(members),
    ..LangHooks::NONE
};

/// The generic member path of `emit_class_def` (extract_defs.c:8157): methods, typed fields,
/// and class variables.
fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}
