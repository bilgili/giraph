//! `fish` (batch B7): upstream row `CBM_LANG_FISH` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-fish` 3.6.0.
//!
//! - Module variables: Fish has no module-parent table (helpers.c:1556), so
//!   `extract_variables` mints no module variable (helpers.c:1651).
//! - Not ported (design D4): `is_reference_node` variable expansions
//!   (extract_usages.c:145) and the function-parameter lexical binding
//!   (extract_usages.c:898).

use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(tree_sitter_fish::language),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::FISH
};

crate::plugin::register_row!(PLUGIN, SPEC);
