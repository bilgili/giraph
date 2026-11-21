//! Python `LangSpec` row (upstream `internal/cbm/lang_specs.c:200-213,
//! 1720-1724`) and the `case CBM_LANG_PYTHON` branches of `extract_defs.c`,
//! `extract_imports.c`, `extract_calls.c`, `extract_unified.c`, and
//! `extract_usages.c` as `LangHooks` (codebase-memory-mcp @ d4980ad7570b, MIT).

use std::rc::Rc;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::calls::ChainSpec;
use crate::defs::{DefWalk, extract_func_def, find_class_body, func_name_node, push_var_def};
use crate::facts::{
    Call, ClassSite, Import, PyBindingKind, PyNamespace, PyNsDefKind, PyNsFact, PyNsKind, PyNsReason, PyNsSequence,
    PyNsStatus, PyScopeBinding,
};
use crate::helpers::{PYTHON_KEYWORDS, PYTHON_RESOLVABLE_BUILTINS, is_exported_python, node_text, path_last};
use crate::spec::{Flow, LangHooks, LangSpec};
use crate::type_refs::TypeNames;
use crate::unified::{PyRecv, PySite, Walk};
use crate::usages::{is_direct_argument_value, paren_wrapped_direct_argument};

pub static PYTHON: LangSpec = LangSpec {
    name: "python",
    extensions: &["py"], // src/discover/language.c:249
    grammar: Some(|| tree_sitter_python::LANGUAGE.into()),
    function_node_types: &["function_definition"],
    class_node_types: &["class_definition"],
    field_node_types: &[],
    module_node_types: &["module"],
    call_node_types: &["call"],
    import_node_types: &["import_statement", "import"],
    import_from_types: &["import_from_statement", "future_import_statement"],
    branching_node_types: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "try_statement",
        "except_clause",
        "with_statement",
        "elif_clause",
    ],
    variable_node_types: &["assignment", "augmented_assignment"],
    assignment_node_types: &["assignment", "augmented_assignment"],
    throw_node_types: &["raise_statement"],
    throws_clause_field: None,
    decorator_node_types: &["decorator"],
    embedded: &[],
    hooks: &HOOKS,
    resolver: Some(&crate::py_resolve::PY_RESOLVER),
    // 3: type names of defs (`signature-type-edges`); 4: member call callees and parameter arguments
    // (`callee-name-chains`); 5: scoped imports, scope bindings, receiver class (`python-proof-coverage`);
    // 6: read sites (`proven-variable-reads`).
    version: 6,
};

crate::plugin::register_row!(P_PYTHON, PYTHON);

static HOOKS: LangHooks = LangHooks {
    def: Some(def_hook),
    class_body: Some(push_method_bodies),
    vars: Some(vars),
    import: Some(parse_imports),
    callee: Some(dict_dispatch_callee),
    chain: Some(&CHAIN),
    call: Some(call_flags),
    call_dispatch: Some(string_dispatch),
    qn_outer: Some(Walk::nearest_func_or_class_qn),
    params: Some(bind_params),
    boundary: Some(boundary),
    usage_site: Some(usage_site),
    pre_node: Some(pre_node),
    exported: Some(is_exported_python),
    keywords: PYTHON_KEYWORDS,
    resolvable_builtins: PYTHON_RESOLVABLE_BUILTINS,
    type_refs: Some(type_refs),
    ..LangHooks::NONE
};

// ---- extract_defs.c ----

/// walk_defs Python branch (extract_defs.c:12588) with `py_push_def_body`
/// (extract_defs.c:12011): a def's body is walked under the def's QN, so a
/// nested def is `mod.outer.inner`. The walk does not descend otherwise.
fn def_hook<'t>(ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "function_definition" {
        return Flow::Generic;
    }
    if let Some(qn) = extract_func_def(ctx, node)
        && let Some(body) = node.child_by_field_name("body")
    {
        s.push(body, Some(qn));
    }
    Flow::Handled
}

/// `py_push_method_bodies` (extract_defs.c:12021): methods come from
/// `extract_class_methods`, so their bodies are pushed here as `Class.m`.
fn push_method_bodies<'t>(ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, class: Node<'t>, class_qn: &str) {
    let Some(body) = find_class_body(class) else {
        return;
    };
    let mut c = body.walk();
    let kids: Vec<Node<'t>> = body.named_children(&mut c).collect();
    for mut method in kids.into_iter().rev() {
        if method.kind() == "decorated_definition" {
            match method.child_by_field_name("definition") {
                Some(d) => method = d,
                None => continue,
            }
        }
        if method.kind() != "function_definition" {
            continue;
        }
        let Some(name) = func_name_node(method).map(|n| node_text(n, ctx.src)) else {
            continue;
        };
        if !name.is_empty()
            && let Some(b) = method.child_by_field_name("body")
        {
            s.push(b, Some(format!("{class_qn}.{name}")));
        }
    }
}

/// `extract_vars_mainstream` Python case (extract_defs.c:9749).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let Some(left) = node.child_by_field_name("left") else {
        return;
    };
    match left.kind() {
        "identifier" => {
            let name = node_text(left, ctx.src);
            push_var_def(ctx, &name, node);
        }
        "pattern_list" | "tuple_pattern" | "list_pattern" => {
            let mut c = left.walk();
            let parts: Vec<Node> = left.named_children(&mut c).collect();
            for part in parts {
                if part.kind() == "identifier" {
                    let name = node_text(part, ctx.src);
                    push_var_def(ctx, &name, node);
                }
            }
        }
        _ => {}
    }
}

// ---- extract_imports.c ----

/// `python_import_root` (extract_imports.c:118).
fn import_root(path: &str) -> String {
    path.split('.').next().unwrap_or(path).to_owned()
}

/// `python_join_from_import` (extract_imports.c:131).
fn join_from_import(module: &str, name: &str) -> String {
    if module.ends_with('.') {
        format!("{module}{name}")
    } else {
        format!("{module}.{name}")
    }
}

fn push_import(ctx: &mut ExtractCtx, local_name: String, module_path: String) {
    ctx.facts.imports.push(Import {
        local_name,
        module_path,
        member: None,
        is_default: false,
        type_checking_only: false,
    });
}

/// `emit_py_aliased_import` (extract_imports.c:212).
fn aliased_import(ctx: &mut ExtractCtx, child: Node, prefix: Option<&str>) {
    let Some(m) = child.child_by_field_name("name") else {
        return;
    };
    let name = node_text(m, ctx.src);
    if name.is_empty() {
        return;
    }
    let local = match child.child_by_field_name("alias") {
        Some(a) => node_text(a, ctx.src),
        None => path_last(&name),
    };
    let full = match prefix {
        Some(p) => join_from_import(p, &name),
        None => name,
    };
    push_import(ctx, local, full);
}

/// `process_py_import_stmt` (extract_imports.c:231).
fn import_stmt(ctx: &mut ExtractCtx, node: Node) {
    match node.child_by_field_name("name") {
        None => {
            let mut c = node.walk();
            let kids: Vec<Node> = node.children(&mut c).collect();
            for child in kids {
                match child.kind() {
                    "dotted_name" | "identifier" => {
                        let m = node_text(child, ctx.src);
                        if !m.is_empty() {
                            push_import(ctx, import_root(&m), m);
                        }
                    }
                    "aliased_import" => aliased_import(ctx, child, None),
                    _ => {}
                }
            }
        }
        Some(n) if n.kind() == "aliased_import" => aliased_import(ctx, n, None),
        Some(n) => {
            let m = node_text(n, ctx.src);
            if !m.is_empty() {
                push_import(ctx, import_root(&m), m);
            }
        }
    }
}

/// `resolve_py_module_node` (extract_imports.c:263).
fn module_node(node: Node) -> Option<Node> {
    node.child_by_field_name("module_name").or_else(|| {
        let mut c = node.walk();
        node.children(&mut c)
            .find(|n| matches!(n.kind(), "dotted_name" | "relative_import"))
    })
}

/// `process_py_import_from` (extract_imports.c:290).
fn import_from(ctx: &mut ExtractCtx, node: Node) {
    if node.kind() == "future_import_statement" {
        push_import(ctx, "__future__".into(), "__future__".into());
        return;
    }
    let module = module_node(node);
    let mod_path = module.map(|m| node_text(m, ctx.src));
    let mut emitted = false;
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    for child in kids {
        match child.kind() {
            "identifier" | "dotted_name" => {
                if module.is_some_and(|m| m.start_byte() == child.start_byte()) {
                    continue;
                }
                let name = node_text(child, ctx.src);
                if !name.is_empty() {
                    let full = match &mod_path {
                        Some(p) => join_from_import(p, &name),
                        None => name.clone(),
                    };
                    push_import(ctx, name, full);
                }
                emitted = true;
            }
            "aliased_import" => {
                aliased_import(ctx, child, mod_path.as_deref());
                emitted = true;
            }
            "wildcard_import" => {
                if let Some(p) = mod_path.as_ref().filter(|p| !p.is_empty()) {
                    push_import(ctx, path_last(p), p.clone());
                    emitted = true;
                }
            }
            _ => {}
        }
    }
    if !emitted && let Some(p) = mod_path.filter(|p| !p.is_empty()) {
        push_import(ctx, path_last(&p), p);
    }
}

fn is_import_node(node: Node) -> bool {
    matches!(
        node.kind(),
        "import_statement" | "import_from_statement" | "future_import_statement"
    )
}

