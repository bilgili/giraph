//! `glsl` (batch B10): upstream row `CBM_LANG_GLSL` with its special
//! cases as `LangHooks`. Grammar: crate `tree-sitter-glsl` 0.2.0`.
//! The C declarator rules live in `lang/c_family.rs`; this row reuses them
//! (extract_defs.c:723, 5319, 5511, 5578, 8622 and helpers.c:1155, 1178; see `docs/port-status.md`).

use crate::lang::b1::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    defs_done: Some(c_family::defs_done),
    // `GLSL` falls to `parse_spec_imports` (extract_imports.c:3993).
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_glsl::LANGUAGE_GLSL.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::GLSL
};

crate::plugin::register_row!(PLUGIN, SPEC);
