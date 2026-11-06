//! Shared parts of the batch B2 languages (JVM, .NET, mobile): the upstream
//! functions that several `case CBM_LANG_*` branches of
//! codebase-memory-mcp @ d4980ad7570b (MIT) reach together. One owner here,
//! so Java, Kotlin, Scala, Groovy, C#, Swift, Dart, F#, Smali, and Apex agree.
//!
//! - Keyword tables of Java and Kotlin (`cbm_is_keyword`, helpers.c:272).
//! - Base classes (`extract_base_classes`, extract_defs.c:4575).
//! - Class members (`extract_class_methods`, `extract_class_fields`,
//!   `extract_class_variables`); the fence is the core
//!   `defs::fence_fields_named_like_methods`.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::{
    collect_bases_from_field, extract_decorators, find_class_body, find_function_params, func_name_node, new_def,
    return_type,
};
use crate::helpers::node_text;
use crate::helpers::{DESCENDANT_MAX_DEPTH, find_child_by_kind, find_descendant_by_kind};
use crate::spec::kind_in;

// ---- helpers.c: keyword tables and export rule ----

/// `java_keywords` (helpers.c:119), also the Scala table (helpers.c:294).
pub(crate) const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "true",
    "try",
    "void",
    "volatile",
    "while",
    "var",
    "record",
    "sealed",
    "permits",
    "yield",
    "System",
    "String",
    "Integer",
    "Long",
    "Double",
    "Float",
    "Boolean",
    "Object",
    "List",
    "Map",
    "Set",
    "Optional",
    "Stream",
    "Arrays",
    "Collections",
];

/// `kotlin_keywords` (helpers.c:140).
pub(crate) const KOTLIN_KEYWORDS: &[&str] = &[
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];

