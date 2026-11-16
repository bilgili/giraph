//! `kotlin` (batch B2): upstream row `CBM_LANG_KOTLIN` and its special cases.
//! Grammar: vendored `third_party/grammars/kotlin`.

use tree_sitter::Node;

use super::common::{self, KOTLIN_KEYWORDS};
use crate::ExtractCtx;
use crate::calls::ChainSpec;
use crate::defs::push_var_def;
use crate::defs::{DefWalk, new_def};
use crate::facts::Impl;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::imports::generic_import;
use crate::spec::{ClassNameSite, Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_kotlin)),
    hooks: &HOOKS,
    version: 5, // 3: declared implementations (`declared-implements-edges`); 4: member call callees (`callee-name-chains`); 5: member names (`row-fixes-from-probe`)
    ..crate::rows::KOTLIN
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    def: Some(def_hook),
    vars: Some(vars),
    import: Some(imports),
    callee: Some(callee),
    chain: Some(&CHAIN),
    usage_site: Some(usage_site),
    exported: Some(common::is_exported_upper),
    keywords: KOTLIN_KEYWORDS,
    bases: Some(common::bases),
    implements: Some(common::kotlin_implements),
    func_name: Some(common::simple_identifier_func_name),
    class_name: Some(class_name),
    func_params: Some(func_params),
    decorator_wrapper: "modifiers",
    members: Some(members),
    ..LangHooks::NONE
};

/// `cbm_resolve_func_name` Kotlin branch (extract_defs.c:788) is
/// `simple_identifier_func_name`. `find_function_params` (extract_defs.c:5507):
/// newer grammars expose `function_value_parameters` as a plain child.
fn func_params(node: Node<'_>) -> Option<Node<'_>> {
    find_child_by_kind(node, "function_value_parameters")
}

/// Class names: `extract_class_def` (extract_defs.c:7896) and the unified
/// `compute_class_qn` (extract_unified.c:1150) read the `type_identifier`
/// child. The definitions-walk `compute_class_qn` (extract_defs.c:11896) does
/// not: it only has the Swift fallback, so a Kotlin scope there stays the
/// enclosing one.
fn class_name(node: Node<'_>, site: ClassNameSite) -> Option<Node<'_>> {
    match site {
        ClassNameSite::DefScope => None,
        ClassNameSite::Def | ClassNameSite::WalkScope => common::type_identifier_class_name(node),
    }
}

/// `parse_kotlin_imports` (extract_imports.c:1748): each `import_header`,
/// directly under the root or inside `import_list`.
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids {
        match node.kind() {
            "import_header" => generic_import(ctx, node),
            "import_list" => {
                let mut c2 = node.walk();
                let hs: Vec<Node> = node.children(&mut c2).filter(|k| k.kind() == "import_header").collect();
                for h in hs {
                    generic_import(ctx, h);
                }
            }
            _ => {}
        }
    }
}

/// The Kotlin member call (`callee-name-chains` D2): a `call_expression`
/// calls its named child 0. A `navigation_expression` has its receiver as
/// named child 0 and the member as the `simple_identifier` of its
/// `navigation_suffix`, so a safe call joins with `.` (`w?.bump` is
/// `w.bump`), and a non-null assertion is transparent (`a!!.b` is `a.b`). A
/// chain ends in a `simple_identifier`, `this_expression`, or
/// `super_expression` (`super`, without type arguments); any other receiver
/// gives the member name (`f().g()` is `g`).
static CHAIN: ChainSpec = ChainSpec {
    access: |call| {
        let f = call
            .named_child(0)
            .filter(|f| call.kind() == "call_expression" && f.kind() == "navigation_expression")?;
        Some((f, receiver(f)))
    },
    link: |n| (n.kind() == "navigation_expression").then(|| receiver(n)).flatten(),
    member: |ctx, n| {
        let suffix = find_child_by_kind(n, "navigation_suffix")?;
        find_child_by_kind(suffix, "simple_identifier").map(|m| node_text(m, ctx.src))
    },
    terminal: |ctx, n| match n.kind() {
        "simple_identifier" | "this_expression" => Some(node_text(n, ctx.src)),
        "super_expression" => Some("super".to_owned()),
        _ => None,
    },
};

/// The receiver of a `navigation_expression`, through each non-null
/// assertion (`a!!`, a `postfix_expression` that ends in `!!`).
fn receiver(nav: Node) -> Option<Node> {
    let mut r = nav.named_child(0)?;
    while r.kind() == "postfix_expression"
        && r.child(r.child_count().checked_sub(1)?)
            .is_some_and(|op| op.kind() == "!!")
    {
        r = r.named_child(0)?;
    }
    Some(r)
}

/// `extract_scripting_callee` Kotlin branch (extract_calls.c:533): the text of
/// the first child, only when it is a `simple_identifier`
/// (`callee-name-chains`): `f()()` and `xs[0]()` record no callee, not the
/// source text `f()` and `xs[0]`.
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    node.child(0)
        .filter(|c| c.kind() == "simple_identifier")
        .map(|c| node_text(c, ctx.src))
}

