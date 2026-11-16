//! TypeScript `LangSpec` row (upstream
//! `internal/cbm/lang_specs.c:216-254,1727-1748`) and the
//! `case CBM_LANG_TYPESCRIPT` / `CBM_LANG_TSX` / `CBM_LANG_JAVASCRIPT` branches
//! of `extract_defs.c`, `extract_imports.c`, `extract_calls.c`,
//! `extract_unified.c`, and `extract_usages.c` as `LangHooks`
//! (codebase-memory-mcp @ d4980ad7570b, MIT).
//!
//! The TSX row lives in `lang/tsx.rs` and the JavaScript row in
//! `lang/javascript.rs`; both use the hooks of this module. The JavaScript
//! hooks are the TypeScript hooks minus the TypeScript-only branches (heritage
//! walker, namespaces), as upstream gates them.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::calls::ChainSpec;
use crate::defs::{compute_class_qn, new_def, push_var_def};
use crate::facts::{Call, EsNsFact, Import};
use crate::helpers::{JS_KEYWORDS, node_text, path_last};
use crate::spec::{LangHooks, LangSpec};
use crate::type_refs::TypeNames;
use crate::unified::{Binding, Walk};
use crate::usages::{is_direct_argument_value, paren_wrapped_direct_argument};

pub(super) const TS_FUNC: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "arrow_function",
    "method_definition",
    "function_signature",
];
pub(super) const TS_CLASS: &[&str] = &[
    "class_declaration",
    "class",
    "abstract_class_declaration",
    "enum_declaration",
    "interface_declaration",
    "type_alias_declaration",
    "internal_module",
];
pub(super) const JS_IMPORT: &[&str] = &["import_statement", "export_statement", "import", "extends", "require"];
pub(super) const JS_BRANCH: &[&str] = &[
    "if_statement",
    "for_statement",
    "for_in_statement",
    "while_statement",
    "switch_statement",
    "switch_case",
    "switch_default",
    "try_statement",
    "catch_clause",
    "do_statement",
];
pub(super) const JS_VAR: &[&str] = &["lexical_declaration", "variable_declaration"];
pub(super) const JS_ASSIGN: &[&str] = &["assignment_expression", "augmented_assignment_expression"];

#[cfg(feature = "lang-typescript")]
pub static TYPESCRIPT: LangSpec = LangSpec {
    name: "typescript",
    extensions: &["ts", "mts", "cts"], // src/discover/language.c:290-292
    grammar: Some(|| tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
    function_node_types: TS_FUNC,
    class_node_types: TS_CLASS,
    field_node_types: &[],
    module_node_types: &["program"],
    call_node_types: &["call_expression", "new_expression"],
    import_node_types: JS_IMPORT,
    import_from_types: JS_IMPORT,
    branching_node_types: JS_BRANCH,
    variable_node_types: JS_VAR,
    assignment_node_types: JS_ASSIGN,
    throw_node_types: &["throw_statement"],
    throws_clause_field: None,
    decorator_node_types: &["decorator"],
    embedded: &[],
    hooks: &TS_HOOKS,
    resolver: Some(&crate::ts_resolve::TS_RESOLVER),
    // 3: declared implementations (`declared-implements-edges`); 4: type names (`signature-type-edges`);
    // 5: member call callees (`callee-name-chains`); 6: the class of `this` (`python-proof-coverage`);
    // 7: `require` bindings, no `Variable` node for them (`javascript-resolver`);
    // 8: one definition for a function overload set (`node-key-collisions`).
    version: 8,
};

#[cfg(feature = "lang-typescript")]
crate::plugin::register_row!(P_TYPESCRIPT, TYPESCRIPT);

/// Branches shared by all three rows.
const JS_BASE: LangHooks = LangHooks {
    bases: Some(ts_bases),
    vars: Some(vars),
    import: Some(parse_imports),
    chain: Some(&JS_CHAIN),
    call: Some(call_flags),
    params: Some(js_params),
    node_calls: Some(class_field),
    usage_site: Some(usage_site),
    keywords: JS_KEYWORDS,
    descend_func: true,
    ..LangHooks::NONE
};

/// The TypeScript-only branches (`CBM_LANG_TYPESCRIPT || CBM_LANG_TSX`).
const TS_BASE: LangHooks = LangHooks {
    implements: Some(ts_implements),
    namespace_kinds: &["internal_module"], // cbm_is_namespace_scope_kind, helpers.c:600
    namespace_def: Some(namespace_def),
    def: Some(overload_def),
    func_def: Some(overload_func_def),
    ..JS_BASE
};

/// The `javascript` row: the JSX tag and the CommonJS exports
/// (`javascript-resolver` D4), which TypeScript files do not record.
pub(crate) static JS_HOOKS: LangHooks = LangHooks {
    node_calls: Some(fields_and_jsx),
    import: Some(parse_js_imports),
    ..JS_BASE
};
// The type names hook sits on the two TypeScript rows, not on `TS_BASE`
// (`signature-type-edges` D3). ArkTS copies these hooks and clears it.
#[cfg(feature = "lang-typescript")]
static TS_HOOKS: LangHooks = LangHooks {
    type_refs: Some(type_refs),
    ..TS_BASE
};
pub(super) static TSX_HOOKS: LangHooks = LangHooks {
    node_calls: Some(fields_and_jsx),
    type_refs: Some(type_refs),
    ..TS_BASE
};

// ---- extract_defs.c ----

/// `strip_quotes` (extract_imports.c:82).
fn strip_quotes(s: String) -> String {
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        return s[1..s.len() - 1].to_owned();
    }
    s
}

/// `is_require_import_call` (extract_defs.c:9546).
fn is_require_import_call(ctx: &ExtractCtx, value: Node) -> bool {
    if value.kind() != "call_expression" {
        return false;
    }
    let Some(f) = value.child_by_field_name("function") else {
        return false;
    };
    if f.kind() != "identifier" || node_text(f, ctx.src) != "require" {
        return false;
    }
    let Some(args) = value.child_by_field_name("arguments") else {
        return false;
    };
    let mut c = args.walk();
    args.named_children(&mut c)
        .any(|a| matches!(a.kind(), "string" | "string_literal" | "template_string"))
}

/// The path of a `require("p")` call with exactly one argument, a string
/// literal: the call that binds names (`javascript-resolver` D2, D3).
fn require_path(ctx: &ExtractCtx, value: Node) -> Option<String> {
    let f = value
        .child_by_field_name("function")
        .filter(|f| value.kind() == "call_expression" && f.kind() == "identifier")?;
    if node_text(f, ctx.src) != "require" {
        return None;
    }
    let args = value.child_by_field_name("arguments")?;
    let mut c = args.walk();
    let mut named = args.named_children(&mut c).filter(|a| a.kind() != "comment");
    let (Some(a), None) = (named.next(), named.next()) else {
        return None;
    };
    let path = strip_quotes(node_text(a, ctx.src));
    (matches!(a.kind(), "string" | "string_literal") && !path.is_empty()).then_some(path)
}

/// A `variable_declarator` of a declaration that is a top-level statement.
fn top_level_declarator(d: Node) -> bool {
    d.parent()
        .and_then(|p| p.parent())
        .is_some_and(|g| g.kind() == "program")
}

