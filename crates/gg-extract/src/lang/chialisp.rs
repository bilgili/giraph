//! `chialisp` (batch B5): upstream row `CBM_LANG_CHIALISP` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/chialisp`.
//!
//! - Definitions: `extract_lisp_def` with the Chialisp labels (`Module`,
//!   `Constant`, `Macro`), quote and comment handling
//!   (extract_defs.c:12292); the walk branch descends into every list
//!   (extract_defs.c:12544-12560).
//! - Calls: `chialisp_head_is_not_call`, `chialisp_node_is_binder_list`,
//!   `cbm_lisp_node_in_quote` (extract_calls.c:777-873, 1571). Chialisp is not
//!   in `call_node_is_definition_container` (extract_calls.c:745).
//! - Scope: `compute_lisp_func_qn` (extract_unified.c:520, 994).
//! - Imports: `include` with dialect sigils, `embed-file`, `compile-file`
//!   (extract_imports.c:2745, 3889).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:165,
//!   `chialisp_head_binds_params_at_2` extract_usages.c:555; design D4).

use super::common::{lisp_callee, lisp_func_qn, lisp_walk_def, parse_lisp_imports};
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(lisp_walk_def),
    import: Some(parse_lisp_imports),
    callee: Some(lisp_callee),
    func_qn: Some(lisp_func_qn),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_chialisp)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::CHIALISP
};

crate::plugin::register_row!(PLUGIN, SPEC);
