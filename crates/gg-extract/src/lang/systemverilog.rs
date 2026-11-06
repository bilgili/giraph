//! `systemverilog` (batch B10): upstream row `CBM_LANG_SYSTEMVERILOG` with its special cases
//! as `LangHooks`. The hooks live in `lang/hdl.rs` (see `docs/port-status.md`).

use crate::lang::b10::hdl;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(hdl::func_name),
    class_name: Some(hdl::class_name),
    callee: Some(hdl::callee),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_systemverilog::LANGUAGE.into()),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::SYSTEMVERILOG
};

crate::plugin::register_row!(PLUGIN, SPEC);