/// `process_py_import_node` (extract_imports.c:354).
fn import_node(ctx: &mut ExtractCtx, node: Node, type_only: bool) {
    let before = ctx.facts.imports.len();
    match node.kind() {
        "import_statement" => import_stmt(ctx, node),
        "import_from_statement" | "future_import_statement" => import_from(ctx, node),
        _ => {}
    }
    if type_only {
        for i in &mut ctx.facts.imports[before..] {
            i.type_checking_only = true;
        }
    }
}

/// `py_is_type_checking_condition` (extract_imports.c:338).
fn is_type_checking(ctx: &ExtractCtx, cond: Option<Node>) -> bool {
    let Some(cond) = cond else {
        return false;
    };
    let name = if cond.kind() == "attribute" {
        cond.child_by_field_name("attribute")
    } else {
        Some(cond)
    };
    name.is_some_and(|n| n.kind() == "identifier" && node_text(n, ctx.src) == "TYPE_CHECKING")
}

/// `py_record_subtree_imports` (extract_imports.c:391): returns true on a star
/// import.
fn record_subtree_imports(ctx: &mut ExtractCtx, root: Node) -> bool {
    let mut star = false;
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let is_import = is_import_node(node);
        if is_import {
            import_node(ctx, node, false);
            let mut c = node.walk();
            star |= node.children(&mut c).any(|n| n.kind() == "wildcard_import");
        }
        if !is_import && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return star;
            }
        }
    }
}

/// `process_py_type_checking_block` (extract_imports.c:440) with
/// `py_drop_rebound_imports` (extract_imports.c:415).
fn type_checking_block(ctx: &mut ExtractCtx, if_node: Node) {
    if !is_type_checking(ctx, if_node.child_by_field_name("condition")) {
        return;
    }
    let Some(body) = if_node.child_by_field_name("consequence") else {
        return;
    };
    let first = ctx.facts.imports.len();
    let mut c = body.walk();
    let stmts: Vec<Node> = body.children(&mut c).collect();
    for s in stmts {
        import_node(ctx, s, true);
    }
    let mark = ctx.facts.imports.len();
    let mut star = false;
    let mut c = if_node.walk();
    let alts: Vec<Node> = if_node.children(&mut c).collect();
    for alt in alts {
        if matches!(alt.kind(), "elif_clause" | "else_clause") {
            star = record_subtree_imports(ctx, alt) || star;
        }
    }
    let later: Vec<String> = ctx.facts.imports[mark..].iter().map(|i| i.local_name.clone()).collect();
    let (kept, dropped): (Vec<Import>, Vec<Import>) = ctx.facts.imports[first..mark]
        .iter()
        .cloned()
        .partition(|i| !star && !later.contains(&i.local_name));
    // `python-proof-coverage` D4: the imports the upstream rule drops (a
    // rebound name, every alternative) stay import statements of the file.
    let alternatives: Vec<Import> = ctx.facts.imports.drain(mark..).collect();
    ctx.facts.scoped_imports.extend(dropped);
    ctx.facts.scoped_imports.extend(alternatives);
    ctx.facts.imports.truncate(first);
    ctx.facts.imports.extend(kept);
}

/// `parse_python_imports` (extract_imports.c:470): top-level statements only,
/// then the imports below the top level into `scoped_imports`.
fn parse_imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for &node in &kids {
        if node.kind() == "if_statement" {
            type_checking_block(ctx, node);
        } else {
            import_node(ctx, node, false);
        }
    }
    for node in kids {
        if is_import_node(node) {
            continue;
        }
        if node.kind() == "if_statement" && is_type_checking(ctx, node.child_by_field_name("condition")) {
            // `type_checking_block` handles the direct imports of the
            // consequence and every import of the alternatives: `imports`
            // keeps the upstream set, `scoped_imports` the dropped ones.
            if let Some(body) = node.child_by_field_name("consequence") {
                let mut c = body.walk();
                let stmts: Vec<Node> = body.children(&mut c).filter(|s| !is_import_node(*s)).collect();
                for s in stmts {
                    scoped_imports(ctx, s);
                }
            }
            continue;
        }
        scoped_imports(ctx, node);
    }
    namespace_facts(ctx);
}

/// Every import statement in the subtree of `root`, into `scoped_imports`
/// (`python-proof-coverage` D4); `imports` keeps the top-level set.
fn scoped_imports(ctx: &mut ExtractCtx, root: Node) {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let is_import = is_import_node(node);
        if is_import {
            let before = ctx.facts.imports.len();
            import_node(ctx, node, false);
            let moved: Vec<Import> = ctx.facts.imports.drain(before..).collect();
            ctx.facts.scoped_imports.extend(moved);
        }
        if !is_import && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

// ---- scope bindings (`python-proof-coverage` D3) ----

/// The `boundary` hook: the scope bindings of a `def` or `class`, then the
/// site context that the node opens for its children.
fn boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    scope_bindings(ctx, walk, node, depth);
    site_boundary(ctx, walk, node, depth);
}

/// After the walk opened the scope of a `def` or `class`, record the names
/// that scope binds. A nested def, a lambda, and a comprehension are scopes
/// of their own; only a walrus in a comprehension binds in the enclosing
/// scope.
fn scope_bindings(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    use crate::unified::ScopeKind;
    let kind = match node.kind() {
        "function_definition" => ScopeKind::Func,
        "class_definition" => ScopeKind::Class,
        _ => return,
    };
    let Some(qn) = walk.frame_qn(kind, depth).map(str::to_owned) else {
        return;
    };
    let mut b = Bindings::default();
    if let Some(params) = node.child_by_field_name("parameters") {
        b.params(ctx, params);
    }
    if let Some(tp) = node.child_by_field_name("type_parameters") {
        b.type_params(ctx, tp);
    }
    if let Some(body) = node.child_by_field_name("body") {
        b.scan(ctx, body);
    }
    // A `global` or `nonlocal` name binds the scope only when the scope
    // also assigns it; then it is one `Other` binding (W8 of the review).
    let Bindings { names, globals, .. } = b;
    let mut assigned: Vec<String> = Vec::new();
    let names: Vec<Bound> = names
        .into_iter()
        .filter_map(|b| {
            if !globals.contains(&b.name) {
                return Some(b);
            }
            (!assigned.contains(&b.name)).then(|| {
                assigned.push(b.name.clone());
                Bound {
                    kind: PyBindingKind::Other,
                    ..b
                }
            })
        })
        .collect();
    let start = walk.py_scope_bindings.len();
    let span = [line_of(node), node.end_position().row as u32 + 1];
    let class = kind == ScopeKind::Class;
    walk.py_scope_bindings.extend(names.into_iter().map(|b| PyScopeBinding {
        scope_qn: qn.clone(),
        span,
        class,
        line: b.line,
        conditional: b.conditional,
        name: b.name,
        kind: b.kind,
    }));
    let end = walk.py_scope_bindings.len();
    walk.py_scope_ranges.insert(node.id(), start..end);
}

/// One binding of a scan.
struct Bound {
    name: String,
    kind: PyBindingKind,
    /// The line where the binding takes effect.
    line: u32,
    /// Under an `if`, a loop, a `match`, or a `with` of the scanned body.
    conditional: bool,
}

#[derive(Default)]
struct Bindings {
    names: Vec<Bound>,
    /// Names of `global` and `nonlocal` statements: no binding of the scope.
    globals: Vec<String>,
    /// The line where the bindings of the current statement take effect:
    /// the last line of the statement (re-check N1). `None`: the line of
    /// each name.
    at: Option<u32>,
    /// The current statement is under a conditional statement (re-check N2).
    conditional: bool,
}

/// The 1-based last line of a node.
fn end_line(node: Node) -> u32 {
    node.end_position().row as u32 + 1
}

impl Bindings {
    /// The names a parameter list binds.
    fn params(&mut self, ctx: &ExtractCtx, params: Node) {
        let mut c = params.walk();
        let kids: Vec<Node> = params.named_children(&mut c).collect();
        for p in kids {
            let target = match p.kind() {
                "default_parameter" | "typed_default_parameter" => p.child_by_field_name("name"),
                "typed_parameter" => p.named_child(0),
                _ => Some(p),
            };
            self.targets(ctx, target);
        }
    }

    fn bind(&mut self, name: String, kind: PyBindingKind, n: Node) {
        self.names.push(Bound {
            name,
            kind,
            line: self.at.unwrap_or_else(|| line_of(n)),
            conditional: self.conditional,
        });
    }

    fn other(&mut self, ctx: &ExtractCtx, n: Node) {
        self.bind(node_text(n, ctx.src), PyBindingKind::Other, n);
    }

    /// The names an assignment-like target binds; an attribute or a
    /// subscript binds none. A loop, not recursion: nesting has no bound.
    fn targets(&mut self, ctx: &ExtractCtx, n: Option<Node>) {
        let mut stack: Vec<Node> = n.into_iter().collect();
        while let Some(n) = stack.pop() {
            match n.kind() {
                "identifier" => self.other(ctx, n),
                "pattern_list"
                | "tuple_pattern"
                | "list_pattern"
                | "tuple"
                | "list"
                | "parenthesized_expression"
                | "expression_list"
                | "list_splat_pattern"
                | "dictionary_splat_pattern"
                | "as_pattern_target"
                | "type" => {
                    let mut c = n.walk();
                    let kids: Vec<Node> = n.named_children(&mut c).collect();
                    stack.extend(kids.into_iter().rev());
                }
                _ => {}
            }
        }
    }

    fn type_params(&mut self, ctx: &ExtractCtx, tp: Node) {
        let mut c = tp.walk();
        let kids: Vec<Node> = tp.named_children(&mut c).collect();
        for t in kids {
            self.targets(ctx, Some(t));
        }
    }

