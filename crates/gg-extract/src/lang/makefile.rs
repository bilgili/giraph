//! `makefile` (batch B7): upstream row `CBM_LANG_MAKEFILE`
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: vendored
//! `third_party/grammars/makefile`.
//!
//! - Function name: a `rule` is named by the first of its `targets`, else its
//!   `word` child (`resolve_makefile_func_name`, extract_defs.c:454, 505).
//! - Rule def: a dot-prefixed target (`.PHONY`) and a target-specific variable
//!   (`t: export V := 1`) mint no def (extract_defs.c:6862, 6868,
//!   `make_rule_sets_variable` 6739); every further target of the rule gets a
//!   def of its own over the same span (`push_make_rule_targets`, 6797, 7127).
//! - Calls: `$(shell ...)` is the callee `shell`; a `function_call` is named
//!   by its `function` field or first named child (`extract_make_callee`,
//!   extract_calls.c:1453, 1656).
//! - Imports: `parse_make_imports` (extract_imports.c:2969, 3831): the
//!   filenames of an include directive outside recipes.
//! - Module variables: the module-parent table is `{makefile}` (helpers.c:1622,
//!   1539), the root of a parse and the generic loop.
//! - Not ported (design D4): `is_reference_node` variable references
//!   (extract_usages.c:168) and their name rewrite (extract_usages.c:1707).
//!   `language_specific_callee_expr` (extract_calls.c:4199) feeds the call
//!   descriptor, which the port drops.

use crate::ExtractCtx;
use crate::defs::{extract_func_def, func_name_node};
use crate::helpers::walk_all;
use crate::helpers::{find_child_by_kind, node_text};
use crate::imports::push_import_as;
use crate::spec::{Flow, LangHooks, LangSpec};
use tree_sitter::Node;

/// `resolve_func_name_fp`, `CBM_LANG_MAKEFILE` (extract_defs.c:505), after the
/// generic name.
fn func_name<'t>(node: Node<'t>) -> Option<Node<'t>> {
    func_name_node(node).or_else(|| {
        if node.kind() != "rule" {
            return None;
        }
        match find_child_by_kind(node, "targets") {
            Some(t) if t.named_child_count() > 0 => t.named_child(0),
            _ => find_child_by_kind(node, "word"),
        }
    })
}

/// `make_name_char` (extract_defs.c:6693).
fn name_char(c: u8) -> bool {
    c == b'_' || c == b'.' || c == b'-' || c.is_ascii_alphanumeric()
}

/// `make_rule_sets_variable` (extract_defs.c:6739): after the colon(s) of the
/// targets come `[export|override|private|unexport]... NAME` and an assignment
/// operator.
fn rule_sets_variable(rule: Node, src: &[u8]) -> bool {
    const KWS: [&[u8]; 4] = [b"export", b"override", b"private", b"unexport"];
    let Some(targets) = find_child_by_kind(rule, "targets") else {
        return false;
    };
    let end = rule.end_byte().min(src.len());
    let blank = |c: u8| c == b' ' || c == b'\t';
    let mut p = targets.end_byte();
    while p < end && blank(src[p]) {
        p += 1;
    }
    if p >= end || src[p] != b':' {
        return false;
    }
    while p < end && src[p] == b':' {
        p += 1;
    }
    loop {
        while p < end && blank(src[p]) {
            p += 1;
        }
        let kw = KWS
            .iter()
            .find(|k| p + k.len() < end && src[p..].starts_with(k) && blank(src[p + k.len()]));
        match kw {
            Some(k) => p += k.len(),
            None => break,
        }
    }
    let name = p;
    while p < end && name_char(src[p]) {
        p += 1;
    }
    if p == name {
        return false;
    }
    while p < end && blank(src[p]) {
        p += 1;
    }
    if p < end && src[p] == b':' {
        while p < end && src[p] == b':' {
            p += 1;
        }
        return p < end && src[p] == b'=';
    }
    p < end && (src[p] == b'=' || (b"+?!".contains(&src[p]) && p + 1 < end && src[p + 1] == b'='))
}

/// `push_make_rule_targets` (extract_defs.c:6797): the targets after the
/// first, each over the rule span of the first def.
fn push_rule_targets(ctx: &mut ExtractCtx, rule: Node) {
    let Some(first) = ctx.facts.defs.last().cloned() else {
        return;
    };
    let Some(targets) = find_child_by_kind(rule, "targets") else {
        return;
    };
    let mut c = targets.walk();
    let names: Vec<String> = targets.named_children(&mut c).map(|t| node_text(t, ctx.src)).collect();
    for i in 1..names.len() {
        let name = &names[i];
        if name.is_empty() || name.starts_with('.') || *name == first.name || names[1..i].iter().any(|p| p == name) {
            continue;
        }
        let mut d = first.clone();
        d.name = name.clone();
        d.qn = ctx.fqn(Some(name));
        d.exported = ctx.is_exported(name);
        ctx.facts.defs.push(d);
    }
}

/// `extract_func_def` of a `rule` with the Makefile guards (extract_defs.c:6862-6868, 7127).
fn def<'t>(ctx: &mut ExtractCtx<'t>, _s: &mut crate::defs::DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "rule" {
        return Flow::Generic;
    }
    let Some(name_node) = func_name(node) else {
        return Flow::Handled;
    };
    let name = node_text(name_node, ctx.src);
    if name.is_empty() || name == "function" || name.starts_with('.') || rule_sets_variable(node, ctx.src) {
        return Flow::Handled;
    }
    if extract_func_def(ctx, node).is_some() {
        push_rule_targets(ctx, node);
    }
    Flow::Handled
}

/// `extract_make_callee` (extract_calls.c:1453).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    match node.kind() {
        "shell_function" => Some("shell".to_owned()),
        "function_call" => {
            let f = node.child_by_field_name("function").or_else(|| node.named_child(0))?;
            Some(node_text(f, ctx.src))
        }
        _ => None,
    }
}

/// `push_make_include` (extract_imports.c:2952): the local name is the base
/// name of the file; a name with a variable reference stays out.
fn push_include(ctx: &mut ExtractCtx, word: Node) {
    let path = node_text(word, ctx.src);
    if path.is_empty() || path.contains('$') {
        return;
    }
    let local = path.rsplit_once('/').map_or(path.as_str(), |(_, b)| b).to_owned();
    push_import_as(ctx, local, path);
}

/// `parse_make_imports` (extract_imports.c:2969).
fn imports(ctx: &mut ExtractCtx) {
    let mut names = Vec::new();
    walk_all(ctx.root, |node| {
        match node.kind() {
            "recipe" => {}
            "include_directive" => {
                if let Some(f) = node.child_by_field_name("filenames") {
                    if f.kind() != "list" || f.named_child_count() == 0 {
                        names.push(f);
                    } else {
                        let mut c = f.walk();
                        names.extend(f.named_children(&mut c));
                    }
                }
            }
            _ => return false,
        }
        true
    });
    for n in names {
        push_include(ctx, n);
    }
}

static HOOKS: LangHooks = LangHooks {
    def: Some(def),
    import: Some(imports),
    callee: Some(callee),
    func_name: Some(func_name),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_make)),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::MAKEFILE
};

crate::plugin::register_row!(PLUGIN, SPEC);
