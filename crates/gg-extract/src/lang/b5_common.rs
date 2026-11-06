//! Helpers that several batch B5 languages share (codebase-memory-mcp @
//! d4980ad7570b, MIT): the S-expression (Lisp family) definition,
//! call, scope, and import code of `extract_defs.c`, `extract_calls.c`,
//! `extract_unified.c`, and `extract_imports.c`.

use std::ops::ControlFlow;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::DefWalk;
use crate::defs::new_def;
use crate::helpers::{fqn_compute, node_text};
use crate::imports::{push_import, strip_quotes};
use crate::spec::Flow;

/// All children of the node, named or not, in order.
pub(super) fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut c = node.walk();
    node.children(&mut c).collect()
}

/// `cbm_lisp_named_child_skip_comments` (helpers.c:235): the `want`-th named
/// child that is not a comment.
pub(super) fn named_child_skip_comments(node: Node, want: usize) -> Option<Node> {
    let mut c = node.walk();
    node.named_children(&mut c).filter(|k| k.kind() != "comment").nth(want)
}

fn is_list(kind: &str) -> bool {
    kind == "list" || kind == "list_lit"
}

/// `call_node_contains` (extract_calls.c:570).
fn contains(outer: Option<Node>, inner: Node) -> bool {
    outer.is_some_and(|o| o.start_byte() <= inner.start_byte() && o.end_byte() >= inner.end_byte())
}

/// Heads that define a name in Clojure, Scheme, Racket, and Emacs Lisp
/// (`lisp_is_def_head`, extract_defs.c:12246; `clojure_scheme_racket_heads`,
/// extract_calls.c:586; `lisp_head_is_def`, extract_unified.c:482).
const LISP_DEF_HEADS: &[&str] = &[
    "defn",
    "defn-",
    "def",
    "defmacro",
    "defmulti",
    "defmethod",
    "defprotocol",
    "defrecord",
    "deftype",
    "definterface",
    "defonce",
    "define",
    "define-syntax",
    "define-values",
    "define-syntax-rule",
    "define-struct",
    "define-record-type",
    "define/contract",
    "struct",
];

/// `common_lisp_heads` (extract_calls.c:599).
const COMMON_LISP_HEADS: &[&str] = &[
    "defun",
    "defmacro",
    "defgeneric",
    "defmethod",
    "defvar",
    "defparameter",
    "defconstant",
    "deftype",
    "defstruct",
    "defclass",
];

/// `cbm_chialisp_is_def_head` (helpers.c:252). `export` and `namespace` are
/// absent on purpose: `(export foo)` names a function defined elsewhere.
fn chialisp_is_def_head(t: &str) -> bool {
    matches!(
        t,
        "mod"
            | "defun"
            | "defun-inline"
            | "defmacro"
            | "defmac"
            | "defconstant"
            | "defconst"
            | "embed-file"
            | "compile-file"
    )
}

/// `chialisp_head_is_not_call` (extract_calls.c:777): CLVM primitives,
/// syntax words, and def and include heads.
fn chialisp_head_is_not_call(t: &str) -> bool {
    const FILTERED: &[&str] = &[
        "q",
        "a",
        "i",
        "c",
        "f",
        "r",
        "l",
        "x",
        "=",
        ">s",
        "sha256",
        "substr",
        "strlen",
        "concat",
        "+",
        "-",
        "*",
        "/",
        "divmod",
        ">",
        "ash",
        "lsh",
        "logand",
        "logior",
        "logxor",
        "lognot",
        "point_add",
        "pubkey_for_exp",
        "not",
        "any",
        "all",
        "softfork",
        "coinid",
        "g1_subtract",
        "g1_multiply",
        "g1_negate",
        "g2_add",
        "g2_subtract",
        "g2_multiply",
        "g2_negate",
        "g1_map",
        "g2_map",
        "bls_pairing_identity",
        "bls_verify",
        "modpow",
        "%",
        "secp256k1_verify",
        "secp256r1_verify",
        "keccak256",
        "quote",
        "qq",
        "unquote",
        "&rest",
        "let",
        "let*",
        "assign",
        "assign-inline",
        "assign-lambda",
        "lambda",
        "mod",
        "if",
        "list",
        "com",
        "opt",
        "@",
        "@*env*",
        "print",
        "defun",
        "defun-inline",
        "defmacro",
        "defmac",
        "defconstant",
        "defconst",
        "namespace",
        "export",
        "embed-file",
        "compile-file",
        "include",
    ];
    FILTERED.contains(&t)
}

