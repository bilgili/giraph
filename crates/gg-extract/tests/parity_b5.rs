//! Batch B5 parity suite (US-006): ports of the pinned upstream tests that
//! extract Haskell, OCaml, Elm, PureScript, ReScript, Agda, Lean, Racket,
//! Scheme, Common Lisp, Clojure, Emacs Lisp, Fennel, Janet, and Chialisp.
//! The inventory is in `PORTING.md`, section "Batch B5".
//!
//! Upstream tests that run the index pipeline (`cbm_store_t`, `index_repository`)
//! assert node counts and edges. The port keeps the extraction facts behind
//! them: a node is a distinct QN of a definition, and an upstream `Function` or
//! type-like count is the count of those definitions. The pipeline half is N/A
//! with a reason letter of design D4.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{FileFacts, QnCtx, extract, kind_for_label, registry};

// ---------------------------------------------------------------- helpers

/// `extract(src, lang, proj, path)` of upstream; the port selects the grammar
/// from the extension of `path`.
fn x(proj: &str, path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: proj }).unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

fn has_def_any(f: &FileFacts, name: &str) -> bool {
    f.defs.iter().any(|d| d.name == name)
}

/// Substring match, as upstream `has_call`.
fn has_call(f: &FileFacts, callee: &str) -> bool {
    f.calls.iter().any(|c| c.callee_name.contains(callee))
}

/// Substring match on the module path, as upstream `has_import`.
fn has_import(f: &FileFacts, path_substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(path_substr))
}

fn count_defs_named(f: &FileFacts, name: &str) -> usize {
    f.defs.iter().filter(|d| d.name == name).count()
}

/// Nodes with the label: the distinct QNs of its definitions (the store keeps
/// one node per QN).
fn nodes(f: &FileFacts, label: &str) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// Type-like nodes (`gpd_type_nodes`): the labels that map to the class kind.
fn type_nodes(f: &FileFacts) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label != "Module" && kind_for_label(&d.label) == Some(gg_extract::Kind::Class))
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// The language row that claims `path` (`cbm_language_for_extension`).
fn lang_of(path: &str) -> Option<&'static str> {
    registry().for_path(path).map(|p| p.name())
}

enum Disp {
    /// Ported: the function holds the upstream snippet and assertions.
    Port(fn()),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the
    /// upstream assertion that justifies it.
    Na(char, &'static str),
}

struct Case {
    /// Unique, stable: `<file prefix>:<line>` of the TEST block, plus `#<row>`
    /// for table rows.
    id: &'static str,
    /// Upstream test name, or the table row.
    name: &'static str,
    lang: &'static str,
    disp: Disp,
    /// What a partial port omits.
    note: &'static str,
}

const fn port(id: &'static str, name: &'static str, lang: &'static str, f: fn()) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Port(f),
        note: "",
    }
}

const fn port_note(id: &'static str, name: &'static str, lang: &'static str, f: fn(), note: &'static str) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Port(f),
        note,
    }
}

