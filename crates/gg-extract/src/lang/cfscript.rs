//! `cfscript` (batch B10): upstream row `CBM_LANG_CFSCRIPT` on the generic
//! table path. Grammar: crate `tree-sitter-cfml` 0.26.30.
//! Upstream has one branch for CFScript: extract_usages.c:109 (`property_identifier`
//! value usages), which D4 drops. The row needs no hook.

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_cfml::LANGUAGE_CFSCRIPT.into()),
    ..crate::rows::CFSCRIPT
};

crate::plugin::register_row!(PLUGIN, SPEC);
