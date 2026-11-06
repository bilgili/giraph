//! `mojo` (batch B6): upstream row `CBM_LANG_MOJO`. Grammar: vendored
//! `third_party/grammars/mojo`.
//!
//! Upstream has no `CBM_LANG_MOJO` branch in the extractor. The row runs the
//! generic table path. The only language effect is the variable walk: the
//! language is not Python and has no module-parent table (helpers.c:1556,
//! 1651), so no module variable is minted (`no_module_variables`).

use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_mojo)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::MOJO
};

crate::plugin::register_row!(PLUGIN, SPEC);
