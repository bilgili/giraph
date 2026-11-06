//! `php` (batch B3): upstream row `CBM_LANG_PHP` (lang_specs.c) and its
//! `case CBM_LANG_PHP` branches (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: crate `tree-sitter-php` 0.24.2.
//!
//! Ported: the `attribute_list` decorator wrapper (extract_defs.c:3963), the
//! heritage walker (`extract_php_bases`, extract_defs.c:4372, called at 4616),
//! the variable branch (extract_defs.c:9926), the callee spelling
//! (extract_calls.c:525) with the `Route::get` qualification
//! (extract_calls.c:2277), the first-class callable `f(...)`
//! (extract_calls.c:3615, 3920, 4383), `parse_php_imports`
//! (extract_imports.c:2054), and the generic keyword table (helpers.c:305).
//! Dropped with D4: docstrings (extract_defs.c:1443), the namespace name
//! (`capture_namespace_decl`, extract_imports.c:3771), the import kind
//! `function` / `const` (`php_use_kind`, extract_imports.c:1960), routes and
//! their handlers (extract_calls.c:2115, 3141, 4383, 4527), the PHP language
//! server (cbm.c:3940), the doc links (doclink.c:250), the spawn table
//! (spawn_patterns.c:343), and the module-level and function-kind tables
//! (helpers.c:898, 1576).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::facts::{Call, Usage};
use crate::helpers::find_first_descendant_of;
use crate::helpers::{node_text, path_last};
use crate::imports::push_import_as;
use crate::imports::{generic_import_from_text, try_generic_path_fields};
use crate::spec::{LangHooks, LangSpec};
use crate::unified::Walk;

/// `MAX_BASES_MINUS_1` (extract_defs.c:26).
const MAX_BASES: usize = 15;

/// `extract_php_bases` (extract_defs.c:4372): the named children of the
/// `base_clause` (extends) and `class_interface_clause` (implements) children.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = node.walk();
    for clause in node
        .children(&mut c)
        .filter(|k| matches!(k.kind(), "base_clause" | "class_interface_clause"))
    {
        let mut cc = clause.walk();
        for base in clause.named_children(&mut cc) {
            if out.len() >= MAX_BASES {
                break;
            }
            out.extend(base_text(ctx, base));
        }
    }
    out
}

/// `declared-implements-edges` D3: the named children of the
/// `class_interface_clause` (implements), through `base_text`, the reduction
/// `bases` applies to the same children.
fn implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = node.walk();
    for clause in node.children(&mut c).filter(|k| k.kind() == "class_interface_clause") {
        let mut cc = clause.walk();
        for base in clause.named_children(&mut cc) {
            out.extend(base_text(ctx, base));
        }
    }
    out
}

/// `extract_php_vars` (extract_defs.c:9926): the `left` side of each
/// assignment of an expression statement, without its `$`.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if node.kind() != "expression_statement" {
        return;
    }
    let mut c = node.walk();
    let inners: Vec<Node> = node.named_children(&mut c).collect();
    for inner in inners {
        if inner.kind() != "assignment_expression" {
            continue;
        }
        if let Some(left) = inner.child_by_field_name("left") {
            let text = node_text(left, ctx.src);
            push_var_def(ctx, text.strip_prefix('$').unwrap_or(&text), node);
        }
    }
}

/// `extract_scripting_callee`, PHP branch (extract_calls.c:525): the `function`
/// field, else the `name` field, as written. Deliberate deviation
/// (`php-namespaced-calls` D1): a `qualified_name` or `relative_name`
/// function gives its last `name` child (`\App\Util\helper` is `helper`);
/// upstream keeps the path, which the query layer never matches by name.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let n = node
        .child_by_field_name("function")
        .or_else(|| node.child_by_field_name("name"))?;
    let n = match n.kind() {
        "qualified_name" | "relative_name" => {
            let mut c = n.walk();
            n.named_children(&mut c)
                .filter(|k| k.kind() == "name")
                .last()
                .unwrap_or(n)
        }
        _ => n,
    };
    Some(node_text(n, ctx.src))
}

/// `extract_callee_name`, PHP route branch (extract_calls.c:2277): a `Route::`
/// facade call of a route method (`cbm_service_pattern_route_method` suffixes
/// `::get`, `::post`, `::put`, `::delete`, `::patch`, service_patterns.c:560)
/// keeps its scope in the callee, so the bare `get` is not a call of `get`.
fn call(ctx: &ExtractCtx, _walk: &Walk, node: Node, call: &mut Call) {
    if node.kind() != "scoped_call_expression" {
        return;
    }
    let (Some(scope), Some(name)) = (node.child_by_field_name("scope"), node.child_by_field_name("name")) else {
        return;
    };
    let (sc, mn) = (node_text(scope, ctx.src), node_text(name, ctx.src));
    if sc == "Route" && matches!(mn.as_str(), "get" | "post" | "put" | "delete" | "patch") {
        call.callee_name = format!("{sc}::{mn}");
    }
}

