//! `cpp` (batch B1): upstream row `CBM_LANG_CPP` with its special
//! cases as `LangHooks`. Grammar: vendored `third_party/grammars/cpp`.
//! The hooks live in `lang/c_family.rs` (see `docs/port-status.md`).

use super::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    defs_done: Some(c_family::defs_done),
    post_extract: Some(c_family::post_extract),
    vars: Some(c_family::module_vars),
    import: Some(c_family::c_imports),
    usage_site: Some(c_family::usage_site),
    chain: Some(&c_family::CHAIN),
    callee_first: Some(c_family::callee_first),
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    // `cbm_is_namespace_scope_kind` (helpers.c:597).
    namespace_kinds: &["namespace_definition"],
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_cpp)),
    hooks: &HOOKS,
    // The hooks change the output of the generic table path (D3); 3: the
    // preprocessed second pass (wave 2 consolidation); 4: path callees,
    // path usages, and qualified bases (`cpp-qualified-calls-and-bases`); 5: member
    // call callees (`callee-name-chains`).
    version: 5,
    ..crate::rows::CPP
};

crate::plugin::register_row!(PLUGIN, SPEC);