    /// The captures of a `match` pattern: a one-name `dotted_name` (not the
    /// class of a class pattern, not a value pattern `a.b`), a splat name,
    /// and an `as` name.
    fn captures(&mut self, ctx: &ExtractCtx, n: Node) {
        match n.kind() {
            "dotted_name" if n.named_child_count() == 1 => {
                if let Some(id) = n.named_child(0) {
                    self.other(ctx, id);
                }
                return;
            }
            "splat_pattern" => return self.targets(ctx, n.named_child(0)),
            "as_pattern" => self.targets(ctx, n.child_by_field_name("alias")),
            _ => {}
        }
        let class_name = (n.kind() == "class_pattern").then(|| n.named_child(0)).flatten();
        let mut c = n.walk();
        let kids: Vec<Node> = n.named_children(&mut c).collect();
        for k in kids.into_iter().filter(|k| Some(*k) != class_name) {
            self.captures(ctx, k);
        }
    }

    /// The names of an import statement: its namespace facts, else (a name
    /// the facts cannot read) each local name as `Other`.
    fn import(&mut self, ctx: &ExtractCtx, node: Node) {
        let mut ns = Vec::new();
        if ns_import(ctx, &mut ns, node, node.kind() == "import_from_statement") {
            for f in ns {
                if let Some(n) = f.local_name.clone() {
                    self.bind(n, PyBindingKind::Import(f), node);
                }
            }
            return;
        }
        let module = node.child_by_field_name("module_name");
        let mut c = node.walk();
        let kids: Vec<Node> = node.named_children(&mut c).collect();
        for k in kids.into_iter().filter(|k| Some(*k) != module) {
            let local = match k.kind() {
                "aliased_import" => k.child_by_field_name("alias").map(|a| node_text(a, ctx.src)),
                "dotted_name" | "identifier" => Some(import_root(&node_text(k, ctx.src))),
                _ => None,
            };
            if let Some(l) = local.filter(|l| !l.is_empty()) {
                self.bind(l, PyBindingKind::Other, node);
            }
        }
    }

    /// The bindings below `body`. A loop over a stack, not recursion: an
    /// attribute chain has no depth bound. `true` marks a comprehension. A
    /// nested definition or lambda is a scope of its own, but its header (a
    /// default, an annotation, a decorator, a base) runs in this scope, so
    /// a walrus there binds this scope (re-check m2).
    ///
    /// A binding takes effect at the last line of its statement: a `def` or
    /// `class` after its header, an assignment or a walrus after its value,
    /// a `for` target after its iterable, an `as` name after its expression
    /// (re-check N1). A binding under an `if`, `while`, `for`, `match`, or
    /// `with` is conditional (re-check N2); a `try` is not.
    fn scan(&mut self, ctx: &ExtractCtx, body: Node) {
        // (node, in a comprehension, under a conditional statement)
        let mut stack = vec![(body, false, false)];
        while let Some((n, in_comprehension, cond)) = stack.pop() {
            let mut c = n.walk();
            let kids: Vec<Node> = n.named_children(&mut c).collect();
            for k in kids.into_iter().rev() {
                let cond = cond
                    || matches!(
                        k.kind(),
                        "if_statement"
                            | "while_statement"
                            | "for_statement"
                            | "match_statement"
                            | "with_statement"
                            | "except_clause"
                            | "except_group_clause"
                    );
                self.conditional = cond;
                self.at = None;
                match k.kind() {
                    "lambda" => stack.extend(k.child_by_field_name("parameters").map(|p| (p, in_comprehension, cond))),
                    "named_expression" => {
                        self.at = Some(end_line(k));
                        self.targets(ctx, k.child_by_field_name("name"));
                        stack.push((k, in_comprehension, cond));
                    }
                    "list_comprehension"
                    | "set_comprehension"
                    | "dictionary_comprehension"
                    | "generator_expression" => stack.push((k, true, cond)),
                    _ if in_comprehension => stack.push((k, true, cond)),
                    "function_definition" | "class_definition" => {
                        if let Some(name) = k.child_by_field_name("name") {
                            self.at = Some(end_line(k));
                            self.bind(node_text(name, ctx.src), PyBindingKind::Def, name);
                        }
                        for field in ["parameters", "return_type", "superclasses"] {
                            stack.extend(k.child_by_field_name(field).map(|h| (h, false, cond)));
                        }
                    }
                    // The decorators, then the definition.
                    "decorated_definition" => stack.push((k, false, cond)),
                    "import_statement" | "import_from_statement" => {
                        self.at = Some(end_line(k));
                        self.import(ctx, k);
                    }
                    "future_import_statement" => {}
                    "global_statement" | "nonlocal_statement" => {
                        let mut c = k.walk();
                        self.globals.extend(
                            k.named_children(&mut c)
                                .filter(|i| i.kind() == "identifier")
                                .map(|i| node_text(i, ctx.src)),
                        );
                    }
                    "assignment" | "augmented_assignment" | "type_alias_statement" => {
                        self.at = Some(end_line(k));
                        self.targets(ctx, k.child_by_field_name("left"));
                        stack.push((k, false, cond));
                    }
                    "for_statement" => {
                        self.at = k.child_by_field_name("right").map(end_line);
                        self.targets(ctx, k.child_by_field_name("left"));
                        stack.push((k, false, cond));
                    }
                    "as_pattern" => {
                        self.at = Some(end_line(k));
                        self.targets(ctx, k.child_by_field_name("alias"));
                        stack.push((k, false, cond));
                    }
                    "delete_statement" => {
                        self.at = Some(end_line(k));
                        self.targets(ctx, k.named_child(0));
                    }
                    "case_pattern" => self.captures(ctx, k),
                    _ => stack.push((k, false, cond)),
                }
            }
        }
    }
}

// ---- namespace facts (extract_imports.c:484-1063) ----
//
// `cbm_extract_python_namespace_facts`, a faithful port: same fact kinds,
// same order, same unknown barriers. Allocation and limit failures
// (`CBMPyNamespaceFailure`) cannot happen in Rust and are not ported.

type Ns = Vec<PyNsFact>;

fn fact(kind: PyNsKind) -> PyNsFact {
    PyNsFact::new(kind)
}

/// `py_ns_unknown` (extract_imports.c:596).
fn ns_unknown(b: &mut Ns, reason: PyNsReason) -> bool {
    b.push(PyNsFact {
        reason,
        ..fact(PyNsKind::Unknown)
    });
    true
}

/// `py_ns_slice` (extract_imports.c:533): the node text, refusing a NUL byte.
fn ns_slice<'s>(ctx: &ExtractCtx<'s>, node: Option<Node>) -> Option<&'s [u8]> {
    let n = node?;
    let t = ctx.src.get(n.start_byte()..n.end_byte())?;
    (!t.contains(&0)).then_some(t)
}

/// `py_ns_identifier_bytes` (extract_imports.c:544): ASCII identifier,
/// dotted when `dotted`.
fn ns_identifier_bytes(s: &[u8], dotted: bool) -> bool {
    let mut initial = true;
    if s.is_empty() {
        return false;
    }
    for &c in s {
        if dotted && c == b'.' && !initial {
            initial = true;
            continue;
        }
        if c == b'_' || c.is_ascii_alphabetic() || (!initial && c.is_ascii_digit()) {
            initial = false;
            continue;
        }
        return false;
    }
    !initial
}

/// `py_ns_name` (extract_imports.c:563).
fn ns_name(ctx: &ExtractCtx, node: Option<Node>, dotted: bool) -> Option<String> {
    let t = ns_slice(ctx, node)?;
    ns_identifier_bytes(t, dotted).then(|| String::from_utf8_lossy(t).into_owned())
}

/// `py_ns_plain_string` (extract_imports.c:600): a one-line string literal
/// with no escape and no inner quote; returns its content.
fn ns_plain_string(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "string" {
        return None;
    }
    let t = ns_slice(ctx, Some(node))?;
    if t.len() < 2 {
        return None;
    }
    let q = t[0];
    if (q != b'\'' && q != b'"') || t[t.len() - 1] != q {
        return None;
    }
    let inner = &t[1..t.len() - 1];
    if inner.iter().any(|&c| c == b'\\' || c == q || c == b'\n' || c == b'\r') {
        return None;
    }
    Some(String::from_utf8_lossy(inner).into_owned())
}

/// `py_ns_safe_expr` (extract_imports.c:617): bounded syntactic proof that an
/// expression has no effect.
fn ns_safe_expr(ctx: &ExtractCtx, node: Option<Node>, depth: u32) -> bool {
    let Some(node) = node else {
        return true;
    };
    if depth >= 64 {
        return false;
    }
    let kind = node.kind();
    if matches!(
        kind,
        "identifier" | "integer" | "float" | "true" | "false" | "none" | "comment"
    ) {
        return true;
    }
    if kind == "string" {
        return ns_plain_string(ctx, node).is_some();
    }
    let container = matches!(
        kind,
        "tuple"
            | "list"
            | "parenthesized_expression"
            | "parameters"
            | "default_parameter"
            | "typed_parameter"
            | "typed_default_parameter"
            | "list_splat_pattern"
            | "dictionary_splat_pattern"
            | "type"
    );
    if !container {
        return false;
    }
    let mut c = node.walk();
    let kids: Vec<Node> = node.named_children(&mut c).collect();
    kids.into_iter().all(|k| ns_safe_expr(ctx, Some(k), depth + 1))
}

/// `py_ns_signature_safe` (extract_imports.c:654).
fn ns_signature_safe(ctx: &ExtractCtx, node: Node) -> bool {
    ns_safe_expr(ctx, node.child_by_field_name("parameters"), 0)
        && ns_safe_expr(ctx, node.child_by_field_name("return_type"), 0)
}

