//! `rust` (batch B4): upstream row `CBM_LANG_RUST` plus every `case CBM_LANG_RUST`
//! branch that feeds a retained field (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/rust` (tree-sitter-rust 0.24.2, e2bee853694a).
//!
//! Ported (see `PORTING.md`, "Batch B4"): the keyword table (helpers.c:93), the
//! `Struct` label (extract_defs.c:8203), `extract_rust_impl` (extract_defs.c:8767)
//! and its walk branch (extract_defs.c:12627), the struct `Field` defs
//! (extract_defs.c:11023), constants and statics (extract_defs.c:9810),
//! `parse_rust_imports` (extract_imports.c:1333), the `impl_item` class scope
//! (extract_unified.c:1167, 1184, 2533), and the call-reference candidate sites
//! (extract_usages.c:69, 1662).

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::imports::push_import_as;

use crate::ExtractCtx;
use crate::calls::ChainSpec;
use crate::defs::{DefWalk, func_name_node, new_def, push_var_def};
use crate::facts::Impl;
use crate::helpers::node_text;
use crate::spec::{Flow, LangHooks, LangSpec, kind_in};
use crate::type_refs::TypeNames;
use crate::unified::Walk;
use crate::usages::{is_direct_argument_value, paren_wrapped_direct_argument};

/// `rust_keywords` (helpers.c:93).
const RUST_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "struct",
    "super",
    "trait",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
    "abstract",
    "become",
    "box",
    "do",
    "final",
    "macro",
    "override",
    "priv",
    "try",
    "typeof",
    "unsized",
    "virtual",
    "yield",
    "Some",
    "None",
    "Ok",
    "Err",
    "Vec",
    "String",
    "Box",
    "Rc",
    "Arc",
    "Option",
    "Result",
    "println",
    "eprintln",
    "format",
    "write",
    "writeln",
    "print",
    "eprint",
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "todo",
    "unimplemented",
    "cfg",
    "derive",
    "test",
    "allow",
    "deny",
    "warn",
    "forbid",
    "deprecated",
];

pub(super) static HOOKS: LangHooks = LangHooks {
    keywords: RUST_KEYWORDS,
    def: Some(def),
    class_label: Some(class_label),
    vars: Some(vars),
    import: Some(imports),
    class_qn: Some(impl_scope_qn),
    usage_site: Some(usage_site),
    callee_first: Some(callee_first),
    callee_resolve: Some(callee_resolve),
    chain: Some(&CHAIN),
    type_refs: Some(type_refs),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_rust)),
    hooks: &HOOKS,
    // 2: the output changed from the generic table path (D3).
    // 3: path callees, path usages, and `Impl` facts (`rust-qualified-calls-and-impls`).
    // 4: type names of defs (`signature-type-edges`) and method names for chained receivers
    //    (`rust-method-chain-callees`); neither was released at version 3.
    // 5: one import for each `use` leaf, and the alias rewrite (`row-fixes-from-probe`).
    version: 5,
    ..crate::rows::RUST
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// `emit_class_def` (extract_defs.c:8203): a Rust `struct_item` is a Struct.
fn class_label(_ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    if node.kind() == "struct_item" { "Struct" } else { label }
}

/// `walk_defs` branch (extract_defs.c:12627): an `impl_item` is read by
/// `extract_rust_impl` and its body is not walked.
fn def<'t>(ctx: &mut ExtractCtx<'t>, _walk: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "impl_item" {
        return Flow::Generic;
    }
    extract_rust_impl(ctx, node);
    Flow::Handled
}

