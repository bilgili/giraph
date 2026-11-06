//! `requirements` (batch B9): upstream row `CBM_LANG_REQUIREMENTS` on the generic
//! table path. Grammar: crate `tree-sitter-requirements` 0.6.1.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_requirements::LANGUAGE.into()),
    ..crate::rows::REQUIREMENTS
};

crate::plugin::register_row!(PLUGIN, SPEC);