/// `cbm_is_exported` (helpers.c:342), Java, C#, and Kotlin: an upper-case
/// first letter.
pub(crate) fn is_exported_upper(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

// ---- tree helpers ----

/// `extract_java_field_name` (extract_defs.c:9306): the name of the first
/// declarator of a Java or C# field declaration.
pub(crate) fn java_field_name(ctx: &ExtractCtx, field: Node) -> Option<String> {
    let declarator = field.child_by_field_name("declarator").or_else(|| {
        let mut c = field.walk();
        field.named_children(&mut c).find(|k| k.kind() == "variable_declarator")
    })?;
    declarator.child_by_field_name("name").map(|n| node_text(n, ctx.src))
}

/// `cbm_resolve_func_name`, Swift and Kotlin branch (extract_defs.c:788): a
/// function declaration has no `name` field; its name is a `simple_identifier`
/// child.
pub(crate) fn simple_identifier_func_name(node: Node<'_>) -> Option<Node<'_>> {
    // The generic name runs first (`func_name_node`, extract_defs.c:771).
    if let Some(n) = crate::defs::func_name_node(node) {
        return Some(n);
    }
    if matches!(node.kind(), "function_declaration" | "protocol_function_declaration") {
        return find_child_by_kind(node, "simple_identifier");
    }
    None
}

/// `extract_class_def`, Swift and Kotlin branch (extract_defs.c:7896): the
/// class name is a `type_identifier` child.
pub(crate) fn type_identifier_class_name(node: Node<'_>) -> Option<Node<'_>> {
    find_child_by_kind(node, "type_identifier")
}

/// `strip_generic_args` (extract_calls.c:199): cut at `<` and at `[`.
fn strip_generic_args(t: &str) -> &str {
    let t = t.split('<').next().unwrap_or("");
    t.split('[').next().unwrap_or("")
}

/// `extract_constructor_callee` (extract_calls.c:221), the fallback half: with
/// no type field, the first type-like named child is the constructed type
/// (Scala `instance_expression`). The field half is in the core.
pub(crate) fn constructor_child_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !matches!(
        node.kind(),
        "new_expression" | "object_creation_expression" | "instance_expression"
    ) {
        return None;
    }
    let mut c = node.walk();
    for child in node.named_children(&mut c) {
        if matches!(
            child.kind(),
            "type_identifier"
                | "identifier"
                | "qualified_name"
                | "scoped_type_identifier"
                | "qualified_identifier"
                | "name"
                | "type"
                | "generic_type"
                | "simple_type"
                | "stable_type_identifier"
                | "user_type"
        ) {
            let mut ch = child;
            if ch.kind() == "generic_type"
                && let Some(n) = ch.named_child(0)
            {
                ch = n;
            }
            let t = strip_generic_args(&node_text(ch, ctx.src)).to_owned();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// `extract_fp_callee` (extract_calls.c:368): the head of an application, or
/// the operator of an infix expression.
pub(crate) fn fp_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    fn is_apply(k: &str) -> bool {
        matches!(k, "apply" | "application_expression" | "exp_apply")
    }
    let mut node = node;
    while is_apply(node.kind()) && node.child_count() > 0 {
        let callee = node.child(0)?;
        let ck = callee.kind();
        if matches!(
            ck,
            "identifier" | "variable" | "constructor" | "value_path" | "exp_name"
        ) {
            return Some(node_text(callee, ctx.src));
        }
        if !is_apply(ck) {
            break;
        }
        node = callee;
    }
    if matches!(node.kind(), "infix" | "infix_expression") {
        if let Some(op) = node.child_by_field_name("operator") {
            return Some(node_text(op, ctx.src));
        }
        if node.child_count() >= 3 {
            return node.child(1).map(|c| node_text(c, ctx.src));
        }
    }
    None
}

// ---- extract_calls.c / extract_usages.c: callable references ----

/// `first_present_field` (extract_calls.c:3923).
fn first_field<'t>(node: Node<'t>, fields: &[&str]) -> Option<Node<'t>> {
    fields.iter().find_map(|f| node.child_by_field_name(f))
}

/// `is_dynamic_callee_expr` (extract_calls.c:3935): a subscripted or computed
/// callee names no static target.
fn is_dynamic_callee_expr(expr: Node) -> bool {
    let kind = expr.kind();
    if ["subscript", "element_access", "index_expression", "computed"]
        .iter()
        .any(|k| kind.contains(k))
    {
        return true;
    }
    // A bracket before the terminal name (`a[b]`): the previous token.
    if let Some(t) = first_field(expr, &["property", "field", "attribute", "name", "method"])
        && t.start_byte() > expr.start_byte()
    {
        let mut prev = t.prev_sibling();
        while let Some(p) = prev {
            if p.is_extra() {
                prev = p.prev_sibling();
                continue;
            }
            return p.kind() == "[";
        }
    }
    false
}

/// `terminal_callee_leaf` (extract_calls.c:3996).
fn terminal_callee_leaf<'t>(mut expr: Node<'t>) -> Option<Node<'t>> {
    loop {
        if is_dynamic_callee_expr(expr) {
            return None;
        }
        if let Some(t) = first_field(expr, &["property", "field", "attribute", "method", "name"]) {
            expr = t;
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

/// `callable_reference_is_branch_alternative` (extract_calls.c:4348): an
/// alternative of a conditional is no explicit reference. `ancestors` are the
/// ancestors of the reference, nearest last.
fn is_branch_alternative(ancestors: &[Node<'_>]) -> bool {
    for p in ancestors.iter().rev() {
        match p.kind() {
            "ternary_expression" | "conditional_expression" | "if_expression" => return true,
            "arguments" | "argument_list" | "assignment_expression" | "assignment" | "variable_declarator" => {
                return false;
            }
            _ => {}
        }
    }
    false
}

/// `is_callable_reference_value` (extract_calls.c:3910), `describe_callable_reference`
/// (extract_calls.c:4365), and the callable-reference half of `handle_usages`
/// (extract_usages.c:2677): the identifier nodes of a Java `method_reference`
/// or a Kotlin `callable_reference` that name the referenced callable (the
/// callee expression and its terminal leaf). `Type::class` is no reference.
/// `ancestors` are the ancestors of `node`, nearest last.
pub(crate) fn is_callable_reference_name<'t>(java: bool, node: Node<'t>, ancestors: &[Node<'t>]) -> bool {
    if !matches!(node.kind(), "identifier" | "simple_identifier" | "type_identifier") {
        return false;
    }
    let want = if java { "method_reference" } else { "callable_reference" };
    for k in 1..=8 {
        let Some(idx) = ancestors.len().checked_sub(k) else {
            return false;
        };
        let r = ancestors[idx];
        if r.kind() != want {
            continue;
        }
        let has = |tok: &str| {
            let mut c = r.walk();
            r.children(&mut c).any(|k| k.kind() == tok)
        };
        if !java && has("class") {
            return false;
        }
        if is_branch_alternative(&ancestors[..idx]) {
            return false;
        }
        let count = r.named_child_count();
        if count == 0 {
            return false;
        }
        let at = if java && has("new") { 0 } else { count - 1 };
        let Some(expr) = r.named_child(at) else {
            return false;
        };
        if is_dynamic_callee_expr(expr) {
            return false;
        }
        return node == expr || terminal_callee_leaf(expr) == Some(node);
    }
    false
}

// ---- extract_imports.c: generic import helpers ----

// ---- extract_defs.c: base classes ----

const MAX_BASES: usize = 15;

/// `extract_csharp_base_child_text` (extract_defs.c:4221) and
/// `collect_csharp_bases` (extract_defs.c:4244).
fn csharp_base_list(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut c = node.walk();
    for child in node.children(&mut c).filter(|k| k.kind() == "base_list") {
        let mut out = Vec::new();
        let mut c2 = child.walk();
        // The constructor arguments of a class with a primary constructor
        // (`class P(int x) : B(x), I`) are an `argument_list` sibling of the
        // base, not a base (`declared-implements-edges`; upstream reads them
        // as one).
        for bc in child.named_children(&mut c2).filter(|k| k.kind() != "argument_list") {
            if out.len() >= MAX_BASES {
                break;
            }
            let text = if matches!(bc.kind(), "identifier" | "generic_name" | "qualified_name") {
                node_text(bc, ctx.src)
            } else {
                bc.named_child(0).map(|i| node_text(i, ctx.src)).unwrap_or_default()
            };
            let text = text.split('<').next().unwrap_or("").to_owned();
            if !text.is_empty() {
                out.push(text);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

/// The base name of one Kotlin `delegation_specifier`: a
/// `constructor_invocation` (`Base(x)`) and an `explicit_delegation`
/// (`Store by impl`) unwrapped to their type, the text cut at `<`. A
/// qualified `user_type` keeps its dotted path (`pkg.IBar`), which the query
/// layer matches by its last segment. Deliberate deviation
/// (`declared-implements-edges` D3): upstream takes the first segment and
/// keeps the whole `explicit_delegation` text.
pub(crate) fn kotlin_base_name(ctx: &ExtractCtx, spec: Node) -> Option<String> {
    let mut t = spec.named_child(0)?;
    if matches!(t.kind(), "constructor_invocation" | "explicit_delegation") {
        t = t.named_child(0)?;
    }
    let text = node_text(t, ctx.src);
    let text = text.split('<').next().unwrap_or("").trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// `extract_kotlin_bases` (extract_defs.c:4392): the types of the
/// `delegation_specifier` children.
fn kotlin_bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut c = node.walk();
    node.children(&mut c)
        .filter(|k| k.kind() == "delegation_specifier")
        .filter_map(|k| kotlin_base_name(ctx, k))
        .take(MAX_BASES)
        .collect()
}

/// `declared-implements-edges` D3: the Kotlin delegation specifiers that are
/// no constructor call (a bare `user_type`, an `explicit_delegation`), of a
/// class or an object. An interface declares none. A class without a primary
/// constructor and with a secondary constructor declares none either: its
/// bare supertype can be the superclass.
pub(crate) fn kotlin_implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if !matches!(node.kind(), "class_declaration" | "object_declaration") {
        return Vec::new();
    }
    let mut c = node.walk();
    let kids: Vec<Node> = node.children(&mut c).collect();
    if kids.iter().any(|k| !k.is_named() && k.kind() == "interface") {
        return Vec::new();
    }
    let primary = kids.iter().any(|k| k.kind() == "primary_constructor");
    let secondary = kids.iter().filter(|k| k.kind() == "class_body").any(|b| {
        let mut bc = b.walk();
        b.named_children(&mut bc).any(|m| m.kind() == "secondary_constructor")
    });
    if node.kind() == "class_declaration" && !primary && secondary {
        return Vec::new();
    }
    kids.iter()
        .filter(|k| k.kind() == "delegation_specifier")
        .filter(|k| {
            k.named_child(0)
                .is_some_and(|t| matches!(t.kind(), "user_type" | "explicit_delegation"))
        })
        .filter_map(|k| kotlin_base_name(ctx, *k))
        .take(MAX_BASES)
        .collect()
}

/// `declared-implements-edges` D3: C# requires the base class first, and a
/// struct lists only interfaces. A struct and a `record struct` declare every
/// `base_list` entry; a class or record every entry but the first; an
/// interface none. The names go through `csharp_base_list`, the walk `bases`
/// takes for C#.
pub(crate) fn csharp_implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let record_struct = || {
        let mut c = node.walk();
        node.children(&mut c).any(|k| !k.is_named() && k.kind() == "struct")
    };
    let skip = match node.kind() {
        "struct_declaration" => 0,
        "record_declaration" if record_struct() => 0,
        "class_declaration" | "record_declaration" => 1,
        _ => return Vec::new(),
    };
    csharp_base_list(ctx, node).into_iter().skip(skip).collect()
}

/// `declared-implements-edges` D3: the `interfaces` field of a Java or Apex
/// class, record, or enum, through `collect_bases_from_field`, the reduction
/// `bases` applies to the same field. An interface has no such field.
pub(crate) fn jvm_interfaces(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(f) = node.child_by_field_name("interfaces") {
        crate::defs::collect_bases_from_field(ctx, f, &mut out);
    }
    out
}

/// `extract_base_classes` (extract_defs.c:4575) for the B2 languages: the
/// Kotlin walker (4622), the F# `inherit` clause (4663), the field path with
/// the heritage children (4757), the C# `base_list` (4797), and the fallback
/// over common heritage kinds (4808).
pub(crate) fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if ctx.spec.name == "kotlin" {
        let r = kotlin_bases(ctx, node);
        if !r.is_empty() {
            return r;
        }
    }
    if ctx.spec.name == "fsharp"
        && let Some(inh) = find_descendant_by_kind(node, "class_inherits_decl", DESCENDANT_MAX_DEPTH)
        && let Some(st) = find_child_by_kind(inh, "simple_type")
    {
        let bn = node_text(st, ctx.src);
        if !bn.is_empty() {
            return vec![bn];
        }
    }
    let mut out = Vec::new();
    for f in [
        "superclass",
        "superclasses",
        "superinterfaces",
        "interfaces",
        "bases",
        "type_inheritance_clause",
        "delegation_specifiers",
    ] {
        if let Some(sup) = node.child_by_field_name(f) {
            collect_bases_from_field(ctx, sup, &mut out);
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        if out.len() >= MAX_BASES {
            break;
        }
        if matches!(child.kind(), "extends_interfaces" | "super_interfaces") {
            collect_bases_from_field(ctx, child, &mut out);
        }
    }
    if !out.is_empty() {
        return out;
    }
    let cs = csharp_base_list(ctx, node);
    if !cs.is_empty() {
        return cs;
    }
    crate::defs::find_base_from_children(ctx, node).into_iter().collect()
}

// ---- extract_defs.c: members of a class ----

/// `member_iter` (extract_defs.c:8764): the children of a class body, looking
/// through the conditional blocks of the row (`MEMBER_CONDITIONAL_DEPTH_MAX` 16).
pub(crate) fn member_nodes<'t>(ctx: &ExtractCtx, body: Node<'t>, named: bool) -> Vec<Node<'t>> {
    fn rec<'t>(n: Node<'t>, cond: &[&str], depth: usize, named: bool, out: &mut Vec<Node<'t>>) {
        let mut c = n.walk();
        let kids: Vec<Node<'t>> = n.children(&mut c).collect();
        for child in kids {
            if cond.contains(&child.kind()) {
                if depth < 16 {
                    rec(child, cond, depth + 1, named, out);
                }
                continue;
            }
            if named && !child.is_named() {
                continue;
            }
            out.push(child);
        }
    }
    let mut out = Vec::new();
    rec(body, ctx.spec.hooks.conditional_blocks, 0, named, &mut out);
    out
}

/// The member body of a class: the hook of the row, else `find_class_body`
/// (`find_class_member_body`, extract_defs.c:8545).
pub(crate) fn class_member_body<'t>(ctx: &ExtractCtx, class: Node<'t>) -> Option<Node<'t>> {
    // Smali: the members are direct children of the class node
    // (`find_class_body`, extract_defs.c:8494).
    if ctx.spec.name == "smali" {
        return Some(class);
    }
    match ctx.spec.hooks.member_body {
        Some(h) => h(class),
        None => find_class_body(class),
    }
}

/// `resolve_method_name` (extract_defs.c:8610), B2 branches.
fn resolve_method_name<'t>(lang: &str, child: Node<'t>) -> Option<Node<'t>> {
    if let Some(n) = func_name_node(child) {
        return Some(n);
    }
    let ck = child.kind();
    match lang {
        "groovy" if ck == "function_definition" => child
            .child_by_field_name("function")
            .or_else(|| find_child_by_kind(child, "identifier")),
        "dart" => match ck {
            "method_signature" => {
                let sig = find_child_by_kind(child, "function_signature")?;
                func_name_node(sig).or_else(|| find_child_by_kind(sig, "identifier"))
            }
            "function_signature" => find_child_by_kind(child, "identifier"),
            _ => None,
        },
        "swift" | "kotlin" if matches!(ck, "function_declaration" | "protocol_function_declaration") => {
            find_child_by_kind(child, "simple_identifier")
        }
        _ => None,
    }
}

