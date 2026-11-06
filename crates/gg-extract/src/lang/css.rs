//! `css` (batch B8): upstream row `CBM_LANG_CSS` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-css`
//! 0.25.0.
//!
//! - Imports: `parse_css_imports` (extract_imports.c:3846, 3028).
//! - Calls: a `call_expression` names its callee in a `function_name` child
//!   (`extract_css_callee` extract_calls.c:1548, 896; callee expression
//!   extract_calls.c:4159). The generic keyword table holds `var`, and the
//!   `function_name` role overrides it (`primary_callee_name_is_allowed`
//!   extract_calls.c:4323), so `var(--x)` is a call: `resolvable_builtins`.
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:130,
//!   callee leaf extract_calls.c:4242; design D4).

use super::b8_common::{function_name_callee, parse_css_imports};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_css_imports),
    callee: Some(function_name_callee),
    resolvable_builtins: &["var"],
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_css::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::CSS
};

crate::plugin::register_row!(PLUGIN, SPEC);
