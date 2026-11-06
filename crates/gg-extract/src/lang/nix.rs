//! `nix` (batch B7): upstream row `CBM_LANG_NIX` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: crate `tree-sitter-nix` 0.3.0.
//!
//! A Nix binding's name is a path (`a.b.fn = x: ...`): the last attribute is
//! the name and the leading attributes are scope, so the spelling and the
//! nested spelling `a = { b = { fn = ...; }; }` give one QN. The definitions
//! walk and the unified walk share the helpers below, as upstream shares
//! `cbm_nix_*` (helpers.c:1205-1316), so a def QN and a call-scope QN agree.
//!
//! - Function def: a `function_expression` is named by the last attribute of
//!   the attrpath of its parent `binding`; a quoted segment loses its quotes;
//!   an interpolated segment mints no def; the QN carries the attrpath scope
//!   and the enclosing attrset scope (extract_defs.c:905, 6899, 6923, 6954;
//!   helpers.c:1213, 1329).
//! - Scope: a binding whose value is an attribute set is a named scope that
//!   is no def (extract_defs.c:11879, 11889; extract_unified.c:1145, 2523).
//! - Descent: the walk descends into a function body, so the bindings below a
//!   header lambda are reached (extract_defs.c:12620).
//! - Calls: `apply_expression` is named by the head `variable_expression`
//!   (`extract_nix_callee`, extract_calls.c:1388, 1650); the call scope QN is
//!   the def QN (extract_unified.c:1118).
//! - Imports: `import <path>` (`parse_nix_imports`, extract_imports.c:3922,
//!   3268).
//! - Module variables: the bindings of the file scope behind the header
//!   lambdas, `let`, and the returned attribute set (extract_defs.c:10273,
//!   10691, `extract_vars_nix` 10188, `extract_nix_module_vars` 10246).
//! - Not ported (design D4): the occurrence kind (extract_usages.c:488).

use std::ops::ControlFlow;

use crate::ExtractCtx;
use crate::defs::{DefWalk, find_function_params, func_name_node, new_def, return_type};
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, find_first_descendant_of, node_text};
use crate::imports::push_path_import;
use crate::spec::{Flow, LangHooks, LangSpec};
use crate::unified::{ScopeKind, Walk};
use tree_sitter::Node;

/// `NIX_ATTR_SCAN_MAX` (helpers.c:1235).
const ATTR_SCAN_MAX: usize = 32;
/// `NIX_HEADER_HOP_MAX` (extract_defs.c:44).
const HEADER_HOP_MAX: usize = 8;

/// `cbm_nix_strip_attr_quotes` (helpers.c:1228): one pair of double quotes.
fn strip_attr_quotes(text: String) -> String {
    match text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(inner) if text.len() >= 2 => inner.to_owned(),
        _ => text,
    }
}

/// `cbm_nix_attr_is_interpolated` (helpers.c:1244): a segment with a `${...}`
/// has no static name. The scan is bounded as upstream's stack is.
fn attr_is_interpolated(attr: Node) -> bool {
    let mut stack = vec![attr];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "interpolation" {
            return true;
        }
        let mut c = cur.walk();
        for k in cur.named_children(&mut c) {
            if stack.len() >= ATTR_SCAN_MAX {
                break;
            }
            stack.push(k);
        }
    }
    false
}

/// `cbm_nix_attrpath_last_attr` (helpers.c:1267): the leaf segment.
fn attrpath_last_attr(attrpath: Node) -> Option<Node> {
    let n = attrpath.named_child_count();
    n.checked_sub(1).and_then(|i| attrpath.named_child(i))
}

/// `cbm_nix_attrpath_scope` (helpers.c:1282): the leading segments, quote
/// stripped and dot-joined. `None` for a single segment, an interpolated
/// segment, or an empty one.
fn attrpath_scope(ctx: &ExtractCtx, attrpath: Node) -> Option<String> {
    let n = attrpath.named_child_count();
    if n <= 1 {
        return None;
    }
    let mut scope: Option<String> = None;
    for i in 0..n - 1 {
        let seg = attrpath.named_child(i)?;
        if attr_is_interpolated(seg) {
            return None;
        }
        let text = node_text(seg, ctx.src);
        if text.is_empty() {
            return None;
        }
        let text = strip_attr_quotes(text);
        scope = Some(match scope {
            Some(s) => format!("{s}.{text}"),
            None => text,
        });
    }
    scope
}

