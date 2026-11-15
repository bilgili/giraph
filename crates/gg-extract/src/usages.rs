//! Port of upstream `internal/cbm/extract_usages.c` (codebase-memory-mcp @
//! d4980ad7570b, MIT), reduced to the call-reference candidates (design D4:
//! "function passed as a value").
//!
//! Upstream emits every reference as a value USAGE and upgrades a candidate
//! site to `CBM_USAGE_CALL_REFERENCE` only when its language-server pass
//! proves one target. v1 drops that pass, so the port keeps the candidates
//! (`may_be_call_reference`) as [`Usage`] facts and drops plain value reads.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::Usage;
use crate::helpers::node_text;
use crate::unified::Walk;

/// `is_argument_container_kind` (extract_usages.c:1292).
pub(crate) fn is_argument_container(kind: &str) -> bool {
    matches!(kind, "arguments" | "argument_list" | "value_arguments")
}

/// `is_labeled_argument_kind` (extract_usages.c:1297).
pub(crate) fn is_labeled_argument(kind: &str) -> bool {
    matches!(kind, "keyword_argument" | "named_argument" | "labeled_argument")
}

/// `is_direct_argument_value` (extract_usages.c:1348) over the ancestors of
/// `node` (nearest last): `node` is an argument of a call, or the value of a
/// labelled argument.
pub(crate) fn is_direct_argument_value<'t>(mut node: Node<'t>, mut ancestors: &[Node<'t>]) -> bool {
    loop {
        let Some((&parent, rest)) = ancestors.split_last() else {
            return false;
        };
        if is_labeled_argument(parent.kind()) {
            if parent.child_by_field_name("value") != Some(node) {
                return false;
            }
            node = parent;
            ancestors = rest;
            continue;
        }
        if parent.child_by_field_name("arguments") == Some(node) || is_argument_container(parent.kind()) {
            return true;
        }
        return match parent.kind() {
            "list_expression" => rest.last().and_then(|call| call.child_by_field_name("arguments")) == Some(parent),
            "argument" | "value_argument" => rest.last().is_some_and(|g| is_argument_container(g.kind())),
            _ => false,
        };
    }
}

/// `paren_wrapped_direct_argument_site` (extract_usages.c:1571) over the
/// ancestors of `node`: the node in parentheses is a direct argument.
pub(crate) fn paren_wrapped_direct_argument<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    let mut site = node;
    let mut anc = ancestors;
    let mut wrapped = false;
    for _ in 0..64 {
        let Some((&wrapper, rest)) = anc.split_last() else {
            break;
        };
        if wrapper.kind() != "parenthesized_expression" {
            break;
        }
        let inner = wrapper.child_by_field_name("expression").or_else(|| {
            (wrapper.named_child_count() == 1)
                .then(|| wrapper.named_child(0))
                .flatten()
        });
        if inner != Some(site) {
            return false;
        }
        site = wrapper;
        anc = rest;
        wrapped = true;
    }
    wrapped && is_direct_argument_value(site, anc)
}

/// `is_direct_argument_value` for a caller outside the unified walk, which has
/// no ancestor chain: the chain is rebuilt with `Node::parent`.
// ponytail: O(depth^2) per call (Node::parent descends from the root); only
// the Perl `\&name` call hook uses it. Pass the walk ancestors if that grows.
pub(crate) fn is_direct_argument_value_climbing(node: Node) -> bool {
    let mut chain = Vec::new();
    let mut cur = node.parent();
    while let Some(p) = cur {
        chain.push(p);
        cur = p.parent();
    }
    chain.reverse();
    is_direct_argument_value(node, &chain)
}

/// `handle_usages` (extract_usages.c:2653), candidate path. `ancestors` are the
/// ancestors of `node` in the walk, nearest last.
pub(crate) fn handle_usages(ctx: &mut ExtractCtx, walk: &Walk, node: Node, ancestors: &[Node]) {
    if !ctx.spec.hooks.usage_site.is_some_and(|site| site(node, ancestors)) {
        return;
    }
    let name = node_text(node, ctx.src);
    if name.is_empty() || ctx.spec.hooks.keyword_table().contains(&name.as_str()) {
        return;
    }
    // A parameter of an enclosing function passed on is no function value
    // (`callee-name-chains` D5). Only a row with a `params` hook binds any.
    if walk.param_is_bound(&name)
        && (is_direct_argument_value(node, ancestors) || paren_wrapped_direct_argument(node, ancestors))
    {
        return;
    }
    ctx.facts.usages.push(Usage {
        ref_name: name,
        enclosing_func_qn: walk.enclosing_func_qn.clone(),
    });
}
