//! `ispc` (batch B1): upstream row `CBM_LANG_ISPC` with its special
//! cases as `LangHooks`. Grammar: vendored `third_party/grammars/ispc`.
//! The hooks live in `lang/c_family.rs` (see `docs/port-status.md`).

use super::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    defs_done: Some(c_family::defs_done),
    // ISPC falls to `parse_spec_imports` (extract_imports.c:3993).
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_ispc)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::ISPC
};

crate::plugin::register_row!(PLUGIN, SPEC);
