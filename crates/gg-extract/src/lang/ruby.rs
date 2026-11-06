//! `ruby` (batch B3): upstream row `CBM_LANG_RUBY` (lang_specs.c) and its
//! `case CBM_LANG_RUBY` branches (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: crate `tree-sitter-ruby` 0.23.1.
//!
//! Ported: the variable branch (extract_defs.c:9954), `parse_ruby_imports`
//! (extract_imports.c:1489), the `Widget.new` constructor callee
//! (extract_calls.c:2252), and the generic keyword table (helpers.c:305).
//! Dropped with D4: the channel pass (extract_channels.c:1077), the
//! `inside_import` boundary (extract_unified.c:2185, ordinary usages only), the
//! test-file rule (helpers.c:440), and the module-level tables (helpers.c:1578).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::push_var_def;
use crate::facts::Call;
use crate::helpers::node_text;
use crate::imports::{push_import, strip_quotes};
use crate::spec::{LangHooks, LangSpec};
use crate::unified::Walk;

/// `extract_vars_dynamic`, `CBM_LANG_RUBY` case (extract_defs.c:9954): the
/// `left` side of an assignment, when it is an identifier or a constant.
fn vars(ctx: &mut ExtractCtx, node: Node) {
    if let Some(left) = node.child_by_field_name("left")
        && matches!(left.kind(), "identifier" | "constant")
    {
        let name = node_text(left, ctx.src);
        push_var_def(ctx, &name, node);
    }
}

/// `extract_callee_name`, Ruby branch (extract_calls.c:2252): `Widget.new(...)`
/// is the constructor call of `Widget`, since the body lives in `initialize`.
fn call(ctx: &ExtractCtx, _walk: &Walk, node: Node, call: &mut Call) {
    let (Some(m), Some(recv)) = (node.child_by_field_name("method"), node.child_by_field_name("receiver")) else {
        return;
    };
    if recv.kind() == "constant" && node_text(m, ctx.src) == "new" {
        let rt = node_text(recv, ctx.src);
        if !rt.is_empty() {
            call.callee_name = rt;
        }
    }
}

/// `ruby_require_method` (extract_imports.c:1451): the method of a call is
/// `require` or `require_relative`.
fn is_require(ctx: &ExtractCtx, node: Node) -> bool {
    let method = node.child_by_field_name("method").or_else(|| node.child(0));
    method.is_some_and(|m| matches!(node_text(m, ctx.src).as_str(), "require" | "require_relative"))
}

/// `extract_ruby_require_arg` (extract_imports.c:1467): the first string
/// argument, else the whole argument node, without quotes.
fn require_arg(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let args = node
        .child_by_field_name("arguments")
        .or_else(|| (node.child_count() > 1).then(|| node.child(1)).flatten())?;
    let mut c = args.walk();
    let string = args
        .children(&mut c)
        .find(|k| matches!(k.kind(), "string" | "string_literal"));
    Some(strip_quotes(&node_text(string.unwrap_or(args), ctx.src)).to_owned())
}

/// `parse_ruby_imports` (extract_imports.c:1489): `require` and
/// `require_relative` calls among the children of the root.
fn parse_imports(ctx: &mut ExtractCtx) {
    let mut c = ctx.root.walk();
    let kids: Vec<Node> = ctx.root.children(&mut c).collect();
    for node in kids {
        if !matches!(node.kind(), "call" | "command_call") || !is_require(ctx, node) {
            continue;
        }
        if let Some(arg) = require_arg(ctx, node).filter(|a| !a.is_empty()) {
            push_import(ctx, arg);
        }
    }
}

static HOOKS: LangHooks = LangHooks {
    bases: Some(bases),
    implements: Some(implements),
    vars: Some(vars),
    import: Some(parse_imports),
    call: Some(call),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_ruby::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 3, // 2: batch B3 (D3); 3: declared implementations (`declared-implements-edges`)
    ..crate::rows::RUBY
};

crate::plugin::register_row!(PLUGIN, SPEC);

/// The text after the last `::` of a plain constant path; any other text
/// as it is (`declared-implements-edges` D3, the rule of the other `::` rows).
fn last_segment(t: String) -> String {
    let plain = !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':');
    match t.rfind("::") {
        Some(i) if plain => t[i + 2..].to_owned(),
        _ => t,
    }
}

/// Ruby bases: the `superclass` field, each plain path cut at the last `::`
/// (`class B < ActiveRecord::Base` gives `Base`). Deliberate deviation
/// (`declared-implements-edges` D3): upstream keeps the path, which the query
/// layer never matches by name.
fn bases(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(sup) = node.child_by_field_name("superclass") {
        crate::defs::collect_bases_from_field(ctx, sup, &mut out);
    }
    out.into_iter().map(last_segment).collect()
}

/// `declared-implements-edges` D3: the `include` and `prepend` calls of a
/// class or module body, each constant argument cut at the last `::`. An
/// `extend` adds to the singleton and is no implementation.
fn implements(ctx: &ExtractCtx, node: Node) -> Vec<String> {
    if !matches!(node.kind(), "class" | "module") {
        return Vec::new();
    }
    let Some(body) = node.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut c = body.walk();
    for call in body.named_children(&mut c).filter(|k| k.kind() == "call") {
        let is_mixin = call.child_by_field_name("receiver").is_none()
            && call
                .child_by_field_name("method")
                .is_some_and(|m| matches!(node_text(m, ctx.src).as_str(), "include" | "prepend"));
        let Some(args) = call.child_by_field_name("arguments").filter(|_| is_mixin) else {
            continue;
        };
        let mut ac = args.walk();
        for a in args.named_children(&mut ac) {
            if matches!(a.kind(), "constant" | "scope_resolution") {
                out.push(last_segment(node_text(a, ctx.src)));
            }
        }
    }
    out
}