/// `extract_vars_jvm` Kotlin case (extract_defs.c:10015) with
/// `resolve_kotlin_var_name` (extract_defs.c:9959).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let name = node
        .child_by_field_name("name")
        .or_else(|| find_child_by_kind(node, "simple_identifier"))
        .or_else(|| find_child_by_kind(node, "identifier"))
        .or_else(|| {
            let vd = find_child_by_kind(node, "variable_declaration")?;
            find_child_by_kind(vd, "simple_identifier").or_else(|| find_child_by_kind(vd, "identifier"))
        });
    if let Some(n) = name {
        push_var_def(ctx, &node_text(n, ctx.src), node);
    }
}

fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    Flow::Handled
}

/// `recover_kotlin_error_classes` (extract_defs.c:12395), called for an
/// `ERROR` node by `walk_defs` (extract_defs.c:12497): the grammar loses a
/// class that has an anonymous companion with delegation, or an inner class
/// with a base, inside one `ERROR` node. Each `class` or `object` keyword
/// followed by a name gives a Class with its `delegation_specifier` bases.
/// Additive: the walk goes on into the children.
fn def_hook<'t>(ctx: &mut ExtractCtx<'t>, _s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "ERROR" {
        return Flow::Generic;
    }
    let mut c = node.walk();
    let kids: Vec<Node<'t>> = node.children(&mut c).collect();
    for (i, kw) in kids.iter().enumerate() {
        if !matches!(kw.kind(), "class" | "object") {
            continue;
        }
        let Some(name_node) = kids
            .get(i + 1)
            .filter(|n| matches!(n.kind(), "simple_identifier" | "type_identifier"))
        else {
            continue;
        };
        let name = node_text(*name_node, ctx.src);
        if name.is_empty() {
            continue;
        }
        let class_qn = match &ctx.enclosing_class_qn {
            Some(enc) => format!("{enc}.{name}"),
            None => crate::helpers::fqn_compute(ctx.qn, ctx.path, Some(&name)),
        };
        let mut bases = Vec::new();
        let mut impls = Vec::new();
        for sib in kids.iter().skip(i + 2) {
            if bases.len() >= 15 || matches!(sib.kind(), "{" | "class" | "object") {
                break;
            }
            if sib.kind() != "delegation_specifier" {
                continue;
            }
            bases.extend(common::kotlin_base_name(ctx, *sib));
            // `declared-implements-edges` D3: a specifier that is no
            // constructor call is declared. The recovered node has no body to
            // test for a secondary constructor.
            if sib
                .named_child(0)
                .is_some_and(|t| matches!(t.kind(), "user_type" | "explicit_delegation"))
                && let Some(trait_name) = common::kotlin_base_name(ctx, *sib)
            {
                impls.push(trait_name);
            }
        }
        let mut def = new_def(ctx, *name_node, "Class", &name, class_qn);
        def.start_line = name_node.start_position().row as u32 + 1;
        def.end_line = node.end_position().row as u32 + 1;
        def.bases = bases;
        let type_qn = def.qn.clone();
        ctx.facts.defs.push(def);
        // Only a `class` or `object` keyword reaches here, never `interface`.
        ctx.facts.impls.extend(impls.into_iter().map(|trait_name| Impl {
            type_qn: type_qn.clone(),
            trait_name,
        }));
    }
    Flow::Generic
}

/// `call_reference_candidate_site` Kotlin cases (extract_usages.c:1677, 1610)
/// and the callable reference of `handle_usages` (extract_usages.c:2690): the
/// name of `::name` (not `Type::class`), a navigation member, a direct
/// argument, or a parenthesised direct argument. A navigation member is a
/// site only when its `navigation_expression` is a direct argument, in
/// parentheses or not (`row-fixes-from-probe` D4; upstream takes every member), so a member call
/// records its callee only.
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if common::is_callable_reference_name(false, node, ancestors) {
        return true;
    }
    if !matches!(node.kind(), "simple_identifier" | "identifier") {
        return false;
    }
    if let [rest @ .., nav, suffix] = ancestors
        && suffix.kind() == "navigation_suffix"
    {
        return nav.kind() == "navigation_expression"
            && (crate::usages::is_direct_argument_value(*nav, rest)
                || crate::usages::paren_wrapped_direct_argument(*nav, rest));
    }
    crate::usages::is_direct_argument_value(node, ancestors)
        || crate::usages::paren_wrapped_direct_argument(node, ancestors)
}