/// The names that a parameter or a binding pattern binds.
fn pattern_names(ctx: &ExtractCtx, n: Node, out: &mut Vec<String>) {
    let mut inner = |f: &str| {
        if let Some(c) = n.child_by_field_name(f) {
            pattern_names(ctx, c, out);
        }
    };
    match n.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => out.push(node_text(n, ctx.src)),
        "required_parameter" | "optional_parameter" => inner("pattern"),
        "assignment_pattern" | "object_assignment_pattern" => inner("left"),
        "pair_pattern" => inner("value"),
        "rest_pattern" | "object_pattern" | "array_pattern" => {
            let mut c = n.walk();
            let kids: Vec<Node> = n.named_children(&mut c).collect();
            for k in kids {
                pattern_names(ctx, k, out);
            }
        }
        _ => {}
    }
}

/// The `params` hook of the JS family (`javascript-resolver` P1): the
/// parameters of a function, an arrow function, or a method bind their
/// names in its scope, so a call of such a name is locally bound. A
/// `require` declarator below the top level binds its names the same way:
/// it binds nothing at the module scope (W2). A block binds the names that
/// its own statements declare (D9).
fn js_params(ctx: &ExtractCtx, walk: &mut Walk, node: Node) {
    let mut names = Vec::new();
    // m1: the names a `catch`, a `for` header, and a function or class
    // expression bind in their own frame (`javascript-resolver` D9).
    let mut decls = Vec::new();
    match node.kind() {
        "statement_block" => block_decls(ctx, walk, node),
        "catch_clause" => decls.extend(node.child_by_field_name("parameter")),
        "for_in_statement" if node.child_by_field_name("kind").is_some() => {
            decls.extend(node.child_by_field_name("left"))
        }
        "for_statement" => {
            if let Some(init) = node.child_by_field_name("initializer") {
                let mut out = Vec::new();
                stmt_decls(ctx, init, false, &mut out);
                for (n, _) in out {
                    walk.bind_decl(n, None);
                }
            }
        }
        "function_expression" | "class" => {
            if let Some(n) = node.child_by_field_name("name") {
                let qn = ctx.def_nodes.get(&node.start_byte()).cloned();
                walk.bind_decl(node_text(n, ctx.src), qn);
            }
        }
        _ => {}
    }
    for d in decls {
        let mut out = Vec::new();
        pattern_names(ctx, d, &mut out);
        for n in out {
            walk.bind_decl(n, None);
        }
    }
    if ctx.spec.function_node_types.contains(&node.kind()) {
        if let Some(ps) = node.child_by_field_name("parameters") {
            let mut c = ps.walk();
            let kids: Vec<Node> = ps.named_children(&mut c).collect();
            for p in kids {
                pattern_names(ctx, p, &mut names);
            }
        }
        if let Some(p) = node.child_by_field_name("parameter") {
            pattern_names(ctx, p, &mut names);
        }
    } else if node.kind() == "variable_declarator"
        && !top_level_declarator(node)
        && node
            .child_by_field_name("value")
            .and_then(|v| require_path(ctx, v))
            .is_some()
        && let Some(n) = node.child_by_field_name("name")
    {
        pattern_names(ctx, n, &mut names);
    }
    for n in names {
        walk.bind_param(n);
    }
}

/// The names that one statement declares, each with the QN of the
/// definition that the definitions pass gave the declaring node
/// (`ExtractCtx::def_nodes`; `javascript-resolver` D8, D9): a function or
/// class declaration, an enum, and an identifier declarator whose value has
/// one (an arrow function, a named function or class expression). A
/// destructured name has none. The statement is read through `export`,
/// `declare`, and an expression statement (a `namespace`). `types` also
/// takes an interface, a type alias, and a namespace, which bind no value
/// in a block.
fn stmt_decls(ctx: &ExtractCtx, stmt: Node, types: bool, out: &mut Vec<(String, Option<String>)>) {
    let def = |n: Node| ctx.def_nodes.get(&n.start_byte()).cloned();
    let mut d = stmt;
    while let Some(inner) = match d.kind() {
        "export_statement" => d.child_by_field_name("declaration"),
        "ambient_declaration" | "expression_statement" => {
            let mut dc = d.walk();
            d.named_children(&mut dc).find(|k| k.kind() != "comment")
        }
        _ => None,
    } {
        d = inner;
    }
    let name = |n: Node| {
        n.child_by_field_name("name")
            .filter(|n| matches!(n.kind(), "identifier" | "type_identifier"))
            .map(|n| node_text(n, ctx.src))
    };
    match d.kind() {
        "lexical_declaration" | "variable_declaration" => {
            let mut dc = d.walk();
            let decls: Vec<Node> = d
                .named_children(&mut dc)
                .filter(|v| v.kind() == "variable_declarator")
                .collect();
            for v in decls {
                let Some(pat) = v.child_by_field_name("name") else {
                    continue;
                };
                if pat.kind() == "identifier" {
                    let qn = v.child_by_field_name("value").and_then(value_node).and_then(def);
                    out.push((node_text(pat, ctx.src), qn));
                    continue;
                }
                let mut names = Vec::new();
                pattern_names(ctx, pat, &mut names);
                out.extend(names.into_iter().map(|n| (n, None)));
            }
        }
        // A signature of an overload set that is not the kept member has no
        // definition; it declares the same function, so it is no statement of
        // its own (`javascript-resolver` N2).
        "function_signature" if def(d).is_none() => {}
        "function_declaration"
        | "generator_function_declaration"
        | "function_signature"
        | "class_declaration"
        | "abstract_class_declaration"
        | "enum_declaration" => out.extend(name(d).map(|n| (n, def(d)))),
        "interface_declaration" | "type_alias_declaration" | "internal_module" | "module" if types => {
            out.extend(name(d).map(|n| (n, def(d))))
        }
        _ => {}
    }
}

/// The node of a declarator value that is itself a function or class value
/// (`javascript-resolver` N1). A call or a member access whose left end is a
/// named function or class expression starts at the same byte, but holds
/// another value. A value in parentheses or a cast has no definition of its
/// own (the definitions pass gives the declarator a `Variable`).
fn value_node(v: Node) -> Option<Node> {
    matches!(
        v.kind(),
        "arrow_function" | "function_expression" | "generator_function" | "class"
    )
    .then_some(v)
}

/// The names that the statements of a block (a function body and a
/// namespace body included) declare, bound in the frame of the block
/// (`javascript-resolver` D9), with the QN of their definition when the
/// declaring node has one. A name with no definition hides a module name
/// and proves nothing. The definitions pass does not walk a class body
/// below its members, so a block there carries no definition. ponytail: a
/// `var` of a nested block and a `switch` case declaration bind nothing (a
/// known limit, as before).
fn block_decls(ctx: &ExtractCtx, walk: &mut Walk, block: Node) {
    let mut c = block.walk();
    let mut out = Vec::new();
    for s in block.named_children(&mut c) {
        stmt_decls(ctx, s, false, &mut out);
    }
    // N2: a name that the block declares twice (`var h = ..; function h()
    // {}`) carries a definition only when each declaration has that one.
    let mut merged: Vec<(String, Option<String>)> = Vec::new();
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (n, qn) in out {
        match at.get(&n) {
            Some(&i) if merged[i].1 != qn => merged[i].1 = None,
            Some(_) => {}
            None => {
                at.insert(n.clone(), merged.len());
                merged.push((n, qn));
            }
        }
    }
    for (n, qn) in merged {
        walk.bind_decl(n, qn);
    }
}

