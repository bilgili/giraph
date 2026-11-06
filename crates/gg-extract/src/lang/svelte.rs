//! `svelte` (batch B8): upstream row `CBM_LANG_SVELTE` and its branch
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate `tree-sitter-svelte-ng` 1.0.2.
//!
//! - Imports: the inline `<script>` blocks go through the embedded-language
//!   walker (`parse_embedded_imports`, extract_imports.c:3984, 2390; `crate::embedded`).

use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(crate::embedded::parse_embedded_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_svelte_ng::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 3, // 3: the embedded TypeScript row emits type names (`signature-type-edges`)
    ..crate::rows::SVELTE
};

crate::plugin::register_row!(PLUGIN, SPEC);
