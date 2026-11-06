//! `magma` (batch B6): upstream row `CBM_LANG_MAGMA` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/magma`.
//!
//! - Imports: only `load_statement` children of the root
//!   (`parse_generic_imports` extract_imports.c:3868). The row also lists
//!   `require` and `require_statement`, which the language branch ignores.
//! - Not ported: the enclosing-function table (helpers.c:926, 1632; it gates
//!   test definitions). The module-parent table (helpers.c:1632,
//!   `source_file`) is the generic root walk of the core. The content check
//!   that tells a `.m` file of Magma from MATLAB and Objective-C
//!   (`lang_m_text`, language.c:1357) belongs to file discovery, not to the
//!   extractor.

use crate::ExtractCtx;
use crate::imports::parse_generic_imports;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_extract_imports` Magma branch (extract_imports.c:3868).
fn parse_imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "load_statement");
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_magma)),
    hooks: &HOOKS,
    version: 2, // the output of the row changed in batch B6 (D3)
    ..crate::rows::MAGMA
};

crate::plugin::register_row!(PLUGIN, SPEC);