const fn na(id: &'static str, name: &'static str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

/// Run one case body; `Err` carries the panic text.
fn run(f: fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

// ------------------------------------------------- test_extraction.c cases

fn ext_haskell_function() {
    let r = x(
        "t",
        "Math.hs",
        "add :: Int -> Int -> Int\nadd x y = x + y\n\nmultiply :: Int -> Int -> Int\nmultiply x y = x * y\n",
    );
    assert!(has_def(&r, "Function", "add"));
    assert!(!r.parse_incomplete);
}

fn ext_ocaml_function() {
    let r = x("t", "math.ml", "let add x y = x + y\nlet multiply x y = x * y\n");
    assert!(has_def(&r, "Function", "add"));
}

#[cfg(feature = "lang-lean")]
fn ext_lean_function() {
    let r = x("t", "Math.lean", "def add (x y : Nat) : Nat := x + y\n");
    assert!(has_def(&r, "Function", "add"));
}

const CHIALISP_PUZZLE: &str = "; a Chialisp puzzle\n(mod (ARG)\n  (include condition_codes.clib)\n  (defconstant TWO 2)\n  (defconstant HASH (sha256 1))\n  (defun-inline square (x) (* x x))\n  (defun apply_twice (v) (square (square v)))\n  (defmacro assert items (f items))\n  (apply_twice ARG)\n)\n";

fn ext_chialisp_puzzle_defs_and_labels() {
    let r = x("t", "puzzles/my_puzzle.clsp", CHIALISP_PUZZLE);
    assert!(!r.parse_incomplete);
    // `mod` has no name of its own: the puzzle is named by its file.
    assert!(has_def(&r, "Module", "my_puzzle"));
    // The defs are nested inside `(mod ...)`.
    assert!(has_def(&r, "Function", "square"));
    assert!(has_def(&r, "Function", "apply_twice"));
    assert!(has_def(&r, "Macro", "assert"));
    // `defconstant` binds an arbitrary expression.
    assert!(has_def(&r, "Constant", "TWO"));
    assert!(has_def(&r, "Constant", "HASH"));
    // A dotted include filename resolves as one symbol.
    assert!(has_import(&r, "condition_codes.clib"));
    // Real calls survive; CLVM primitives and def heads are no calls.
    assert!(has_call(&r, "square"));
    assert!(has_call(&r, "apply_twice"));
    assert!(!has_call(&r, "sha256"));
    assert!(!has_call(&r, "defun"));
    assert!(!has_call(&r, "mod"));
    assert!(!has_call(&r, "include"));
    // A parameter list binds; it does not invoke.
    assert!(!has_call(&r, "x"));
    assert!(!has_call(&r, "v"));
    assert!(!has_call(&r, "items"));
}

fn ext_chialisp_comment_line_endings() {
    let lf = "(mod (A)\n; note\n(defun f (x) x)\n)\n";
    let crlf = "(mod (A)\r\n; note\r\n(defun f (x) x)\r\n)\r\n";
    let eof = "(mod (A)\n(defun f (x) x)\n)\n; trailing comment, no newline";
    for src in [lf, crlf, eof] {
        let r = x("t", "c.clsp", src);
        assert!(!r.parse_incomplete);
        assert!(has_def(&r, "Function", "f"));
    }
}

fn ext_chialisp_library_defs_and_quoted_data() {
    let src = "(\n  (defconstant TWO 2)\n  (defmacro emit () (q . (defun ghost (x) (real_helper x))))\n  (defun real_helper (x) (+ x TWO))\n)\n";
    let r = x("t", "curry.clib", src);
    assert!(has_def(&r, "Constant", "TWO"));
    assert!(has_def(&r, "Macro", "emit"));
    assert!(has_def(&r, "Function", "real_helper"));
    assert!(!has_def_any(&r, "ghost"));
    assert!(!has_call(&r, "real_helper"));
}

fn ext_chialisp_export_names_do_not_duplicate_defs() {
    let src = "(\n  (defun foo (x) x)\n  (export foo)\n)\n";
    let r = x("t", "e.clsp", src);
    assert_eq!(count_defs_named(&r, "foo"), 1);
    assert!(!has_call(&r, "export"));
    assert!(!has_call(&r, "foo"));
}

fn ext_chialisp_comment_before_def_head_keeps_the_name() {
    let src =
        "(mod ()\n  (defun ; why this exists\n     documented (x) (* x 2))\n  (defun caller () (documented 21))\n)\n";
    let r = x("t", "d.clsp", src);
    assert!(has_def(&r, "Function", "documented"));
    assert!(has_def(&r, "Function", "caller"));
    assert!(has_call(&r, "documented"));
    // Call scope and definition agree on the name.
    assert!(
        r.calls
            .iter()
            .any(|c| c.callee_name == "documented" && c.enclosing_func_qn == "t.d.caller")
    );
}

fn ext_chialisp_dialect_sigil_is_not_a_file_import() {
    let src = "(mod ()\n  (include *standard-cl-26*)\n  (include curry.clib)\n)\n";
    let r = x("t", "s.clsp", src);
    assert!(has_import(&r, "curry.clib"));
    assert!(!has_import(&r, "standard-cl-26"));
}

fn ext_elm_function() {
    let r = x("t", "Math.elm", "add x y = x + y\nmultiply x y = x * y\n");
    assert!(has_def(&r, "Function", "add"));
}

fn ext_emacs_lisp_defun() {
    let r = x(
        "t",
        "init.el",
        "(defun greet (name)\n  (message \"Hello %s\" name))\n(defun main ()\n  (greet \"World\"))\n",
    );
    assert!(has_def(&r, "Function", "greet"));
    assert!(has_def(&r, "Function", "main"));
}

fn ext_emacs_lisp_defvar() {
    let r = x(
        "t",
        "vars.el",
        "(defvar my-count 0 \"A counter.\")\n(defcustom my-name \"World\" \"The name.\"\n  :type 'string)\n",
    );
    assert!(!r.defs.is_empty());
}

fn ext_haskell_data_type() {
    let r = x(
        "t",
        "Shape.hs",
        "data Shape = Circle Double | Rectangle Double Double\narea :: Shape -> Double\narea (Circle r) = pi * r * r\narea (Rectangle w h) = w * h\n",
    );
    assert!(!r.defs.is_empty());
}

fn ext_clojure_function() {
    let r = x(
        "t",
        "core.clj",
        "(ns greeter.core)\n(defn greet [name]\n  (str \"Hello \" name))\n(defn -main [& args]\n  (println (greet \"World\")))\n",
    );
    // Upstream asserts nothing about the defs (comment: "known limitation").
    // The extractor finds the two `defn` forms.
    assert!(has_def(&r, "Function", "greet"));
    assert!(has_def(&r, "Function", "-main"));
}

#[cfg(feature = "lang-lean")]
fn ext_lean_parse() {
    let r = x(
        "t",
        "Comm.lean",
        "theorem add_comm (a b : Nat) : a + b = b + a := by omega\n",
    );
    assert!(!r.parse_incomplete);
    assert!(has_def(&r, "Function", "add_comm"));
}

#[cfg(feature = "lang-lean")]
fn ext_lean_call() {
    let r = x(
        "t",
        "Fib.lean",
        "def fib : Nat \u{2192} Nat\n  | 0 => 1\n  | 1 => 1\n  | n + 2 => fib (n + 1) + fib n\n",
    );
    assert!(!r.parse_incomplete);
    assert!(!r.calls.is_empty());
    assert!(has_call(&r, "fib"));
}

#[cfg(feature = "lang-lean")]
fn ext_lean_type_annotation_not_call() {
    let r = x(
        "t",
        "Types.lean",
        "def listLen (xs : List Nat) : Nat := 0\ndef greet : IO Unit := IO.println \"hi\"\n",
    );
    // "List" in binder type position is no call.
    assert!(r.calls.iter().all(|c| c.callee_name != "List"));
    // IO.println in the body is one.
    assert!(r.calls.iter().any(|c| c.callee_name.contains("println")));
}

fn ext_commonlisp_defun() {
    let r = x("test", "hello.lisp", "(defun hello () \"world\")\n");
    // Upstream comment: "known limitation: grammar produces list_lit". The
    // crate grammar has `defun` nodes, so the function is found.
    assert!(has_def(&r, "Function", "hello"));
}

fn ext_commonlisp_multiple_functions() {
    let r = x(
        "test",
        "math.lisp",
        "(defun add (a b) (+ a b))\n(defun mul (a b) (* a b))\n",
    );
    assert!(has_def(&r, "Function", "add"));
    assert!(has_def(&r, "Function", "mul"));
}

fn ext_commonlisp_defmacro() {
    let r = x(
        "test",
        "macros.lisp",
        "(defmacro when2 (condition &body body)\n  `(if ,condition (progn ,@body)))\n",
    );
    assert!(!r.parse_incomplete);
    assert!(has_def(&r, "Function", "when2"));
}

// -------------------------------------------- test_grammar_imports.c rows

fn gi_haskell() {
    let r = x(
        "imp",
        "a.hs",
        "module Main where\n\nimport Data.List (sort)\nimport qualified Data.Map as Map\n\nmain :: IO ()\nmain = print (sort [3, 1, 2])\n",
    );
    assert!(r.imports.len() >= 2);
    assert!(has_import(&r, "Data.List") && has_import(&r, "Data.Map"));
}

#[cfg(feature = "lang-lean")]
fn gi_lean() {
    let r = x(
        "imp",
        "imports.lean",
        "import Std.Data.List.Basic\nimport Mathlib.Tactic\n\ndef hello : String := \"world\"\n",
    );
    assert!(r.imports.len() >= 2);
}

fn gi_ocaml() {
    let r = x(
        "imp",
        "a.ml",
        "open List\nopen String\n\nlet greet name = String.cat \"Hi \" name\n",
    );
    assert!(r.imports.len() >= 2);
}

// ---------------------------------------- test_grammar_regression.c rows

/// A row: `defs >= min_defs` and the expected names (`grammar_regression_all`).
fn gr(path: &str, src: &str, min_defs: usize, expect: &[&str]) {
    let r = x("reg", path, src);
    assert!(r.defs.len() >= min_defs, "defs={} < min={min_defs}", r.defs.len());
    for e in expect {
        assert!(has_def_any(&r, e), "missing def '{e}'");
    }
}

fn gr_agda() {
    gr("a.agda", "module M where\nfoo : Set\nfoo = Set\n", 0, &[]);
}
fn gr_clojure() {
    gr("a.clj", "(defn foo [] 1)\n(defn bar [] 2)\n", 1, &[]);
}
fn gr_commonlisp() {
    gr("a.lisp", "(defun foo () 1)\n(defun bar () 2)\n", 1, &[]);
}
fn gr_emacslisp() {
    gr("a.el", "(defun foo () 1)\n(defun bar () 2)\n", 1, &[]);
}
fn gr_fennel() {
    gr("a.fnl", "(fn foo [] 1)\n(fn bar [] 2)\n", 1, &[]);
}
fn gr_haskell() {
    gr("a.hs", "foo :: Int\nfoo = 1\n", 1, &[]);
}
fn gr_ocaml() {
    gr("a.ml", "let foo () = 1\nlet bar () = 2\n", 1, &[]);
}
fn gr_purescript() {
    gr("a.purs", "foo :: Int\nfoo = 1\n", 0, &[]);
}
fn gr_racket() {
    gr("a.rkt", "(define (foo) 1)\n(define (bar) 2)\n", 1, &[]);
}
fn gr_rescript() {
    gr("a.res", "let foo = () => 1\nlet bar = () => 2\n", 1, &[]);
}
fn gr_scheme() {
    gr("a.scm", "(define (foo) 1)\n(define (bar) 2)\n", 1, &[]);
}
fn gr_chialisp() {
    gr(
        "a.clsp",
        "(mod (ARG)\n  (include condition_codes.clib)\n  (defconstant TWO 2)\n  (defun-inline square (x) (* x x))\n  (defmacro twice (v) (qq (+ (unquote v) (unquote v))))\n  (square ARG)\n)\n",
        3,
        &["square", "TWO", "twice"],
    );
}
fn gr_elm() {
    gr("a.elm", "module M exposing (..)\nfoo = 1\n", 0, &[]);
}
#[cfg(feature = "lang-lean")]
fn gr_lean() {
    gr("a.lean", "def foo : Nat := 1\ndef bar : Nat := 2\n", 0, &[]);
}
fn gr_janet() {
    gr("a.janet", "(defn foo [] 1)\n(defn bar [] 2)\n", 0, &[]);
}

// ------------------------------------------------ test_grammar_probe_a.c

fn gpa_clojure_functions() {
    let r = x(
        "lc",
        "core.clj",
        "(ns myapp.core)\n\n(defn greet [name]\n  (str \"Hello, \" name))\n\n(defn farewell [name]\n  (str \"Goodbye, \" name))\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}
fn gpa_clojure_defmulti() {
    let r = x(
        "lc",
        "dispatch.clj",
        "(ns myapp.dispatch)\n\n(defmulti area :shape)\n\n(defmethod area :circle [s]\n  (* Math/PI (:r s) (:r s)))\n\n(defmethod area :rect [s]\n  (* (:w s) (:h s)))\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}
fn gpa_clojure_defrecord() {
    let r = x(
        "lc",
        "model.clj",
        "(ns myapp.model)\n\n(defrecord Point [x y])\n\n(defn make-point [x y] (->Point x y))\n",
    );
    assert!(!r.defs.is_empty());
    assert!(has_def(&r, "Struct", "Point"));
}
fn gpa_commonlisp_functions() {
    let r = x(
        "lc",
        "math.lisp",
        "(defun square (x)\n  (* x x))\n\n(defun cube (x)\n  (* x (square x)))\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}
fn gpa_commonlisp_defmacro() {
    let r = x(
        "lc",
        "macros.lisp",
        "(defmacro when-positive (n &body body)\n  `(when (> ,n 0) ,@body))\n\n(defun use-macro (x)\n  (when-positive x\n    (format t \"positive~%\")))\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}
fn gpa_commonlisp_defstruct() {
    let r = x(
        "lc",
        "types.lisp",
        "(defstruct point\n  (x 0)\n  (y 0))\n\n(defun make-pt (a b)\n  (make-point :x a :y b))\n",
    );
    assert!(!r.defs.is_empty());
}
fn gpa_emacslisp_functions() {
    let r = x(
        "lc",
        "util.el",
        "(defun el-square (x)\n  \"Return X squared.\"\n  (* x x))\n\n(defun el-cube (x)\n  \"Return X cubed.\"\n  (* x (el-square x)))\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}
fn gpa_emacslisp_defvar() {
    let r = x(
        "lc",
        "config.el",
        "(defvar my-config-max 100\n  \"Maximum value for config.\")\n\n(defconst my-version \"1.0\"\n  \"Package version.\")\n\n(defun my-get-max () my-config-max)\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}
fn gpa_fennel_functions() {
    let r = x(
        "lc",
        "ops.fnl",
        "(fn add [a b]\n  (+ a b))\n\n(fn mul [a b]\n  (* a b))\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}
fn gpa_fennel_lambda() {
    let r = x(
        "lc",
        "lambdas.fnl",
        "(fn double [x] (* 2 x))\n(fn square [x] (* x x))\n(fn cube [x] (* x x x))\n",
    );
    assert!(nodes(&r, "Function") >= 3);
}

// ------------------------------------------------ test_grammar_probe_b.c

fn gpb_racket_function_nodes() {
    let r = x(
        "lc",
        "math.rkt",
        "#lang racket\n\n(define (square x) (* x x))\n\n(define (cube x) (* x (square x)))\n\n(define (sum-of-squares a b)\n  (+ (square a) (square b)))\n\n(define (hypotenuse a b)\n  (sqrt (sum-of-squares a b)))\n",
    );
    // Upstream counts callable nodes (Function and Method).
    assert!(nodes(&r, "Function") >= 1);
    for n in ["square", "cube", "sum-of-squares", "hypotenuse"] {
        assert!(has_def(&r, "Function", n), "{n}");
    }
}
fn gpb_racket_struct_node() {
    let r = x(
        "lc",
        "point.rkt",
        "#lang racket\n\n(struct point (x y) #:transparent)\n\n(struct circle (center radius) #:transparent)\n\n(define (distance p1 p2)\n  (let ([dx (- (point-x p2) (point-x p1))]\n        [dy (- (point-y p2) (point-y p1))])\n    (sqrt (+ (* dx dx) (* dy dy)))))\n",
    );
    assert!(type_nodes(&r) >= 1);
    assert!(has_def(&r, "Struct", "point") && has_def(&r, "Struct", "circle"));
}
fn gpb_racket_require_import_extracted() {
    let r = x(
        "lc",
        "utils.rkt",
        "#lang racket\n\n(require racket/list)\n(require racket/string)\n(require (only-in racket/math pi))\n\n(define (circle-area r)\n  (* pi r r))\n\n(define (join-words words)\n  (string-join words \" \"))\n",
    );
    assert!(!r.imports.is_empty());
    assert!(has_import(&r, "racket/list") && has_import(&r, "racket/string"));
}
fn gpb_rescript_function_nodes() {
    let r = x(
        "lc",
        "math.res",
        "let square = (x: float) => x *. x\n\nlet cube = (x: float) => x *. square(x)\n\nlet clamp = (v: float, lo: float, hi: float) =>\n  if v < lo { lo } else if v > hi { hi } else { v }\n",
    );
    assert!(nodes(&r, "Function") >= 1);
    for n in ["square", "cube", "clamp"] {
        assert!(has_def(&r, "Function", n), "{n}");
    }
}
fn gpb_rescript_type_node() {
    let r = x(
        "lc",
        "types.res",
        "type color = Red | Green | Blue\n\ntype point = {\n  x: float,\n  y: float,\n}\n\nlet origin: point = {x: 0.0, y: 0.0}\n\nlet to_hex = (c: color) =>\n  switch c {\n  | Red => \"#ff0000\"\n  | Green => \"#00ff00\"\n  | Blue => \"#0000ff\"\n  }\n",
    );
    assert!(type_nodes(&r) >= 1);
    assert!(has_def_any(&r, "color") && has_def_any(&r, "point"));
}
fn gpb_rescript_open_import_extracted() {
    let r = x(
        "lc",
        "utils.res",
        "open Belt\nopen Belt.Array\n\nlet sum = (arr: array<int>) =>\n  Array.reduce(arr, 0, (acc, x) => acc + x)\n\nlet max_val = (arr: array<int>) =>\n  Array.reduce(arr, Int.min_int, (acc, x) => if x > acc { x } else { acc })\n",
    );
    assert!(!r.imports.is_empty());
    assert!(has_import(&r, "Belt") && has_import(&r, "Belt.Array"));
}

// ------------------------------------------------ test_grammar_probe_c.c

fn gpc_scheme_function_nodes() {
    let r = x(
        "lc",
        "a.scm",
        "(define (compute x)\n  (* x x))\n\n(define (display-result n)\n  (display n)\n  (newline))\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}
fn gpc_scheme_import_not_extracted() {
    // Upstream comment: "no import_types configured; extraction yields 0
    // imports; CURRENTLY FAILS". The extractor reads `import` lists.
    let r = x(
        "lc",
        "a.scm",
        "(import (rnrs io ports))\n(import (srfi srfi-1))\n\n(define (run) (display \"hi\"))\n",
    );
    assert!(!r.imports.is_empty());
}
fn gpc_scheme_require_not_extracted() {
    let r = x(
        "lc",
        "a.scm",
        "(require 'srfi/1)\n(require 'json)\n\n(define (run) (display 1))\n",
    );
    assert!(!r.imports.is_empty());
    assert!(has_import(&r, "srfi/1") && has_import(&r, "json"));
}
fn gpc_scheme_module_node() {
    let r = x("lc", "calc.scm", "(define (add a b) (+ a b))\n");
    assert!(nodes(&r, "Module") >= 1);
}

// ------------------------------------------------ test_grammar_probe_d.c

fn gpd_agda_function() {
    let r = x(
        "lc",
        "Nat.agda",
        "module Nat where\n\ndouble : Nat -> Nat\ndouble n = n + n\n\ntriple : Nat -> Nat\ntriple n = n + n + n\n",
    );
    assert!(nodes(&r, "Function") >= 1);
    assert!(has_def(&r, "Function", "double") && has_def(&r, "Function", "triple"));
    // The type signature and the body clause are one node (one QN).
    assert_eq!(count_defs_named(&r, "double"), 1);
}
fn gpd_agda_data_type() {
    let r = x(
        "lc",
        "Shape.agda",
        "module Shape where\n\ndata Shape : Set where\n  Circle : Shape\n  Square : Shape\n\narea : Shape -> Nat\narea Circle = 1\narea Square = 2\n",
    );
    assert!(type_nodes(&r) >= 1);
    assert!(has_def(&r, "Class", "Shape"));
}
fn gpd_elm_function() {
    let r = x(
        "lc",
        "Math.elm",
        "module Math exposing (..)\n\ndouble : Int -> Int\ndouble n = n * 2\n\ntriple : Int -> Int\ntriple n = n * 3\n",
    );
    assert!(nodes(&r, "Function") >= 1);
    assert!(has_def(&r, "Function", "double") && has_def(&r, "Function", "triple"));
}
fn gpd_elm_type_alias() {
    let r = x(
        "lc",
        "Types.elm",
        "module Types exposing (..)\n\ntype alias Point = { x : Float, y : Float }\n\ntype Shape\n    = Circle Float\n    | Rectangle Float Float\n\narea : Shape -> Float\narea s =\n    case s of\n        Circle r -> 3.14159 * r * r\n        Rectangle w h -> w * h\n",
    );
    assert!(type_nodes(&r) >= 1);
    assert!(has_def(&r, "Type", "Point") && has_def(&r, "Class", "Shape"));
}
fn gpd_janet_no_crash() {
    let r = x(
        "lc",
        "math.janet",
        "(defn double [n] (* 2 n))\n\n(defn square [n] (* n n))\n",
    );
    assert!(!r.defs.is_empty());
}
fn gpd_janet_function_extraction_gap() {
    // Upstream comment: "empty func_types in spec; expected RED". The
    // `par_tup_lit` def branch (extract_defs.c:12562) extracts the forms.
    let r = x(
        "lc",
        "ops.janet",
        "(defn add [a b] (+ a b))\n(defn sub [a b] (- a b))\n(defn mul [a b] (* a b))\n",
    );
    assert!(nodes(&r, "Function") >= 1);
    for n in ["add", "sub", "mul"] {
        assert!(has_def(&r, "Function", n), "{n}");
    }
}
#[cfg(feature = "lang-lean")]
fn gpd_lean_def_functions() {
    let r = x(
        "lc",
        "math.lean",
        "def double (n : Nat) : Nat := n * 2\n\ndef square (n : Nat) : Nat := n * n\n",
    );
    assert!(nodes(&r, "Function") >= 2);
}
#[cfg(feature = "lang-lean")]
fn gpd_lean_theorem() {
    let r = x(
        "lc",
        "proofs.lean",
        "theorem add_comm (a b : Nat) : a + b = b + a := by\n  omega\n\ntheorem mul_comm (a b : Nat) : a * b = b * a := by\n  omega\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}
#[cfg(feature = "lang-lean")]
fn gpd_lean_structure_type() {
    let r = x(
        "lc",
        "types.lean",
        "structure Point where\n  x : Float\n  y : Float\n\ndef origin : Point := { x := 0, y := 0 }\n",
    );
    assert!(type_nodes(&r) >= 1);
}
fn gpd_purescript_function() {
    let r = x(
        "lc",
        "Math.purs",
        "module Math where\n\ndouble :: Int -> Int\ndouble n = n * 2\n\nsquare :: Int -> Int\nsquare n = n * n\n",
    );
    assert!(nodes(&r, "Function") >= 1);
    assert!(has_def(&r, "Function", "double") && has_def(&r, "Function", "square"));
}
fn gpd_purescript_data_type() {
    let r = x(
        "lc",
        "Types.purs",
        "module Types where\n\ndata Shape\n  = Circle Number\n  | Rectangle Number Number\n\ntype Alias = Shape\n\narea :: Shape -> Number\narea (Circle r) = 3.14159 * r * r\narea (Rectangle w h) = w * h\n",
    );
    assert!(type_nodes(&r) >= 1);
    assert!(has_def_any(&r, "Shape"));
}

// ------------------------------------- test_node_creation_probe.c, cv tests

fn ncp_haskell_functions_calls() {
    let r = x(
        "lc",
        "math.hs",
        "module Math where\n\nsquare :: Int -> Int\nsquare x = x * x\n\ncube :: Int -> Int\ncube x = x * square x\n\nrun :: Int -> Int\nrun n = cube n + square n\n",
    );
    assert!(nodes(&r, "Function") >= 1);
    assert!(!r.calls.is_empty());
}
fn ncp_haskell_data_type() {
    let r = x(
        "lc",
        "tree.hs",
        "module Tree where\n\ndata Tree a = Leaf | Node (Tree a) a (Tree a)\n\ninsert :: Ord a => a -> Tree a -> Tree a\ninsert x Leaf = Node Leaf x Leaf\ninsert x (Node l v r)\n    | x < v    = Node (insert x l) v r\n    | x > v    = Node l v (insert x r)\n    | otherwise = Node l v r\n\ndepth :: Tree a -> Int\ndepth Leaf = 0\ndepth (Node l _ r) = 1 + max (depth l) (depth r)\n",
    );
    assert!(nodes(&r, "Function") >= 1);
}
fn ncp_ocaml_functions_calls() {
    let r = x(
        "lc",
        "math.ml",
        "let square x = x * x\n\nlet cube x = x * square x\n\nlet sum_squares a b = square a + square b\n\nlet () =\n    let _ = cube 3 in\n    let _ = sum_squares 3 4 in\n    ()\n",
    );
    assert!(nodes(&r, "Function") >= 2);
    assert!(!r.calls.is_empty());
}

/// The extraction half of `CV_ONE` (`cv_measure`): one `pick` node (one QN),
/// at least two spans of it, calls `pick` to `alpha` and to `beta`, and a call
/// `caller` to `pick`.
fn cv_check(path: &str, src: &str) {
    let r = x("t", path, src);
    let picks: Vec<_> = r.defs.iter().filter(|d| d.name == "pick").collect();
    assert_eq!(
        picks.iter().map(|d| d.qn.as_str()).collect::<BTreeSet<_>>().len(),
        1,
        "one pick QN"
    );
    assert!(picks.len() >= 2, "a span per branch: {}", picks.len());
    let calls = |from: &str, to: &str| {
        r.calls
            .iter()
            .any(|c| c.callee_name == to && c.enclosing_func_qn.ends_with(&format!(".{from}")))
    };
    assert!(calls("pick", "alpha"), "pick -> alpha");
    assert!(calls("pick", "beta"), "pick -> beta");
    assert!(calls("caller", "pick"), "caller -> pick");
}
fn cv_haskell_cpp() {
    cv_check(
        "Pick.hs",
        "{-# LANGUAGE CPP #-}\nmodule Pick where\nalpha :: Int -> Int\nalpha x = x\nbeta :: Int -> Int\nbeta x = x\n#if defined(mingw32_HOST_OS)\npick :: Int -> Int\npick x = alpha x\n#else\npick :: Int -> Int\npick x = beta x\n#endif\ncaller :: Int -> Int\ncaller x = pick x\n",
    );
}
fn cv_haskell_cpp_elif_nested() {
    cv_check(
        "Pick.hs",
        "{-# LANGUAGE CPP #-}\nmodule Pick where\nalpha :: Int -> Int\nalpha x = x\nbeta :: Int -> Int\nbeta x = x\n#if defined(mingw32_HOST_OS)\npick :: Int -> Int\npick x = x\n#elif defined(darwin_HOST_OS)\npick :: Int -> Int\npick x = alpha x\n#else\n# if WORD_SIZE_IN_BITS == 64\npick :: Int -> Int\npick x = x\n# else\npick :: Int -> Int\npick x = beta x\n# endif\n#endif\ncaller :: Int -> Int\ncaller x = pick x\n",
    );
}

// ------------------------------------------------------ test_language.c

fn lang_haskell() {
    assert_eq!(lang_of("a.hs"), Some("haskell"));
}
fn lang_ocaml() {
    assert_eq!(lang_of("a.ml"), Some("ocaml"));
}
fn lang_mli() {
    assert_eq!(lang_of("a.mli"), Some("ocaml"));
}
fn lang_clojure() {
    assert_eq!(lang_of("a.clj"), Some("clojure"));
}
fn lang_cljs() {
    assert_eq!(lang_of("a.cljs"), Some("clojure"));
}
fn lang_cljc() {
    assert_eq!(lang_of("a.cljc"), Some("clojure"));
}
fn lang_commonlisp() {
    assert_eq!(lang_of("a.lisp"), Some("commonlisp"));
}
fn lang_lsp() {
    assert_eq!(lang_of("a.lsp"), Some("commonlisp"));
}
fn lang_cl() {
    assert_eq!(lang_of("a.cl"), Some("commonlisp"));
}
fn lang_elm() {
    assert_eq!(lang_of("a.elm"), Some("elm"));
}
fn lang_emacslisp() {
    assert_eq!(lang_of("a.el"), Some("emacslisp"));
}
#[cfg(feature = "lang-lean")]
fn lang_lean() {
    assert_eq!(lang_of("a.lean"), Some("lean"));
}
fn lang_scheme() {
    assert_eq!(lang_of("a.scm"), Some("scheme"));
    assert_eq!(lang_of("a.ss"), Some("scheme"));
}
fn lang_chialisp() {
    assert_eq!(lang_of("a.clsp"), Some("chialisp"));
    assert_eq!(lang_of("a.clib"), Some("chialisp"));
    assert_eq!(lang_of("a.clinc"), Some("chialisp"));
    // .clj stays Clojure: the Chialisp extensions do not widen it.
    assert_eq!(lang_of("a.clj"), Some("clojure"));
}
fn lang_fennel() {
    assert_eq!(lang_of("a.fnl"), Some("fennel"));
}
fn lang_agda() {
    assert_eq!(lang_of("a.agda"), Some("agda"));
}
fn lang_racket() {
    assert_eq!(lang_of("a.rkt"), Some("racket"));
}
fn lang_rescript() {
    assert_eq!(lang_of("a.res"), Some("rescript"));
    assert_eq!(lang_of("a.resi"), Some("rescript"));
}
fn lang_purescript() {
    assert_eq!(lang_of("a.purs"), Some("purescript"));
}
fn lang_janet() {
    assert_eq!(lang_of("a.janet"), Some("janet"));
}

// ------------------------------------------------------------- the table

fn lean_cases() -> Vec<Case> {
    #[cfg(feature = "lang-lean")]
    {
        vec![
            port("ext:1874", "lean_function", "Lean", ext_lean_function),
            port("ext:3142", "lean_parse", "Lean", ext_lean_parse),
            port("ext:3152", "lean_call", "Lean", ext_lean_call),
            port(
                "ext:3165",
                "lean_type_annotation_not_call",
                "Lean",
                ext_lean_type_annotation_not_call,
            ),
            port("gi:lean", "grammar_imports_extracted lean", "Lean", gi_lean),
            port("gr:lean", "grammar_regression_all lean", "Lean", gr_lean),
            port("gpd:676", "probe_lean_def_functions", "Lean", gpd_lean_def_functions),
            port("gpd:688", "probe_lean_theorem", "Lean", gpd_lean_theorem),
            port("gpd:704", "probe_lean_structure_type", "Lean", gpd_lean_structure_type),
            port("lang:323", "lang_ext_lean", "Lean", lang_lean),
        ]
    }
    #[cfg(not(feature = "lang-lean"))]
    {
        Vec::new()
    }
}

fn all_cases() -> Vec<Case> {
    let mut v = vec![
        // test_extraction.c
        port("ext:1769", "haskell_function", "Haskell", ext_haskell_function),
        port("ext:1781", "ocaml_function", "OCaml", ext_ocaml_function),
        port(
            "ext:1966",
            "chialisp_puzzle_defs_and_labels",
            "Chialisp",
            ext_chialisp_puzzle_defs_and_labels,
        ),
        port(
            "ext:2007",
            "chialisp_comment_line_endings",
            "Chialisp",
            ext_chialisp_comment_line_endings,
        ),
        port(
            "ext:2026",
            "chialisp_library_defs_and_quoted_data",
            "Chialisp",
            ext_chialisp_library_defs_and_quoted_data,
        ),
        port(
            "ext:2047",
            "chialisp_export_names_do_not_duplicate_defs",
            "Chialisp",
            ext_chialisp_export_names_do_not_duplicate_defs,
        ),
        port(
            "ext:2071",
            "chialisp_comment_before_def_head_keeps_the_name",
            "Chialisp",
            ext_chialisp_comment_before_def_head_keeps_the_name,
        ),
        port(
            "ext:2090",
            "chialisp_dialect_sigil_is_not_a_file_import",
            "Chialisp",
            ext_chialisp_dialect_sigil_is_not_a_file_import,
        ),
        port("ext:2159", "elm_function", "Elm", ext_elm_function),
        port("ext:2729", "emacs_lisp_defun", "Emacs Lisp", ext_emacs_lisp_defun),
        port("ext:2742", "emacs_lisp_defvar", "Emacs Lisp", ext_emacs_lisp_defvar),
        port("ext:2754", "haskell_data_type", "Haskell", ext_haskell_data_type),
        port("ext:2767", "clojure_function", "Clojure", ext_clojure_function),
        port("ext:3501", "commonlisp_defun", "Common Lisp", ext_commonlisp_defun),
        port(
            "ext:3512",
            "commonlisp_multiple_functions",
            "Common Lisp",
            ext_commonlisp_multiple_functions,
        ),
        port(
            "ext:3521",
            "commonlisp_defmacro",
            "Common Lisp",
            ext_commonlisp_defmacro,
        ),
        na(
            "ext:10418",
            "extract_rescript_let_bindings_use_the_walk_cursor",
            "ReScript",
            'a',
            "asserts `result->usages` count of `target` (128 and 1024 reads) and the slow-parent counter; value usages are dropped (PORTING.md, Usages) and the counter is a C seam (c)",
        ),
        // test_grammar_imports.c
        port("gi:haskell", "grammar_imports_extracted haskell", "Haskell", gi_haskell),
        port("gi:ocaml", "grammar_imports_extracted ocaml", "OCaml", gi_ocaml),
        // test_grammar_regression.c
        port("gr:agda", "grammar_regression_all agda", "Agda", gr_agda),
        port("gr:clojure", "grammar_regression_all clojure", "Clojure", gr_clojure),
        port(
            "gr:commonlisp",
            "grammar_regression_all commonlisp",
            "Common Lisp",
            gr_commonlisp,
        ),
        port(
            "gr:emacslisp",
            "grammar_regression_all emacslisp",
            "Emacs Lisp",
            gr_emacslisp,
        ),
        port("gr:fennel", "grammar_regression_all fennel", "Fennel", gr_fennel),
        port("gr:haskell", "grammar_regression_all haskell", "Haskell", gr_haskell),
        port("gr:ocaml", "grammar_regression_all ocaml", "OCaml", gr_ocaml),
        port(
            "gr:purescript",
            "grammar_regression_all purescript",
            "PureScript",
            gr_purescript,
        ),
        port("gr:racket", "grammar_regression_all racket", "Racket", gr_racket),
        port(
            "gr:rescript",
            "grammar_regression_all rescript",
            "ReScript",
            gr_rescript,
        ),
        port("gr:scheme", "grammar_regression_all scheme", "Scheme", gr_scheme),
        port(
            "gr:chialisp",
            "grammar_regression_all chialisp",
            "Chialisp",
            gr_chialisp,
        ),
        port("gr:elm", "grammar_regression_all elm", "Elm", gr_elm),
        port("gr:janet", "grammar_regression_all janet", "Janet", gr_janet),
        // test_grammar_probe_a.c
        port("gpa:372", "probe_clojure_functions", "Clojure", gpa_clojure_functions),
        port("gpa:388", "probe_clojure_defmulti", "Clojure", gpa_clojure_defmulti),
        port("gpa:406", "probe_clojure_defrecord", "Clojure", gpa_clojure_defrecord),
        na(
            "gpa:420",
            "probe_clojure_imports_edge",
            "Clojure",
            'c',
            "asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`); the import facts are ported in gpb:1017, gpb:1099, and gpc:196",
        ),
        port(
            "gpa:447",
            "probe_commonlisp_functions",
            "Common Lisp",
            gpa_commonlisp_functions,
        ),
        port(
            "gpa:461",
            "probe_commonlisp_defmacro",
            "Common Lisp",
            gpa_commonlisp_defmacro,
        ),
        port(
            "gpa:476",
            "probe_commonlisp_defstruct",
            "Common Lisp",
            gpa_commonlisp_defstruct,
        ),
        na(
            "gpa:491",
            "probe_commonlisp_imports_edge",
            "Common Lisp",
            'c',
            "asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`)",
        ),
        port(
            "gpa:734",
            "probe_emacslisp_functions",
            "Emacs Lisp",
            gpa_emacslisp_functions,
        ),
        port("gpa:750", "probe_emacslisp_defvar", "Emacs Lisp", gpa_emacslisp_defvar),
        na(
            "gpa:767",
            "probe_emacslisp_imports_edge",
            "Emacs Lisp",
            'c',
            "asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`)",
        ),
        port("gpa:793", "probe_fennel_functions", "Fennel", gpa_fennel_functions),
        port("gpa:807", "probe_fennel_lambda", "Fennel", gpa_fennel_lambda),
        na(
            "gpa:820",
            "probe_fennel_imports_edge",
            "Fennel",
            'c',
            "asserts IMPORTS edges of the index pipeline and store (`m.imports >= 1`)",
        ),
        // test_grammar_probe_b.c
        port("gpb:983", "racket_function_nodes", "Racket", gpb_racket_function_nodes),
        port("gpb:1000", "racket_struct_node", "Racket", gpb_racket_struct_node),
        port(
            "gpb:1017",
            "racket_require_import_extracted",
            "Racket",
            gpb_racket_require_import_extracted,
        ),
        na(
            "gpb:1037",
            "racket_imports_edge",
            "Racket",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        port(
            "gpb:1063",
            "rescript_function_nodes",
            "ReScript",
            gpb_rescript_function_nodes,
        ),
        port("gpb:1077", "rescript_type_node", "ReScript", gpb_rescript_type_node),
        port(
            "gpb:1099",
            "rescript_open_import_extracted",
            "ReScript",
            gpb_rescript_open_import_extracted,
        ),
        na(
            "gpb:1117",
            "rescript_imports_edge",
            "ReScript",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        // test_grammar_probe_c.c
        port("gpc:179", "scheme_function_nodes", "Scheme", gpc_scheme_function_nodes),
        port(
            "gpc:196",
            "scheme_import_not_extracted",
            "Scheme",
            gpc_scheme_import_not_extracted,
        ),
        port(
            "gpc:209",
            "scheme_require_not_extracted",
            "Scheme",
            gpc_scheme_require_not_extracted,
        ),
        port("gpc:222", "scheme_module_node", "Scheme", gpc_scheme_module_node),
        // test_grammar_probe_d.c
        port("gpd:191", "probe_agda_function", "Agda", gpd_agda_function),
        port("gpd:209", "probe_agda_data_type", "Agda", gpd_agda_data_type),
        na(
            "gpd:228",
            "probe_agda_imports_edge",
            "Agda",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        port("gpd:511", "probe_elm_function", "Elm", gpd_elm_function),
        port("gpd:527", "probe_elm_type_alias", "Elm", gpd_elm_type_alias),
        na(
            "gpd:550",
            "probe_elm_imports_edge",
            "Elm",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        port("gpd:640", "probe_janet_no_crash", "Janet", gpd_janet_no_crash),
        port(
            "gpd:654",
            "probe_janet_function_extraction_gap",
            "Janet",
            gpd_janet_function_extraction_gap,
        ),
        na(
            "gpd:719",
            "probe_lean_imports_edge",
            "Lean",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        port(
            "gpd:1197",
            "probe_purescript_function",
            "PureScript",
            gpd_purescript_function,
        ),
        port(
            "gpd:1213",
            "probe_purescript_data_type",
            "PureScript",
            gpd_purescript_data_type,
        ),
        na(
            "gpd:1234",
            "probe_purescript_imports_edge",
            "PureScript",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`imports >= 1`)",
        ),
        // test_node_creation_probe.c
        port(
            "ncp:1409",
            "probe_haskell_functions_calls",
            "Haskell",
            ncp_haskell_functions_calls,
        ),
        port("ncp:1424", "probe_haskell_data_type", "Haskell", ncp_haskell_data_type),
        port(
            "ncp:1495",
            "probe_ocaml_functions_calls",
            "OCaml",
            ncp_ocaml_functions_calls,
        ),
        // test_conditional_variants.c
        port_note(
            "cv:349",
            "cv_haskell_cpp",
            "Haskell",
            cv_haskell_cpp,
            "`variants` property and graph edges omitted (a)",
        ),
        port_note(
            "cv:360",
            "cv_haskell_cpp_elif_nested",
            "Haskell",
            cv_haskell_cpp_elif_nested,
            "`variants` property and graph edges omitted (a)",
        ),
        // test_complexity.c, test_spawns.c, test_lang_contract.c, test_language.c
        na(
            "cx:1313",
            "complexity_rescript_error_recovery_lexing_is_linear",
            "ReScript",
            'c',
            "counts the bytes the C lexer pulls through a `TSInput` callback; the grammar scanner is the same, but the byte counter is a C test seam",
        ),
        na(
            "sp:81",
            "spawn_match_bare_names (Haskell rows)",
            "Haskell",
            'a',
            "asserts `cbm_spawn_api` matches `callProcess`; process-spawn facts are not retained (design D4)",
        ),
        na(
            "lc:705",
            "contract_chialisp_constant_resolves_across_files",
            "Chialisp",
            'a',
            "asserts a cross-file USAGE edge to a `Constant` node of the index store; value usages and cross-file registry edges are not ported (the `Constant` definition is asserted in ext:1966)",
        ),
        port("lang:167", "lang_ext_haskell", "Haskell", lang_haskell),
        port("lang:171", "lang_ext_ocaml", "OCaml", lang_ocaml),
        port("lang:175", "lang_ext_mli", "OCaml", lang_mli),
        port("lang:217", "lang_ext_clojure", "Clojure", lang_clojure),
        port("lang:221", "lang_ext_cljs", "Clojure", lang_cljs),
        port("lang:225", "lang_ext_cljc", "Clojure", lang_cljc),
        port("lang:253", "lang_ext_commonlisp", "Common Lisp", lang_commonlisp),
        port("lang:257", "lang_ext_lsp", "Common Lisp", lang_lsp),
        port("lang:261", "lang_ext_cl", "Common Lisp", lang_cl),
        port("lang:265", "lang_ext_elm", "Elm", lang_elm),
        port("lang:309", "lang_ext_emacslisp", "Emacs Lisp", lang_emacslisp),
        port("lang:926", "lang_ext_scheme", "Scheme", lang_scheme),
        port("lang:932", "lang_ext_chialisp", "Chialisp", lang_chialisp),
        port("lang:941", "lang_ext_fennel", "Fennel", lang_fennel),
        port("lang:972", "lang_ext_agda", "Agda", lang_agda),
        port("lang:977", "lang_ext_racket", "Racket", lang_racket),
        port("lang:987", "lang_ext_rescript", "ReScript", lang_rescript),
        port("lang:993", "lang_ext_purescript", "PureScript", lang_purescript),
        port("lang:1044", "lang_ext_janet", "Janet", lang_janet),
        na(
            "lang:799",
            "lang_res_rescript_stays_rescript",
            "ReScript",
            'c',
            "asserts `cbm_disambiguate_res` reads the file to tell ReScript from a Godot `.res` resource; content disambiguation is not ported (PORTING.md, LangSpec rows)",
        ),
        na(
            "lang:1431",
            "language_classify table rows r.res and q.res",
            "ReScript",
            'c',
            "asserts `cbm_disambiguate_res` on file content (`RSRC` binary gives no language); content disambiguation is not ported (PORTING.md, LangSpec rows)",
        ),
    ];
    v.extend(lean_cases());
    v
}

#[test]
fn parity_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = c.disp
            && let Err(e) = run(f)
        {
            failures.push(format!("{} {}: {e}", c.id, c.name));
        }
    }
    assert!(
        failures.is_empty(),
        "{} parity failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn harness_detects_failures() {
    assert!(run(|| panic!("boom")).is_err());
    assert!(run(|| assert_eq!(1, 2)).is_err());
    assert!(run(|| {}).is_ok());
}

/// Every case has a unique id; every N/A names a reason letter of design D4 and a justification; `PORTING.md` lists exactly
/// the cases of the suite with the same disposition.
#[test]
fn inventory_matches_porting_md() {
    let cases = all_cases();
    let mut ids = BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id), "duplicate id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
            assert!(why.len() > 20, "{}: justification too short", c.id);
        }
    }
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B5\n")
        .nth(1)
        .expect("`## Batch B5` section in PORTING.md");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .filter(|l| l.split(" | ").count() == 5)
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id, c)).collect();
    // The Lean rows exist only with the feature `lang-lean`; the table lists them.
    for r in &rows {
        let (id, name, lang, disp, note) = (r[0], r[1], r[2], r[3], r[4]);
        let Some(c) = by_id.get(id) else {
            assert!(lang == "Lean", "PORTING.md row {id} ({lang}) has no case in this build");
            continue;
        };
        assert_eq!(c.name, name, "{id}: name");
        assert_eq!(c.lang, lang, "{id}: language");
        let want = match &c.disp {
            Disp::Port(_) => "ported".to_owned(),
            Disp::Na(l, _) => format!("N/A({l})"),
        };
        assert_eq!(disp, want, "{id}: disposition");
        if matches!(c.disp, Disp::Port(_)) {
            assert_eq!(note, c.note, "{id}: note");
        }
    }
    for c in &cases {
        assert!(
            rows.iter().any(|r| r[0] == c.id),
            "{} is not listed in PORTING.md",
            c.id
        );
    }
}
