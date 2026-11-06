//! `yaml` (batch B9): upstream row `CBM_LANG_YAML` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `treease-ts-yaml` 0.7.4 (MATCH).
//!
//! - Variables: every `block_mapping_pair` whose parent is a `document`,
//!   `stream`, or `block_mapping` is a variable named by its `key` field
//!   (`extract_vars_config`, extract_defs.c:10137; `walk_variables_iter`,
//!   extract_defs.c:10700; `cbm_is_module_level_p`, helpers.c:1668).
//! - Helm `values.yaml` and `values.yml`: only the top-level keys
//!   (`extract_yaml_toplevel_keys`, extract_defs.c:10641).
//! - A Kubernetes object (top-level `apiVersion` and `kind`) has no variables
//!   (`yaml_is_k8s_object`, extract_defs.c:10649).
//! - Not ported: the top-level `description` promoted onto the Module
//!   (extract_defs.c:10576, docstring), the leaf string references and the
//!   infra-binding scan (extract_unified.c:2046, 2070), and the document-link
//!   scan (doclink.c:182): dropped fields (design D4). The Kubernetes,
//!   Kustomize, and OpenAPI extractors (`extract_k8s.c`, `openapi.c`) that read
//!   YAML documents are out of scope (design D4).

use tree_sitter::Node;

use super::common::walk_config_variables;
use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::helpers::node_text;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    // The variable walk runs in `defs_done`, between the definitions walk and
    // where `extract_variables` would run (extract_defs.c:12790).
    defs_done: Some(variables),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| treease_ts_yaml::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2, // the output changed from the generic table path (D3)
    ..crate::rows::YAML
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `cbm_is_module_level_p` for YAML (helpers.c:1668).
fn module_level(kind: &str) -> bool {
    matches!(kind, "document" | "stream" | "block_mapping")
}

/// `extract_vars_config`, YAML case (extract_defs.c:10137).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(key) = node.child_by_field_name("key") {
        let name = node_text(key, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

/// `find_yaml_toplevel_mapping` (extract_defs.c:10457): `stream` → `document` →
/// `block_node` down to the first `block_mapping`, at most six levels.
fn toplevel_mapping(root: Node) -> Option<Node> {
    let mut cur = root;
    for _ in 0..6 {
        let mut c = cur.walk();
        let mut next = None;
        for ch in cur.children(&mut c) {
            let ck = ch.kind();
            if ck == "block_mapping" {
                return Some(ch);
            }
            if next.is_none() && matches!(ck, "document" | "block_node") {
                next = Some(ch);
            }
        }
        cur = next?;
    }
    None
}

/// The text of the `key` field of a `block_mapping_pair`, for the pairs of `bm`.
fn pairs<'t>(bm: Node<'t>) -> Vec<Node<'t>> {
    let mut c = bm.walk();
    bm.named_children(&mut c)
        .filter(|p| p.kind() == "block_mapping_pair")
        .collect()
}

/// `is_helm_values_file` (extract_defs.c:10439): the basename of the path.
fn is_helm_values_file(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path);
    base == "values.yaml" || base == "values.yml"
}

/// `yaml_is_k8s_object` (extract_defs.c:10612).
fn is_k8s_object(ctx: &ExtractCtx, root: Node) -> bool {
    let Some(bm) = toplevel_mapping(root) else {
        return false;
    };
    let (mut api_version, mut kind) = (false, false);
    for pair in pairs(bm) {
        if api_version && kind {
            break;
        }
        if let Some(key) = pair.child_by_field_name("key") {
            match node_text(key, ctx.src).as_str() {
                "apiVersion" => api_version = true,
                "kind" => kind = true,
                _ => {}
            }
        }
    }
    api_version && kind
}

/// `extract_variables` (extract_defs.c:10635), YAML cases.
fn variables(ctx: &mut ExtractCtx, _first_def: usize) {
    let root = ctx.root;
    if is_helm_values_file(ctx.path) {
        // `extract_yaml_toplevel_keys` (extract_defs.c:10586).
        if let Some(bm) = toplevel_mapping(root) {
            for pair in pairs(bm) {
                if let Some(key) = pair.child_by_field_name("key") {
                    let name = node_text(key, ctx.src);
                    push_var_def(ctx, &name, pair);
                }
            }
        }
        return;
    }
    if is_k8s_object(ctx, root) {
        return;
    }
    walk_config_variables(ctx, module_level);
}