/// `py_ns_class_safe` (extract_imports.c:659): no bases, and a body of
/// `pass`, comments, safe-signature methods, and docstrings only.
fn ns_class_safe(ctx: &ExtractCtx, node: Node) -> bool {
    if node.child_by_field_name("superclasses").is_some() {
        return false;
    }
    let Some(body) = node.child_by_field_name("body") else {
        return false;
    };
    let mut c = body.walk();
    let kids: Vec<Node> = body.named_children(&mut c).collect();
    kids.into_iter().all(|child| match child.kind() {
        "pass_statement" | "comment" => true,
        "function_definition" => ns_signature_safe(ctx, child),
        "expression_statement" if child.named_child_count() == 1 => child
            .named_child(0)
            .is_some_and(|e| e.kind() == "string" && ns_safe_expr(ctx, Some(e), 0)),
        _ => false,
    })
}

/// `py_ns_import_fact` (extract_imports.c:697). `from` is `Some((module,
/// level))` for a from-import.
fn ns_import_fact(ctx: &ExtractCtx, child: Node, from: Option<(&str, u32)>) -> Option<PyNsFact> {
    let mut f = PyNsFact {
        module_name: from.map(|(m, _)| m.to_owned()),
        relative_level: from.map_or(0, |(_, l)| l),
        ..fact(if from.is_some() {
            PyNsKind::ImportName
        } else {
            PyNsKind::ImportModule
        })
    };
    if from.is_some() && child.kind() == "wildcard_import" {
        f.kind = PyNsKind::ImportStar;
        return Some(f);
    }
    let alias = child.kind() == "aliased_import";
    if !alias && !matches!(child.kind(), "dotted_name" | "identifier") {
        return None;
    }
    let name = if alias {
        child.child_by_field_name("name")
    } else {
        Some(child)
    };
    let imported = ns_name(ctx, name, from.is_none())?;
    if alias {
        f.local_name = Some(ns_name(ctx, child.child_by_field_name("alias"), false)?);
    } else if from.is_some() {
        f.local_name = Some(imported.clone());
    } else {
        f.local_name = Some(import_root(&imported));
        f.binds_root = true;
    }
    if from.is_some() {
        f.member_name = Some(imported);
    } else {
        f.module_name = Some(imported);
    }
    Some(f)
}

/// `py_ns_import` (extract_imports.c:735).
fn ns_import(ctx: &ExtractCtx, b: &mut Ns, node: Node, from: bool) -> bool {
    let module = if from {
        node.child_by_field_name("module_name")
    } else {
        None
    };
    let mut head = None;
    if from {
        let Some(text) = ns_slice(ctx, module) else {
            return false;
        };
        let level = text.iter().take_while(|&&c| c == b'.').count();
        let ok = if level == text.len() {
            level != 0
        } else {
            ns_identifier_bytes(&text[level..], true)
        };
        if !ok {
            return false;
        }
        head = Some((
            String::from_utf8_lossy(&text[level..]).into_owned(),
            u32::try_from(level).unwrap_or(u32::MAX),
        ));
    }
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    let mut emitted = 0;
    for child in kids {
        if !child.is_named() || module.is_some_and(|m| m.id() == child.id()) || child.kind() == "comment" {
            continue;
        }
        match ns_import_fact(ctx, child, head.as_ref().map(|(m, l)| (m.as_str(), *l))) {
            Some(f) => b.push(f),
            None => return false,
        }
        emitted += 1;
    }
    emitted > 0
}

/// `py_ns_all_literal` (extract_imports.c:770).
fn ns_all_literal(ctx: &ExtractCtx, node: Option<Node>, f: &mut PyNsFact) -> bool {
    let Some(node) = node else {
        return false;
    };
    let seq = match node.kind() {
        "list" => PyNsSequence::List,
        "tuple" => PyNsSequence::Tuple,
        _ => return false,
    };
    let mut c = node.walk();
    let kids: Vec<Node> = node.named_children(&mut c).filter(|n| n.kind() != "comment").collect();
    let Some(names) = kids
        .into_iter()
        .map(|k| ns_plain_string(ctx, k))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    f.sequence = seq;
    f.names = names;
    true
}

/// `py_ns_assignment` (extract_imports.c:812).
fn ns_assignment(ctx: &ExtractCtx, b: &mut Ns, node: Node) -> bool {
    let right = node.child_by_field_name("right");
    let Some(name) = ns_name(ctx, node.child_by_field_name("left"), false) else {
        return false;
    };
    if !ns_safe_expr(ctx, right, 0) || !ns_safe_expr(ctx, node.child_by_field_name("type"), 0) {
        ns_unknown(b, PyNsReason::Effect);
    }
    if right.is_none() {
        return true; // annotation alone does not bind the target
    }
    let augmented = node.kind() == "augmented_assignment";
    if name != "__all__" {
        if augmented {
            return ns_unknown(b, PyNsReason::Unsupported);
        }
        b.push(PyNsFact {
            local_name: Some(name),
            reason: PyNsReason::Value,
            ..fact(PyNsKind::Shadow)
        });
        return true;
    }
    let mut f = fact(if augmented {
        PyNsKind::AllAppend
    } else {
        PyNsKind::AllSet
    });
    let plus = !augmented || ns_slice(ctx, node.child_by_field_name("operator")) == Some(b"+=".as_slice());
    if plus && ns_all_literal(ctx, right, &mut f) {
        b.push(f);
    } else {
        b.push(PyNsFact {
            reason: PyNsReason::Value,
            ..fact(PyNsKind::AllUnknown)
        });
    }
    true
}

/// `py_ns_delete` (extract_imports.c:851).
fn ns_delete(ctx: &ExtractCtx, b: &mut Ns, node: Node, depth: u32) -> bool {
    if depth > 2 {
        return false;
    }
    if node.kind() == "identifier" {
        let Some(name) = ns_name(ctx, Some(node), false) else {
            return false;
        };
        b.push(if name == "__all__" {
            fact(PyNsKind::AllDelete)
        } else {
            PyNsFact {
                local_name: Some(name),
                ..fact(PyNsKind::Delete)
            }
        });
        return true;
    }
    if !matches!(node.kind(), "delete_statement" | "expression_list") {
        return false;
    }
    let mut c = node.walk();
    let kids: Vec<Node> = node.named_children(&mut c).filter(|k| k.kind() != "comment").collect();
    kids.into_iter().all(|k| ns_delete(ctx, b, k, depth + 1))
}

/// `py_ns_alternative_imports` (extract_imports.c:906): every name an
/// elif/else import binds becomes a SHADOW (reason UNSUPPORTED); a star or
/// unreadable import makes the namespace unknown.
fn ns_alternative_imports(ctx: &ExtractCtx, b: &mut Ns, root: Node) {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let from = node.kind() == "import_from_statement";
        let is_import = from || node.kind() == "import_statement";
        if is_import {
            let start = b.len();
            let mut star = !ns_import(ctx, b, node, from);
            for f in &mut b[start..] {
                if star {
                    break;
                }
                star = f.kind == PyNsKind::ImportStar;
                *f = PyNsFact {
                    local_name: f.local_name.take(),
                    reason: PyNsReason::Unsupported,
                    ..fact(PyNsKind::Shadow)
                };
            }
            if star {
                b.truncate(start);
                ns_unknown(b, PyNsReason::Compound);
            }
        }
        if !is_import && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// `py_ns_type_checking_block` (extract_imports.c:948): the consequence runs
/// for a type checker; elif/else imports are withdrawn.
fn ns_type_checking_block(ctx: &ExtractCtx, b: &mut Ns, node: Node) -> bool {
    let Some(body) = node.child_by_field_name("consequence") else {
        return ns_unknown(b, PyNsReason::Compound);
    };
    let mut c = body.walk();
    let stmts: Vec<Node> = body.named_children(&mut c).collect();
    for stmt in stmts {
        let start = b.len();
        if !ns_statement(ctx, b, stmt) {
            b.truncate(start);
            ns_unknown(b, PyNsReason::Unsupported);
        }
    }
    let mut c = node.walk();
    let alts: Vec<Node> = node.children(&mut c).collect();
    for alt in alts {
        if matches!(alt.kind(), "elif_clause" | "else_clause") {
            ns_alternative_imports(ctx, b, alt);
        }
    }
    true
}

/// `py_ns_statement` (extract_imports.c:972).
fn ns_statement(ctx: &ExtractCtx, b: &mut Ns, node: Node) -> bool {
    let kind = node.kind();
    match kind {
        "comment" | "pass_statement" => return true,
        "import_statement" => return ns_import(ctx, b, node, false),
        "import_from_statement" => return ns_import(ctx, b, node, true),
        _ => {}
    }
    let decorated = kind == "decorated_definition";
    let def = if decorated {
        node.child_by_field_name("definition")
    } else {
        Some(node)
    };
    if let Some(def) = def {
        let function = def.kind() == "function_definition";
        let class = def.kind() == "class_definition";
        if function || class {
            let Some(name) = ns_name(ctx, def.child_by_field_name("name"), false) else {
                return false;
            };
            let proven = !decorated && (function || ns_class_safe(ctx, def));
            if !proven || (function && !ns_signature_safe(ctx, def)) {
                ns_unknown(b, PyNsReason::Effect);
            }
            b.push(if proven {
                PyNsFact {
                    local_name: Some(name),
                    def_kind: if function {
                        PyNsDefKind::Function
                    } else {
                        PyNsDefKind::Class
                    },
                    ..fact(PyNsKind::OwnDef)
                }
            } else {
                PyNsFact {
                    local_name: Some(name),
                    reason: if decorated {
                        PyNsReason::Decorated
                    } else {
                        PyNsReason::UnprovenClass
                    },
                    ..fact(PyNsKind::Shadow)
                }
            });
            return true;
        }
    }
    match kind {
        "delete_statement" => ns_delete(ctx, b, node, 0),
        "expression_statement" if node.named_child_count() == 1 => {
            let Some(expr) = node.named_child(0) else {
                return false;
            };
            if matches!(expr.kind(), "assignment" | "augmented_assignment") {
                return ns_assignment(ctx, b, expr);
            }
            ns_safe_expr(ctx, Some(expr), 0) || ns_unknown(b, PyNsReason::Effect)
        }
        "if_statement" if is_type_checking(ctx, node.child_by_field_name("condition")) => {
            ns_type_checking_block(ctx, b, node)
        }
        "if_statement" | "try_statement" | "for_statement" | "while_statement" | "with_statement"
        | "match_statement" => ns_unknown(b, PyNsReason::Compound),
        _ => false,
    }
}

/// `cbm_extract_python_namespace_facts` (extract_imports.c:1025): module-level
/// statements in source order; a parse error is one UNKNOWN (reason PARSE).
fn namespace_facts(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut b: Ns = Vec::new();
    if root.has_error() {
        ns_unknown(&mut b, PyNsReason::Parse);
    } else {
        let mut c = root.walk();
        let kids: Vec<Node> = root.named_children(&mut c).collect();
        for node in kids {
            let start = b.len();
            if !ns_statement(ctx, &mut b, node) {
                b.truncate(start);
                ns_unknown(&mut b, PyNsReason::Unsupported);
            }
        }
    }
    ctx.facts.py_namespace = PyNamespace {
        status: PyNsStatus::Complete,
        facts: b,
    };
}

// ---- extract_calls.c ----

/// The Python member call (`callee-name-chains` D2): an `attribute` on a
/// chain of `attribute`s that ends in an `identifier` (`self` and `cls` are
/// identifiers) gives the chain (`os.path.join`); on any other receiver the
/// attribute name (`f().strip()` is `strip`).
static CHAIN: ChainSpec = ChainSpec {
    access: |call| {
        let f = call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "attribute")?;
        Some((f, f.child_by_field_name("object")))
    },
    link: |n| {
        (n.kind() == "attribute")
            .then(|| n.child_by_field_name("object"))
            .flatten()
    },
    member: |ctx, n| n.child_by_field_name("attribute").map(|a| node_text(a, ctx.src)),
    terminal: |ctx, n| (n.kind() == "identifier").then(|| node_text(n, ctx.src)),
};