/// `extract_rust_impl` (extract_defs.c:8767): one Method per function of the
/// impl body, qualified by the implementing type. The type text loses its generic
/// arguments (`Buffer<T>` is `Buffer`). Upstream records the trait, the return
/// type, and no decorators here: the port keeps the signature only.
fn extract_rust_impl(ctx: &mut ExtractCtx, node: Node) {
    let Some(type_node) = node.child_by_field_name("type") else {
        return;
    };
    let mut type_name = node_text(type_node, ctx.src);
    if type_name.is_empty() {
        return;
    }
    if let Some(i) = type_name.find('<') {
        type_name.truncate(i);
    }
    let type_qn = ctx.fqn(Some(&type_name));
    // `rust-qualified-calls-and-impls` D3: `impl Trait for Type` is an `Impl`
    // fact; an inherent impl, a negative `impl !Trait for Type`, and a blanket
    // `impl<T> Trait for T` (the type is a type parameter, not a node) are not.
    if let Some(trait_node) = node.child_by_field_name("trait") {
        let mut c = node.walk();
        let negative = node.children(&mut c).any(|k| k.kind() == "!");
        let blanket = type_node.kind() == "type_identifier" && type_params(ctx, node).contains(&type_name);
        if !negative && !blanket {
            ctx.facts.impls.push(Impl {
                type_qn: type_qn.clone(),
                trait_name: trait_name(ctx, trait_node),
            });
        }
    }
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let mut c = body.walk();
    let kids: Vec<Node> = body.children(&mut c).collect();
    for child in kids {
        if !kind_in(child, ctx.spec.function_node_types) {
            continue;
        }
        let Some(name_node) = func_name_node(child) else {
            continue;
        };
        let name = node_text(name_node, ctx.src);
        if name.is_empty() {
            continue;
        }
        let mut def = new_def(ctx, child, "Method", &name, format!("{type_qn}.{name}"));
        def.parent = Some(type_qn.clone());
        if let Some(p) = child.child_by_field_name("parameters") {
            def.signature = node_text(p, ctx.src);
        }
        ctx.facts.defs.push(def);
    }
}

/// The type parameters of an item (`impl<T, U: Bound = D>`, `fn f<T>`): the
/// `name` of each `type_parameter` (tree-sitter-rust 0.24). Lifetimes and
/// const parameters are no types.
fn type_params(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let Some(params) = node.child_by_field_name("type_parameters") else {
        return Vec::new();
    };
    let mut c = params.walk();
    params
        .named_children(&mut c)
        .filter(|p| p.kind() == "type_parameter")
        .filter_map(|p| p.child_by_field_name("name"))
        .map(|p| node_text(p, ctx.src))
        .collect()
}

/// The trait name of an `impl_item`: a `generic_type` unwrapped to its `type`,
/// a `scoped_type_identifier` reduced to its `name` (`fmt::Display` is
/// `Display`, `From<Vec<T>>` is `From`).
fn trait_name(ctx: &ExtractCtx, mut t: Node) -> String {
    if t.kind() == "generic_type"
        && let Some(inner) = t.child_by_field_name("type")
    {
        t = inner;
    }
    if t.kind() == "scoped_type_identifier"
        && let Some(name) = t.child_by_field_name("name")
    {
        t = name;
    }
    node_text(t, ctx.src)
}

/// Callee of a path call (`rust-qualified-calls-and-impls`, design D1): the
/// `name` field of a `scoped_identifier` function, through a
/// `generic_function` (`a::b::f`, `Self::f`, `Vec::<u8>::new`,
/// `<T as Tr>::f`, `Type::f::<T>` give `f`, `new`). An `identifier` under a
/// `generic_function` gives its own text (`parse::<u32>` is `parse`). A
/// method call is the shared rule of [`CHAIN`]. Everything else takes the
/// generic path.
fn callee_first(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let f = node.child_by_field_name("function")?;
    let (f, turbofish) = match f.kind() {
        "generic_function" => (f.child_by_field_name("function")?, true),
        _ => (f, false),
    };
    match f.kind() {
        "scoped_identifier" => f.child_by_field_name("name").map(|n| node_text(n, ctx.src)),
        "identifier" if turbofish => Some(node_text(f, ctx.src)),
        _ => None,
    }
}

