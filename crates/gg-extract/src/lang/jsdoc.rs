//! `jsdoc` (batch B8): upstream row `CBM_LANG_JSDOC` on the generic
//! table path. Grammar: crate `tree-sitter-jsdoc` 0.25.0.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_jsdoc::LANGUAGE.into()),
    ..crate::rows::JSDOC
};

crate::plugin::register_row!(PLUGIN, SPEC);