/// `CBM_LISP_QUOTE_ANCESTOR_MAX` (helpers.c:25).
const QUOTE_ANCESTOR_MAX: usize = 256;

/// `cbm_lisp_node_in_quote` (helpers.c:214): an ancestor list headed by
/// `q`, `quote`, or `qq`.
fn node_in_quote(ctx: &ExtractCtx, node: Node) -> bool {
    let mut cur = node.parent();
    for _ in 0..QUOTE_ANCESTOR_MAX {
        let Some(c) = cur else {
            break;
        };
        if is_list(c.kind())
            && let Some(h) = c.named_child(0)
            && matches!(h.kind(), "symbol" | "sym_lit")
            && matches!(node_text(h, ctx.src).as_str(), "q" | "quote" | "qq")
        {
            return true;
        }
        cur = c.parent();
    }
    false
}

fn is_chialisp(ctx: &ExtractCtx) -> bool {
    ctx.spec.name == "chialisp"
}

/// A def form: its head text, label, name node, per `extract_lisp_def`.
struct LispDef {
    head: String,
    name: String,
}

/// The head and name of a definition list (`extract_lisp_def`,
/// extract_defs.c:12292; `compute_lisp_func_qn`, extract_unified.c:520 reads
/// the same two). `None`: the list defines nothing.
fn lisp_def_parts(ctx: &ExtractCtx, node: Node) -> Option<LispDef> {
    let chialisp = is_chialisp(ctx);
    if node.named_child_count() < 2 {
        return None;
    }
    let head_node = if chialisp {
        named_child_skip_comments(node, 0)?
    } else {
        node.named_child(0)?
    };
    let head = node_text(head_node, ctx.src);
    if !(if chialisp {
        chialisp_is_def_head(&head)
    } else {
        LISP_DEF_HEADS.contains(&head.as_str())
    }) {
        return None;
    }
    // A def head inside `(q ...)` is quoted data.
    if chialisp && node_in_quote(ctx, node) {
        return None;
    }
    let name = if chialisp && head == "mod" {
        // `mod` has no name of its own: the file names the puzzle
        // (`lisp_path_stem`, extract_defs.c:12281).
        let base = ctx.path.rsplit('/').next().unwrap_or(ctx.path);
        match base.rfind('.') {
            Some(i) if i != 0 => base[..i].to_owned(),
            _ => base.to_owned(),
        }
    } else {
        let target = if chialisp {
            named_child_skip_comments(node, 1)?
        } else {
            node.named_child(1)?
        };
        // (define (foo args) ...): the name is the head of the nested list.
        let name_node = if is_list(target.kind()) && target.named_child_count() > 0 {
            target.named_child(0)?
        } else {
            target
        };
        node_text(name_node, ctx.src)
    };
    if name.is_empty() {
        return None;
    }
    Some(LispDef { head, name })
}

/// `extract_lisp_def` (extract_defs.c:12292): a definition is a macro form in
/// a generic list node.
fn extract_lisp_def(ctx: &mut ExtractCtx, node: Node) {
    let Some(LispDef { head, name }) = lisp_def_parts(ctx, node) else {
        return;
    };
    let label = if is_chialisp(ctx) {
        match head.as_str() {
            "mod" => "Module",
            "defconstant" | "defconst" | "embed-file" | "compile-file" => "Constant",
            "defmacro" | "defmac" => "Macro",
            _ => "Function",
        }
    } else {
        match head.as_str() {
            "struct" | "define-struct" | "define-record-type" | "defrecord" | "deftype" => "Struct",
            "definterface" | "defprotocol" => "Interface",
            _ => "Function",
        }
    };
    let qn = fqn_compute(ctx.qn, ctx.path, Some(&name));
    let def = new_def(ctx, node, label, &name, qn);
    ctx.facts.defs.push(def);
}

