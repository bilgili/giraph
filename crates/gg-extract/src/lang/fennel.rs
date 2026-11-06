//! `fennel` (batch B5): upstream row `CBM_LANG_FENNEL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/fennel`.
//!
//! - Calls: `extract_lisp_callee` (extract_calls.c:1570, 855).
//! - Imports: `parse_lisp_imports` walks every list, because Fennel binds
//!   requires inside other forms (extract_imports.c:3886).
//! - The definitions use the generic `name` field. Not ported: the value
//!   usages (`is_reference_node` extract_usages.c:163, `is_fennel_fn_binding`
//!   extract_usages.c:584; design D4).

use super::common::{lisp_callee, parse_lisp_imports};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_lisp_imports),
    callee: Some(lisp_callee),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_fennel)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::FENNEL
};

crate::plugin::register_row!(PLUGIN, SPEC);