// ---- first-class callable `f(...)` (extract_calls.c) ----

/// `php_is_first_class_callable` (extract_calls.c:3615): the `arguments` field
/// is, or holds, a `variadic_placeholder`.
fn is_first_class_callable(node: Node) -> bool {
    let Some(args) = node.child_by_field_name("arguments") else {
        return false;
    };
    if args.kind() == "variadic_placeholder" {
        return true;
    }
    let mut c = args.walk();
    args.named_children(&mut c).any(|k| k.kind() == "variadic_placeholder")
}

/// `callable_reference_is_branch_alternative` (extract_calls.c:4348): a
/// reference inside a ternary or `if` expression names a possible value, not
/// one selected callee.
fn is_branch_alternative(reference: Node) -> bool {
    let mut cur = reference.parent();
    while let Some(parent) = cur {
        match parent.kind() {
            "ternary_expression" | "conditional_expression" | "if_expression" => return true,
            "arguments" | "argument_list" | "assignment_expression" | "assignment" | "variable_declarator" => {
                return false;
            }
            _ => {}
        }
        cur = parent.parent();
    }
    false
}

/// `first_present_field` (extract_calls.c:3923).
fn first_field<'t>(node: Node<'t>, fields: &[&str]) -> Option<Node<'t>> {
    fields.iter().find_map(|f| node.child_by_field_name(f))
}

/// `primary_callee_expr` (extract_calls.c:3966): the callee fields, else the
/// first named child.
fn primary_callee_expr(node: Node) -> Option<Node> {
    first_field(node, &["function", "name", "method", "target", "macro", "subroutine"]).or_else(|| node.named_child(0))
}

/// `is_dynamic_callee_expr` (extract_calls.c:3938): a computed callee, or a
/// terminal name written inside `[ ]`.
fn is_dynamic_callee_expr(ctx: &ExtractCtx, expr: Node) -> bool {
    let kind = expr.kind();
    if ["subscript", "element_access", "index_expression", "computed"]
        .iter()
        .any(|k| kind.contains(k))
    {
        return true;
    }
    let Some(terminal) = first_field(expr, &["property", "field", "attribute", "name", "method"]) else {
        return false;
    };
    let mut start = terminal.start_byte();
    while start > expr.start_byte() && ctx.src[start - 1].is_ascii_whitespace() {
        start -= 1;
    }
    start > expr.start_byte() && ctx.src[start - 1] == b'['
}

/// `terminal_callee_leaf` (extract_calls.c:3988): the static name inside a
/// callee expression.
fn terminal_callee_leaf<'t>(ctx: &ExtractCtx, mut expr: Node<'t>) -> Option<Node<'t>> {
    loop {
        if is_dynamic_callee_expr(ctx, expr) {
            return None;
        }
        if let Some(terminal) = first_field(expr, &["property", "field", "attribute", "method", "name"]) {
            expr = terminal;
            continue;
        }
        let kind = expr.kind();
        if matches!(
            kind,
            "identifier"
                | "simple_identifier"
                | "type_identifier"
                | "field_identifier"
                | "property_identifier"
                | "name"
                | "variable_name"
                | "attribute"
                | "symbol"
                | "sym_lit"
                | "user_symbol"
        ) {
            return Some(expr);
        }
        let count = expr.named_child_count();
        if count == 0 {
            return None;
        }
        let last = [
            "qualified",
            "scoped",
            "member",
            "selector",
            "navigation",
            "field_expression",
        ]
        .iter()
        .any(|k| kind.contains(k));
        expr = expr.named_child(if last { count - 1 } else { 0 })?;
    }
}

/// `is_reference_node`, PHP case (extract_usages.c:122): identifier kinds and
/// `name` / `variable_name`.
fn is_reference_node(node: Node) -> bool {
    matches!(
        node.kind(),
        "identifier" | "simple_identifier" | "type_identifier" | "name" | "variable_name"
    )
}

