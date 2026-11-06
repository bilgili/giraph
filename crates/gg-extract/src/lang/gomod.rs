//! `gomod` (batch B4): upstream row `CBM_LANG_GOMOD` plus every `case CBM_LANG_GOMOD`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/gomod`.
//!
//! Ported (see `PORTING.md`, "Batch B4"): one Variable per required or replaced
//! module (extract_defs.c:10362) and the spec-driven imports
//! (extract_imports.c:3995). The module scope is the filename-stem module: only
//! Java and Go use the directory module (helpers.c:1841).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

pub(super) static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_gomod)),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::GOMOD
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `extract_var_names` go.mod case (extract_defs.c:10362): a `require_directive`
/// or `replace_directive` wraps `require_spec` or `replace_spec` children; each
/// is a Variable named by its `module_path`.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if !matches!(node.kind(), "require_directive" | "replace_directive") {
        return;
    }
    let mut c = node.walk();
    let specs: Vec<Node> = node.named_children(&mut c).collect();
    for spec in specs {
        if !matches!(spec.kind(), "require_spec" | "replace_spec") {
            continue;
        }
        if let Some(mp) = find_child_by_kind(spec, "module_path") {
            let name = node_text(mp, ctx.src);
            push_var_def(ctx, &name, spec);
        }
    }
}