/// Python dict-dispatch callee `funcs["a"](v)` (extract_calls.c:1514).
fn dict_dispatch_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call" {
        return None;
    }
    let f = node
        .child_by_field_name("function")
        .filter(|f| f.kind() == "subscript")?;
    let val = f.child_by_field_name("value")?;
    let idx = f.child_by_field_name("subscript")?;
    (val.kind() == "identifier" && idx.kind() == "string").then(|| node_text(val, ctx.src))
}

/// `python_receiver_rooted_at_self` (extract_calls.c:3718).
fn receiver_rooted_at_self(ctx: &ExtractCtx, receiver: Option<Node>) -> bool {
    let Some(mut root) = receiver.filter(|r| r.kind() == "attribute") else {
        return false;
    };
    while root.kind() == "attribute" {
        match root.child_by_field_name("object") {
            Some(o) => root = o,
            None => return false,
        }
    }
    root.kind() == "identifier" && matches!(node_text(root, ctx.src).as_str(), "self" | "cls")
}

/// `python_receiver_is_exempt` (extract_calls.c:3733).
fn receiver_is_exempt(ctx: &ExtractCtx, receiver: Option<Node>) -> bool {
    let Some(receiver) = receiver else {
        return false;
    };
    if receiver.kind() == "call" {
        return receiver
            .child_by_field_name("function")
            .is_some_and(|f| f.kind() == "identifier" && node_text(f, ctx.src) == "super");
    }
    let direct = receiver.kind() == "identifier";
    let mut root = receiver;
    while root.kind() == "attribute" {
        match root.child_by_field_name("object") {
            Some(o) => root = o,
            None => return false,
        }
    }
    if root.kind() != "identifier" {
        return false;
    }
    let name = node_text(root, ctx.src);
    if direct && (name == "self" || name == "cls") {
        return true;
    }
    ctx.facts.imports.iter().any(|i| i.local_name == name)
}

/// The name of the first parameter of a `def`, when it is a plain name.
fn first_param(ctx: &ExtractCtx, def: Node) -> Option<String> {
    let params = def.child_by_field_name("parameters")?;
    let mut c = params.walk();
    let p = params.named_children(&mut c).find(|k| k.kind() != "comment")?;
    let id = match p.kind() {
        "identifier" => Some(p),
        "default_parameter" | "typed_default_parameter" => p.child_by_field_name("name"),
        "typed_parameter" => p.named_child(0),
        _ => None,
    }?;
    (id.kind() == "identifier").then(|| node_text(id, ctx.src))
}

/// `CBM_QUOTE_PAIR`, `MAX_STRING_ARG_LEN`, `MIN_PRINTABLE` (extract_calls.c:24-28)
/// in `strip_and_validate_string_arg` (extract_calls.c:2316).
fn strip_and_validate(text: String) -> Option<String> {
    let t = if text.len() >= 2 && (text.starts_with('"') || text.starts_with('\'')) {
        text[1..text.len() - 1].to_owned()
    } else {
        text
    };
    if t.is_empty() || t.len() >= 512 || t.bytes().any(|b| b < 0x20 && b != b'\t') {
        return None;
    }
    Some(t)
}

/// `is_string_like` (extract_calls.c:62).
fn is_string_like(kind: &str) -> bool {
    matches!(
        kind,
        "string"
            | "string_literal"
            | "interpreted_string_literal"
            | "raw_string_literal"
            | "string_content"
            | "line_string_literal"
    )
}

/// `python_iris_cls_callee` (extract_calls.c:2400): `iris.cls("P.X").M()` is
/// `P.X.M`.
fn iris_cls_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let f = node
        .child_by_field_name("function")
        .filter(|f| f.kind() == "attribute")?;
    let recv = f.child_by_field_name("object").filter(|r| r.kind() == "call")?;
    let meth = f.child_by_field_name("attribute")?;
    let recv_fn = recv.child_by_field_name("function")?;
    let args = recv.child_by_field_name("arguments")?;
    if node_text(recv_fn, ctx.src) != "iris.cls" {
        return None;
    }
    let cls_arg = args.named_child(0).filter(|a| is_string_like(a.kind()))?;
    let cls_text = node_text(cls_arg, ctx.src);
    if !(cls_text.starts_with('"') || cls_text.starts_with('\'')) {
        return None;
    }
    let cls = strip_and_validate(cls_text)?;
    let m = node_text(meth, ctx.src);
    (!m.is_empty()).then(|| format!("{cls}.{m}"))
}

/// `handle_calls` Python flags (extract_calls.c:4463) and the IRIS callee
/// rewrite (extract_calls.c:4579).
/// The scope of the call is the scope of its site (`PySite`), the same rule
/// as for a read; `enclosing_func_qn` stays the source of the edge.
fn call_flags(ctx: &ExtractCtx, walk: &Walk, node: Node, call: &mut Call) {
    let site = walk.py_sites.last();
    if let Some(s) = site {
        (call.scope_qn, call.scope_line) = scope_of(ctx, s);
        call.class_first = s.class_first;
        call.site_line = if s.class_first { line_of(node) } else { 0 };
    }
    if node.kind() == "call"
        && let Some(f) = node.child_by_field_name("function")
    {
        if f.kind() == "attribute" {
            let obj = f.child_by_field_name("object");
            call.is_method = !receiver_is_exempt(ctx, obj);
            call.receiver_is_self_attribute = receiver_rooted_at_self(ctx, obj);
            call.self_class_qn = self_class(ctx, site, obj);
        } else if f.kind() == "identifier" {
            // One rule with the reads: a parameter does not bind its own
            // default (re-check m4).
            let name = node_text(f, ctx.src);
            call.callee_is_locally_bound = match site {
                Some(s) => head_bound(walk, s, &name),
                None => walk.param_is_bound(&name),
            };
        }
        let mut head = f;
        while head.kind() == "attribute"
            && let Some(o) = head.child_by_field_name("object")
        {
            head = o;
        }
        if head.kind() == "identifier" && site.is_some_and(|s| comp_bound(walk, s, &node_text(head, ctx.src))) {
            call.callee_is_locally_bound = true;
        }
    }
    if let Some(c) = iris_cls_callee(ctx, node) {
        call.callee_name = c;
        call.is_method = false;
        // The class name replaces the dropped `iris.cls(..)` receiver, so
        // the callee is a name chain again (`callee-name-chains` D4).
        call.receiver_is_expression = false;
    }
}