/// The `walk_defs` branch of Clojure, Racket, Scheme, and Chialisp
/// (extract_defs.c:12544): lists define names. Chialisp nests its defs in
/// the top-level `(mod ...)`, so it descends here and skips the generic
/// function match (which would `continue` without descending). The others
/// fall through to that match.
pub(super) fn lisp_walk_def<'t>(ctx: &mut ExtractCtx<'t>, s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if !is_list(node.kind()) {
        return Flow::Generic;
    }
    extract_lisp_def(ctx, node);
    if is_chialisp(ctx) {
        let enclosing = ctx.enclosing_class_qn.clone();
        s.push_children_reverse(node, &enclosing);
        return Flow::Handled;
    }
    Flow::Generic
}

/// `compute_lisp_func_qn` (extract_unified.c:520): the call-scope QN of a
/// definition list, `None` for any other list.
pub(super) fn lisp_func_qn(ctx: &ExtractCtx, _walk: &crate::unified::Walk, node: Node) -> ControlFlow<Option<String>> {
    ControlFlow::Break(lisp_def_parts(ctx, node).map(|d| fqn_compute(ctx.qn, ctx.path, Some(&d.name))))
}

/// `lisp_definition_head` (extract_calls.c:596).
fn lisp_definition_head(ctx: &ExtractCtx, head: Option<Node>) -> bool {
    let Some(h) = head else {
        return false;
    };
    let t = node_text(h, ctx.src);
    let heads = if ctx.spec.name == "commonlisp" {
        COMMON_LISP_HEADS
    } else {
        LISP_DEF_HEADS
    };
    heads.contains(&t.as_str())
}

/// `call_node_is_definition_container`, Lisp branch (extract_calls.c:745) with
/// `lisp_list_is_definition_role` (extract_calls.c:626). For Clojure, Scheme,
/// Racket, Common Lisp, and Emacs Lisp.
pub(super) fn lisp_call_skip(ctx: &ExtractCtx, node: Node, _: &[Node]) -> bool {
    if !is_list(node.kind()) {
        return false;
    }
    if lisp_definition_head(ctx, node.named_child(0)) {
        return true;
    }
    let lang = ctx.spec.name;
    let mut cur = node.parent();
    while let Some(parent) = cur {
        let pk = parent.kind();
        if lang == "commonlisp" && (pk == "defun_header" || pk == "lambda_list") {
            return true;
        }
        if lang == "emacslisp" && (pk == "function_definition" || pk == "macro_definition") {
            return contains(parent.child_by_field_name("parameters"), node);
        }
        if is_list(pk) && parent.named_child_count() >= 2 && lisp_definition_head(ctx, parent.named_child(0)) {
            // `(define (name args) body)` nests the signature list in the
            // second form; body lists remain calls.
            return contains(parent.named_child(1), node);
        }
        cur = parent.parent();
    }
    false
}

/// `chialisp_node_is_binder_list` (extract_calls.c:818): the list sits in a
/// binder position, which names things and is no invocation.
fn chialisp_node_is_binder_list(ctx: &ExtractCtx, mut node: Node) -> bool {
    for _ in 0..2 {
        let Some(parent) = node.parent() else {
            return false;
        };
        if parent.kind() != "list" {
            return false;
        }
        if let Some(head) = named_child_skip_comments(parent, 0)
            && head.kind() == "symbol"
        {
            let ht = node_text(head, ctx.src);
            return match ht.as_str() {
                "defun" | "defun-inline" | "defmacro" | "defmac" => named_child_skip_comments(parent, 2) == Some(node),
                "mod" | "lambda" | "let" | "let*" => named_child_skip_comments(parent, 1) == Some(node),
                _ => false,
            };
        }
        node = parent;
    }
    false
}

/// `extract_lisp_callee` (extract_calls.c:853): the head symbol of a list.
/// Chialisp drops CLVM operators, syntax words, def heads, binder positions,
/// and quoted data.
pub(super) fn lisp_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    if !is_list(node.kind()) {
        return None;
    }
    let head = node.named_child(0)?;
    if !matches!(head.kind(), "symbol" | "sym_lit" | "identifier") {
        return None;
    }
    let ht = node_text(head, ctx.src);
    if is_chialisp(ctx)
        && (chialisp_head_is_not_call(&ht) || chialisp_node_is_binder_list(ctx, node) || node_in_quote(ctx, node))
    {
        return None;
    }
    Some(ht)
}

