//! `beancount` (batch B10): upstream row `CBM_LANG_BEANCOUNT` on the generic
//! table path. Grammar: vendored `third_party/grammars/beancount`.
//! Upstream has no `CBM_LANG_BEANCOUNT` branch. The row needs no hook.

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_beancount)),
    ..crate::rows::BEANCOUNT
};

crate::plugin::register_row!(PLUGIN, SPEC);
