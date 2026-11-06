//! `qml` (batch B10): upstream row `CBM_LANG_QML` on the generic
//! table path. Grammar: crate `tree-sitter-qmljs` 0.3.1.
//! Upstream has one branch for QML: extract_usages.c:108 (`property_identifier` value
//! usages), which D4 drops. The row needs no hook.

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_qmljs::LANGUAGE.into()),
    ..crate::rows::QML
};

crate::plugin::register_row!(PLUGIN, SPEC);