/// `push_method_def` (extract_defs.c:8687).
fn push_method_def(ctx: &mut ExtractCtx, node: Node, class_qn: &str, name_node: Node) {
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return;
    }
    let mut def = new_def(ctx, node, "Method", &name, format!("{class_qn}.{name}"));
    def.parent = Some(class_qn.to_owned());
    if let Some(p) = find_function_params(ctx.spec, node) {
        def.signature = node_text(p, ctx.src);
    }
    def.return_type = return_type(ctx, node);
    def.decorators = extract_decorators(ctx, node);
    ctx.facts.defs.push(def);
}

/// `extract_class_methods` (extract_defs.c:8882), B2 branches: the Kotlin
/// secondary constructor (8962) named after its class.
fn extract_class_methods<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) {
    let Some(body) = class_member_body(ctx, class) else {
        return;
    };
    let lang = ctx.spec.name;
    for child in member_nodes(ctx, body, false) {
        if !kind_in(child, ctx.spec.function_node_types) {
            continue;
        }
        if lang == "kotlin" && child.kind() == "secondary_constructor" {
            if let Some(n) = class
                .child_by_field_name("name")
                .or_else(|| find_child_by_kind(class, "type_identifier"))
            {
                push_method_def(ctx, child, class_qn, n);
            }
            continue;
        }
        if let Some(n) = resolve_method_name(lang, child) {
            push_method_def(ctx, child, class_qn, n);
        }
    }
}