/// `destructure_ident` (extract_defs.c:9567).
fn destructure_ident(pat: Node) -> Option<Node> {
    match pat.kind() {
        "shorthand_property_identifier_pattern" | "identifier" => Some(pat),
        "pair_pattern" => pat.child_by_field_name("value"),
        _ => pat.named_child(0),
    }
}

/// `extract_js_vars` (extract_defs.c:9703) with `extract_destructured_vars`
/// (extract_defs.c:9583): declarators bound to a function are not variables;
/// `const x = require(...)` and `const { a } = require(...)` are import
/// bindings, not variables (`javascript-resolver` D3; upstream keeps the
/// destructured names). An identifier keeps the upstream test
/// (`is_require_import_call`); a pattern needs `require_path`. The axios
/// client marker is dropped (design D4).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut c = node.walk();
    let declarators: Vec<Node> = node.named_children(&mut c).collect();
    for child in declarators {
        if child.kind() != "variable_declarator" {
            continue;
        }
        let value = child.child_by_field_name("value");
        if value.is_some_and(|v| {
            matches!(
                v.kind(),
                "arrow_function" | "function_expression" | "generator_function"
            )
        }) {
            continue;
        }
        let Some(vname) = child.child_by_field_name("name") else {
            continue;
        };
        let is_require = match vname.kind() {
            "identifier" => value.is_some_and(|v| is_require_import_call(ctx, v)),
            "object_pattern" => value.and_then(|v| require_path(ctx, v)).is_some(),
            _ => false,
        };
        if is_require {
            continue;
        }
        if matches!(vname.kind(), "object_pattern" | "array_pattern") {
            let mut pc = vname.walk();
            let pats: Vec<Node> = vname.named_children(&mut pc).collect();
            for p in pats {
                if let Some(id) = destructure_ident(p) {
                    let name = node_text(id, ctx.src);
                    push_var_def(ctx, &name, child);
                }
            }
        } else {
            let name = node_text(vname, ctx.src);
            push_var_def(ctx, &name, child);
        }
    }
}

/// `collect_ts_bases` (extract_defs.c:4303) with `push_base_text`
/// (extract_defs.c:4273): generic arguments and a leading namespace path are
/// stripped.
fn collect_ts_bases(ctx: &ExtractCtx, clause: Node, out: &mut Vec<String>) {
    const CAP: usize = 15; // MAX_BASES_MINUS_1
    let push = |n: Node, out: &mut Vec<String>| {
        if out.len() >= CAP {
            return;
        }
        let mut t = node_text(n, ctx.src);
        if let Some(i) = t.find('<') {
            t.truncate(i);
        }
        if let Some(i) = t.rfind('\\') {
            t = t[i + 1..].to_owned();
        }
        if !t.is_empty() {
            out.push(t);
        }
    };
    match clause.kind() {
        "extends_clause" => {
            if let Some(v) = clause.child_by_field_name("value") {
                push(v, out);
            }
        }
        "implements_clause" | "extends_type_clause" => {
            let mut c = clause.walk();
            for n in clause.named_children(&mut c) {
                if out.len() >= CAP {
                    break;
                }
                if n.kind() == "type_arguments" {
                    continue;
                }
                if n.kind() == "generic_type"
                    && let Some(nm) = n.child_by_field_name("name")
                {
                    push(nm, out);
                    continue;
                }
                push(n, out);
            }
        }
        // JavaScript heritage: `class_heritage` holds the `extends` token and the
        // superclass expression itself, with no `extends_clause`. Deliberate
        // deviation: upstream gates the walker on TS/TSX/ArkTS (extract_defs.c:4610)
        // and gives JavaScript the raw `extends B` text (PORTING.md, Batch B3).
        "comment" => {}
        _ if clause.is_named() && clause.parent().is_some_and(|p| p.kind() == "class_heritage") => push(clause, out),
        _ => {}
    }
}

/// `declared-implements-edges` D3: the `implements_clause` of a class
/// heritage, through `collect_ts_bases`, the reduction `ts_bases` applies to
/// the same clause. JavaScript has no such clause and no hook.
fn ts_implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = node.walk();
    for h in node.children(&mut c).filter(|k| k.kind() == "class_heritage") {
        let mut hc = h.walk();
        for clause in h.children(&mut hc).filter(|k| k.kind() == "implements_clause") {
            collect_ts_bases(ctx, clause, &mut out);
        }
    }
    out
}

/// `extract_ts_bases` (extract_defs.c:4338): bases live in `class_heritage`
/// (class) or `extends_type_clause` (interface).
fn ts_bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    for child in kids {
        match child.kind() {
            "class_heritage" => {
                let mut hc = child.walk();
                let clauses: Vec<Node> = child.children(&mut hc).collect();
                for clause in clauses {
                    collect_ts_bases(ctx, clause, &mut out);
                }
            }
            "extends_type_clause" => collect_ts_bases(ctx, child, &mut out),
            _ => {}
        }
    }
    out
}

/// `extract_typescript_namespace_def` (extract_defs.c:11917): a namespace is a
/// Module def under the enclosing scope.
fn namespace_def<'t>(ctx: &mut ExtractCtx<'t>, node: Node<'t>, saved: &Option<String>) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = node_text(name_node, ctx.src);
    let Some(qn) = compute_class_qn(ctx, node, saved).filter(|q| !q.is_empty()) else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let mut def = new_def(ctx, node, "Module", &name, qn);
    def.exported = true;
    ctx.facts.defs.push(def);
}

// ---- node-key-collisions D2: function overload sets ----

/// The statement that holds a function node in its scope: the node, or its
/// `export_statement` and `ambient_declaration` wrappers
/// (`export declare function f(): void;` has both).
fn overload_stmt(n: Node) -> Node {
    let mut s = n;
    while let Some(p) = s
        .parent()
        .filter(|p| matches!(p.kind(), "export_statement" | "ambient_declaration"))
    {
        s = p;
    }
    s
}

/// The `function_signature` or `function_declaration` that a statement
/// declares, through its wrappers, if its name is `name`.
fn overload_member<'t>(ctx: &ExtractCtx, stmt: Node<'t>, name: &str) -> Option<Node<'t>> {
    let mut d = stmt;
    loop {
        d = match d.kind() {
            "function_signature" | "function_declaration" => break,
            "export_statement" => d.child_by_field_name("declaration")?,
            "ambient_declaration" => {
                let mut c = d.walk();
                d.named_children(&mut c).find(|k| k.kind() != "comment")?
            }
            _ => return None,
        };
    }
    (node_text(d.child_by_field_name("name")?, ctx.src) == name).then_some(d)
}