/// The Rust member call (`rust-method-chain-callees` D1, `callee-name-chains`
/// D2): a method call, with or without a turbofish, on a name chain gives
/// the chain joined by `.` without white space (`self.x.y`, `s.parse::<u32>`
/// is `s.parse`), on any other receiver its method name (`f(x).trim()` is
/// `trim`, `xs[0].len()` is `len`). A name chain is an `identifier`, `self`,
/// a path of names, or a field of a name chain (`self.entries`, `Foo::BAR`,
/// `self.0`); a path through a type (`<T as Tr>::X`, `Vec::<u8>::X`) is none.
static CHAIN: ChainSpec = ChainSpec {
    access: |call| {
        if call.kind() != "call_expression" {
            return None;
        }
        let mut f = call.child_by_field_name("function")?;
        if f.kind() == "generic_function" {
            f = f.child_by_field_name("function")?;
        }
        (f.kind() == "field_expression").then(|| (f, f.child_by_field_name("value")))
    },
    link: |n| {
        (n.kind() == "field_expression")
            .then(|| n.child_by_field_name("value"))
            .flatten()
    },
    // An error tree without a method gives the empty callee, which
    // `callee_allowed` drops, never the generic source text.
    member: |ctx, n| {
        Some(
            n.child_by_field_name("field")
                .map_or_else(String::new, |f| node_text(f, ctx.src)),
        )
    },
    terminal: |ctx, n| match n.kind() {
        "identifier" | "self" => Some(node_text(n, ctx.src)),
        "scoped_identifier" => path_text(ctx, n),
        _ => None,
    },
};

/// The text of a `scoped_identifier` whose `path` is absent (`::f`) or only
/// names, built from its names (no white space, no comments); `None` for a
/// path through a type. A loop: a path has no depth bound.
fn path_text(ctx: &ExtractCtx, mut n: Node) -> Option<String> {
    let mut names = vec![node_text(n.child_by_field_name("name")?, ctx.src)];
    loop {
        let Some(p) = n.child_by_field_name("path") else {
            names.push(String::new());
            break;
        };
        match p.kind() {
            "identifier" | "self" | "crate" | "super" => {
                names.push(node_text(p, ctx.src));
                break;
            }
            "scoped_identifier" => {
                names.push(node_text(p.child_by_field_name("name")?, ctx.src));
                n = p;
            }
            _ => return None,
        }
    }
    names.reverse();
    Some(names.join("::"))
}

/// `extract_vars_mainstream` Rust case (extract_defs.c:9810): the `name` field.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(n) = node.child_by_field_name("name") {
        let name = node_text(n, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

/// `parse_rust_imports` (extract_imports.c:1333) with the deviation of
/// `row-fixes-from-probe` D1: one import for each leaf of a `use` tree and
/// for each `extern crate`, at any depth of the file, in source order. The
/// module path is the full path of the leaf joined by `::`, with no
/// visibility prefix and no leading `::` (upstream keeps the text of the
/// declaration).
fn imports(ctx: &mut ExtractCtx) {
    build_aliases(ctx);
    let mut stack = vec![ctx.root];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "use_declaration" => {
                for (path, local) in use_leaves(ctx, n) {
                    push_import_as(ctx, local, path);
                }
            }
            "extern_crate_declaration" => {
                let Some(name) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = node_text(name, ctx.src);
                let local = n
                    .child_by_field_name("alias")
                    .map_or_else(|| name.clone(), |a| node_text(a, ctx.src));
                push_import_as(ctx, local, name);
            }
            _ => {
                let mut c = n.walk();
                let kids: Vec<Node> = n.children(&mut c).collect();
                stack.extend(kids.into_iter().rev());
            }
        }
    }
}

/// The names of a `use` path (`a::b::c`, `crate`, `self`), outermost first.
/// A leading `::` has no name. A loop: a path has no depth bound.
fn use_names(ctx: &ExtractCtx, mut n: Node) -> Vec<String> {
    let mut names = Vec::new();
    while n.kind() == "scoped_identifier" {
        if let Some(name) = n.child_by_field_name("name") {
            names.push(node_text(name, ctx.src));
        }
        match n.child_by_field_name("path") {
            Some(p) => n = p,
            None => {
                names.reverse();
                return names;
            }
        }
    }
    names.push(node_text(n, ctx.src));
    names.reverse();
    names
}

