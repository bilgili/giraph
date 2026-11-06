//! Batch B5 branch tests (US-006): one test per upstream per-language special
//! case that no upstream test pins. Each test cites the upstream branch. The
//! expected facts follow from reading the branch; the upstream tests do not
//! cover them. The upstream cases are in `parity_b5.rs`.

use gg_extract::{FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn labels(f: &FileFacts, label: &str) -> Vec<String> {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.name.clone())
        .collect()
}

fn callees(f: &FileFacts) -> Vec<(&str, &str)> {
    f.calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect()
}

fn imports(f: &FileFacts) -> Vec<(&str, &str)> {
    f.imports
        .iter()
        .map(|i| (i.module_path.as_str(), i.local_name.as_str()))
        .collect()
}

// -------------------------------------------------------------- Haskell

#[test]
fn haskell_signature_makes_no_function() {
    // extract_defs.c:742: a `signature` resolves to no name.
    let f = x("M.hs", "f :: Int -> Int\nf x = x\n");
    assert_eq!(labels(&f, "Function"), ["f"]);
}

#[test]
fn haskell_bind_and_instance_members_are_functions() {
    // `bind` is a function node type (lang_specs.c:529); an instance member is walked.
    let f = x(
        "M.hs",
        "g = 1\nclass C a where\n  m :: a -> Int\ninstance C Int where\n  m = id\n",
    );
    assert_eq!(labels(&f, "Function"), ["g", "m"]);
    assert_eq!(labels(&f, "Class"), ["C"]);
}

#[test]
fn haskell_calls_use_the_apply_head_and_the_infix_operator() {
    // extract_calls.c:368: the head of a curried application, else the operator.
    let f = x("M.hs", "f x = g x + h x 1\n");
    let names: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    // `h x 1` nests two apply nodes; each is a call whose head is `h`.
    assert_eq!(names, ["+", "g", "h", "h"]);
    assert!(f.calls.iter().all(|c| c.enclosing_func_qn == "t.M.f"));
}

#[test]
fn haskell_imports_sit_under_the_imports_container() {
    // extract_imports.c:1826: the `module` field gives the path.
    let f = x(
        "M.hs",
        "module M where\nimport Data.List (sort)\nimport qualified Data.Map as Map\n",
    );
    assert_eq!(imports(&f), [("Data.List", "List"), ("Data.Map", "Map")]);
}

#[test]
fn haskell_branch_views_extract_each_conditional_branch() {
    // cbm.c:3392: the scanner parses the first branch of an `#if` group only.
    let src = "module M where\n#ifdef X\nimport A.B\nk = 1\n#elif defined(Y)\nimport C.D\nk2 = 2\n#else\nk3 = 3\n#endif\nz = k\n";
    let f = x("M.hs", src);
    assert_eq!(labels(&f, "Function"), ["k", "z", "k2", "k3"]);
    assert_eq!(imports(&f), [("A.B", "B"), ("C.D", "D")]);
    // A definition outside the conditionals is not repeated (cbm.c:3340).
    assert_eq!(f.defs.iter().filter(|d| d.name == "z").count(), 1);
    assert_eq!(f.defs.iter().filter(|d| d.label == "Module").count(), 1);
}

#[test]
fn haskell_without_conditionals_has_no_views() {
    let f = x("M.hs", "f = 1\n");
    assert_eq!(f.defs.len(), 2);
}

// ---------------------------------------------------------------- OCaml

#[test]
fn ocaml_names_a_value_definition_by_its_binding_pattern() {
    // extract_defs.c:368.
    let f = x("a.ml", "let v = 3\nlet rec fact n = fact (n - 1)\n");
    assert_eq!(labels(&f, "Function"), ["v", "fact"]);
}

