//! `nickel` (batch B7): upstream row `CBM_LANG_NICKEL` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-nickel` 0.5.0.
//!
//! - Function name: a `fun_expr` has no name; the name is the pattern of the
//!   `let_binding` within four parents (`fun_expr` > `term` > `uni_term` >
//!   `let_binding`). An anonymous lambda names nothing
//!   (`cbm_resolve_func_name`, extract_defs.c:875).
//! - Calls: a curried `applicative` chain is one call, keyed on the leftmost
//!   `ident` (`extract_nickel_callee`, extract_calls.c:1159, 1531).
//! - Imports: `parse_nickel_imports` (extract_imports.c:3328, 3931): the
//!   `static_string` after an `import` token.
//! - Module variables: the row has no module-parent table (helpers.c:1556),
//!   so `extract_variables` mints no variable (helpers.c:1651).
//! - Not ported (design D4): `is_reference_node` identifiers
//!   (extract_usages.c:191) and the binding table (`nickel_binding_nodes`,
//!   extract_usages.c:483). The callee leaf (extract_calls.c:4260) feeds the
//!   call descriptor, which the port drops.

use crate::ExtractCtx;
use crate::defs::func_name_node;
use crate::helpers::node_text;
use crate::helpers::walk_all;
use crate::imports::push_string_descendant_import;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `FUNC_PARENT_CLIMB_LIMIT` (extract_defs.c:40).
const FUNC_PARENT_CLIMB_LIMIT: usize = 4;

/// `cbm_resolve_func_name`, `CBM_LANG_NICKEL` (extract_defs.c:875).
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        if node.kind() != "fun_expr" {
            return None;
        }
        let mut parent = node.parent();
        for _ in 0..FUNC_PARENT_CLIMB_LIMIT {
            let p = parent?;
            if p.kind() == "let_binding" {
                let pat = p.child_by_field_name("pat")?;
                return Some(pat.child_by_field_name("pat").unwrap_or(pat));
            }
            parent = p.parent();
        }
        None
    })
}

/// `NICKEL_APPLY_DEPTH` (extract_calls.c:1177).
const NICKEL_APPLY_DEPTH: usize = 8;

/// `extract_nickel_callee` (extract_calls.c:1159).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "applicative" || node.child_by_field_name("t2").is_none() {
        return None;
    }
    // Only the outermost applicative of a curried chain is a call.
    if node.parent().is_some_and(|p| p.kind() == "applicative") {
        return None;
    }
    let mut cur = node;
    for _ in 0..NICKEL_APPLY_DEPTH {
        if cur.kind() == "ident" {
            return Some(node_text(cur, ctx.src));
        }
        let next = cur.child_by_field_name("t1").or_else(|| cur.named_child(0))?;
        if next == cur {
            break;
        }
        cur = next;
    }
    None
}

/// `parse_nickel_imports` (extract_imports.c:3328).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        let n = node.child_count();
        for j in 0..n.saturating_sub(1) {
            let c = node.child(j).expect("index below child_count");
            if ctx.src.get(c.byte_range()).is_some_and(|t| t == b"import") {
                for m in j + 1..n {
                    let s = node.child(m).expect("index below child_count");
                    if s.kind() == "static_string" {
                        found.push(s);
                        break;
                    }
                }
            }
        }
        false
    });
    for s in found {
        push_string_descendant_import(ctx, s);
    }
}

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    callee: Some(callee),
    func_name: Some(func_name),
    no_module_variables: true,
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_nickel::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::NICKEL
};

crate::plugin::register_row!(PLUGIN, SPEC);