/// `cbm_nix_binding_is_attrset_scope` (helpers.c:1303).
fn binding_is_attrset_scope(node: Node) -> bool {
    node.kind() == "binding"
        && node
            .child_by_field_name("expression")
            .is_some_and(|v| matches!(v.kind(), "attrset_expression" | "rec_attrset_expression"))
}

/// `cbm_nix_binding_scope_qn` (helpers.c:1327): the scope QN of an
/// attrset-valued binding; `saved` when the binding cannot name a scope.
fn binding_scope_qn(ctx: &ExtractCtx, node: Node, saved: &Option<String>) -> Option<String> {
    if node.kind() != "binding" {
        return saved.clone();
    }
    let Some(attrpath) = node.child_by_field_name("attrpath") else {
        return saved.clone();
    };
    let leaf = attrpath_last_attr(attrpath);
    let Some(leaf) = leaf.filter(|l| !attr_is_interpolated(*l)) else {
        return saved.clone();
    };
    let leaf_text = node_text(leaf, ctx.src);
    if leaf_text.is_empty() {
        return saved.clone();
    }
    let leaf_text = strip_attr_quotes(leaf_text);
    let rel = match attrpath_scope(ctx, attrpath) {
        Some(s) => format!("{s}.{leaf_text}"),
        None => leaf_text,
    };
    Some(match saved {
        Some(s) => format!("{s}.{rel}"),
        None => ctx.fqn(Some(&rel)),
    })
}

/// `cbm_nix_qn_name` (helpers.c:1355): the attrpath scope of the parent
/// binding joined to the name.
fn qn_name(ctx: &ExtractCtx, func: Node, name: &str) -> String {
    let scope = func
        .parent()
        .filter(|p| p.kind() == "binding")
        .and_then(|p| p.child_by_field_name("attrpath"))
        .and_then(|a| attrpath_scope(ctx, a));
    match scope {
        Some(s) => format!("{s}.{name}"),
        None => name.to_owned(),
    }
}

/// `cbm_resolve_func_name`, `CBM_LANG_NIX` (extract_defs.c:905): the last
/// attribute of the parent binding's attrpath, else the attrpath.
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        if node.kind() != "function_expression" {
            return None;
        }
        let parent = node.parent().filter(|p| p.kind() == "binding")?;
        let attrpath = parent.child_by_field_name("attrpath")?;
        Some(attrpath_last_attr(attrpath).unwrap_or(attrpath))
    })
}

/// `cbm_func_name_node_text`, `CBM_LANG_NIX` (helpers.c:1213).
fn name_text(ctx: &ExtractCtx, name_node: Node) -> String {
    strip_attr_quotes(node_text(name_node, ctx.src))
}

/// `extract_func_def` for a Nix function (extract_defs.c:6832).
fn extract_function(ctx: &mut ExtractCtx, node: Node) {
    let Some(name_node) = func_name(node) else {
        return;
    };
    let name = name_text(ctx, name_node);
    if name.is_empty() || name == "function" || attr_is_interpolated(name_node) {
        return;
    }
    let qn_name = qn_name(ctx, node, &name);
    let qn = match &ctx.enclosing_class_qn {
        Some(enc) => format!("{enc}.{qn_name}"),
        None => ctx.fqn(Some(&qn_name)),
    };
    let mut def = new_def(ctx, node, "Function", &name, qn);
    if let Some(p) = find_function_params(ctx.spec, node) {
        def.signature = node_text(p, ctx.src);
    }
    def.return_type = return_type(ctx, node);
    ctx.facts.defs.push(def);
}

/// `walk_defs` (extract_defs.c:12480) for Nix: a function is extracted and
/// then descended into; an attrset-valued binding extends the scope.
fn def<'t>(ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    let enclosing = ctx.enclosing_class_qn.clone();
    if node.kind() == "function_expression" {
        extract_function(ctx, node);
        s.push_children_reverse(node, &enclosing);
        return Flow::Handled;
    }
    if binding_is_attrset_scope(node) {
        let scope = binding_scope_qn(ctx, node, &enclosing);
        s.push_children_reverse(node, &scope);
        return Flow::Handled;
    }
    Flow::Generic
}

/// `compute_func_qn`, `CBM_LANG_NIX` (extract_unified.c:1118).
fn func_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    let Some(name_node) = func_name(node) else {
        return ControlFlow::Break(None);
    };
    let name = name_text(ctx, name_node);
    if name.is_empty() {
        return ControlFlow::Break(None);
    }
    let qn_name = qn_name(ctx, node, &name);
    ControlFlow::Break(Some(match &walk.enclosing_class_qn {
        Some(o) => format!("{o}.{qn_name}"),
        None => ctx.fqn(Some(&qn_name)),
    }))
}