/// The `(full path, local name)` of each leaf of a `use_declaration`
/// (`row-fixes-from-probe` D1). The local name is the alias, else the last
/// name, and empty for a glob. A `self` leaf of a list is the path of the
/// list. A loop over an explicit stack: a list has no depth bound.
fn use_leaves(ctx: &ExtractCtx, decl: Node) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(arg) = decl.child_by_field_name("argument") else {
        return out;
    };
    // A stack in reverse source order, so the leaves come out in source order.
    let mut stack: Vec<(Node, Vec<String>)> = vec![(arg, Vec::new())];
    while let Some((n, prefix)) = stack.pop() {
        let with = |names: Vec<String>| [prefix.clone(), names].concat();
        match n.kind() {
            "scoped_use_list" => {
                let Some(list) = n.child_by_field_name("list") else {
                    continue;
                };
                let base = n
                    .child_by_field_name("path")
                    .map_or_else(Vec::new, |p| use_names(ctx, p));
                let mut c = list.walk();
                let kids: Vec<Node> = list.named_children(&mut c).collect();
                stack.extend(kids.into_iter().rev().map(|k| (k, with(base.clone()))));
            }
            "use_list" => {
                let mut c = n.walk();
                let kids: Vec<Node> = n.named_children(&mut c).collect();
                stack.extend(kids.into_iter().rev().map(|k| (k, prefix.clone())));
            }
            "use_wildcard" => {
                let mut c = n.walk();
                let base = n
                    .named_children(&mut c)
                    .next()
                    .map_or_else(Vec::new, |p| use_names(ctx, p));
                out.push((with([base, vec!["*".to_owned()]].concat()).join("::"), String::new()));
            }
            "use_as_clause" => {
                let (Some(p), Some(a)) = (n.child_by_field_name("path"), n.child_by_field_name("alias")) else {
                    continue;
                };
                let names = if p.kind() == "self" && !prefix.is_empty() {
                    prefix.clone()
                } else {
                    with(use_names(ctx, p))
                };
                out.push((names.join("::"), node_text(a, ctx.src)));
            }
            "identifier" | "scoped_identifier" | "self" | "crate" | "super" | "metavariable" => {
                let names = if n.kind() == "self" && !prefix.is_empty() {
                    prefix.clone()
                } else {
                    with(use_names(ctx, n))
                };
                let local = names.last().cloned().unwrap_or_default();
                out.push((names.join("::"), local));
            }
            _ => {}
        }
    }
    out
}