#[test]
fn ocaml_only_the_outermost_value_definition_opens_a_scope() {
    // extract_unified.c:2439: a nested `let ... in` has no definition.
    let f = x(
        "a.ml",
        "let add x y = x + y\nlet outer a =\n  let inner b = add b 1 in\n  inner a\n",
    );
    assert_eq!(labels(&f, "Function"), ["add", "outer"]);
    let c = callees(&f);
    assert!(c.contains(&("add", "t.a.outer")) && c.contains(&("inner", "t.a.outer")));
}

#[test]
fn ocaml_reads_open_module_only() {
    // extract_imports.c:3843: `include` is not an import.
    let f = x("a.ml", "open Belt.Array\ninclude Foo\nlet f = 1\n");
    assert_eq!(imports(&f), [("Belt.Array", "Array")]);
}

#[test]
fn ocaml_has_no_class_definition() {
    // The class node types carry no `name` field and upstream has no OCaml branch.
    let f = x(
        "a.ml",
        "type t = { x : int }\nmodule M = struct let g z = z end\nexception E\n",
    );
    assert!(labels(&f, "Class").is_empty() && labels(&f, "Type").is_empty());
    // The member of a module is not found: a module body is not walked as a class.
    assert!(labels(&f, "Function").contains(&"g".to_owned()));
}

#[test]
fn ocaml_call_head_is_the_function_value_path() {
    // extract_calls.c:368.
    let f = x("a.ml", "let g s = String.cat \"a\" s\n");
    assert_eq!(callees(&f), [("String.cat", "t.a.g")]);
}

// ------------------------------------------------------------------ Elm

#[test]
fn elm_names_a_value_declaration_by_its_left_side() {
    // extract_defs.c:1064.
    let f = x(
        "Math.elm",
        "module Math exposing (..)\n\nadd x y = x + y\n\nhelper = 1\n",
    );
    assert_eq!(labels(&f, "Function"), ["add", "helper"]);
}

#[test]
fn elm_import_dots_become_slashes() {
    // extract_imports.c:3503.
    let f = x("Math.elm", "import Utils.Math as M\nimport Html\n\nf = 1\n");
    assert_eq!(imports(&f), [("Utils/Math", "Math"), ("Html", "Html")]);
}

#[test]
fn elm_callee_is_the_lower_case_identifier_of_the_target() {
    // extract_calls.c:1111.
    let f = x("Math.elm", "f a = helper a\n\ng b = Html.text b\n");
    assert_eq!(callees(&f), [("helper", "t.Math.f"), ("text", "t.Math.g")]);
}

// ----------------------------------------------------------- PureScript

#[test]
fn purescript_reads_root_import_nodes_and_exp_apply_heads() {
    // extract_imports.c:4028 (default path), extract_calls.c:368 (`exp_name`).
    let f = x(
        "Math.purs",
        "module Math where\n\nimport Data.List (sort)\nimport Prelude\n\ndouble n = helper n\n\nhelper n = n\n",
    );
    assert_eq!(imports(&f), [("Data.List", "List"), ("Prelude", "Prelude")]);
    assert_eq!(callees(&f), [("helper", "t.Math.double")]);
}

#[test]
fn purescript_class_declaration_has_no_name_branch() {
    let f = x(
        "Math.purs",
        "module Math where\n\ndata Shape = Circle Number\n\nclass Show a where\n  show :: a -> String\n",
    );
    assert_eq!(labels(&f, "Class"), ["Shape"]);
}

// ------------------------------------------------------------- ReScript

#[test]
fn rescript_names_an_arrow_function_by_its_let_binding() {
    // extract_defs.c:861: the anonymous callback has no name.
    let f = x(
        "u.res",
        "let sum = (arr) => Array.reduce(arr, 0, (acc, x) => acc + x)\nlet f = x => sum(x)\n",
    );
    assert_eq!(labels(&f, "Function"), ["sum", "f"]);
    assert_eq!(callees(&f), [("Array.reduce", "t.u.sum"), ("sum", "t.u.f")]);
}