/// `push_boundary_scopes`, Nix `binding` (extract_unified.c:2523): an
/// attrset-valued binding is a class scope.
fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    if binding_is_attrset_scope(node) {
        let saved = walk.enclosing_class_qn.clone();
        if let Some(qn) = binding_scope_qn(ctx, node, &saved) {
            walk.push(ScopeKind::Class, depth, Some(qn));
        }
    }
}

/// `extract_nix_callee` (extract_calls.c:1388).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "apply_expression" {
        return None;
    }
    let mut f = node.child_by_field_name("function");
    for _ in 0..8 {
        let cur = f?;
        match cur.kind() {
            "apply_expression" => f = cur.child_by_field_name("function"),
            "variable_expression" => return cur.child_by_field_name("name").map(|n| node_text(n, ctx.src)),
            "identifier" => return Some(node_text(cur, ctx.src)),
            _ => return None,
        }
    }
    None
}

/// `parse_nix_imports` (extract_imports.c:3268).
fn imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "apply_expression"
            && node.named_child_count() > 1
            && node.named_child(0).is_some_and(|f| node_text(f, ctx.src) == "import")
            && let Some(arg) = node.named_child(1)
        {
            found.push(
                find_first_descendant_of(arg, "path_fragment")
                    .or_else(|| find_first_descendant_of(arg, "string_content"))
                    .unwrap_or(arg),
            );
        }
        false
    });
    for n in found {
        push_path_import(ctx, n);
    }
}

/// `extract_vars_nix` (extract_defs.c:10188): a binding that is neither a
/// lambda nor an attribute set is a Variable named by its attrpath leaf; the
/// QN carries the whole path.
fn extract_vars(ctx: &mut ExtractCtx, node: Node) {
    if node.kind() != "binding" {
        return;
    }
    let Some(value) = node.child_by_field_name("expression") else {
        return;
    };
    if value.kind() == "function_expression" || binding_is_attrset_scope(node) {
        return;
    }
    let Some(attrpath) = node.child_by_field_name("attrpath") else {
        return;
    };
    let Some(leaf) = attrpath_last_attr(attrpath).filter(|l| !attr_is_interpolated(*l)) else {
        return;
    };
    let name = strip_attr_quotes(node_text(leaf, ctx.src));
    if name.is_empty() || name == "_" {
        return;
    }
    let qn_name = match attrpath_scope(ctx, attrpath) {
        Some(s) => format!("{s}.{name}"),
        None => name.clone(),
    };
    let qn = ctx.fqn(Some(&qn_name));
    let def = new_def(ctx, node, "Variable", &name, qn);
    ctx.facts.defs.push(def);
}

/// `extract_nix_binding_set` (extract_defs.c:10228): every direct binding.
fn binding_set_vars(ctx: &mut ExtractCtx, set: Option<Node>) {
    let Some(set) = set else { return };
    let mut c = set.walk();
    let bindings: Vec<Node> = set.named_children(&mut c).filter(|b| b.kind() == "binding").collect();
    for b in bindings {
        extract_vars(ctx, b);
    }
}

/// `extract_nix_module_vars` (extract_defs.c:10246): past the header lambdas
/// to the `let` bindings and the returned attribute set.
fn module_vars(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut cur = root.named_child(0).unwrap_or(root);
    for _ in 0..HEADER_HOP_MAX {
        if cur.kind() != "function_expression" {
            break;
        }
        let Some(body) = cur.child_by_field_name("body") else {
            return;
        };
        cur = body;
    }
    if cur.kind() == "let_expression" {
        binding_set_vars(ctx, find_child_by_kind(cur, "binding_set"));
        let Some(body) = cur.child_by_field_name("body") else {
            return;
        };
        cur = body;
    }
    if matches!(cur.kind(), "attrset_expression" | "rec_attrset_expression") {
        binding_set_vars(ctx, find_child_by_kind(cur, "binding_set"));
    }
}

static HOOKS: LangHooks = LangHooks {
    def: Some(def),
    import: Some(imports),
    callee: Some(callee),
    boundary: Some(boundary),
    func_name: Some(func_name),
    func_qn: Some(func_qn),
    module_vars: Some(module_vars),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_nix::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::NIX
};

crate::plugin::register_row!(PLUGIN, SPEC);
