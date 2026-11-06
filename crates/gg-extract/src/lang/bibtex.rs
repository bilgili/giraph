//! `bibtex` (batch B8): upstream row `CBM_LANG_BIBTEX` on the generic
//! table path. Grammar: vendored `third_party/grammars/bibtex`.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_bibtex)),
    ..crate::rows::BIBTEX
};

crate::plugin::register_row!(PLUGIN, SPEC);