/// `is_callable_reference_value` + `describe_callable_reference`
/// (extract_calls.c:3920, 4363) + the exact-callee branch of `handle_usages`
/// (extract_usages.c:2653): `f(...)` is not a call. The callee occurrence (the
/// callee expression and its static leaf) is one call-reference usage.
fn call_reference(ctx: &mut ExtractCtx, walk: &Walk, node: Node) -> bool {
    if !is_first_class_callable(node) {
        return false;
    }
    if is_branch_alternative(node) {
        return true;
    }
    let Some(expr) = primary_callee_expr(node) else {
        return true;
    };
    // `$obj->$method(...)`: the member name is an evaluated variable.
    if matches!(
        node.kind(),
        "member_call_expression" | "nullsafe_member_call_expression" | "scoped_call_expression"
    ) && matches!(expr.kind(), "variable_name" | "dynamic_variable_name")
    {
        return true;
    }
    if is_dynamic_callee_expr(ctx, expr) {
        return true;
    }
    let leaf = terminal_callee_leaf(ctx, expr);
    let mut sites = vec![expr];
    sites.extend(leaf.filter(|l| l.id() != expr.id()));
    for site in sites.into_iter().filter(|s| is_reference_node(*s)) {
        let name = node_text(site, ctx.src);
        if !name.is_empty() && !ctx.spec.hooks.keyword_table().contains(&name.as_str()) {
            ctx.facts.usages.push(Usage {
                ref_name: name,
                enclosing_func_qn: walk.enclosing_func_qn.clone(),
            });
        }
    }
    true
}

// ---- extract_imports.c ----

/// `emit_php_use_clause` (extract_imports.c:1978): the path is the first
/// `qualified_name`, else `namespace_name`, else `name` below the clause; a
/// group prefix is joined with `\`; the local name is the alias or the last
/// path segment.
fn use_clause(ctx: &mut ExtractCtx, clause: Node, group_prefix: Option<&str>) {
    let Some(path_node) = ["qualified_name", "namespace_name", "name"]
        .iter()
        .find_map(|k| find_first_descendant_of(clause, k))
    else {
        return;
    };
    let mut path = node_text(path_node, ctx.src);
    if path.is_empty() {
        return;
    }
    if let Some(prefix) = group_prefix.filter(|p| !p.is_empty()) {
        path = format!("{prefix}\\{path}");
    }
    let local = match clause.child_by_field_name("alias") {
        Some(a) => node_text(a, ctx.src),
        None => path_last(&path),
    };
    push_import_as(ctx, local, path);
}

/// `emit_php_use_decl` (extract_imports.c:2009): a grouped `use A\{B, C}` emits
/// one import per group clause under the prefix; a flat one emits one per
/// clause, or the declaration itself when it has no clause.
fn use_decl(ctx: &mut ExtractCtx, decl: Node) {
    if let Some(group) = find_first_descendant_of(decl, "namespace_use_group") {
        let mut c = decl.walk();
        let prefix = decl
            .named_children(&mut c)
            .find(|k| matches!(k.kind(), "qualified_name" | "namespace_name" | "name"))
            .map(|p| node_text(p, ctx.src));
        let mut gc = group.walk();
        let clauses: Vec<Node> = group.named_children(&mut gc).collect();
        for clause in clauses {
            if matches!(clause.kind(), "namespace_use_group_clause" | "namespace_use_clause") {
                use_clause(ctx, clause, prefix.as_deref());
            }
        }
        return;
    }
    let mut c = decl.walk();
    let clauses: Vec<Node> = decl
        .named_children(&mut c)
        .filter(|k| k.kind() == "namespace_use_clause")
        .collect();
    if clauses.is_empty() {
        use_clause(ctx, decl, None);
    }
    for clause in clauses {
        use_clause(ctx, clause, None);
    }
}

/// `parse_php_imports` (extract_imports.c:2054): `use` declarations and, as
/// text, every expression statement (`require` / `include`) among the
/// children of the root.
fn parse_imports(ctx: &mut ExtractCtx) {
    let mut c = ctx.root.walk();
    let kids: Vec<Node> = ctx.root.children(&mut c).collect();
    for node in kids {
        match node.kind() {
            "namespace_use_declaration" => use_decl(ctx, node),
            // The guard pushes the import of a node that has a path field; the arm is the text fallback.
            "expression_statement" if !try_generic_path_fields(ctx, node) => generic_import_from_text(ctx, node),
            _ => {}
        }
    }
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    import: Some(parse_imports),
    callee: Some(callee),
    call: Some(call),
    bases: Some(bases),
    implements: Some(implements),
    decorator_wrapper: "attribute_list",
    call_reference: Some(call_reference),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_php::LANGUAGE_PHP_ONLY.into()),
    hooks: &HOOKS,
    version: 4, // 2: batch B3 (D3); 3: declared implementations (`declared-implements-edges`); 4: `php-namespaced-calls`
    ..crate::rows::PHP
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `push_base_text` (extract_defs.c:4276): generic arguments and a leading
/// namespace path (`\`) are stripped. An empty result pushes nothing.
pub(super) fn base_text(ctx: &ExtractCtx, n: Node) -> Option<String> {
    let mut t = node_text(n, ctx.src);
    if let Some(i) = t.find('<') {
        t.truncate(i);
    }
    if let Some(i) = t.rfind('\\') {
        t = t[i + 1..].to_owned();
    }
    (!t.is_empty()).then_some(t)
}