/// The overload set of a function node, in source order, or `None` when the
/// node is alone (D2). A set is a run of sibling statements of one scope
/// that declare one name: signatures, then at most one implementation, which
/// ends the run. A comment does not split a run; any other statement does.
fn overload_set<'t>(ctx: &ExtractCtx, n: Node<'t>) -> Option<Vec<Node<'t>>> {
    if !matches!(n.kind(), "function_signature" | "function_declaration") {
        return None;
    }
    let name = node_text(n.child_by_field_name("name")?, ctx.src);
    let sibling = |s: Node<'t>, back: bool| match back {
        true => s.prev_named_sibling(),
        false => s.next_named_sibling(),
    };
    let next = |s: Node<'t>, back: bool| {
        let mut k = sibling(s, back);
        while let Some(c) = k.filter(|c| c.kind() == "comment") {
            k = sibling(c, back);
        }
        k
    };
    let stmt = overload_stmt(n);
    let mut set = Vec::new();
    let mut s = stmt;
    while let Some(p) = next(s, true)
        && let Some(m) = overload_member(ctx, p, &name).filter(|m| m.kind() == "function_signature")
    {
        set.push(m);
        s = p;
    }
    set.reverse();
    set.push(n);
    let mut s = stmt;
    while set.last().is_some_and(|l| l.kind() == "function_signature")
        && let Some(p) = next(s, false)
        && let Some(m) = overload_member(ctx, p, &name)
    {
        set.push(m);
        s = p;
    }
    (set.len() > 1).then_some(set)
}

/// The member of a set that gives the definition: the implementation, else
/// the first signature (D2).
fn overload_kept<'t>(set: &[Node<'t>]) -> Node<'t> {
    match set.last() {
        Some(l) if l.kind() == "function_declaration" => *l,
        _ => set[0],
    }
}

/// The `def` hook (D2): a member of an overload set that is not the kept
/// one gives no definition. It is a signature, so it has no body to descend.
fn overload_def<'t>(ctx: &mut ExtractCtx<'t>, _s: &mut crate::defs::DefWalk<'t>, node: Node<'t>) -> crate::spec::Flow {
    match overload_set(ctx, node) {
        Some(set) if overload_kept(&set) != node => crate::spec::Flow::Handled,
        _ => crate::spec::Flow::Generic,
    }
}

/// The `func_def` hook (D2): the kept definition of a set spans the whole
/// set, its body hash covers the bytes of the whole set (so an edit of any
/// member changes the node), and it has the type names of every member, in
/// source order.
fn overload_func_def<'t>(ctx: &ExtractCtx<'t>, node: Node<'t>, def: &mut crate::facts::Def) {
    let Some(set) = overload_set(ctx, node) else {
        return;
    };
    let last = set.iter().max_by_key(|m| m.end_byte()).copied().unwrap_or(node);
    def.start_line = crate::defs::line(set[0].start_position().row);
    def.end_line = crate::defs::line(last.end_position().row);
    def.body_hash = crate::defs::range_hash(ctx.src, set[0].start_byte()..last.end_byte());
    let Some(h) = ctx.spec.hooks.type_refs else {
        return;
    };
    let mut refs: Vec<String> = Vec::new();
    for m in &set {
        let names = if *m == node {
            std::mem::take(&mut def.type_refs)
        } else {
            h(ctx, *m)
        };
        for t in names {
            if !refs.contains(&t) {
                refs.push(t);
            }
        }
    }
    def.type_refs = refs;
}

// ---- extract_imports.c ----

fn push_import(
    ctx: &mut ExtractCtx,
    local_name: String,
    module_path: String,
    member: Option<String>,
    is_default: bool,
) {
    ctx.facts.imports.push(Import {
        local_name,
        module_path,
        member,
        is_default,
        type_checking_only: false,
    });
}

/// Module-scope binding of an import (resolver input, [`EsNsFact::Import`]).
fn bind(ctx: &mut ExtractCtx, local: &str, module: &str, member: Option<&str>) {
    ctx.facts.es_namespace.push(EsNsFact::Import {
        local: local.to_owned(),
        module: module.to_owned(),
        member: member.map(str::to_owned),
    });
}

/// Export facts of an `export` statement (resolver input): `export * from`,
/// `export * as n from`, `export { a as b } [from]`, `export default x`.
fn export_facts(ctx: &mut ExtractCtx, node: Node, source: Option<&str>) {
    let text = |n: Node| strip_quotes(node_text(n, ctx.src));
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    let mut facts = Vec::new();
    for k in &kids {
        match (k.kind(), source) {
            ("*", Some(m)) if !kids.iter().any(|n| n.kind() == "namespace_export") => {
                facts.push(EsNsFact::Star { module: m.to_owned() })
            }
            ("namespace_export", Some(m)) => {
                if let Some(n) = k.named_child(0) {
                    facts.push(EsNsFact::ReExport {
                        name: text(n),
                        module: m.to_owned(),
                        member: None,
                    });
                }
            }
            ("export_clause", _) => {
                let mut c = k.walk();
                for spec in k.named_children(&mut c).filter(|n| n.kind() == "export_specifier") {
                    let Some(name) = spec.child_by_field_name("name").map(text) else {
                        continue;
                    };
                    let exported = spec.child_by_field_name("alias").map_or_else(|| name.clone(), text);
                    facts.push(match source {
                        Some(m) => EsNsFact::ReExport {
                            name: exported,
                            module: m.to_owned(),
                            member: Some(name),
                        },
                        None => EsNsFact::Export {
                            name: exported,
                            local: name,
                        },
                    });
                }
            }
            _ => {}
        }
    }
    if source.is_none() && kids.iter().any(|n| n.kind() == "default") {
        let local = node
            .child_by_field_name("value")
            .filter(|v| v.kind() == "identifier")
            .or_else(|| {
                node.child_by_field_name("declaration")
                    .and_then(|d| d.child_by_field_name("name"))
            });
        if let Some(l) = local {
            facts.push(EsNsFact::Export {
                name: "default".into(),
                local: node_text(l, ctx.src),
            });
        }
    }
    ctx.facts.es_namespace.extend(facts);
}

/// `find_es_source_node` (extract_imports.c:1076).
fn es_source_node(node: Node) -> Option<Node> {
    node.child_by_field_name("source").or_else(|| {
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        kids.into_iter()
            .rev()
            .find(|k| matches!(k.kind(), "string" | "string_literal"))
    })
}

/// `process_named_imports` (extract_imports.c:1092): `{A, B as C}`.
fn named_imports(ctx: &mut ExtractCtx, sub: Node, path: &str) -> bool {
    let mut found = false;
    let mut c = sub.walk();
    let specs: Vec<Node> = sub.children(&mut c).collect();
    for spec in specs {
        if spec.kind() != "import_specifier" {
            continue;
        }
        let local = spec.child_by_field_name("alias");
        let Some(orig) = spec.child_by_field_name("name").or_else(|| spec.child(0)) else {
            continue;
        };
        let member = node_text(orig, ctx.src);
        let local_name = local.map_or_else(|| member.clone(), |l| node_text(l, ctx.src));
        bind(ctx, &local_name, path, Some(&member));
        push_import(ctx, local_name, path.to_owned(), Some(member), false);
        found = true;
    }
    found
}

/// `process_import_clause` (extract_imports.c:1118): default, namespace, and
/// named imports.
fn import_clause(ctx: &mut ExtractCtx, clause: Node, path: &str) -> bool {
    let mut found = false;
    let mut c = clause.walk();
    let subs: Vec<Node> = clause.children(&mut c).collect();
    for sub in subs {
        match sub.kind() {
            "identifier" => {
                let name = node_text(sub, ctx.src);
                bind(ctx, &name, path, Some("default"));
                push_import(ctx, name, path.to_owned(), None, true);
                found = true;
            }
            "namespace_import" => {
                let as_name = sub
                    .child_by_field_name("name")
                    .or_else(|| sub.child(sub.child_count().saturating_sub(1)));
                if let Some(n) = as_name {
                    let name = node_text(n, ctx.src);
                    bind(ctx, &name, path, None);
                    push_import(ctx, name, path.to_owned(), None, false);
                    found = true;
                }
            }
            "named_imports" => found |= named_imports(ctx, sub, path),
            _ => {}
        }
    }
    found
}