#[test]
fn rescript_names_a_type_by_its_binding_and_walks_module_members() {
    // extract_defs.c:8072; a `module_declaration` has no name branch.
    let f = x(
        "u.res",
        "type color = Red | Green\nmodule M = {\n  let g = (x) => x\n}\n",
    );
    assert_eq!(labels(&f, "Class"), ["color"]);
    assert_eq!(labels(&f, "Function"), ["g"]);
}

#[test]
fn rescript_open_statement_text_is_the_import() {
    // extract_imports.c:4028: no path field, so the text after the first word.
    let f = x("u.res", "open Belt\nopen Belt.Array\n");
    assert_eq!(imports(&f), [("Belt", "Belt"), ("Belt.Array", "Array")]);
}

// ----------------------------------------------------------------- Agda

#[test]
fn agda_signature_and_body_clause_are_one_function() {
    // extract_defs.c:965: only the signature's `lhs` has a `function_name`.
    let f = x("S.agda", "double : Nat -> Nat\ndouble n = add n n\n");
    assert_eq!(labels(&f, "Function"), ["double"]);
}

#[test]
fn agda_body_clause_scopes_its_calls() {
    // extract_unified.c:1056, extract_calls.c:1442.
    let f = x(
        "S.agda",
        "double : Nat -> Nat\ndouble n = add n n\n\nadd : Nat -> Nat -> Nat\nadd a b = a\n",
    );
    assert_eq!(callees(&f), [("add", "t.S.double")]);
}

#[test]
fn agda_names_data_and_record_by_their_name_child() {
    // extract_defs.c:7976; the constructors are functions.
    let f = x(
        "S.agda",
        "data Shape : Set where\n  Circle : Shape\n\nrecord P : Set where\n  field x : Nat\n",
    );
    assert_eq!(labels(&f, "Class"), ["Shape", "P"]);
    assert_eq!(labels(&f, "Function"), ["Circle"]);
}

#[test]
fn agda_an_expr_in_a_definition_role_is_no_call() {
    // extract_calls.c:757: a signature type and an operator expression.
    let f = x("S.agda", "len : List Nat -> Nat\nlen xs = double (len xs)\n");
    assert_eq!(callees(&f), [("double", "t.S.len"), ("len", "t.S.len")]);
}

#[test]
fn agda_imports_use_the_text_of_the_open_node() {
    // extract_imports.c:4028: `open import X` keeps the word `import`.
    let f = x("S.agda", "open import Data.Nat\nimport Utils\n");
    assert_eq!(imports(&f), [("import Data.Nat", "Nat"), ("Utils", "Utils")]);
}

// ----------------------------------------------------------------- Lean

#[cfg(feature = "lang-lean")]
#[test]
fn lean_binder_types_are_no_calls_and_value_applies_are() {
    // extract_calls.c:117, 2217.
    let f = x(
        "T.lean",
        "def listLen (xs : List Nat) : Nat := 0\ndef g (n : Nat) : Nat := h n\n",
    );
    let c: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    assert_eq!(c, ["h"]);
}

#[cfg(feature = "lang-lean")]
#[test]
fn lean_definitions_and_structures() {
    // extract_defs.c:524.
    let f = x(
        "T.lean",
        "structure S where\n  x : Nat\n\ndef add (x y : Nat) : Nat := x + y\ntheorem t (a : Nat) : a = a := rfl\nabbrev N := Nat\n",
    );
    assert_eq!(labels(&f, "Function"), ["add", "t", "N"]);
    assert_eq!(labels(&f, "Class"), ["S"]);
}

#[cfg(feature = "lang-lean")]
#[test]
fn lean_imports_are_the_module_field() {
    // extract_imports.c:3862.
    let f = x("T.lean", "import Std.Data.List.Basic\nimport Mathlib.Tactic\n");
    assert_eq!(
        imports(&f),
        [("Std.Data.List.Basic", "Basic"), ("Mathlib.Tactic", "Tactic")]
    );
}

