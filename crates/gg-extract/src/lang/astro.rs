//! `astro` (batch B8): upstream row `CBM_LANG_ASTRO` and its branch
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/astro`.
//!
//! - Imports: the inline `<script>` blocks go through the embedded-language
//!   walker (`parse_embedded_imports`, extract_imports.c:3984, 2390; `crate::embedded`).
//!   Astro's frontmatter fence and `<script>` bodies default to TypeScript.

use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(crate::embedded::parse_embedded_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_astro)),
    hooks: &HOOKS,
    version: 3, // 3: the embedded TypeScript row emits type names (`signature-type-edges`)
    ..crate::rows::ASTRO
};

crate::plugin::register_row!(PLUGIN, SPEC);