/// `process_es_import_statement` (extract_imports.c:1151).
fn es_import_statement(ctx: &mut ExtractCtx, node: Node) -> bool {
    let Some(source) = es_source_node(node) else {
        return false;
    };
    let path = strip_quotes(node_text(source, ctx.src));
    if path.is_empty() {
        return false;
    }
    let mut found = false;
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    for child in kids {
        match child.kind() {
            "identifier" => {
                let name = node_text(child, ctx.src);
                bind(ctx, &name, &path, None);
                push_import(ctx, name, path.clone(), None, false);
                found = true;
            }
            "import_clause" => found |= import_clause(ctx, child, &path),
            _ => {}
        }
    }
    if !found {
        push_import(ctx, path_last(&path), path, None, false);
    }
    true
}

/// `process_commonjs_require` (extract_imports.c:1188): `const x = require("p")`
/// binds `x`; a bare `require("p")` binds the last path component. An object
/// pattern binds each shorthand property `{ a }` and each pair `{ a: b }`
/// with an identifier value to the member `a` (`javascript-resolver` D2); a
/// rest element and a nested pattern bind nothing. A binding needs a
/// top-level declaration and exactly one string argument. The import fact is
/// the upstream one.
fn commonjs_require(ctx: &mut ExtractCtx, call: Node) -> bool {
    if call.child_count() < 2 {
        return false;
    }
    let Some(f) = call.child_by_field_name("function").or_else(|| call.child(0)) else {
        return false;
    };
    if f.kind() != "identifier" || node_text(f, ctx.src) != "require" {
        return false;
    }
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let mut c = args.walk();
    let Some(arg) = args
        .named_children(&mut c)
        .find(|a| matches!(a.kind(), "string" | "string_literal" | "template_string"))
    else {
        return false;
    };
    let path = strip_quotes(node_text(arg, ctx.src));
    if path.is_empty() {
        return false;
    }
    let decl = call.parent().filter(|p| p.kind() == "variable_declarator");
    let target = decl.and_then(|p| p.child_by_field_name("name"));
    let bound = target
        .filter(|n| n.kind() == "identifier")
        .map(|n| node_text(n, ctx.src));
    // Only a top-level declaration binds at the module scope
    // (`javascript-resolver` W2); `js_params` binds a nested one locally.
    let binds = decl.is_some_and(top_level_declarator) && require_path(ctx, call).is_some();
    if let Some(b) = bound.as_ref().filter(|_| binds) {
        bind(ctx, b, &path, None);
    }
    if let Some(pat) = target.filter(|n| binds && n.kind() == "object_pattern") {
        let mut c = pat.walk();
        let props: Vec<Node> = pat.named_children(&mut c).collect();
        for p in props {
            let (member, local) = match p.kind() {
                "shorthand_property_identifier_pattern" => (Some(p), Some(p)),
                "pair_pattern" => (
                    p.child_by_field_name("key")
                        .filter(|k| k.kind() == "property_identifier"),
                    p.child_by_field_name("value").filter(|v| v.kind() == "identifier"),
                ),
                _ => (None, None),
            };
            if let (Some(m), Some(l)) = (member, local) {
                let (m, l) = (node_text(m, ctx.src), node_text(l, ctx.src));
                bind(ctx, &l, &path, Some(&m));
            }
        }
    }
    let local = bound.unwrap_or_else(|| path_last(&path));
    push_import(ctx, local, path, None, false);
    true
}

/// `walk_es_imports` (extract_imports.c:1244) and `parse_es_imports`
/// (extract_imports.c:1291): pre-order over the whole tree. A handled import
/// or `require` call is not descended into. A re-export with a `source`
/// records the module as an import.
fn parse_imports(ctx: &mut ExtractCtx) {
    let mut stack = vec![ctx.root];
    while let Some(node) = stack.pop() {
        let mut descend = true;
        match node.kind() {
            "import_statement" => descend = !es_import_statement(ctx, node),
            "export_statement" => {
                let path = node
                    .child_by_field_name("source")
                    .map(|s| strip_quotes(node_text(s, ctx.src)));
                match path.filter(|p| !p.is_empty()) {
                    Some(path) => {
                        export_facts(ctx, node, Some(&path));
                        push_import(ctx, path_last(&path), path, None, false);
                    }
                    None => export_facts(ctx, node, None),
                }
            }
            "call_expression" => descend = !commonjs_require(ctx, node),
            _ => {}
        }
        if descend {
            let mut c = node.walk();
            let kids: Vec<Node> = node.children(&mut c).collect();
            stack.extend(kids.into_iter().rev());
        }
    }
    module_decls(ctx);
}

/// The [`EsNsFact::Decl`] facts of the top-level statements
/// (`javascript-resolver` D8). `own`: the declaring node has its own
/// definition, with the QN of the top-level name.
fn module_decls(ctx: &mut ExtractCtx) {
    let mut out = Vec::new();
    let mut c = ctx.root.walk();
    for stmt in ctx.root.named_children(&mut c) {
        stmt_decls(ctx, stmt, true, &mut out);
    }
    let facts: Vec<EsNsFact> = out
        .into_iter()
        .map(|(name, qn)| {
            let own = qn.is_some_and(|q| q == ctx.fqn(Some(&name)));
            EsNsFact::Decl { name, own }
        })
        .collect();
    ctx.facts.es_namespace.extend(facts);
}

/// The import pass of the `javascript` row: the shared ES pass, then the
/// CommonJS exports (`javascript-resolver` D4).
fn parse_js_imports(ctx: &mut ExtractCtx) {
    parse_imports(ctx);
    commonjs_exports(ctx);
}

/// `object.name` with a plain property name.
fn member_of<'t>(n: Node<'t>, src: &[u8]) -> Option<(Node<'t>, String)> {
    let p = n
        .child_by_field_name("property")
        .filter(|p| n.kind() == "member_expression" && p.kind() == "property_identifier")?;
    Some((n.child_by_field_name("object")?, node_text(p, src)))
}

fn is_ident(n: Node, src: &[u8], name: &str) -> bool {
    n.kind() == "identifier" && node_text(n, src) == name
}

/// `module.exports`.
fn is_module_exports(n: Node, src: &[u8]) -> bool {
    member_of(n, src).is_some_and(|(o, p)| p == "exports" && is_ident(o, src, "module"))
}

/// A write target of the CommonJS exports: `module.exports`, a member or a
/// subscript of it, or of `exports`.
fn is_exports_target(n: Node, src: &[u8]) -> bool {
    let object = matches!(n.kind(), "member_expression" | "subscript_expression")
        .then(|| n.child_by_field_name("object"))
        .flatten();
    is_module_exports(n, src) || object.is_some_and(|o| is_module_exports(o, src) || is_ident(o, src, "exports"))
}

