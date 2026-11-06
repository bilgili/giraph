//! `regex` (batch B8): upstream row `CBM_LANG_REGEX` on the generic
//! table path. Grammar: crate `tree-sitter-regex` 0.25.0.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_regex::LANGUAGE.into()),
    ..crate::rows::REGEX
};

crate::plugin::register_row!(PLUGIN, SPEC);
