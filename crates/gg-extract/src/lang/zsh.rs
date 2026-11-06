//! `zsh` (batch B7): upstream row `CBM_LANG_ZSH` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/zsh`.
//!
//! - Imports: `parse_shell_source_imports` (extract_imports.c:3901, 2924),
//!   shared with Bash.
//! - Module variables: Zsh has no module-parent table (helpers.c:1556), so
//!   `extract_variables` mints no module variable (helpers.c:1651).
//! - Not ported (design D4): `is_reference_node` variable expansions
//!   (extract_usages.c:146).

use super::b7_common::shell_source_imports;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    import: Some(shell_source_imports),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_zsh)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::ZSH
};

crate::plugin::register_row!(PLUGIN, SPEC);