/// The CommonJS mark (`javascript-resolver` D4, W3): a write to the
/// exports at any depth, or `Object.assign(module.exports | exports, ..)`.
fn writes_exports(root: Node, src: &[u8]) -> bool {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let hit = match n.kind() {
            "assignment_expression" | "augmented_assignment_expression" => {
                n.child_by_field_name("left").is_some_and(|l| is_exports_target(l, src))
            }
            "call_expression" => {
                let assign = n
                    .child_by_field_name("function")
                    .and_then(|f| member_of(f, src))
                    .is_some_and(|(o, p)| p == "assign" && is_ident(o, src, "Object"));
                let first = n.child_by_field_name("arguments").and_then(|a| a.named_child(0));
                assign && first.is_some_and(|a| is_module_exports(a, src) || is_ident(a, src, "exports"))
            }
            _ => false,
        };
        if hit {
            return true;
        }
        let mut c = n.walk();
        stack.extend(n.named_children(&mut c));
    }
    false
}

/// The CommonJS exports of the top-level statements, in source order
/// (`javascript-resolver` D4). `module.exports = ..` removes the exports of
/// the statements before it; `exports.a = x` counts only in a file with no
/// such statement (`exports` then no longer is the export object). A value
/// that is no identifier gives no fact. A file with the mark
/// (`writes_exports`) also records its ES export declarations
/// (`export function f`, `export class C`, `export const x`) as export
/// facts, since it has no implicit export (W3).
fn commonjs_exports(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    if !writes_exports(ctx.root, src) {
        return;
    }
    let ident = |n: Node| (n.kind() == "identifier").then(|| node_text(n, src));
    let (mut replaced, mut whole) = (false, None);
    // `(name, local, via the exports alias)` after the last reset.
    let mut named: Vec<(String, String, bool)> = Vec::new();
    let mut c = ctx.root.walk();
    let mut declared: Vec<String> = Vec::new();
    for stmt in ctx.root.named_children(&mut c) {
        if stmt.kind() == "export_statement" {
            let mut sc = stmt.walk();
            let is_default = stmt.children(&mut sc).any(|k| k.kind() == "default");
            if let Some(d) = stmt.child_by_field_name("declaration").filter(|_| !is_default) {
                match d.child_by_field_name("name") {
                    Some(n) => declared.push(node_text(n, src)),
                    None => {
                        let mut dc = d.walk();
                        let names = d
                            .named_children(&mut dc)
                            .filter(|v| v.kind() == "variable_declarator")
                            .filter_map(|v| v.child_by_field_name("name").and_then(ident));
                        declared.extend(names);
                    }
                }
            }
            continue;
        }
        let Some(a) = stmt
            .named_child(0)
            .filter(|a| stmt.kind() == "expression_statement" && a.kind() == "assignment_expression")
        else {
            continue;
        };
        let (Some(left), Some(right)) = (a.child_by_field_name("left"), a.child_by_field_name("right")) else {
            continue;
        };
        if is_module_exports(left, src) {
            (replaced, whole) = (true, ident(right));
            named.clear();
            if right.kind() == "object" {
                let mut rc = right.walk();
                for p in right.named_children(&mut rc) {
                    let pair = match p.kind() {
                        "shorthand_property_identifier" => Some((node_text(p, src), node_text(p, src))),
                        "pair" => p
                            .child_by_field_name("key")
                            .filter(|k| k.kind() == "property_identifier")
                            .zip(p.child_by_field_name("value").and_then(ident))
                            .map(|(k, v)| (node_text(k, src), v)),
                        _ => None,
                    };
                    named.extend(pair.map(|(n, l)| (n, l, false)));
                }
            }
        } else if let Some((obj, name)) = member_of(left, src) {
            let alias = is_ident(obj, src, "exports");
            if alias || is_module_exports(obj, src) {
                named.extend(ident(right).map(|l| (name, l, alias)));
            }
        }
    }
    let es = declared.into_iter().map(|n| EsNsFact::Export {
        name: n.clone(),
        local: n,
    });
    ctx.facts.es_namespace.extend(es);
    for (name, local, alias) in named {
        if !(alias && replaced) {
            ctx.facts.es_namespace.push(EsNsFact::Export { name, local });
        }
    }
    ctx.facts.commonjs = Some(crate::facts::CommonJs { whole });
}

// ---- extract_calls.c ----

/// The receiver of a `member_expression`, through a non-null assertion
/// (`a!.b` is `a.b`). An optional chain (`a?.b`) is a field of the access.
fn js_object(n: Node) -> Option<Node> {
    let mut o = n.child_by_field_name("object")?;
    while o.kind() == "non_null_expression" {
        o = o.named_child(0)?;
    }
    Some(o)
}

/// The JS-family member call (`callee-name-chains` D2), shared by the
/// TypeScript, TSX, ArkTS, and JavaScript rows: a `member_expression` on a
/// chain that ends in an `identifier`, `this`, or `super` gives the chain
/// (`this.a.b`, `a?.b` is `a.b`); on any other receiver the property name
/// (`new Foo().bar()` is `bar`).
static JS_CHAIN: ChainSpec = ChainSpec {
    access: |call| {
        let f = call
            .child_by_field_name("function")
            .filter(|f| call.kind() == "call_expression" && f.kind() == "member_expression")?;
        Some((f, js_object(f)))
    },
    link: |n| (n.kind() == "member_expression").then(|| js_object(n)).flatten(),
    member: |ctx, n| {
        n.child_by_field_name("property")
            .filter(|p| matches!(p.kind(), "property_identifier" | "private_property_identifier"))
            .map(|p| node_text(p, ctx.src))
    },
    terminal: |ctx, n| matches!(n.kind(), "identifier" | "this" | "super").then(|| node_text(n, ctx.src)),
};

/// `handle_calls` TS/JS receiver guard (extract_calls.c:4482): a member call
/// whose receiver is not `this` or `super`. A direct `this` receiver records
/// the class of `this` (`python-proof-coverage` D2). A callee whose head is a
/// parameter of an enclosing function is locally bound (`javascript-resolver`
/// P1).
fn call_flags(ctx: &ExtractCtx, walk: &Walk, node: Node, call: &mut Call) {
    let callee = match node.kind() {
        "call_expression" => node.child_by_field_name("function"),
        "new_expression" => node.child_by_field_name("constructor"),
        _ => None,
    };
    let Some(f) = callee else {
        return;
    };
    let mut head = f;
    while let Some(o) = (head.kind() == "member_expression").then(|| js_object(head)).flatten() {
        head = o;
    }
    if head.kind() == "identifier" {
        local_head(walk, &node_text(head, ctx.src), call);
    }
    if node.kind() != "call_expression" || f.kind() != "member_expression" {
        return;
    }
    match f.child_by_field_name("object") {
        Some(obj) if obj.kind() == "this" => call.self_class_qn = this_class(walk, node),
        Some(obj) if obj.kind() != "super" => call.is_method = true,
        _ => {}
    }
}

/// The innermost binding of the callee head `head` in the function and
/// block frames: a parameter makes the call locally bound (P1); a block
/// declaration gives the QN of its definition, or locally bound when it has
/// none (D9).
fn local_head(walk: &Walk, head: &str, call: &mut Call) {
    match walk.binding(head) {
        Some(Binding::Decl(Some(qn))) => call.local_def_qn = Some(qn.clone()),
        Some(_) => call.callee_is_locally_bound = true,
        None => {}
    }
}

