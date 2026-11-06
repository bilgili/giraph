//! `puppet` (batch B7): upstream row `CBM_LANG_PUPPET` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-puppet` 1.3.0.
//!
//! - Function name: `function_declaration` and `lambda` have no `name` field;
//!   the name is the `identifier` child, else the `class_identifier` child
//!   (`cbm_resolve_func_name`, extract_defs.c:1193).
//! - Class name: the same two children name `class_definition`,
//!   `type_declaration`, and the other class nodes (`extract_class_def`,
//!   extract_defs.c:7993). Only the class def asks; the scope QN does not
//!   (`compute_class_qn`, extract_defs.c:11885).
//! - Keywords: `puppet_keywords` (helpers.c:160, 301).
//! - Calls: `include foo` is the callee `include`; a `function_call` is named
//!   by its leading `identifier` (`extract_puppet_callee`, extract_calls.c:1483,
//!   1668). The call descriptor of an include (extract_calls.c:4222) is
//!   dropped (design D4).
//! - Imports: the default `parse_spec_imports` (extract_imports.c:3995).
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).
//! - Not ported (design D4): the `identifier` skip inside a `variable` and the
//!   `variable` reference node (extract_usages.c:86, 140), and the occurrence
//!   row (extract_usages.c:499).

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::{find_child_by_kind, node_text};
use crate::spec::{ClassNameSite, LangHooks, LangSpec};
use tree_sitter::Node;

/// `puppet_keywords` (helpers.c:160).
const KEYWORDS: &[&str] = &[
    "true", "false", "undef", "if", "elsif", "else", "unless", "case", "and", "or", "in", "node", "class", "define",
    "inherits", "default", "return",
];

/// The `identifier` child, else the `class_identifier` child.
fn name_child<'t>(node: Node<'t>) -> Option<Node<'t>> {
    find_child_by_kind(node, "identifier").or_else(|| find_child_by_kind(node, "class_identifier"))
}

/// `cbm_resolve_func_name`, `CBM_LANG_PUPPET` (extract_defs.c:1193).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        matches!(node.kind(), "function_declaration" | "lambda")
            .then(|| name_child(node))
            .flatten()
    })
}

/// `extract_class_def`, `CBM_LANG_PUPPET` (extract_defs.c:7993).
fn class_name<'t>(node: Node<'t>, site: ClassNameSite) -> Option<Node<'t>> {
    (site == ClassNameSite::Def).then(|| name_child(node)).flatten()
}

/// `extract_puppet_callee` (extract_calls.c:1483).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "include_statement" => Some("include".to_owned()),
        "function_call" => node
            .named_child(0)
            .filter(|h| h.kind() == "identifier")
            .map(|h| node_text(h, ctx.src)),
        _ => None,
    }
}

static HOOKS: LangHooks = LangHooks {
    callee: Some(callee),
    keywords: KEYWORDS,
    class_name: Some(class_name),
    func_name: Some(func_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_puppet::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::PUPPET
};

crate::plugin::register_row!(PLUGIN, SPEC);
