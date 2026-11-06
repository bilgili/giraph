//! `rst` (batch B8): upstream row `CBM_LANG_RST` on the generic
//! table path. Grammar: crate `tree-sitter-rst` 0.2.0.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_rst::LANGUAGE.into()),
    ..crate::rows::RST
};

crate::plugin::register_row!(PLUGIN, SPEC);
