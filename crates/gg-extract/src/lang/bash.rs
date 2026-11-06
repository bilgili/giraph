//! `bash` (batch B7): upstream row `CBM_LANG_BASH` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-bash` 0.25.1.
//!
//! - Variables: `extract_vars_config` Bash branch (extract_defs.c:10169,
//!   10315): the `name` field, else the first `variable_name` or `word` child.
//! - Imports: `parse_shell_source_imports` (extract_imports.c:3828, 2924).
//! - Module variables: the module-parent table `{program}` (helpers.c:1586,
//!   1527) is the generic loop over the root; the root of a parse is `program`.
//! - Not ported (design D4): `is_reference_node` variable expansions
//!   (extract_usages.c:144), `inside_import` (extract_unified.c:2188),
//!   enclosing-function kinds (helpers.c:914).

use super::b7_common::shell_source_imports;
use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `extract_vars_config`, `CBM_LANG_BASH` (extract_defs.c:10169).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let name = node.child_by_field_name("name").or_else(|| {
        // `push_first_matching_child`: the first named child of one of the kinds.
        let mut c = node.walk();
        node.named_children(&mut c)
            .find(|k| matches!(k.kind(), "variable_name" | "word"))
    });
    if let Some(n) = name {
        let text = node_text(n, ctx.src);
        push_var_def(ctx, &text, node);
    }
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    import: Some(shell_source_imports),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_bash::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::BASH
};

crate::plugin::register_row!(PLUGIN, SPEC);
