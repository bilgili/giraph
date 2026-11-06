//! `diff` (batch B9): upstream row `CBM_LANG_DIFF` on the generic
//! table path. Grammar: crate `tree-sitter-diff` 0.1.0.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_diff::LANGUAGE.into()),
    ..crate::rows::DIFF
};

crate::plugin::register_row!(PLUGIN, SPEC);
