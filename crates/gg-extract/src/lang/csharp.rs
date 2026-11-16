//! `csharp` (batch B2): upstream row `CBM_LANG_CSHARP` and its special cases.
//! Grammar: crate `tree-sitter-c-sharp` 0.23.5.

use tree_sitter::Node;

use super::common::{self};
use crate::ExtractCtx;
use crate::defs::{new_def, push_var_def};
use crate::facts::Impl;
use crate::helpers::find_child_by_kind;
use crate::helpers::node_text;
use crate::imports::generic_import;
use crate::spec::{Flow, LangHooks, LangSpec};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_c_sharp::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 5, // 3: declared implementations (`declared-implements-edges`); 4: `callee-type-arguments`; 5: `row-fixes-from-probe`
    ..crate::rows::CSHARP
};

crate::plugin::register_row!(PLUGIN, SPEC);

static HOOKS: LangHooks = LangHooks {
    import: Some(imports),
    vars: Some(vars),
    usage_site: Some(usage_site),
    exported: Some(common::is_exported_upper),
    bases: Some(common::bases),
    implements: Some(common::csharp_implements),
    defs_done: Some(first_base_interfaces),
    callee_first: Some(callee_first),
    decorator_wrapper: "attribute_list",
    conditional_blocks: CONDITIONAL_BLOCKS,
    members: Some(members),
    ..LangHooks::NONE
};

/// `c_family_conditional_types` (lang_specs.c:2761), the C# entry of
/// `cbm_conditional_block_types` (lang_specs.c:2764).
const CONDITIONAL_BLOCKS: &[&str] = &[
    "preproc_if",
    "preproc_ifdef",
    "preproc_else",
    "preproc_elif",
    "preproc_elifdef",
];

/// `parse_csharp_imports` (extract_imports.c:2083): the right-most name of
/// each root `using_directive` is the target. An alias gives the local name.
fn imports(ctx: &mut ExtractCtx) {
    let root = ctx.root;
    let mut c = root.walk();
    let kids: Vec<Node> = root.children(&mut c).collect();
    for node in kids.into_iter().filter(|k| k.kind() == "using_directive") {
        let mut c2 = node.walk();
        let named: Vec<Node> = node.named_children(&mut c2).collect();
        let path_node = named.iter().rev().find(|k| {
            matches!(
                k.kind(),
                "qualified_name" | "identifier" | "member_access_expression" | "name"
            )
        });
        let path = path_node.map(|n| node_text(*n, ctx.src)).filter(|p| !p.is_empty());
        let Some(path) = path else {
            // `using static X;` and other shapes: the generic text path.
            generic_import(ctx, node);
            continue;
        };
        let local = match node.child_by_field_name("alias") {
            Some(a) => node_text(a, ctx.src),
            None => crate::helpers::path_last(&path),
        };
        ctx.facts.imports.push(crate::facts::Import {
            local_name: local,
            module_path: path,
            member: None,
            is_default: false,
            type_checking_only: false,
        });
    }
}

/// `extract_vars_mainstream` C# case (extract_defs.c:9798) with
/// `extract_csharp_vars` (extract_defs.c:9332): the first declarator name, else
/// every declarator of the nested `variable_declaration`.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(name) = common::java_field_name(ctx, node) {
        push_var_def(ctx, &name, node);
        return;
    }
    let mut c = node.walk();
    let decls: Vec<Node> = node
        .named_children(&mut c)
        .filter(|k| k.kind() == "variable_declaration")
        .collect();
    for vd in decls {
        let mut c2 = vd.walk();
        let ds: Vec<Node> = vd
            .named_children(&mut c2)
            .filter(|k| k.kind() == "variable_declarator")
            .collect();
        for decl in ds {
            let id = decl
                .child_by_field_name("name")
                .or_else(|| find_child_by_kind(decl, "identifier"));
            if let Some(id) = id {
                push_var_def(ctx, &node_text(id, ctx.src), decl);
            }
        }
    }
}

