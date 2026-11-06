//! `sosl` (batch B2): upstream row `CBM_LANG_SOSL`. The extractor has no
//! `CBM_LANG_SOSL` branch; the row has no function, class, or variable types,
//! so only the `default` paths of the shared functions apply: generic keywords
//! (helpers.c:305) and the spec-driven import scan (extract_imports.c:3992).
//! Grammar: crate `tree-sitter-sfapex` 2.4.0.

use crate::spec::{LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_sfapex::sosl::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::SOSL
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks { ..LangHooks::NONE };