/// `lisp_push_module` (extract_imports.c:2579).
fn lisp_push_module(ctx: &mut ExtractCtx, mod_node: Node) {
    let mk = mod_node.kind();
    let mut m = String::new();
    if matches!(mk, "symbol" | "string" | "sym_lit" | "str_lit" | "kwd_lit") {
        m = strip_quotes(&node_text(mod_node, ctx.src)).to_owned();
        // Clojure and Fennel keyword module references carry a leading ':'.
        if let Some(rest) = m.strip_prefix(':') {
            m = rest.to_owned();
        }
    } else if matches!(mk, "list" | "list_lit" | "vec_lit") {
        m = node_text(mod_node, ctx.src);
        if m.len() >= 2 && m.starts_with('(') && m.ends_with(')') {
            m = m[1..m.len() - 1].to_owned();
        }
    }
    if !m.is_empty() {
        push_import(ctx, m);
    }
}

/// `lisp_push_clause_modules` (extract_imports.c:2638): a `(:require ...)`
/// or `(:use ...)` clause lists modules after its keyword head.
fn lisp_push_clause_modules(ctx: &mut ExtractCtx, clause: Node) {
    for j in 1..clause.named_child_count() {
        let Some(item) = clause.named_child(j) else {
            continue;
        };
        if matches!(item.kind(), "vec_lit" | "list_lit" | "list") {
            // `[app.util :as u]`: the module is the first form.
            if let Some(first) = item.named_child(0) {
                lisp_push_module(ctx, first);
            }
        } else {
            lisp_push_module(ctx, item);
        }
    }
}

/// `lisp_head_text` (extract_imports.c:2657): the head symbol of a list.
fn lisp_head_text(ctx: &ExtractCtx, list: Node) -> Option<String> {
    let head = list.named_child(0)?;
    matches!(head.kind(), "symbol" | "sym_lit").then(|| node_text(head, ctx.src))
}

/// `lisp_process_list` (extract_imports.c:2673): one list as an import form.
/// The declared namespace or package (`lisp_set_namespace`,
/// `CBMFileResult.namespace_name`) is a dropped field (design D4).
fn lisp_process_list(ctx: &mut ExtractCtx, node: Node) {
    let Some(hn) = lisp_head_text(ctx, node) else {
        return;
    };
    let nc = node.named_child_count();
    // Clojure `(ns app.core (:require ...) (:use ...))`.
    if hn == "ns" && nc >= 2 {
        for j in 2..nc {
            if let Some(clause) = node.named_child(j)
                && is_list(clause.kind())
            {
                lisp_push_clause_modules(ctx, clause);
            }
        }
        return;
    }
    // Common Lisp `(defpackage :main (:use :cl :util))`.
    if hn == "defpackage" && nc >= 2 {
        for j in 2..nc {
            let Some(clause) = node.named_child(j) else {
                continue;
            };
            if !is_list(clause.kind()) {
                continue;
            }
            let chn = lisp_head_text(ctx, clause);
            if chn.as_deref().is_some_and(|c| c == ":use" || c.contains("import-from")) {
                lisp_push_clause_modules(ctx, clause);
            } else if let Some(ch0) = clause.named_child(0)
                && ch0.kind() == "kwd_lit"
            {
                // CL `(:use ...)` head is a `kwd_lit`, not a symbol.
                let kw = node_text(ch0, ctx.src);
                if kw.contains("use") || kw.contains("import-from") {
                    lisp_push_clause_modules(ctx, clause);
                }
            }
        }
        return;
    }
    // Common Lisp `(in-package :util)` declares the package only.
    if hn == "in-package" && nc >= 2 {
        return;
    }
    if is_chialisp(ctx) {
        if hn == "include" {
            for j in 1..nc {
                let Some(m) = node.named_child(j) else {
                    continue;
                };
                if matches!(m.kind(), "symbol" | "sym_lit") && node_text(m, ctx.src).starts_with('*') {
                    continue; // dialect sigil, not a file
                }
                lisp_push_module(ctx, m);
            }
            return;
        }
        if hn == "embed-file" || hn == "compile-file" {
            // The embedded or compiled path is the last string argument.
            for j in (1..nc).rev() {
                if let Some(arg) = node.named_child(j)
                    && matches!(arg.kind(), "string" | "str_lit")
                {
                    lisp_push_module(ctx, arg);
                    break;
                }
            }
            return;
        }
    }
    // Plain import head: `(require :util)`, `(import ...)`, `(use ...)`.
    if matches!(hn.as_str(), "import" | "require" | "load" | "use" | "include") {
        for j in 1..nc {
            let Some(m) = node.named_child(j) else {
                continue;
            };
            // (require 'json): the quoted datum wraps a symbol.
            if matches!(m.kind(), "quote" | "quoting_lit")
                && let Some(inner) = m.named_child(0)
            {
                lisp_push_module(ctx, inner);
            } else {
                lisp_push_module(ctx, m);
            }
        }
    }
}

