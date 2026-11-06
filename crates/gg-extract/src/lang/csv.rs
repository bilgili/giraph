//! `csv` (batch B9): upstream row `CBM_LANG_CSV` on the generic
//! table path. Grammar: vendored `third_party/grammars/csv`.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_csv)),
    ..crate::rows::CSV
};

crate::plugin::register_row!(PLUGIN, SPEC);