/// Methods, fields, variables (`emit_class_def`, extract_defs.c:8157), then the
/// C# 12 primary-constructor parameters (extract_defs.c:8288): each typed
/// parameter of the class line is a Field.
fn members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) -> Flow {
    common::extract_members(ctx, class, class_qn);
    let params = class
        .child_by_field_name("parameters")
        .or_else(|| find_child_by_kind(class, "parameter_list"));
    let Some(params) = params else {
        return Flow::Handled;
    };
    let mut c = params.walk();
    let kids: Vec<Node> = params.children(&mut c).collect();
    for p in kids.into_iter().filter(|k| k.is_named()) {
        // `resolve_param_name` (extract_defs.c:4934): `parameter` kinds.
        let name = match p.kind() {
            "parameter" => p
                .child_by_field_name("name")
                .or_else(|| p.child_by_field_name("pattern"))
                .filter(|n| matches!(n.kind(), "identifier" | "simple_identifier"))
                .map(|n| node_text(n, ctx.src)),
            "identifier" => Some(node_text(p, ctx.src)),
            _ => None,
        };
        // `resolve_param_type_text` (extract_defs.c:5133): the `type` field.
        let ty = if p.kind() == "parameter" {
            p.child_by_field_name("type").map(|t| node_text(t, ctx.src))
        } else {
            None
        };
        let (Some(name), Some(ty)) = (name.filter(|n| !n.is_empty()), ty.filter(|t| !t.is_empty())) else {
            continue;
        };
        let mut def = new_def(ctx, p, "Field", &name, format!("{class_qn}.{name}"));
        def.parent = Some(class_qn.to_owned());
        def.return_type = Some(ty);
        def.exported = false;
        ctx.facts.defs.push(def);
    }
    Flow::Handled
}

/// `csharp_callable_value_site` (extract_usages.c:1523): a method name passed
/// as an argument, bare, qualified (`obj.M`), generic (`M<T>`), or in
/// parentheses.
fn usage_site<'t>(node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if !matches!(node.kind(), "identifier" | "simple_identifier") {
        return false;
    }
    let mut site = node;
    let mut anc = ancestors;
    let Some((&parent, rest)) = anc.split_last() else {
        return false;
    };
    if parent.kind() == "generic_name" {
        let name = parent.child_by_field_name("name").or_else(|| parent.named_child(0));
        if name != Some(node) {
            return false;
        }
        site = parent;
        anc = rest;
    }
    if let Some((&parent, rest)) = anc.split_last()
        && parent.kind() == "member_access_expression"
    {
        if parent.child_by_field_name("name") != Some(site) {
            return false;
        }
        site = parent;
        anc = rest;
    }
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
    if anc.is_empty() {
        return false;
    }
    crate::usages::is_direct_argument_value(site, anc)
}

/// Callee of a call with type arguments (`callee-type-arguments` D1): a
/// `generic_name` function gives its `identifier` child (`Helper<int>` is
/// `Helper`); a member access whose `name` is a `generic_name` gives
/// `expression.identifier` (`Enumerable.Empty<string>` is
/// `Enumerable.Empty`). Every other function takes the generic path.
fn callee_first(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.kind() != "invocation_expression" {
        return None;
    }
    let ident = |g: Node| {
        let mut c = g.walk();
        g.named_children(&mut c)
            .find(|k| k.kind() == "identifier")
            .map(|i| node_text(i, ctx.src))
    };
    let f = node.child_by_field_name("function")?;
    match f.kind() {
        "generic_name" => ident(f),
        "member_access_expression" => {
            let name = f.child_by_field_name("name").filter(|n| n.kind() == "generic_name")?;
            let expr = f.child_by_field_name("expression")?;
            Some(format!("{}.{}", node_text(expr, ctx.src), ident(name)?))
        }
        _ => None,
    }
}

/// `defs_done` pass (`row-fixes-from-probe` D3): the first base of a class or
/// record is a declared implementation when the file defines exactly one
/// class or interface of its last name and that definition is an interface.
/// The `implements` hook cannot decide this: an interface declared after the
/// class is not in the facts yet. A struct and a `record struct` already
/// declare every base, and an interface has no `Impl`, so only a def that has
/// no `Impl` for that base is added to.
fn first_base_interfaces(ctx: &mut ExtractCtx, first: usize) {
    let mut found: Vec<Impl> = Vec::new();
    for d in &ctx.facts.defs[first..] {
        let Some(base) = d.bases.first().filter(|_| d.label == "Class") else {
            continue;
        };
        let last = base.rsplit('.').next().unwrap_or(base);
        let mut same = ctx
            .facts
            .defs
            .iter()
            .filter(|t| matches!(t.label.as_str(), "Class" | "Interface") && t.name == last);
        let (Some(only), None) = (same.next(), same.next()) else {
            continue;
        };
        let same_impl = |i: &Impl| i.type_qn == d.qn && &i.trait_name == base;
        if only.label == "Interface" && !ctx.facts.impls.iter().chain(&found).any(same_impl) {
            found.push(Impl {
                type_qn: d.qn.clone(),
                trait_name: base.clone(),
            });
        }
    }
    ctx.facts.impls.extend(found);
}
