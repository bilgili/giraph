//! `hlsl` (batch B10): upstream row `CBM_LANG_HLSL` with its special
//! cases as `LangHooks`. Grammar: crate `tree-sitter-hlsl` 0.2.0`.
//! The C declarator rules live in `lang/c_family.rs`; this row reuses them
//! (extract_defs.c:723, 5578 and helpers.c:1155; see `docs/port-status.md`).

use crate::lang::b1::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    defs_done: Some(c_family::defs_done),
    // `HLSL` falls to `parse_spec_imports` (extract_imports.c:3993).
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_hlsl::LANGUAGE_HLSL.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3); 3:
    // qualified bases (`cpp-qualified-calls-and-bases` D3).
    version: 3,
    ..crate::rows::HLSL
};

crate::plugin::register_row!(PLUGIN, SPEC);
