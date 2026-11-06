//! `dlang` (batch B1): upstream row `CBM_LANG_DLANG` with its special
//! cases as `LangHooks`. Grammar: crate `tree-sitter-d` 0.8.2.
//! The hooks live in `lang/c_family.rs` (see `docs/port-status.md`).

use super::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    import: Some(c_family::dlang_imports),
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_d::LANGUAGE.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::DLANG
};

crate::plugin::register_row!(PLUGIN, SPEC);