/// `resolve_field_name_node` (extract_defs.c:10987).
fn resolve_field_name_node<'t>(child: Node<'t>) -> Option<Node<'t>> {
    let name_node = child
        .child_by_field_name("declarator")
        .or_else(|| child.child_by_field_name("name"))?;
    let nk = name_node.kind();
    if nk == "variable_declarator"
        && let Some(inner) = name_node.child_by_field_name("name")
    {
        return Some(inner);
    }
    if matches!(nk, "pointer_declarator" | "array_declarator") {
        return name_node.child_by_field_name("declarator");
    }
    Some(name_node)
}

/// `extract_schema_field` (extract_defs.c:11023), Smali: a `field_definition`
/// carries the name and type on plain children. `None`: not a Smali field.
fn smali_field(ctx: &mut ExtractCtx, child: Node, class_qn: &str) -> bool {
    if ctx.spec.name != "smali" {
        return false;
    }
    let Some(name_node) = find_child_by_kind(child, "field_identifier") else {
        return true;
    };
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return true;
    }
    let mut def = new_def(ctx, child, "Field", &name, format!("{class_qn}.{name}"));
    def.parent = Some(class_qn.to_owned());
    def.return_type = find_child_by_kind(child, "field_type").map(|t| node_text(t, ctx.src));
    ctx.facts.defs.push(def);
    true
}