/// The QN of the class that `this` names at `call`: the nearest function
/// that is not an arrow function is a method of a class body, or the call
/// is in a field initializer. A `function` and an object-literal method
/// rebind `this`, so they give `None`.
fn this_class(walk: &Walk, call: Node) -> Option<String> {
    let mut n = call;
    while let Some(p) = n.parent() {
        match p.kind() {
            "arrow_function" => {}
            "method_definition" | "public_field_definition" | "field_definition" => {
                // In a static member `this` is the constructor (W5).
                if is_static(p) {
                    return None;
                }
                let class = p.parent().filter(|b| b.kind() == "class_body")?.parent()?;
                return walk
                    .frame_qn(crate::unified::ScopeKind::Class, crate::helpers::node_depth(class))
                    .map(str::to_owned);
            }
            k if TS_FUNC.contains(&k)
                || matches!(
                    k,
                    "generator_function" | "generator_function_declaration" | "class_body"
                ) =>
            {
                return None;
            }
            _ => {}
        }
        n = p;
    }
    None
}

/// A member with the `static` keyword.
fn is_static(member: Node) -> bool {
    let mut c = member.walk();
    member.children(&mut c).any(|k| k.kind() == "static")
}

/// The `node_calls` hook of the JS family (`python-proof-coverage` D2): a
/// class field that is no Method definition (`m = 1`, `m: () => void;`)
/// is a binding of the class body, recorded in `FileFacts::class_fields`.
/// An arrow-function field is a Method definition of the defs walk.
fn class_field(ctx: &mut ExtractCtx, walk: &Walk, node: Node) {
    if !matches!(node.kind(), "public_field_definition" | "field_definition") {
        return;
    }
    let Some(class) = node
        .parent()
        .filter(|b| b.kind() == "class_body")
        .and_then(|b| b.parent())
    else {
        return;
    };
    let Some(name) = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("property"))
        .map(|n| node_text(n, ctx.src))
    else {
        return;
    };
    let Some(class_qn) = walk
        .frame_qn(crate::unified::ScopeKind::Class, crate::helpers::node_depth(class))
        .map(str::to_owned)
    else {
        return;
    };
    let qn = format!("{class_qn}.{name}");
    if !ctx.facts.defs.iter().any(|d| d.qn == qn && d.label == "Method") {
        ctx.facts.class_fields.push((class_qn, name));
    }
}

fn fields_and_jsx(ctx: &mut ExtractCtx, walk: &Walk, node: Node) {
    class_field(ctx, walk, node);
    jsx_component_ref(ctx, walk, node);
}

/// `extract_jsx_component_ref` (extract_calls.c:3169): an uppercase JSX tag is
/// a call of the component. Upstream marks it `requires_lsp_resolution`; v1
/// has no language-server pass, so the resolver (slice 5) owns the proof.
fn jsx_component_ref(ctx: &mut ExtractCtx, walk: &Walk, node: Node) {
    if !matches!(node.kind(), "jsx_self_closing_element" | "jsx_opening_element") {
        return;
    }
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = node_text(name_node, ctx.src);
    if name.starts_with(|c: char| c.is_ascii_uppercase()) {
        let head = name.split('.').next().unwrap_or_default().to_owned();
        let mut call = Call {
            callee_is_locally_bound: false,
            callee_name: name,
            enclosing_func_qn: walk.enclosing_func_qn.clone(),
            is_method: false,
            receiver_is_self_attribute: false,
            receiver_is_expression: false,
            self_class_qn: None,
            scope_qn: walk.enclosing_func_qn.clone(),
            scope_line: 0,
            class_first: false,
            site_line: 0,
            local_def_qn: None,
        };
        local_head(walk, &head, &mut call);
        ctx.facts.calls.push(call);
    }
}

// ---- extract_usages.c ----

/// `call_reference_candidate_site` (extract_usages.c:1610), TS cases: a static
/// member name passed as an argument (`f(a.b)`), or a direct (possibly
/// parenthesised) identifier argument.
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    match node.kind() {
        "property_identifier" => {
            let Some((&parent, rest)) = ancestors.split_last() else {
                return false;
            };
            parent.kind() == "member_expression"
                && parent.child_by_field_name("property") == Some(node)
                && rest.last().is_some_and(|a| a.kind() == "arguments")
        }
        "identifier" => is_direct_argument_value(node, ancestors) || paren_wrapped_direct_argument(node, ancestors),
        _ => false,
    }
}

// ---- signature-type-edges ----

/// Standard-library generics, utility types, and wrapper objects
/// (`signature-type-edges` D4).
const TS_TYPE_BUILTINS: &[&str] = &[
    "Array",
    "ReadonlyArray",
    "Promise",
    "PromiseLike",
    "Awaited",
    "Record",
    "Partial",
    "Required",
    "Readonly",
    "Pick",
    "Omit",
    "Exclude",
    "Extract",
    "NonNullable",
    "ReturnType",
    "Parameters",
    "InstanceType",
    "Map",
    "Set",
    "WeakMap",
    "WeakSet",
    "ReadonlyMap",
    "ReadonlySet",
    "Iterable",
    "Iterator",
    "IterableIterator",
    "AsyncIterable",
    "AsyncIterator",
    "Generator",
    "AsyncGenerator",
    "Object",
    "String",
    "Number",
    "Boolean",
    "Symbol",
    "BigInt",
    "Function",
];

/// The `type_refs` hook (`signature-type-edges` D3, D4): the parameter
/// types, return type, and type parameters of a function (and the declared
/// type of the class field that holds it); the body of an interface; the
/// property and signature members of a class; the type parameters and value
/// of a type alias.
fn type_refs(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let field = |f: &str| node.child_by_field_name(f);
    let funcs = ctx.spec.function_node_types;
    let mut positions: Vec<Node> = Vec::new();
    match node.kind() {
        k if funcs.contains(&k) => {
            // `onClick: Handler = () => {}`: the field is the Method def.
            if let Some(f) = node.parent().filter(|f| f.kind() == "public_field_definition")
                && f.child_by_field_name("value") == Some(node)
            {
                positions.extend(f.child_by_field_name("type"));
            }
            positions.extend(field("type_parameters"));
            if let Some(ps) = field("parameters") {
                let mut c = ps.walk();
                positions.extend(ps.named_children(&mut c).filter_map(|p| p.child_by_field_name("type")));
            }
            positions.extend(field("return_type"));
        }
        "interface_declaration" => positions.extend(field("body")),
        "class_declaration" | "abstract_class_declaration" | "class" => {
            if let Some(body) = field("body") {
                let mut c = body.walk();
                for m in body.named_children(&mut c) {
                    match m.kind() {
                        "public_field_definition" => {
                            let is_fn = m
                                .child_by_field_name("value")
                                .is_some_and(|v| funcs.contains(&v.kind()));
                            if !is_fn {
                                positions.extend(m.child_by_field_name("type"));
                            }
                        }
                        "abstract_method_signature" | "method_signature" | "index_signature" => positions.push(m),
                        _ => {}
                    }
                }
            }
        }
        "type_alias_declaration" => {
            positions.extend(field("type_parameters"));
            positions.extend(field("value"));
        }
        _ => return Vec::new(),
    }
    let mut t = TypeNames::new(ctx.spec.hooks.keyword_table(), TS_TYPE_BUILTINS);
    // Type parameters of the def and its enclosing items; a member's own
    // type parameters are scoped to the member (`ts_walk_type`).
    let mut cur = Some(node);
    while let Some(n) = cur {
        if let Some(tp) = n.child_by_field_name("type_parameters") {
            ts_type_params(ctx, tp, &mut t);
        }
        cur = n.parent();
    }
    for p in positions {
        ts_walk_type(ctx, p, &mut t);
    }
    t.finish()
}