/// `s_py_dispatch_suffixes` (extract_calls.c:91) and the dispatch tail of
/// `handle_calls` (extract_calls.c:4589): `x.classMethodValue("C", "m")`
/// also calls `C.m`. The bare method name matches too when the rule dropped
/// a receiver that is no name chain (`callee-name-chains` D4); a bare call does not.
fn string_dispatch(ctx: &ExtractCtx, node: Node, call: &Call) -> Option<Call> {
    const SUFFIXES: &[&str] = &[
        ".classMethodValue",
        ".classMethodVoid",
        ".classMethodBoolean",
        ".classMethodObject",
        ".invokeClassMethod",
    ];
    let args = node.child_by_field_name("arguments")?;
    SUFFIXES
        .iter()
        .find(|s| call.callee_name.ends_with(*s) || (call.receiver_is_expression && call.callee_name == s[1..]))?;
    // extract_nth_string_arg (extract_calls.c:2378), MAX_POSITIONAL_SCAN = 3.
    let mut c = args.walk();
    let strings: Vec<Option<String>> = args
        .named_children(&mut c)
        .take(3 + 1)
        .filter(|a| is_string_like(a.kind()))
        .map(|a| strip_and_validate(node_text(a, ctx.src)))
        .collect();
    let cls = strings.first().cloned().flatten()?;
    let mth = strings.get(1).cloned().flatten()?;
    Some(Call {
        callee_name: format!("{cls}.{mth}"),
        enclosing_func_qn: call.enclosing_func_qn.clone(),
        is_method: false,
        callee_is_locally_bound: false,
        receiver_is_self_attribute: false,
        receiver_is_expression: false,
        self_class_qn: None,
        scope_qn: call.scope_qn.clone(),
        scope_line: call.scope_line,
        class_first: call.class_first,
        site_line: call.site_line,
        local_def_qn: None,
    })
}

// ---- extract_unified.c ----

/// `py_parameter_name` (extract_unified.c:268).
fn parameter_name(ctx: &ExtractCtx, param: Node) -> Option<String> {
    if param.kind() == "identifier" {
        return Some(node_text(param, ctx.src));
    }
    if let Some(n) = param.child_by_field_name("name").filter(|n| n.kind() == "identifier") {
        return Some(node_text(n, ctx.src));
    }
    param
        .named_child(0)
        .filter(|n| n.kind() == "identifier")
        .map(|n| node_text(n, ctx.src))
}

/// The parameter names of a `def` or `lambda` that the walk binds.
fn param_names(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let Some(params) = node.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut c = params.walk();
    params
        .named_children(&mut c)
        .filter_map(|p| parameter_name(ctx, p))
        .collect()
}

/// `py_bind_scope_parameters` (extract_unified.c:291).
fn bind_params(ctx: &ExtractCtx, walk: &mut Walk, node: Node) {
    if !walk.has_scope() || !matches!(node.kind(), "function_definition" | "lambda") {
        return;
    }
    for n in param_names(ctx, node) {
        walk.bind_param(n);
    }
}

// ---- extract_usages.c ----

/// `python_direct_callable_attribute_site` (extract_usages.c:1443).
fn direct_callable_attribute_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if node.kind() != "attribute" {
        return false;
    }
    let mut site = node;
    let mut anc = ancestors;
    while let Some((&parent, rest)) = anc.split_last()
        && parent.kind() == "parenthesized_expression"
    {
        let inner = parent.child_by_field_name("expression").or_else(|| {
            (parent.named_child_count() == 1)
                .then(|| parent.named_child(0))
                .flatten()
        });
        if inner != Some(site) {
            return false;
        }
        site = parent;
        anc = rest;
    }
    is_direct_argument_value(site, anc)
}

/// `call_reference_candidate_site` (extract_usages.c:1610), Python cases:
/// a bound-method leaf passed as an argument, the bare right-hand side of an
/// assignment, a direct argument, or a parenthesised direct argument.
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if node.kind() != "identifier" {
        return false;
    }
    let Some((&parent, rest)) = ancestors.split_last() else {
        return false;
    };
    if parent.kind() == "attribute" {
        return parent.child_by_field_name("attribute") == Some(node) && direct_callable_attribute_site(parent, rest);
    }
    if parent.kind() == "assignment" {
        return parent.child_by_field_name("right") == Some(node);
    }
    is_direct_argument_value(node, ancestors) || paren_wrapped_direct_argument(node, ancestors)
}

// ---- proven-variable-reads ----

// ---- site contexts (branch review M1, M3, m2, m4, m5) ----
//
// One owner gives every call and read site its context: the `boundary`
// hook pushes a `PySite` for a node whose children evaluate in another
// context, and `Walk::pop_expired` pops it with the node. The hooks of a
// site read the top entry only. A check reads the node, the top entry, or
// a field of the node, never an ancestor chain, so a site costs O(1) and a
// deep expression extracts in linear time.

/// The 1-based first line of a node.
fn line_of(node: Node) -> u32 {
    node.start_position().row as u32 + 1
}

/// The scope QN and the first line of its definition for a site; the
/// module QN and 0 at the module level.
fn scope_of(ctx: &ExtractCtx, s: &PySite) -> (String, u32) {
    match &s.scope {
        Some((q, l)) => (q.to_string(), *l),
        None => (ctx.facts.module_qn.clone(), 0),
    }
}

/// `head` is a comprehension target that the site sees: the site names the
/// comprehension variable (W7 of the review). A lambda inside a
/// comprehension sees its targets (`proven-variable-reads` W1); the first
/// iterable does not.
fn comp_bound(walk: &Walk, s: &PySite, head: &str) -> bool {
    walk.py_targets[..s.visible].iter().any(|t| t == head)
}

/// `head` names a local of the site, no outer variable: a parameter of an
/// enclosing `def` or `lambda` (not a parameter of the `def` whose header
/// holds the site), or a comprehension target. One rule for the body and the
/// header of a definition.
fn head_bound(walk: &Walk, s: &PySite, head: &str) -> bool {
    let own = s.own_params.iter().filter(|p| *p == head).count() as u32;
    walk.param_count(head) > own || comp_bound(walk, s, head)
}

/// `python-proof-coverage` D2: for a direct receiver `r`, the QN of the
/// class whose method body holds the site, when `r` is the instance or
/// class object of it. The site entry of the method body holds the rule
/// (`method_recv`); a nested `def` or `lambda` that binds `r` clears it.
fn self_class(ctx: &ExtractCtx, site: Option<&PySite>, receiver: Option<Node>) -> Option<String> {
    let r = receiver.filter(|r| r.kind() == "identifier")?;
    let recv = site?.recv.as_ref()?;
    (node_text(r, ctx.src) == *recv.param).then(|| recv.class.to_string())
}

/// The receiver context of the body of the `def` at `node`, from the
/// context `top` where the `def` stands. A `def` directly in a class body is
/// a method: its first parameter `r` names the instance or class object,
/// unless a `staticmethod` decorator marks it or the method scope binds `r`
/// a second time. A `def` nested in a method keeps the context when its
/// scope does not bind `r`. The scope bindings of the `def` are recorded
/// before this runs.
fn method_recv(ctx: &ExtractCtx, walk: &Walk, top: Option<&PySite>, node: Node) -> Option<Rc<PyRecv>> {
    let binds = |name: &str| {
        let r = walk.py_scope_ranges.get(&node.id())?.clone();
        Some(walk.py_scope_bindings[r].iter().filter(|b| b.name == name).count())
    };
    let top = top?;
    if let Some(class) = &top.class_body {
        let param = first_param(ctx, node)?;
        if top.static_method || binds(&param)? != 1 {
            return None;
        }
        return Some(Rc::new(PyRecv {
            class: class.clone(),
            param: param.into(),
        }));
    }
    let recv = top.recv.clone()?;
    (binds(&recv.param)? == 0).then_some(recv)
}

