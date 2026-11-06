//! `hcl` (batch B7): upstream row `CBM_LANG_HCL` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-hcl` 1.1.0.
//!
//! - Class def: a top-level `block` is a Class named by its keyword and
//!   labels, `resource.aws_instance.web` (`extract_config_class_def`,
//!   extract_defs.c:7567, `find_hcl_block_name` 7507); a nested block has no
//!   def. The def has no members.
//! - Module variables: the attributes of the top-level `body`, named by their
//!   `identifier` child (`extract_variables`, extract_defs.c:10664). The
//!   module-parent table `{config_file}` (helpers.c:1605, 1538) is not
//!   reached: the HCL branch returns first.
//! - Calls: a call in a `.tf` or `.tofu` file is no call (a Terraform module
//!   resolves its references inside its directory; extract_unified.c:2678).
//! - Not ported (design D4): the attribute occurrence kind
//!   (extract_usages.c:479) and the infrastructure bindings
//!   (`scan_infra_bindings`, extract_unified.c:2076).

use crate::ExtractCtx;
use crate::defs::{push_simple_class_def, push_var_def};
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{Flow, LangHooks, LangSpec};
use tree_sitter::Node;

/// `hcl_block_is_top_level` (extract_defs.c:7497).
fn block_is_top_level(node: Node) -> bool {
    node.parent()
        .filter(|b| b.kind() == "body")
        .and_then(|b| b.parent())
        .is_some_and(|f| f.kind() == "config_file")
}

/// `find_hcl_block_name` (extract_defs.c:7507): the keyword, then each quoted
/// label (`string_lit` > `template_literal`) and bare label (`identifier`).
fn block_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let id = find_child_by_kind(node, "identifier")?;
    let mut name = node_text(id, ctx.src);
    if name.is_empty() {
        return None;
    }
    let mut c = node.walk();
    for ch in node.named_children(&mut c) {
        let label = match ch.kind() {
            "string_lit" => find_child_by_kind(ch, "template_literal").map(|l| node_text(l, ctx.src)),
            "identifier" if ch != id => Some(node_text(ch, ctx.src)),
            _ => None,
        };
        if let Some(l) = label.filter(|l| !l.is_empty()) {
            name = format!("{name}.{l}");
        }
    }
    Some(name)
}

/// `extract_config_class_def`, `CBM_LANG_HCL` (extract_defs.c:7567): a
/// top-level block is a Class; every block is handled.
fn class_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "block" {
        return Flow::Generic;
    }
    if block_is_top_level(node)
        && let Some(name) = block_name(ctx, node)
    {
        push_simple_class_def(ctx, node, &name, "Class");
    }
    Flow::Handled
}

/// `extract_variables`, `CBM_LANG_HCL` (extract_defs.c:10664).
fn module_vars(ctx: &mut ExtractCtx) {
    let Some(body) = find_child_by_kind(ctx.root, "body") else {
        return;
    };
    let mut c = body.walk();
    let attrs: Vec<Node> = body
        .named_children(&mut c)
        .filter(|a| a.kind() == "attribute")
        .collect();
    for attr in attrs {
        if let Some(id) = find_child_by_kind(attr, "identifier") {
            let name = node_text(id, ctx.src);
            push_var_def(ctx, &name, attr);
        }
    }
}

/// `tf_module` (extract_unified.c:2678): the file extension is the text from
/// the last dot.
fn call_skip(ctx: &ExtractCtx, _node: Node, _: &[Node]) -> bool {
    matches!(ctx.path.rfind('.').map(|i| &ctx.path[i..]), Some(".tf" | ".tofu"))
}

static HOOKS: LangHooks = LangHooks {
    class_def: Some(class_def),
    call_skip: Some(call_skip),
    module_vars: Some(module_vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_hcl::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::HCL
};

crate::plugin::register_row!(PLUGIN, SPEC);