/// The last name of a `use` path.
fn last_name(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// The alias map of D2 (`row-fixes-from-probe`), built once for the file by
/// the `import` hook, which owns it: each leaf of a top-level `use` whose
/// local name differs from the last name of its path (alias `_` and a glob
/// give none), alias to last name, the first leaf winning. A name that the
/// file defines is left out, so a function of the file shadows the alias. The
/// definitions of the file are complete when the import hook runs.
fn build_aliases(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let mut map = std::collections::HashMap::new();
    for decl in root.children(&mut c).filter(|d| d.kind() == "use_declaration") {
        for (path, local) in use_leaves(ctx, decl) {
            let last = last_name(&path);
            if !local.is_empty() && local != "_" && local != last {
                map.entry(local).or_insert_with(|| last.to_owned());
            }
        }
    }
    if !map.is_empty() {
        let defined: std::collections::HashSet<&str> = ctx.facts.defs.iter().map(|d| d.name.as_str()).collect();
        map.retain(|k, _| !defined.contains(k.as_str()));
    }
    ctx.callee_aliases = map;
}

/// `callee_resolve` (`row-fixes-from-probe` D2): a call whose function is a
/// plain identifier (or a macro name) that is an alias of a top-level `use`
/// leaf gets the last name of that leaf, by one lookup in the map of
/// [`build_aliases`]. A path call (`x::h2()`, `Self::sa()`) already records
/// its last segment and does not go through the alias.
/// ponytail: no scopes; an alias of a `use` inside a function or a `mod`
/// block gives no rewrite, and a local variable of the alias name is not
/// seen. Add a scope key if a wrong match appears.
fn callee_resolve(ctx: &ExtractCtx, _walk: &Walk, node: Node, callee: Option<String>) -> Option<String> {
    let name = callee.as_deref()?;
    let Some(last) = ctx.callee_aliases.get(name) else {
        return callee;
    };
    let mut f = match node.kind() {
        "call_expression" => node.child_by_field_name("function"),
        "macro_invocation" => node.child_by_field_name("macro"),
        _ => None,
    };
    if let Some(g) = f.filter(|g| g.kind() == "generic_function") {
        f = g.child_by_field_name("function");
    }
    if f.is_some_and(|f| f.kind() == "identifier") {
        Some(last.clone())
    } else {
        callee
    }
}

/// `compute_class_qn` Rust branch (extract_unified.c:1167, 1184): the scope of an
/// `impl_item` is its `type` text up to the first `<`; a self type that starts
/// with `<` has no name.
fn impl_scope_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> ControlFlow<Option<String>> {
    if node.kind() != "impl_item" {
        return ControlFlow::Continue(());
    }
    ControlFlow::Break(impl_type_name(ctx, node).and_then(|n| crate::unified::scope_qn(ctx, walk, &n)))
}

fn impl_type_name(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut name = node_text(node.child_by_field_name("type")?, ctx.src);
    if name.starts_with('<') {
        return None;
    }
    if let Some(i) = name.find('<') {
        name.truncate(i);
    }
    Some(name)
}

/// `call_reference_candidate_site` Rust cases (extract_usages.c:69, 1662),
/// with the deviation of `rust-qualified-calls-and-impls` (design D2): a
/// direct-argument `identifier` is a site, and so is the `name` child of a
/// direct-argument `scoped_identifier` (`map(Self::f)` records `f`). Upstream
/// records the whole path text, which nothing matches by name. The path
/// itself and the children of its `path` field are no sites.
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if node.kind() != "identifier" {
        return false;
    }
    match ancestors.split_last() {
        Some((scoped, rest)) if scoped.kind() == "scoped_identifier" => {
            scoped.child_by_field_name("name") == Some(node) && is_direct_argument_value(*scoped, rest)
        }
        _ => is_direct_argument_value(node, ancestors) || paren_wrapped_direct_argument(node, ancestors),
    }
}

/// Standard collections, wrappers, closure and marker traits, and prelude
/// traits (`signature-type-edges` D4): names whose plain-name match says
/// nothing about one type. `Option`, `Result`, `Vec`, `String`, `Box`, `Rc`,
/// and `Arc` are row keywords already.
const RUST_TYPE_BUILTINS: &[&str] = &[
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "Cow",
    "Cell",
    "RefCell",
    "Mutex",
    "RwLock",
    "Weak",
    "Pin",
    "PhantomData",
    "Fn",
    "FnMut",
    "FnOnce",
    "Send",
    "Sync",
    "Sized",
    "Unpin",
    "Clone",
    "Copy",
    "Default",
    "Debug",
    "Drop",
    "Eq",
    "PartialEq",
    "Ord",
    "PartialOrd",
    "Hash",
    "From",
    "Into",
    "AsRef",
    "AsMut",
    "Iterator",
    "IntoIterator",
    "ToString",
    "ToOwned",
];

