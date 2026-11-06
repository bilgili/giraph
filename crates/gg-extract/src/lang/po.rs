//! `po` (batch B8): upstream row `CBM_LANG_PO` on the generic
//! table path. Grammar: vendored `third_party/grammars/po`.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_po)),
    ..crate::rows::PO
};

crate::plugin::register_row!(PLUGIN, SPEC);