/// Declares the `name` of every `type_parameter` under `n`.
fn ts_type_params(ctx: &ExtractCtx, n: Node, t: &mut TypeNames) {
    if n.kind() == "type_parameter"
        && let Some(name) = n.child_by_field_name("name")
    {
        t.param(node_text(name, ctx.src));
    }
    let mut c = n.walk();
    let kids: Vec<Node> = n.named_children(&mut c).collect();
    for k in kids {
        ts_type_params(ctx, k, t);
    }
}

/// D4 TypeScript name rule over one type position. A node with its own
/// type parameters (`m<U>(): U`, `<U>(x: U) => U`) declares them for its
/// subtree only.
fn ts_walk_type(ctx: &ExtractCtx, n: Node, t: &mut TypeNames) {
    match n.kind() {
        "type_identifier" | "nested_type_identifier" => return t.push(node_text(n, ctx.src)),
        "type_query" => return,
        _ => {}
    }
    let mark = t.mark();
    if let Some(tp) = n.child_by_field_name("type_parameters") {
        ts_type_params(ctx, tp, t);
    }
    let mut c = n.walk();
    let kids: Vec<Node> = n.named_children(&mut c).collect();
    for k in kids {
        ts_walk_type(ctx, k, t);
    }
    t.reset(mark);
}

#[cfg(test)]
mod tests {
    use crate::{QnCtx, extract};

    const SRC: &str = "\
import def, { a, b as c } from './m';
import * as ns from \"./n\";
import './side';
export { x } from './re';
const req = require('./r');
interface Shape extends Base { area(): number }
class Circle extends Base implements Shape, Other<T> {
  r = 1;
  handler = () => { this.go(); };
  @dec() area(): number { return helper(this.r); }
  static make() { return new Circle(); }
}
enum Color { Red = 1, Green }
type Alias = string;
namespace Outer.Inner { export function deep() { run(cb); } }
export const f = (x: number) => { obj.call(x); super_(); };
const { p, q: z } = src;
function g() { const inner = () => 1; arr.map(f); take(a.b); }
";

    fn facts(path: &str, src: &str) -> crate::FileFacts {
        extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap()
    }

    #[test]
    fn typescript_defs() {
        let f = facts("src/m.ts", SRC);
        assert!(!f.parse_incomplete);
        let defs: Vec<(&str, &str)> = f.defs.iter().map(|d| (d.label.as_str(), d.qn.as_str())).collect();
        assert_eq!(
            defs,
            [
                ("Module", "t.src.m"),
                ("Interface", "t.src.m.Shape"),
                ("Class", "t.src.m.Circle"),
                ("Method", "t.src.m.Circle.handler"),
                ("Method", "t.src.m.Circle.area"),
                ("Method", "t.src.m.Circle.make"),
                ("Enum", "t.src.m.Color"),
                ("Variable", "t.src.m.Color.Red"),
                ("Type", "t.src.m.Alias"),
                ("Module", "t.src.m.Outer.Inner"),
                ("Function", "t.src.m.Outer.Inner.deep"),
                ("Function", "t.src.m.f"),
                ("Function", "t.src.m.g"),
                ("Function", "t.src.m.inner"),
                ("Variable", "t.src.m.p"),
                ("Variable", "t.src.m.z"),
            ]
        );
        assert_eq!(f.defs[1].bases, ["Base"]);
        assert_eq!(f.defs[2].bases, ["Base", "Shape", "Other"]);
        let area = &f.defs[4];
        assert_eq!(
            (
                area.parent.as_deref(),
                area.signature.as_str(),
                area.return_type.as_deref()
            ),
            (Some("t.src.m.Circle"), "()", Some(": number"))
        );
        assert_eq!(area.decorators, ["@dec()"]);
        // An arrow function bound to a class field is a method; its span is the arrow's.
        assert_eq!((f.defs[3].start_line, f.defs[3].end_line), (9, 9));
    }

    #[test]
    fn typescript_imports() {
        let f = facts("src/m.ts", SRC);
        let imports: Vec<(&str, &str, Option<&str>, bool)> = f
            .imports
            .iter()
            .map(|i| {
                (
                    i.local_name.as_str(),
                    i.module_path.as_str(),
                    i.member.as_deref(),
                    i.is_default,
                )
            })
            .collect();
        assert_eq!(
            imports,
            [
                ("def", "./m", None, true),
                ("a", "./m", Some("a"), false),
                ("c", "./m", Some("b"), false),
                ("ns", "./n", None, false),
                ("side", "./side", None, false),
                ("re", "./re", None, false),
                ("req", "./r", None, false),
            ]
        );
    }

    #[test]
    fn typescript_calls_and_usages() {
        let f = facts("src/m.ts", SRC);
        let calls: Vec<(&str, &str, bool)> = f
            .calls
            .iter()
            .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str(), c.is_method))
            .collect();
        assert_eq!(
            calls,
            [
                ("this.go", "t.src.m.Circle.handler", false),
                ("dec", "t.src.m", false),
                ("helper", "t.src.m.Circle.area", false),
                ("Circle", "t.src.m.Circle.make", false),
                ("run", "t.src.m.Outer.Inner.deep", false),
                ("obj.call", "t.src.m.f", true),
                ("super_", "t.src.m.f", false),
                ("arr.map", "t.src.m.g", true),
                ("take", "t.src.m.g", false),
            ]
        );
        let usages: Vec<(&str, &str)> = f
            .usages
            .iter()
            .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
            .collect();
        assert_eq!(
            usages,
            [
                ("r", "t.src.m.Circle.area"),
                ("cb", "t.src.m.Outer.Inner.deep"),
                // `x` is a parameter of `f`: no usage (`javascript-resolver` P1,
                // `callee-name-chains` D5).
                ("f", "t.src.m.g"),
                ("b", "t.src.m.g"),
            ]
        );
    }

    #[test]
    fn tsx_component_tag_is_a_call() {
        let f = facts(
            "a.tsx",
            "export function App() { return <div><Button a=\"1\" /><Foo.Bar>x</Foo.Bar></div>; }\n",
        );
        let calls: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
        assert_eq!(calls, ["Button", "Foo.Bar"]);
        assert!(f.calls.iter().all(|c| c.enclosing_func_qn == "t.a.App"));
    }

    /// US-006: JavaScript links the vendored upstream fork, which accepts a
    /// lone `&` in JSX text and strings.
    #[cfg(feature = "lang-javascript")]
    #[test]
    fn javascript_links_the_vendored_fork() {
        assert!(crate::is_indexable("a.js"));
        let f = facts(
            "a.jsx",
            "function App() { return <p title=\"a?x=1&y=2\">Tom & Jerry</p>; }\n",
        );
        assert!(!f.parse_incomplete);
        assert!(f.defs.iter().any(|d| d.label == "Function" && d.qn == "t.a.App"));
    }
}
