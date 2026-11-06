//! `json5` (batch B9): upstream row `CBM_LANG_JSON5` on the generic
//! table path. Grammar: vendored `third_party/grammars/json5`.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_json5)),
    ..crate::rows::JSON5
};

crate::plugin::register_row!(PLUGIN, SPEC);
