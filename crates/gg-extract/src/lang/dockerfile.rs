//! `dockerfile` (batch B7): upstream row `CBM_LANG_DOCKERFILE`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/dockerfile`.
//!
//! - Variables: `ENV K=V ...` is an `env_instruction` of `env_pair` children,
//!   each with a `name` field; `ARG K=V` is an `arg_instruction` named by its
//!   `name` field or its first `unquoted_string` child (`extract_var_names`,
//!   extract_defs.c:10324).
//! - Module variables: the module-parent table is `{source_file}`
//!   (helpers.c:1618, 1526), the root of a parse and the generic loop.

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `extract_var_names`, `CBM_LANG_DOCKERFILE` (extract_defs.c:10324).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    match node.kind() {
        "env_instruction" => {
            let mut c = node.walk();
            let pairs: Vec<Node> = node.named_children(&mut c).filter(|p| p.kind() == "env_pair").collect();
            for pair in pairs {
                if let Some(nm) = pair.child_by_field_name("name") {
                    let name = node_text(nm, ctx.src);
                    push_var_def(ctx, &name, pair);
                }
            }
        }
        "arg_instruction" => {
            let nm = node
                .child_by_field_name("name")
                .or_else(|| find_child_by_kind(node, "unquoted_string"));
            if let Some(nm) = nm {
                let name = node_text(nm, ctx.src);
                push_var_def(ctx, &name, node);
            }
        }
        _ => {}
    }
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_dockerfile)),
    hooks: &HOOKS,
    // 3: `Registry::for_path` routes the name variants to the row (wave 2, D3).
    version: 3,
    ..crate::rows::DOCKERFILE
};

crate::plugin::register_row!(PLUGIN, SPEC);