/// `extract_class_fields` (extract_defs.c:11040): one Field per field node
/// with a type and a declarator name.
fn extract_class_fields<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) {
    if ctx.spec.field_node_types.is_empty() {
        return;
    }
    let Some(body) = class_member_body(ctx, class) else {
        return;
    };
    for child in member_nodes(ctx, body, true) {
        if !kind_in(child, ctx.spec.field_node_types) {
            continue;
        }
        if is_func_ptr_field(child) {
            continue;
        }
        if smali_field(ctx, child, class_qn) {
            continue;
        }
        // Direct shape (Java, Swift, Dart): `type` field and a declarator.
        // Nested shape (C#): a `variable_declaration` child holds both.
        let mut type_node = child.child_by_field_name("type");
        let mut name_node = if type_node.is_some() {
            resolve_field_name_node(child)
        } else {
            None
        };
        if type_node.is_none() {
            let mut c = child.walk();
            let inner = child
                .named_children(&mut c)
                .find(|k| k.kind() == "variable_declaration");
            if let Some(inner) = inner {
                type_node = inner.child_by_field_name("type");
                let mut c2 = inner.walk();
                let vd = inner
                    .named_children(&mut c2)
                    .find(|k| k.kind() == "variable_declarator");
                if let Some(vd) = vd
                    && let Some(nm) = vd.child_by_field_name("name")
                {
                    name_node = Some(nm);
                }
            }
        }
        let Some(type_node) = type_node else {
            continue;
        };
        let type_text = node_text(type_node, ctx.src);
        if type_text.is_empty() {
            continue;
        }
        let Some(name_node) = name_node else {
            continue;
        };
        let name = node_text(name_node, ctx.src);
        if name.is_empty() {
            continue;
        }
        let mut def = new_def(ctx, child, "Field", &name, format!("{class_qn}.{name}"));
        def.parent = Some(class_qn.to_owned());
        def.return_type = Some(type_text);
        def.decorators = extract_decorators(ctx, child);
        ctx.facts.defs.push(def);
    }
}

