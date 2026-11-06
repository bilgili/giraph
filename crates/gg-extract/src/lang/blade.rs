//! `blade` (batch B8): upstream row `CBM_LANG_BLADE` on the generic
//! table path. Grammar: vendored `third_party/grammars/blade`.
//! Special cases: none ported yet (upstream refs: 0; see `docs/port-status.md`).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_blade)),
    // 2: `Registry::for_path` routes more names to the row (wave 2, D3).
    version: 2,
    ..crate::rows::BLADE
};

crate::plugin::register_row!(PLUGIN, SPEC);