/// The entry that `node` opens for its children, if any.
fn site_boundary(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    use crate::unified::ScopeKind;
    let mark = walk.py_targets.len();
    let top = walk.py_sites.last();
    // A new entry from the context `t`: the fields of one node only reset.
    let derived = |t: Option<&PySite>| PySite {
        body: None,
        first_clause: None,
        static_method: false,
        ..t.cloned().unwrap_or_default()
    };
    let kind = node.kind();
    let mut site = match kind {
        // A decorator runs in the context of the definition; the reader is
        // the definition (its frame is not open yet).
        "decorated_definition" => {
            let def = node.child_by_field_name("definition");
            let mut s = derived(top);
            s.reader = def.and_then(|d| {
                let name = node_text(d.child_by_field_name("name")?, ctx.src);
                let qn = crate::unified::scope_qn(ctx, walk, &name)?;
                Some((Rc::from(qn), line_of(d)))
            });
            let mut c = node.walk();
            s.static_method = node
                .named_children(&mut c)
                .filter(|k| k.kind() == "decorator")
                .any(|k| {
                    node_text(k, ctx.src)
                        .trim_start_matches('@')
                        .trim()
                        .ends_with("staticmethod")
                });
            s.no_read = false;
            s.del_target = false;
            s
        }
        // The header (parameters, bases, annotations) runs in the context of
        // the definition; the body runs in its own scope.
        "function_definition" | "class_definition" => {
            let class = kind == "class_definition";
            let frame = if class { ScopeKind::Class } else { ScopeKind::Func };
            let reader = walk.frame_qn(frame, depth).map(|q| (Rc::<str>::from(q), line_of(node)));
            let body = PySite {
                scope: reader.clone().or_else(|| top.and_then(|t| t.scope.clone())),
                class_first: class && reader.is_some(),
                reader: reader.clone(),
                visible: top.map_or(0, |t| t.visible),
                recv: if class { None } else { method_recv(ctx, walk, top, node) },
                class_body: if class {
                    reader.as_ref().map(|r| r.0.clone())
                } else {
                    None
                },
                ..PySite::default()
            };
            let mut h = derived(top);
            h.reader = reader;
            h.own_params = if class {
                Rc::from([])
            } else {
                param_names(ctx, node).into()
            };
            h.class_body = None;
            h.no_read = false;
            h.del_target = false;
            h.body = node.child_by_field_name("body").map(|b| (b.id(), Rc::new(body)));
            // The bases and keywords of a class resolve from its header
            // (re-check B1).
            if class && let Some((qn, line)) = &h.reader {
                let (scope_qn, scope_line) = scope_of(ctx, &h);
                walk.class_sites.push(ClassSite {
                    class_qn: qn.to_string(),
                    line: *line,
                    scope_qn,
                    scope_line,
                    class_first: h.class_first,
                });
            }
            h
        }
        // A lambda is a definition with no name (re-check B2): its defaults
        // run in the context around it, where its parameters bind nothing;
        // its body does not see the class scope.
        "lambda" => {
            let params = param_names(ctx, node);
            let mut body = derived(top);
            body.class_first = false;
            body.class_body = None;
            body.no_read = false;
            body.del_target = false;
            if body
                .recv
                .as_ref()
                .is_some_and(|r| params.iter().any(|p| **p == *r.param))
            {
                body.recv = None;
            }
            let mut h = derived(top);
            h.own_params = top
                .map_or(&[][..], |t| &t.own_params[..])
                .iter()
                .cloned()
                .chain(params)
                .collect();
            h.del_target = false;
            h.body = node.child_by_field_name("body").map(|b| (b.id(), Rc::new(body)));
            h
        }
        // A comprehension sees its targets and not the class scope; its
        // first iterable runs in the enclosing context.
        "list_comprehension" | "set_comprehension" | "dictionary_comprehension" | "generator_expression" => {
            let mut b = Bindings::default();
            let mut first = None;
            let mut c = node.walk();
            for cl in node.named_children(&mut c).filter(|k| k.kind() == "for_in_clause") {
                first.get_or_insert(cl.id());
                b.targets(ctx, cl.child_by_field_name("left"));
            }
            let mut s = derived(top);
            s.class_first = false;
            s.class_body = None;
            s.del_target = false;
            s.first_clause = first;
            walk.py_targets.extend(b.names.into_iter().map(|b| b.name));
            s.visible = walk.py_targets.len();
            s
        }
        "for_in_clause" if top.and_then(|t| t.first_clause) == Some(node.id()) => {
            let n = walk.py_sites.len();
            derived(n.checked_sub(2).and_then(|i| walk.py_sites.get(i)))
        }
        "type" | "import_statement" | "import_from_statement" | "future_import_statement" | "case_pattern" => {
            let mut s = derived(top);
            s.no_read = true;
            s
        }
        "delete_statement" => {
            let mut s = derived(top);
            s.del_target = true;
            s
        }
        // A `del` chain ends at a node that is no tuple, list, or
        // parentheses: `Z` of `del Z[0]` is a read.
        _ if top.is_some_and(|t| t.del_target)
            && node.named_child_count() > 0
            && !matches!(kind, "tuple" | "list" | "parenthesized_expression" | "expression_list") =>
        {
            let mut s = derived(top);
            s.del_target = false;
            s
        }
        _ => return,
    };
    site.depth = depth;
    site.targets_mark = mark;
    walk.py_sites.push(site);
}

/// The `pre_node` hook: the body context of the definition or lambda whose
/// header is the top entry opens before the hooks of its node run, since a
/// lambda body can be a site itself; then the read hook.
fn pre_node<'t>(ctx: &ExtractCtx<'t>, walk: &mut Walk, node: Node<'t>, ancestors: &[Node<'t>], depth: u32) {
    let body = walk
        .py_sites
        .last()
        .and_then(|t| t.body.as_ref())
        .filter(|(b, _)| *b == node.id())
        .map(|(_, b)| (**b).clone());
    if let Some(mut b) = body {
        b.depth = depth;
        b.targets_mark = walk.py_targets.len();
        walk.py_sites.push(b);
    }
    read_site(ctx, walk, node, ancestors);
}

/// A read of a name or of a
/// chain of names inside a function or class gives one fact. The site entry
/// gives the reader, the scope, and the class-first flag. A head that a
/// parameter or a comprehension target binds names no outer variable.
fn read_site<'t>(ctx: &ExtractCtx<'t>, walk: &mut Walk, node: Node<'t>, ancestors: &[Node<'t>]) {
    let Some(name) = read_name(ctx, node, ancestors) else {
        return;
    };
    let Some(site) = walk.py_sites.last() else {
        return; // a module-level read
    };
    if site.no_read || site.del_target {
        return;
    }
    let Some((reader, line)) = site.reader.clone() else {
        return;
    };
    let head = name.split('.').next().unwrap_or_default();
    if head.is_empty() || ctx.spec.hooks.keyword_table().contains(&head) || head_bound(walk, site, head) {
        return;
    }
    let (scope, scope_line) = scope_of(ctx, site);
    let class_first = site.class_first;
    let site_line = if class_first { line_of(node) } else { 0 };
    walk.py_reads.insert((
        name,
        reader.to_string(),
        line,
        scope,
        scope_line,
        class_first,
        site_line,
    ));
}

/// The text of a read site at `node`: an identifier, or the outermost
/// `attribute` of a chain of identifiers, in an expression position. No
/// callee, keyword-argument name, attribute member alone, definition or
/// parameter name, binding target, or `global` name. The site entry rules
/// out an annotation, an import, a `match` pattern, and a `del` target.
fn read_name<'t>(ctx: &ExtractCtx, node: Node<'t>, ancestors: &[Node<'t>]) -> Option<String> {
    let parent = *ancestors.last()?;
    match node.kind() {
        "identifier" if parent.kind() != "attribute" => {}
        "attribute" if parent.kind() != "attribute" => {
            let mut h = node;
            while h.kind() == "attribute" {
                h = h.child_by_field_name("object")?;
            }
            if h.kind() != "identifier" {
                return None;
            }
        }
        _ => return None,
    }
    let is = |field: &str| parent.child_by_field_name(field) == Some(node);
    let target = match parent.kind() {
        "call" => is("function"),
        "keyword_argument" | "default_parameter" | "typed_default_parameter" | "named_expression" => is("name"),
        "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => is("left"),
        "function_definition"
        | "class_definition"
        | "parameters"
        | "lambda_parameters"
        | "typed_parameter"
        | "list_splat_pattern"
        | "dictionary_splat_pattern"
        | "pattern_list"
        | "tuple_pattern"
        | "list_pattern"
        | "as_pattern_target"
        | "global_statement"
        | "nonlocal_statement" => true,
        _ => false,
    };
    (!target).then(|| node_text(node, ctx.src))
}

// ---- signature-type-edges ----

/// Builtin types and `typing` generics, wrappers, and markers
/// (`signature-type-edges` D4), matched by last segment.
const PY_TYPE_BUILTINS: &[&str] = &[
    "int",
    "float",
    "complex",
    "str",
    "bytes",
    "bytearray",
    "bool",
    "object",
    "list",
    "dict",
    "set",
    "frozenset",
    "tuple",
    "type",
    "Any",
    "Optional",
    "Union",
    "List",
    "Dict",
    "Set",
    "FrozenSet",
    "Tuple",
    "Type",
    "Callable",
    "Iterable",
    "Iterator",
    "Generator",
    "AsyncIterable",
    "AsyncIterator",
    "AsyncGenerator",
    "Awaitable",
    "Coroutine",
    "Sequence",
    "MutableSequence",
    "Mapping",
    "MutableMapping",
    "Literal",
    "Final",
    "ClassVar",
    "Annotated",
    "TypeVar",
    "Generic",
    "Self",
    "NoReturn",
    "Never",
];

/// The `type_refs` hook (`signature-type-edges` D3, D4): the parameter and
/// return annotations of a function; the annotations of the direct
/// attribute statements of a class body.
fn type_refs(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut positions: Vec<Node> = Vec::new();
    match node.kind() {
        "function_definition" => {
            if let Some(ps) = node.child_by_field_name("parameters") {
                let mut c = ps.walk();
                positions.extend(
                    ps.named_children(&mut c)
                        .filter(|p| matches!(p.kind(), "typed_parameter" | "typed_default_parameter"))
                        .filter_map(|p| p.child_by_field_name("type")),
                );
            }
            positions.extend(node.child_by_field_name("return_type"));
        }
        "class_definition" => {
            if let Some(body) = node.child_by_field_name("body") {
                let mut c = body.walk();
                for stmt in body
                    .named_children(&mut c)
                    .filter(|s| s.kind() == "expression_statement")
                {
                    let mut sc = stmt.walk();
                    positions.extend(
                        stmt.named_children(&mut sc)
                            .filter(|a| a.kind() == "assignment")
                            .filter_map(|a| a.child_by_field_name("type")),
                    );
                }
            }
        }
        _ => return Vec::new(),
    }
    let mut t = TypeNames::new(ctx.spec.hooks.keyword_table(), PY_TYPE_BUILTINS);
    // PEP 695 type parameters of the def and its enclosing classes.
    let mut cur = Some(node);
    while let Some(n) = cur {
        if let Some(tp) = n.child_by_field_name("type_parameters") {
            let mut c = tp.walk();
            for ty in tp.named_children(&mut c).filter(|k| k.kind() == "type") {
                if let Some(id) = ty.named_child(0).filter(|i| i.kind() == "identifier") {
                    t.param(node_text(id, ctx.src));
                }
            }
        }
        cur = n.parent();
    }
    for p in positions {
        py_walk_type(ctx, p, &mut t);
    }
    t.finish()
}

