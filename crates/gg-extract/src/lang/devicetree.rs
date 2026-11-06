//! `devicetree` (batch B10): upstream row `CBM_LANG_DEVICETREE` on the generic
//! table path. Grammar: crate `tree-sitter-devicetree` 0.15.0.
//! Upstream has no `CBM_LANG_DEVICETREE` branch. The row needs no hook.

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_devicetree::LANGUAGE.into()),
    ..crate::rows::DEVICETREE
};

crate::plugin::register_row!(PLUGIN, SPEC);