// ------------------------------------------- Racket, Scheme, and Clojure

#[test]
fn lisp_def_heads_give_labels() {
    // extract_defs.c:12273.
    let f = x(
        "a.rkt",
        "(struct point (x y))\n(define (f a) a)\n(define v 3)\n(define-record-type pt (mk x) pt? (x px))\n",
    );
    assert_eq!(labels(&f, "Struct"), ["point", "pt"]);
    assert_eq!(labels(&f, "Function"), ["f", "v"]);
    let f = x(
        "a.clj",
        "(defprotocol P (m [x]))\n(definterface I)\n(defrecord R [a])\n(defn g [] 1)\n",
    );
    assert_eq!(labels(&f, "Interface"), ["P", "I"]);
    assert_eq!(labels(&f, "Struct"), ["R"]);
    assert_eq!(labels(&f, "Function"), ["g"]);
}

#[test]
fn lisp_walk_does_not_descend_into_a_definition() {
    // extract_defs.c:12544: the list is also a function node type, so the walk
    // continues without descending (the comment there says otherwise).
    let f = x("a.scm", "(define (outer) (define (inner) 1) (inner))\n");
    assert_eq!(labels(&f, "Function"), ["outer"]);
}

#[test]
fn lisp_signature_list_and_parameters_are_no_calls() {
    // extract_calls.c:745, 612.
    let f = x("a.scm", "(define (add a b) (+ a b))\n(define (run) (add 1 2))\n");
    assert_eq!(callees(&f), [("+", "t.a.add"), ("add", "t.a.run")]);
}

#[test]
fn lisp_scope_is_named_by_the_definition_head() {
    // extract_unified.c:512.
    let f = x("a.clj", "(defn greet [n] (str n))\n(println (greet 1))\n");
    assert_eq!(
        callees(&f),
        [("str", "t.a.greet"), ("println", "t.a"), ("greet", "t.a")]
    );
}

#[test]
fn clojure_ns_clauses_and_plain_import_heads_give_imports() {
    // extract_imports.c:2690.
    let f = x(
        "a.clj",
        "(ns app.core\n  (:require [app.util :as u]\n            [clojure.string :as s])\n  (:use app.io))\n",
    );
    assert_eq!(
        imports(&f),
        [("app.util", "util"), ("clojure.string", "string"), ("app.io", "io")]
    );
}

#[test]
fn racket_require_forms() {
    // extract_imports.c:2578, 2781: a list module is the text without parens.
    let f = x(
        "a.rkt",
        "(require racket/list)\n(require (only-in racket/math pi))\n(require \"math.rkt\")\n",
    );
    assert_eq!(
        imports(&f),
        [
            ("racket/list", "list"),
            ("only-in racket/math pi", "math pi"),
            ("math.rkt", "rkt")
        ]
    );
}

#[test]
fn scheme_import_and_quoted_require() {
    let f = x("a.scm", "(import (rnrs io ports))\n(require 'json)\n");
    assert_eq!(imports(&f), [("rnrs io ports", "rnrs io ports"), ("json", "json")]);
}

// ---------------------------------------------------------- Common Lisp

#[test]
fn commonlisp_defun_is_named_by_its_header_and_lambda_lists_are_no_calls() {
    // extract_defs.c:501, extract_calls.c:635.
    let f = x(
        "m.lisp",
        "(defun add (a b) (+ a b))\n(defun mul (a b) (add a b))\n(defmacro w (c &body b) `(if ,c (progn ,@b)))\n",
    );
    assert_eq!(labels(&f, "Function"), ["add", "mul", "w"]);
    assert_eq!(callees(&f), [("+", "t.m.add"), ("add", "t.m.mul"), ("progn", "t.m.w")]);
}

