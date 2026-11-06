//! `perl` (batch B3): upstream row `CBM_LANG_PERL` (lang_specs.c) and its
//! `case CBM_LANG_PERL` branches (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: crate `ts-parser-perl` 1.2.1.
//!
//! Ported: the variable branch (`extract_perl_vars`, extract_defs.c:9866), the
//! callee spelling and its identifier filter (extract_calls.c:505, 451), the
//! method-call flag (extract_calls.c:4447), the generic `use_statement`
//! imports (extract_imports.c:3850), the direct code reference `\&name` passed
//! as an argument (`perl_direct_coderef_name`, extract_usages.c:2476), the
//! nesting guard before the parse (cbm.c:3740), and the generic keyword table
//! (helpers.c:305).
//! Dropped with D4: POD docstrings and module docs (extract_defs.c:2811,
//! 12827), the doc links (doclink.c:218), the Perl language server (cbm.c:3943),
//! the lexical binding of `my` declarations (extract_usages.c:894), the
//! coderef lexical scope (extract_usages.c:2498, ordinary usages only), the
//! spawn table (spawn_patterns.c:345), and the module-level and function-kind
//! tables (helpers.c:1616).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::facts::{Call, Usage};
use crate::helpers::node_text;
use crate::imports::parse_generic_imports;
use crate::spec::{LangHooks, LangSpec};
use crate::unified::Walk;
use crate::usages::is_direct_argument_value_climbing;

/// `is_perl_var_type` (extract_defs.c:9859).
fn is_var_type(kind: &str) -> bool {
    matches!(
        kind,
        "scalar_variable" | "array_variable" | "hash_variable" | "variable_declarator" | "scalar" | "array" | "hash"
    )
}

/// `strip_perl_sigil` (extract_defs.c:9851).
fn strip_sigil(name: &str) -> &str {
    name.strip_prefix(['$', '@', '%']).unwrap_or(name)
}

/// `extract_perl_vars` (extract_defs.c:9866): a direct variable child, else the
/// left side of the first assignment (the first variable of a `my` list).
fn vars(ctx: &mut ExtractCtx, node: Node) {
    let mut c = node.walk();
    let kids: Vec<Node> = node.named_children(&mut c).collect();
    for child in kids {
        if is_var_type(child.kind()) {
            let text = node_text(child, ctx.src);
            push_var_def(ctx, strip_sigil(&text), node);
            return;
        }
        if child.kind() != "assignment_expression" {
            continue;
        }
        let Some(mut left) = child.child_by_field_name("left").or_else(|| child.named_child(0)) else {
            continue;
        };
        if left.kind() == "variable_declaration" {
            let mut lc = left.walk();
            if let Some(v) = left.named_children(&mut lc).find(|v| is_var_type(v.kind())) {
                left = v;
            }
        }
        let text = node_text(left, ctx.src);
        push_var_def(ctx, strip_sigil(&text), node);
        return;
    }
}

/// `perl_is_identifier_callee` (extract_calls.c:451): a sub or method name
/// starts with a letter or `_` and holds only `[A-Za-z0-9_]` and the `::`
/// package separator. Config strings, quoted text, and paths are no callee.
fn is_identifier_callee(name: &str) -> bool {
    let b = name.as_bytes();
    if !b.first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            c if c.is_ascii_alphanumeric() || c == b'_' => i += 1,
            b':' => {
                // Only an adjacent `::` pair: not a lone `:`, `:::`, or a trailing `::`.
                if b.get(i + 1) != Some(&b':') || b.get(i + 2) == Some(&b':') || i + 2 >= b.len() {
                    return false;
                }
                i += 2;
            }
            _ => return false,
        }
    }
    true
}

/// `extract_scripting_callee`, Perl branch (extract_calls.c:505): the token of
/// the `method` field, else of the `function` field, else the first child
/// (`func1op_call_expression` has the builtin keyword there).
fn callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if node.child_count() == 0 {
        return None;
    }
    let name = node
        .child_by_field_name("method")
        .or_else(|| node.child_by_field_name("function"))
        .or_else(|| node.child(0))?;
    let text = node_text(name, ctx.src);
    is_identifier_callee(&text).then_some(text)
}

/// The text after the last `::` (`perl-package-calls`).
fn last_segment(t: &str) -> &str {
    t.rfind("::").map_or(t, |i| &t[i + 2..])
}

/// Callee of a package call (`perl-package-calls` D1): the `function` text of
/// a function call and the `method` text of a method call, cut at the last
/// `::` (`Util::helper` is `helper`, `$self->SUPER::new` is `new`). The
/// generic branch accepts the `function` kind first, so the `callee` hook
/// never sees these calls. A text the identifier filter rejects takes the
/// generic path.
fn callee_first(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let f = match node.kind() {
        "function_call_expression" | "ambiguous_function_call_expression" => node.child_by_field_name("function")?,
        "method_call_expression" => node.child_by_field_name("method")?,
        _ => return None,
    };
    let text = node_text(f, ctx.src);
    is_identifier_callee(&text).then(|| last_segment(&text).to_owned())
}

/// `handle_calls`, Perl flag (extract_calls.c:4447): an arrow call
/// (`$obj->m`, `Class->m`) is a method call.
fn call(_ctx: &ExtractCtx, _walk: &Walk, node: Node, call: &mut Call) {
    if node.kind() == "method_call_expression" {
        call.is_method = true;
    }
}

/// `perl_direct_coderef_name` + `emit_direct_perl_coderef_usage`
/// (extract_usages.c:2476, 2515): `\&handler` passed as an argument is one
/// call-reference usage of `handler`.
fn coderef_usage(ctx: &mut ExtractCtx, walk: &Walk, node: Node) {
    if node.kind() != "refgen_expression" || !is_direct_argument_value_climbing(node) {
        return;
    }
    let text = node_text(node, ctx.src);
    let Some(amp) = text.find('&') else { return };
    let rest = text[amp + 1..].trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
        .unwrap_or(rest.len());
    // `perl-package-calls` D2: `\&Util::cb` names `cb`.
    let name = last_segment(&rest[..end]);
    if !name.is_empty() {
        ctx.facts.usages.push(Usage {
            ref_name: name.to_owned(),
            enclosing_func_qn: walk.enclosing_func_qn.clone(),
        });
    }
}

/// `CBM_PERL_MAX_PARSE_NESTING` (cbm.c:1438).
const MAX_PARSE_NESTING: usize = 128;

/// `cbm_source_nesting_exceeds` (cbm.c:1440): bracket nesting past the cap. The
/// ambiguous call grammar of Perl drives the parser's stack merge to that
/// depth; the pre-parse guard skips such a file, as upstream does. Brackets in
/// strings and comments count too.
fn nesting_exceeds(src: &[u8]) -> bool {
    let mut depth = 0usize;
    for c in src {
        match c {
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > MAX_PARSE_NESTING {
                    return true;
                }
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

/// `parse_generic_imports(ctx, "use_statement")` (extract_imports.c:3850).
fn parse_imports(ctx: &mut ExtractCtx) {
    parse_generic_imports(ctx, "use_statement");
}

static HOOKS: LangHooks = LangHooks {
    vars: Some(vars),
    import: Some(parse_imports),
    callee_first: Some(callee_first),
    callee: Some(callee),
    call: Some(call),
    node_calls: Some(coderef_usage),
    skip_source: Some(nesting_exceeds),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| ts_parser_perl::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 3, // 2: batch B3 (D3); 3: `perl-package-calls`
    ..crate::rows::PERL
};

crate::plugin::register_row!(PLUGIN, SPEC);