/// `parse_lisp_imports` (extract_imports.c:2795): every list of the tree, in
/// pre-order (Fennel binds requires inside other forms).
pub(super) fn parse_lisp_imports(ctx: &mut ExtractCtx) {
    let mut nodes = Vec::new();
    crate::helpers::walk_all(ctx.root, |n| {
        nodes.push(n);
        false
    });
    for node in nodes {
        if is_list(node.kind()) {
            lisp_process_list(ctx, node);
        }
    }
}

/// `janet_is_def_head` (extract_defs.c:12145).
fn janet_is_def_head(t: &str) -> bool {
    matches!(
        t,
        "defn"
            | "defn-"
            | "defmacro"
            | "defmacro-"
            | "varfn"
            | "fn"
            | "def"
            | "def-"
            | "var"
            | "var-"
            | "defstruct"
            | "deftype"
            | "defprotocol"
    )
}

/// `extract_janet_def` (extract_defs.c:12160): definitions are `par_tup_lit`
/// forms whose head `sym_lit` is a def keyword.
pub(super) fn janet_def<'t>(ctx: &mut ExtractCtx<'t>, _s: &mut DefWalk<'t>, node: Node<'t>) -> Flow {
    if node.kind() != "par_tup_lit" || node.named_child_count() < 2 {
        return Flow::Generic;
    }
    let (Some(head), Some(name_node)) = (node.named_child(0), node.named_child(1)) else {
        return Flow::Generic;
    };
    if head.kind() != "sym_lit" || name_node.kind() != "sym_lit" {
        return Flow::Generic;
    }
    let head_text = node_text(head, ctx.src);
    if !janet_is_def_head(&head_text) {
        return Flow::Generic;
    }
    let name = node_text(name_node, ctx.src);
    if name.is_empty() {
        return Flow::Generic;
    }
    let label = if matches!(head_text.as_str(), "defstruct" | "deftype" | "defprotocol") {
        "Class"
    } else {
        "Function"
    };
    let qn = fqn_compute(ctx.qn, ctx.path, Some(&name));
    let def = new_def(ctx, node, label, &name, qn);
    ctx.facts.defs.push(def);
    Flow::Generic
}

/// `fp_is_apply_kind` (extract_calls.c:364).
fn fp_is_apply_kind(kind: &str) -> bool {
    matches!(kind, "apply" | "application_expression" | "exp_apply")
}

/// `extract_fp_callee` (extract_calls.c:368), for Haskell, OCaml, and
/// PureScript: the head of a (curried) application, or the operator of an
/// infix expression.
pub(super) fn fp_callee(ctx: &ExtractCtx, node: Node) -> Option<String> {
    let mut node = node;
    // The left spine of `f a b ...` nests one apply node per argument.
    while fp_is_apply_kind(node.kind()) && node.child_count() > 0 {
        let callee = node.child(0)?;
        let ck = callee.kind();
        if matches!(
            ck,
            "identifier" | "variable" | "constructor" | "value_path" | "exp_name"
        ) {
            return Some(node_text(callee, ctx.src));
        }
        if !fp_is_apply_kind(ck) {
            break;
        }
        node = callee;
    }
    if node.kind() == "infix" || node.kind() == "infix_expression" {
        if let Some(op) = node.child_by_field_name("operator") {
            return Some(node_text(op, ctx.src));
        }
        if node.child_count() >= 3 {
            return Some(node_text(node.child(1)?, ctx.src));
        }
    }
    None
}
