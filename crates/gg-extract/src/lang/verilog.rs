//! `verilog` (batch B10): upstream row `CBM_LANG_VERILOG` with its special cases
//! as `LangHooks`. The hooks live in `lang/hdl.rs` (see `docs/port-status.md`).

use crate::lang::b10::hdl;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    func_name: Some(hdl::func_name),
    class_name: Some(hdl::class_name),
    callee: Some(hdl::callee),
    call_skip: Some(hdl::call_skip),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_verilog)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3).
    version: 2,
    ..crate::rows::VERILOG
};

crate::plugin::register_row!(PLUGIN, SPEC);
