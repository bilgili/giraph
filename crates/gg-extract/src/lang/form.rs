//! `form` (batch B6): upstream row `CBM_LANG_FORM` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/form`.
//!
//! - Imports: `include_directive` children of the root
//!   (`parse_generic_imports` extract_imports.c:3865). The row lists the same
//!   kind, so the output equals the core default and the version stays.
//! - Not ported: the value usages (the procedure parameter binding,
//!   extract_usages.c:877; design D4) and the enclosing-function table
//!   (helpers.c:924, 1630; it gates test definitions). The module-parent
//!   table (helpers.c:1630, `source_file`) is the generic root walk of the
//!   core. The content check that tells a `.frm` file of FORM from Visual
//!   Basic (`lang_frm_text`, language.c:1402) belongs to file discovery.

use crate::ExtractCtx;
use crate::imports::parse_generic_imports;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_extract_imports` FORM branch (extract_imports.c:3865).
fn parse_imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "include_directive");
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_form)),
    hooks: &HOOKS,
    ..crate::rows::FORM
};

crate::plugin::register_row!(PLUGIN, SPEC);
