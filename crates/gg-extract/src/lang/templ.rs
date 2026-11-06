//! `templ` (batch B4): upstream row `CBM_LANG_TEMPL` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/templ`.
//!
//! Upstream has no `case CBM_LANG_TEMPL` branch (0 references). The row runs on
//! the generic upstream paths, which the Go-like grammar reaches: the `receiver`
//! Method promotion (extract_defs.c:6998), the ungated `type_spec` label
//! (extract_defs.c:8189), the keyword table of the default branch
//! (helpers.c:117), and the spec-driven imports (extract_imports.c:3995).

use super::b4_common::{receiver_method, type_spec_label};
use crate::spec::{LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    no_module_variables: true, // no module-parent table: helpers.c:1556
    func_def: Some(receiver_method),
    class_label: Some(type_spec_label),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_templ)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::TEMPL
};

crate::plugin::register_row!(PLUGIN, SPEC);