/// The `type_refs` hook (`signature-type-edges` D3, D4): the parameter
/// types, return type, type-parameter bounds, and `where` clause of a
/// function; the type of a named field; the tuple fields of a struct; the
/// variant fields of an enum; the target of a type alias.
fn type_refs(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let field = |f: &str| node.child_by_field_name(f);
    let mut positions: Vec<Node> = Vec::new();
    match node.kind() {
        "function_item" | "function_signature_item" => {
            positions.extend(field("type_parameters"));
            if let Some(ps) = field("parameters") {
                let mut c = ps.walk();
                positions.extend(
                    ps.named_children(&mut c)
                        .filter(|p| p.kind() == "parameter")
                        .filter_map(|p| p.child_by_field_name("type")),
                );
            }
            positions.extend(field("return_type"));
            let mut c = node.walk();
            positions.extend(node.named_children(&mut c).filter(|k| k.kind() == "where_clause"));
        }
        "field_declaration" | "type_item" => positions.extend(field("type")),
        "struct_item" => positions.extend(field("body").filter(|b| b.kind() == "ordered_field_declaration_list")),
        "enum_item" => {
            if let Some(list) = field("body") {
                let mut c = list.walk();
                positions.extend(
                    list.named_children(&mut c)
                        .filter(|v| v.kind() == "enum_variant")
                        .filter_map(|v| v.child_by_field_name("body")),
                );
            }
        }
        _ => return Vec::new(),
    }
    let mut t = TypeNames::new(ctx.spec.hooks.keyword_table(), RUST_TYPE_BUILTINS);
    // Type parameters of the def and its enclosing items; `Self` names the
    // head of the nearest enclosing `impl` type or the enclosing struct,
    // enum, or union, and nothing in a trait.
    let mut self_name = None;
    let mut self_decided = false;
    let mut cur = Some(node);
    while let Some(n) = cur {
        for name in type_params(ctx, n) {
            t.param(name);
        }
        if !self_decided {
            self_decided = true;
            self_name = match n.kind() {
                "impl_item" => n.child_by_field_name("type").and_then(|ty| type_head(ctx, ty)),
                "struct_item" | "enum_item" | "union_item" => {
                    n.child_by_field_name("name").map(|nm| node_text(nm, ctx.src))
                }
                "trait_item" => None,
                _ => {
                    self_decided = false;
                    None
                }
            };
        }
        cur = n.parent();
    }
    for p in positions {
        walk_type(ctx, p, &mut t, self_name.as_deref());
    }
    t.finish()
}

/// The head name of an impl type: `GraphRepo` for `GraphRepo`, `W<T>`, and
/// `crate::repo::GraphRepo`; nothing for `&T` or `[T]`.
fn type_head(ctx: &ExtractCtx, ty: Node) -> Option<String> {
    match ty.kind() {
        "type_identifier" => Some(node_text(ty, ctx.src)),
        "generic_type" => type_head(ctx, ty.child_by_field_name("type")?),
        "scoped_type_identifier" => ty.child_by_field_name("name").map(|n| node_text(n, ctx.src)),
        _ => None,
    }
}

/// D4 Rust name rule over one type position. `Self` is replaced before the
/// keyword drop (it is a row keyword).
fn walk_type(ctx: &ExtractCtx, n: Node, t: &mut TypeNames, self_name: Option<&str>) {
    match n.kind() {
        "type_identifier" => {
            let name = node_text(n, ctx.src);
            match (name.as_str(), self_name) {
                ("Self", Some(s)) => t.push(s.to_owned()),
                ("Self", None) => {}
                _ => t.push(name),
            }
            return;
        }
        "scoped_type_identifier" => {
            // An associated type (`Self::Err`, `T::Item`, `T::A::B`,
            // `<T as Tr>::X`) names no type: the first path segment decides.
            let mut head = n.child_by_field_name("path");
            while let Some(p) = head.filter(|p| p.kind() == "scoped_identifier") {
                head = p.child_by_field_name("path");
            }
            let assoc = head.is_some_and(|p| {
                p.kind() == "bracketed_type"
                    || (p.kind() == "identifier" && {
                        let head = node_text(p, ctx.src);
                        head == "Self" || t.is_param(&head)
                    })
            });
            if !assoc && let Some(name) = n.child_by_field_name("name") {
                t.push(node_text(name, ctx.src));
            }
            return;
        }
        // `Item = X`: the binding name is no type; its type is.
        "type_binding" => {
            if let Some(ty) = n.child_by_field_name("type") {
                walk_type(ctx, ty, t, self_name);
            }
            return;
        }
        "macro_invocation" => return,
        _ => {}
    }
    let mut c = n.walk();
    let kids: Vec<Node> = n.named_children(&mut c).collect();
    for k in kids {
        walk_type(ctx, k, t, self_name);
    }
}