/// D4 Python name rule: type-like nodes only, never a call or another
/// expression. `Literal[..]` names nothing; `Annotated[X, ..]` names `X`.
fn py_walk_type(ctx: &ExtractCtx, n: Node, t: &mut TypeNames) {
    match n.kind() {
        "identifier" | "attribute" => t.push(node_text(n, ctx.src)),
        "string" => {
            let mut c = n.walk();
            let content: String = n
                .named_children(&mut c)
                .filter(|k| k.kind() == "string_content")
                .map(|k| node_text(k, ctx.src))
                .collect();
            if is_dotted_identifier(&content) {
                t.push(content);
            }
        }
        "type" | "union_type" | "binary_operator" | "type_parameter" | "list" | "tuple" => {
            let mut c = n.walk();
            let kids: Vec<Node> = n.named_children(&mut c).collect();
            for k in kids {
                py_walk_type(ctx, k, t);
            }
        }
        "generic_type" | "subscript" => {
            let (head, args): (Option<Node>, Vec<Node>) = if n.kind() == "subscript" {
                let mut c = n.walk();
                (
                    n.child_by_field_name("value"),
                    n.children_by_field_name("subscript", &mut c).collect(),
                )
            } else {
                let mut c = n.walk();
                let mut kids = n.named_children(&mut c);
                (kids.next(), kids.collect())
            };
            let Some(head) = head else {
                return;
            };
            let head_text = node_text(head, ctx.src);
            match head_text.rsplit('.').next().unwrap_or("") {
                "Literal" => {}
                "Annotated" => {
                    if let Some(first) = first_type_arg(args) {
                        py_walk_type(ctx, first, t);
                    }
                }
                _ => {
                    py_walk_type(ctx, head, t);
                    for a in args {
                        py_walk_type(ctx, a, t);
                    }
                }
            }
        }
        _ => {}
    }
}

/// The first argument of a generic: the first `type` of a `type_parameter`
/// (`generic_type`), or the first subscript (`subscript`).
fn first_type_arg(args: Vec<Node>) -> Option<Node> {
    let first = *args.first()?;
    if first.kind() == "type_parameter" {
        let mut c = first.walk();
        return first.named_children(&mut c).next();
    }
    Some(first)
}

/// `a`, `a.B`: non-empty identifier segments joined by dots.
fn is_dotted_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.split('.').all(|seg| {
            seg.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
                && seg.chars().all(|c| c.is_alphanumeric() || c == '_')
        })
}

#[cfg(test)]
mod tests {
    use crate::{QnCtx, extract};

    const SRC: &str = "\
import os
from pkg.base import Base, helper as h
if TYPE_CHECKING:
    from typing import List
X = 1
a, b = 2, 3

class C(Base, metaclass=M):
    @property
    def m(self, x):
        self.n(x)
        os.getcwd()
        obj.call()
        def inner():
            pass
        return unknown(h)

def f(run, cb=None):
    run()
    g(cb=f)
";

    #[test]
    fn python_facts() {
        let f = extract("pkg/mod.py", SRC.as_bytes(), &QnCtx { project: "t" }).unwrap();
        assert_eq!(f.module_qn, "t.pkg.mod");
        let defs: Vec<(&str, &str)> = f.defs.iter().map(|d| (d.label.as_str(), d.qn.as_str())).collect();
        assert_eq!(
            defs,
            [
                ("Module", "t.pkg.mod"),
                ("Class", "t.pkg.mod.C"),
                ("Method", "t.pkg.mod.C.m"),
                ("Function", "t.pkg.mod.C.m.inner"),
                ("Function", "t.pkg.mod.f"),
                ("Variable", "t.pkg.mod.X"),
                ("Variable", "t.pkg.mod.a"),
                ("Variable", "t.pkg.mod.b"),
            ]
        );
        let c = &f.defs[1];
        assert_eq!(c.bases, ["Base"]);
        let m = &f.defs[2];
        assert_eq!(
            (m.parent.as_deref(), m.signature.as_str()),
            (Some("t.pkg.mod.C"), "(self, x)")
        );
        assert_eq!(m.decorators, ["@property"]);
        assert_eq!((m.start_line, m.end_line), (10, 16));

        let imports: Vec<(&str, &str, bool)> = f
            .imports
            .iter()
            .map(|i| (i.local_name.as_str(), i.module_path.as_str(), i.type_checking_only))
            .collect();
        assert_eq!(
            imports,
            [
                ("os", "os", false),
                ("Base", "pkg.base.Base", false),
                ("h", "pkg.base.helper", false),
                ("List", "typing.List", true),
            ]
        );

        let calls: Vec<(&str, &str, bool, bool, bool)> = f
            .calls
            .iter()
            .map(|c| {
                (
                    c.callee_name.as_str(),
                    c.enclosing_func_qn.as_str(),
                    c.is_method,
                    c.callee_is_locally_bound,
                    c.receiver_is_self_attribute,
                )
            })
            .collect();
        assert_eq!(
            calls,
            [
                ("self.n", "t.pkg.mod.C.m", false, false, false),
                ("os.getcwd", "t.pkg.mod.C.m", false, false, false),
                ("obj.call", "t.pkg.mod.C.m", true, false, false),
                ("unknown", "t.pkg.mod.C.m", false, false, false),
                ("run", "t.pkg.mod.f", false, true, false),
                ("g", "t.pkg.mod.f", false, false, false),
            ]
        );

        let usages: Vec<(&str, &str)> = f
            .usages
            .iter()
            .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
            .collect();
        assert!(usages.contains(&("h", "t.pkg.mod.C.m")), "{usages:?}");
        assert!(usages.contains(&("f", "t.pkg.mod.f")), "{usages:?}");
    }

    #[test]
    fn empty_prefix_has_no_leading_dot() {
        let f = extract("a.py", b"def f():\n    pass\n", &QnCtx { project: "" }).unwrap();
        assert_eq!(f.defs[1].qn, "a.f");
    }

    /// Upstream parity shapes (test_extraction.c:12252, 12290, 12321, 12355,
    /// 12390, 12656); the full cases live in the parity suite.
    #[test]
    fn namespace_facts_match_upstream_cases() {
        use crate::facts::{PyNsKind as K, PyNsReason as R};
        let ns = |path: &str, src: &str| {
            let f = extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap();
            f.py_namespace
                .facts
                .iter()
                .map(|n| (n.kind, n.local_name.clone().unwrap_or_default(), n.reason))
                .collect::<Vec<_>>()
        };
        let kinds = |v: &[(K, String, R)]| v.iter().map(|x| x.0).collect::<Vec<_>>();
        let a = ns(
            "pkg/__init__.py",
            "def item():\n    return 1\nfrom first import item\nfrom second import item as item\nitem = unknown\ndel item\nimport pkg.mod\nimport pkg.mod as alias\nfrom . import child as local\nfrom ..outer import member\nfrom one.shared import *\nfrom two.shared import *\nclass Local:\n    pass\n",
        );
        assert_eq!(
            kinds(&a),
            [
                K::OwnDef,
                K::ImportName,
                K::ImportName,
                K::Shadow,
                K::Delete,
                K::ImportModule,
                K::ImportModule,
                K::ImportName,
                K::ImportName,
                K::ImportStar,
                K::ImportStar,
                K::OwnDef
            ]
        );
        let f = extract(
            "pkg/__init__.py",
            b"import pkg.mod\nfrom ..outer import member\n",
            &QnCtx { project: "t" },
        )
        .unwrap();
        let (m, o) = (&f.py_namespace.facts[0], &f.py_namespace.facts[1]);
        assert!(m.binds_root && m.local_name.as_deref() == Some("pkg") && m.module_name.as_deref() == Some("pkg.mod"));
        assert_eq!(
            (o.relative_level, o.module_name.as_deref(), o.member_name.as_deref()),
            (2, Some("outer"), Some("member"))
        );

        let lazy = ns(
            "lz/__init__.py",
            "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    from .lazy_mod import Lazy\nelse:\n    import sys\n",
        );
        assert_eq!(
            lazy[1..],
            [
                (K::ImportName, "Lazy".into(), R::None),
                (K::Shadow, "sys".into(), R::Unsupported)
            ]
        );

        let all = ns(
            "main.py",
            "__all__ = ['old']; __all__ = []\n__all__ = dynamic\n__all__ = ('new', '_private', 'a,b', '')\n__all__ += ('new',)\n__all__ -= []\ndel __all__\n",
        );
        assert_eq!(
            kinds(&all),
            [
                K::AllSet,
                K::AllSet,
                K::AllUnknown,
                K::AllSet,
                K::AllAppend,
                K::AllUnknown,
                K::AllDelete
            ]
        );

        let eff = ns(
            "main.py",
            "from pkg import Item\nif enabled:\n    from other import Item\n@deco\ndef wrapped():\n    pass\nclass Derived(Base):\n    pass\nItem = factory()\n",
        );
        assert_eq!(
            eff.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(),
            [
                (K::ImportName, R::None),
                (K::Unknown, R::Compound),
                (K::Unknown, R::Effect),
                (K::Shadow, R::Decorated),
                (K::Unknown, R::Effect),
                (K::Shadow, R::UnprovenClass),
                (K::Unknown, R::Effect),
                (K::Shadow, R::Value),
            ]
        );
        assert_eq!(
            ns("main.py", "from pkg import Before\ndef broken(:\n"),
            [(K::Unknown, String::new(), R::Parse)]
        );

        let multi = ns(
            "main.py",
            "import alpha, beta.mod as Beta\nfrom pkg import (One, Two as Local)\nfrom pkg import later\ndef later():\n    pass\nfrom pkg import __all__\ndef __all__():\n    pass\nvalues = {obj: 1}\nclass HasDescriptor:\n    field = descriptor\n__all__ = ['escaped\\n']\n",
        );
        assert_eq!(
            kinds(&multi),
            [
                K::ImportModule,
                K::ImportModule,
                K::ImportName,
                K::ImportName,
                K::ImportName,
                K::OwnDef,
                K::ImportName,
                K::OwnDef,
                K::Unknown,
                K::Shadow,
                K::Unknown,
                K::Shadow,
                K::Unknown,
                K::AllUnknown
            ]
        );
    }
}
