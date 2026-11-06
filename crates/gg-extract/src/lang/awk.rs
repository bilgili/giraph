//! `awk` (batch B7): upstream row `CBM_LANG_AWK` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/awk`.
//!
//! - Module variables: AWK has no module-parent table (helpers.c:1556), so
//!   `extract_variables` mints no module variable (helpers.c:1651).
//! - Not ported (design D4): the lexical binding table
//!   (`awk_binding_nodes`, extract_usages.c:493).

use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_awk)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::AWK
};

crate::plugin::register_row!(PLUGIN, SPEC);