/// `is_func_ptr_field` (extract_defs.c:10760).
fn is_func_ptr_field(field: Node) -> bool {
    let mut decl = field.child_by_field_name("declarator");
    for _ in 0..16 {
        let Some(d) = decl else {
            return false;
        };
        if d.kind() == "function_declarator" {
            return true;
        }
        decl = d.child_by_field_name("declarator").or_else(|| d.named_child(0));
    }
    false
}

/// `extract_class_variables` (extract_defs.c:11426): the variable members of
/// the body that are no Field. The def keeps the module-level QN and records
/// its class as the parent (`var_parent_class`).
fn extract_class_variables<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str, fields_from: usize) {
    if ctx.spec.variable_node_types.is_empty() {
        return;
    }
    let Some(body) = class_member_body(ctx, class) else {
        return;
    };
    let fields_to = ctx.facts.defs.len();
    let mut fi = fields_from;
    for child in member_nodes(ctx, body, true) {
        if !kind_in(child, ctx.spec.variable_node_types) {
            continue;
        }
        let line = child.start_position().row as u32 + 1;
        while fi < fields_to && (ctx.facts.defs[fi].label != "Field" || ctx.facts.defs[fi].start_line < line) {
            fi += 1;
        }
        if fi < fields_to && ctx.facts.defs[fi].start_line == line && kind_in(child, ctx.spec.field_node_types) {
            continue;
        }
        let before = ctx.facts.defs.len();
        crate::defs::extract_var_names(ctx, child);
        for d in &mut ctx.facts.defs[before..] {
            d.parent = Some(class_qn.to_owned());
        }
    }
}

/// The member path of `emit_class_def` (extract_defs.c:8157) shared by the B2
/// languages: methods, typed fields, the fence, and class variables.
pub(crate) fn extract_members<'t>(ctx: &mut ExtractCtx<'t>, class: Node<'t>, class_qn: &str) {
    let methods_from = ctx.facts.defs.len();
    extract_class_methods(ctx, class, class_qn);
    let fields_from = ctx.facts.defs.len();
    extract_class_fields(ctx, class, class_qn);
    crate::defs::fence_fields_named_like_methods(ctx, methods_from, fields_from);
    extract_class_variables(ctx, class, class_qn, fields_from);
}
