//! `kdl` (batch B9): upstream row `CBM_LANG_KDL` on the generic
//! table path. Grammar: vendored `third_party/grammars/kdl`.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_kdl)),
    ..crate::rows::KDL
};

crate::plugin::register_row!(PLUGIN, SPEC);