#[test]
fn commonlisp_defpackage_and_require_give_imports() {
    // extract_imports.c:2705: `(:use ...)` heads are keyword literals.
    let f = x(
        "m.lisp",
        "(defpackage :main (:use :cl :util) (:export :run))\n(in-package :main)\n(require :asdf)\n",
    );
    assert_eq!(imports(&f), [("cl", "cl"), ("util", "util"), ("asdf", "asdf")]);
}

// ---------------------------------------------------------- Emacs Lisp

#[test]
fn emacslisp_parameter_lists_are_no_calls_and_require_quotes_unwrap() {
    // extract_calls.c:639, extract_imports.c:2781.
    let f = x(
        "i.el",
        "(require 'subr-x)\n(defun greet (name)\n  (message \"Hi %s\" name))\n(defun main ()\n  (greet \"w\"))\n",
    );
    assert_eq!(callees(&f), [("message", "t.i.greet"), ("greet", "t.i.main")]);
    assert_eq!(imports(&f), [("subr-x", "subr-x")]);
}

// --------------------------------------------------------------- Fennel

#[test]
fn fennel_requires_bind_inside_other_forms() {
    // extract_imports.c:2795: the walk descends into every list.
    let f = x("a.fnl", "(local util (require :util))\n(fn f [x] (g x))\n");
    assert_eq!(imports(&f), [("util", "util")]);
    assert_eq!(callees(&f), [("g", "t.a.f")]);
}

// ---------------------------------------------------------------- Janet

#[test]
fn janet_def_heads_give_functions_and_classes() {
    // extract_defs.c:12152.
    let f = x(
        "a.janet",
        "(defn foo [] (bar))\n(def x 1)\n(defstruct s)\n(deftype ty)\n(import ./util :as u)\n",
    );
    assert_eq!(labels(&f, "Function"), ["foo", "x"]);
    assert_eq!(labels(&f, "Class"), ["s", "ty"]);
    assert!(f.imports.is_empty() && f.calls.is_empty());
}

// ------------------------------------------------------------- Chialisp

#[test]
fn chialisp_labels_and_the_module_name() {
    // extract_defs.c:12273.
    let f = x(
        "p/my.clsp",
        "(mod (ARG)\n  (defconstant TWO 2)\n  (embed-file DATA bin \"a.bin\")\n  (defmacro m (x) x)\n  (defun f (x) x)\n)\n",
    );
    assert_eq!(labels(&f, "Module"), ["p/my.clsp", "my"]);
    assert_eq!(labels(&f, "Constant"), ["TWO", "DATA"]);
    assert_eq!(labels(&f, "Macro"), ["m"]);
    assert_eq!(labels(&f, "Function"), ["f"]);
}

#[test]
fn chialisp_calls_skip_operators_binders_and_quotes() {
    // extract_calls.c:696, 812, helpers.c:214.
    let f = x(
        "a.clsp",
        "(mod (A)\n  (defun fn1 (x y) (+ (g x) (let ((z 1)) (h z))))\n  (defun g (x) (q . (ghost x)))\n  (fn1 A 1)\n)\n",
    );
    let names: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    assert_eq!(names, ["g", "h", "fn1"]);
}

#[test]
fn chialisp_include_sigils_and_embedded_files() {
    // extract_imports.c:2745.
    let f = x(
        "s.clsp",
        "(mod ()\n  (include *standard-cl-26*)\n  (include curry.clib)\n  (compile-file N \"b.clvm\")\n)\n",
    );
    assert_eq!(imports(&f), [("curry.clib", "clib"), ("b.clvm", "clvm")]);
}

#[test]
fn chialisp_definition_head_inside_a_quote_defines_nothing() {
    // extract_defs.c:12309.
    let f = x("a.clib", "(\n  (defmacro e () (q . (defun ghost (x) x)))\n)\n");
    assert_eq!(labels(&f, "Macro"), ["e"]);
    assert!(labels(&f, "Function").is_empty());
}
