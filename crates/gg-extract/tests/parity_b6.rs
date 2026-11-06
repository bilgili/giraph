//! Batch B6 parity suite (US-006): ports of the pinned upstream tests that extract R, Julia,
//! MATLAB, Wolfram, Magma, FORM, SQL, PL/SQL, COBOL, Fortran, Ada, Pascal, Move, Sway, Solidity,
//! FunC, Cairo, or Mojo (codebase-memory-mcp d4980ad7570b). The inventory of every case is the
//! `## Batch B6` section of `PORTING.md`.
//!
//! - A *ported* case asserts the retained fields (definitions, calls, imports, usages) of the
//!   upstream test. An omitted assertion is named in the notes.
//! - A *N/A* case carries a reason letter and a justification (design D4): (a) dropped field,
//!   (b) upstream `lsp/` pass, (c) C memory, IO, environment, or the C store and pipeline.
//! - The SQL, COBOL, and Fortran cases need `--features all-languages` (the three grammars are in
//!   `heavy`).
//! - Run: `cargo test -p gg-extract --test parity_b6`.
//!
//! The upstream tests that run the index pipeline (`cbm_store_t`, `index_repository`) assert node
//! counts and edges. The port keeps the extraction facts behind them: a node is a distinct QN of a
//! definition. The pipeline half is N/A with a reason letter of design D4.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{FileFacts, QnCtx, extract, kind_for_label, registry};

// ---------------------------------------------------------------- helpers

/// `extract(src, lang, proj, path)` of upstream; the port selects the grammar from the
/// extension of `path`.
fn x(proj: &str, path: &str, src: &str) -> FileFacts {
    xb(proj, path, src.as_bytes())
}

fn xb(proj: &str, path: &str, src: &[u8]) -> FileFacts {
    extract(path, src, &QnCtx { project: proj }).unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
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

#[allow(dead_code)] // the SQL cases need `--features all-languages`
fn has_usage(f: &FileFacts, name: &str) -> bool {
    f.usages.iter().any(|u| u.ref_name == name)
}

fn count_defs(f: &FileFacts, label: &str, name: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label && d.name == name).count()
}

/// Nodes with the label: the distinct QNs of its definitions (the store keeps one node per QN).
fn nodes(f: &FileFacts, label: &str) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// Callable nodes (`pb_callable_nodes`: Function and Method).
fn callable_nodes(f: &FileFacts) -> usize {
    nodes(f, "Function") + nodes(f, "Method")
}

/// Type-like nodes (`gp_type_like`): the labels that map to the class kind.
fn type_nodes(f: &FileFacts) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label != "Module" && kind_for_label(&d.label) == Some(gg_extract::Kind::Class))
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// The sorted `Label:count` histogram of a result (`label_histogram`, test_grammar_labels.c:23).
fn histogram(f: &FileFacts) -> String {
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for d in &f.defs {
        *counts.entry(d.label.as_str()).or_default() += 1;
    }
    counts
        .iter()
        .map(|(l, n)| format!("{l}:{n}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// The language row that claims `path` (`cbm_language_for_extension`).
fn lang_of(path: &str) -> Option<&'static str> {
    registry().for_path(path).map(|p| p.name())
}

/// A call of exactly `callee` whose enclosing QN ends with `.<func>`.
fn call_in(f: &FileFacts, callee: &str, func: &str) -> bool {
    f.calls
        .iter()
        .any(|c| c.callee_name == callee && c.enclosing_func_qn.ends_with(&format!(".{func}")))
}

enum Disp {
    /// Ported: the closure holds the upstream snippet and assertions.
    Port(Box<dyn Fn()>),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the upstream assertion that
    /// justifies it.
    Na(char, &'static str),
    /// Ported as a unit test of the crate (a test that needs a crate-private seam): the source file
    /// and the name of the test function.
    #[allow(dead_code)] // the SQL cases need `--features all-languages`
    Unit(&'static str, &'static str),
}

struct Case {
    /// Unique, stable: `<file prefix>:<line>` of the TEST block, plus a language for table rows.
    id: String,
    /// Upstream test name, or the table row.
    name: String,
    lang: &'static str,
    disp: Disp,
    /// What a partial port omits.
    note: &'static str,
}

fn port(id: &str, name: &str, lang: &'static str, f: impl Fn() + 'static) -> Case {
    port_note(id, name, lang, "", f)
}

fn port_note(id: &str, name: &str, lang: &'static str, note: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang,
        disp: Disp::Port(Box::new(f)),
        note,
    }
}

fn na(id: &str, name: &str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

/// Run one case body; `Err` carries the panic text.
fn run(f: &dyn Fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

/// The languages whose grammar is in the `heavy` feature: their rows exist only in a build that
/// links them.
const HEAVY: &[&str] = &["SQL", "COBOL", "Fortran"];

// ------------------------------------------------- test_extraction.c cases

fn ext_cases() -> Vec<Case> {
    vec![
        port("ext:132", "extract_r_box_use_imports_issue218", "R", || {
            let r = x(
                "t",
                "app.R",
                "box::use(\n  shiny[moduleServer, NS],\n  app/logic/validation[validate_input],\n)\nlibrary(dplyr)\nsource(\"helpers.R\")\n",
            );
            // box::use specs give one import per module (symbol list stripped).
            assert!(has_import(&r, "shiny"));
            assert!(has_import(&r, "app/logic/validation"));
            assert!(!has_import(&r, "["));
            // base-R imports work too.
            assert!(has_import(&r, "dplyr"));
            assert!(has_import(&r, "helpers"));
        }),
        port("ext:152", "extract_r_dollar_call_issue219", "R", || {
            let r = x("t", "app.R", "validation$validate_input(x)\n");
            assert!(has_call(&r, "validation.validate_input"));
        }),
        port_note(
            "ext:602",
            "class_field_is_one_field_not_also_a_variable",
            "Solidity",
            "the Java, C#, Swift, and GDScript parts belong to other batches",
            || {
                let r = x(
                    "t",
                    "Q.sol",
                    "pragma solidity ^0.8.0;\ncontract Q {\n    uint256 public total;\n}\n",
                );
                assert_eq!(count_defs(&r, "Field", "total"), 1);
                assert_eq!(count_defs(&r, "Variable", "total"), 0);
            },
        ),
        port("ext:1715", "r_function", "R", || {
            let r = x(
                "t",
                "math.R",
                "add <- function(x, y) x + y\nmultiply <- function(x, y) x * y\n",
            );
            assert!(has_def(&r, "Function", "add"));
        }),
        port("ext:1863", "matlab_function", "MATLAB", || {
            let r = x("t", "square.m", "function y = square(x)\n  y = x.^2;\nend\n");
            assert!(has_def(&r, "Function", "square"));
        }),
        port("ext:1885", "form_procedure", "FORM", || {
            let r = x("t", "test.frm", "#procedure doSomething\n  id x = y;\n#endprocedure\n");
            assert!(has_def(&r, "Function", "doSomething"));
        }),
        port("ext:1896", "plsql_package_and_call", "PL/SQL", || {
            let src = "CREATE OR REPLACE PACKAGE BODY emp_pkg AS\n  FUNCTION hire(p_name VARCHAR2) RETURN NUMBER IS\n    v_sal NUMBER;\n  BEGIN\n    v_sal := util_pkg.calc_salary(p_name);\n    IF v_sal > 0 THEN\n      RETURN v_sal;\n    END IF;\n    RAISE no_data_found;\n  END;\nEND emp_pkg;\n/\n";
            let r = x("t", "emp_pkg.pkb", src);
            assert!(has_def(&r, "Class", "emp_pkg"));
            assert!(has_def_any(&r, "hire"));
            assert!(has_call(&r, "util_pkg.calc_salary"));
        }),
        port("ext:1919", "plsql_standalone_function", "PL/SQL", || {
            // create_function wraps a body (which ends with END) plus an outer END.
            let src =
                "CREATE OR REPLACE FUNCTION get_bonus RETURN NUMBER IS\nBEGIN\n  RETURN 1;\nEND;\nEND get_bonus;\n/\n";
            let r = x("t", "get_bonus.fnc", src);
            assert!(has_def(&r, "Function", "get_bonus"));
        }),
        port("ext:1935", "plsql_create_type_as_object_limitation", "PL/SQL", || {
            // Known grammar limitation: CREATE TYPE ... AS OBJECT yields ERROR nodes.
            let src =
                "CREATE OR REPLACE TYPE address_t AS OBJECT (\n  street VARCHAR2(100),\n  city   VARCHAR2(50)\n);\n/\n";
            let r = x("t", "address.tps", src);
            assert!(r.parse_incomplete);
            assert!(!has_def(&r, "Class", "address_t"));
        }),
        port("ext:2108", "wolfram_function", "Wolfram", || {
            let r = x("t", "math.wl", "square[x_] := x^2\nadd[x_, y_] := x + y\n");
            assert!(has_def(&r, "Function", "square"));
            assert!(has_def(&r, "Function", "add"));
        }),
        port_note(
            "ext:2120",
            "magma_function",
            "Magma",
            "path `test.mag`: the port gives `.m` to MATLAB (content check belongs to discover)",
            || {
                let r = x(
                    "t",
                    "test.mag",
                    "function Factorial(n)\n  if n le 1 then\n    return 1;\n  end if;\n  return n * Factorial(n - 1);\nend function;\n",
                );
                assert!(has_def(&r, "Function", "Factorial"));
            },
        ),
        port("ext:2148", "julia_function", "Julia", || {
            let r = x(
                "t",
                "math.jl",
                "function add(x, y)\n    x + y\nend\nadd2(x, y) = x + y\n",
            );
            assert!(has_def(&r, "Function", "add"));
        }),
        port("ext:3120", "matlab_parse", "MATLAB", || {
            // Upstream asserts only that the extraction succeeds.
            let _ = x("t", "simple.matlab", "x = 1;\ny = x + 2;\n");
        }),
        port("ext:3129", "matlab_call", "MATLAB", || {
            let r = x(
                "t",
                "foo.matlab",
                "function y = foo(x)\n  y = inv(x);\n  disp hello\nend\n",
            );
            assert!(!r.calls.is_empty());
            assert!(has_call(&r, "inv"));
            assert!(has_call(&r, "disp"));
        }),
        port("ext:3188", "form_parse", "FORM", || {
            // Upstream asserts only that the extraction succeeds.
            let _ = x("t", "example.frm", "Symbols x, y;\nLocal F = x + y;\nPrint;\n.end\n");
        }),
        port("ext:3198", "form_call", "FORM", || {
            let r = x(
                "t",
                "calc.frm",
                "#procedure myproc(x)\n  id `x' = 0;\n#endprocedure\n#procedure caller()\n  #call myproc(1)\n#endprocedure\n",
            );
            assert!(!r.calls.is_empty());
            assert!(has_call(&r, "myproc"));
        }),
        port("ext:3211", "magma_procedure", "Magma", || {
            let r = x(
                "t",
                "hello.mag",
                "procedure PrintHello()\n  print \"Hello\";\nend procedure;\n",
            );
            if r.defs.iter().any(|d| d.label == "Function") {
                assert!(has_def(&r, "Function", "PrintHello"));
            }
        }),
        port("ext:3229", "magma_parse", "Magma", || {
            let _ = x("t", "simple.mag", "x := 42;\ny := x + 1;\n");
        }),
        port("ext:3238", "magma_import", "Magma", || {
            let r = x("t", "main.mag", "load \"utils.mag\";\nload \"lib/helpers.mag\";\n");
            assert!(r.imports.len() >= 2);
        }),
        port("ext:3249", "magma_call", "Magma", || {
            let r = x(
                "t",
                "calls.mag",
                "function Foo(x)\n  y := Bar(x);\n  return y;\nend function;\n",
            );
            assert!(!r.calls.is_empty());
            assert!(has_call(&r, "Bar"));
        }),
        port_note(
            "ext:3261",
            "magma_disambiguation",
            "Magma",
            "path `test.mag`: the port gives `.m` to MATLAB (content check belongs to discover)",
            || {
                let r = x(
                    "t",
                    "test.mag",
                    "function Factorial(n)\n  if n le 1 then\n    return 1;\n  end if;\n  return n * Factorial(n - 1);\nend function;\n",
                );
                assert!(r.defs.iter().filter(|d| d.label == "Function").count() >= 1);
                assert!(has_def(&r, "Function", "Factorial"));
            },
        ),
        port("ext:3281", "wolfram_function_extended", "Wolfram", || {
            let r = x("t", "funcs.wl", "f[x_] := x^2\ng[x_] = x + 1\n");
            assert!(r.defs.iter().filter(|d| d.label == "Function").count() >= 2);
            assert!(has_def(&r, "Function", "f"));
            assert!(has_def(&r, "Function", "g"));
        }),
        port("ext:3298", "wolfram_call", "Wolfram", || {
            let r = x("t", "calls.wl", "f[x_] := g[x] + h[x]\n");
            assert!(!r.calls.is_empty());
            assert!(has_call(&r, "g"));
            assert!(has_call(&r, "h"));
            // "f" is the definition left side, no call.
            assert!(r.calls.iter().all(|c| c.callee_name != "f"));
        }),
        port("ext:3314", "wolfram_caller_attribution", "Wolfram", || {
            let r = x("t", "caller.wl", "f[x_] := g[x] + h[x]\n");
            assert!(!r.calls.is_empty());
            // Calls inside f[] have f as the enclosing function, not the module path.
            for c in r.calls.iter().filter(|c| c.callee_name == "g" || c.callee_name == "h") {
                assert!(!c.enclosing_func_qn.is_empty());
                assert_ne!(c.enclosing_func_qn, "t.caller");
            }
        }),
        port("ext:3415", "wolfram_parse", "Wolfram", || {
            let _ = x("t", "simple.wl", "x = 42;\ny = x + 1;\n");
        }),
        port("ext:3424", "wolfram_import", "Wolfram", || {
            let r = x("t", "main.wl", "<< \"utils.wl\"\nNeeds[\"Package`\"]\n");
            assert!(!r.imports.is_empty());
        }),
        port("ext:3435", "wolfram_nested_def", "Wolfram", || {
            let r = x(
                "t",
                "nested.wl",
                "main[x_] := Module[{localF}, localF[t_] := t + 1; localF[x]]\n",
            );
            assert!(has_def(&r, "Function", "main"));
            assert!(has_def(&r, "Function", "localF"));
        }),
        port("ext:3696", "julia_function_extraction", "Julia", || {
            let r = x(
                "test",
                "hello.jl",
                "function hello()\n  println(\"Hello, World!\")\nend\n",
            );
            if r.defs.iter().any(|d| d.label == "Function") {
                assert!(has_def(&r, "Function", "hello"));
            }
        }),
        port("ext:3713", "julia_function_with_args", "Julia", || {
            let r = x(
                "test",
                "math.jl",
                "function add(a::Int, b::Int)::Int\n  return a + b\nend\n",
            );
            if r.defs.iter().any(|d| d.label == "Function") {
                assert!(has_def(&r, "Function", "add"));
            }
        }),
    ]
}

// Heavy languages: SQL, COBOL, Fortran.

#[cfg(feature = "lang-sql")]
fn ext_sql_cases() -> Vec<Case> {
    vec![
        port("ext:1837", "sql_create_table", "SQL", || {
            // Upstream asserts only that the extraction succeeds.
            let _ = x(
                "t",
                "schema.sql",
                "CREATE TABLE users (\n  id INTEGER PRIMARY KEY,\n  name TEXT NOT NULL\n);\nCREATE VIEW active_users AS SELECT * FROM users;\n",
            );
        }),
        port("ext:2796", "sql_function", "SQL", || {
            let r = x(
                "t",
                "funcs.sql",
                "CREATE FUNCTION get_user_count() RETURNS INTEGER AS $$ SELECT COUNT(*) FROM users; $$ LANGUAGE SQL;\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:2807", "sql_ddl_node_labels", "SQL", || {
            let r = x(
                "t",
                "schema.sql",
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT);\nCREATE VIEW active_users AS SELECT * FROM users;\n",
            );
            assert!(has_def(&r, "Table", "users"));
            assert!(has_def(&r, "View", "active_users"));
        }),
        port("ext:2819", "sql_view_lineage_usages", "SQL", || {
            // A view's FROM/JOIN relations are usages (ref_name = table).
            let r = x(
                "t",
                "schema.sql",
                "CREATE TABLE users (id INTEGER);\nCREATE VIEW active_users AS SELECT * FROM users;\n",
            );
            assert!(has_usage(&r, "users"));
        }),
        port("ext:2838", "sql_schema_qualified_name", "SQL", || {
            // schema.table is named by the table, not the schema.
            let r = x(
                "t",
                "schema.sql",
                "CREATE TABLE app.users (id INTEGER);\nCREATE VIEW app.active AS SELECT * FROM app.users;\n",
            );
            assert!(has_def(&r, "Table", "users"));
            assert!(has_def(&r, "View", "active"));
            assert!(has_usage(&r, "users"));
        }),
        port("ext:2871", "dbt_model_and_ref_lineage", "SQL", || {
            let r = x(
                "t",
                "models/marts/orders_enriched.sql",
                "SELECT o.id, c.name\nFROM {{ ref('stg_orders') }} o\nJOIN {{ ref('stg_customers') }} c ON c.id = o.customer_id\n",
            );
            assert!(has_def(&r, "Model", "orders_enriched"));
            assert!(has_usage(&r, "stg_orders"));
            assert!(has_usage(&r, "stg_customers"));
        }),
        port("ext:2887", "dbt_source_and_two_arg_ref", "SQL", || {
            // Both dbt builtins name the relation in the LAST string argument.
            let r = x(
                "t",
                "models/stg_customers.sql",
                "SELECT * FROM {{ source('raw', 'customers') }}\nUNION ALL SELECT * FROM {{ ref('analytics', 'legacy_customers') }}\n",
            );
            assert!(has_def(&r, "Model", "stg_customers"));
            assert!(has_usage(&r, "customers"));
            assert!(has_usage(&r, "legacy_customers"));
            // the group/package argument is not the relation
            assert!(!has_usage(&r, "raw"));
            assert!(!has_usage(&r, "analytics"));
        }),
        port("ext:2906", "dbt_ignores_non_dbt_jinja", "SQL", || {
            // Templated SQL without a dbt builtin: the dbt pass adds nothing.
            let r = x(
                "t",
                "queries/daily_events.sql",
                "SELECT * FROM events WHERE day = '{{ ds }}'\n  AND region = '{{ params.region_code }}'\n",
            );
            assert!(!has_def(&r, "Model", "daily_events"));
            // The control: the same statement with plain string literals.
            let plain = x(
                "t",
                "queries/daily_events.sql",
                "SELECT * FROM events WHERE day = '2026-01-01'\n  AND region = 'eu-west'\n",
            );
            assert!(!has_def(&plain, "Model", "daily_events"));
            assert_eq!(r.usages.len(), plain.usages.len());
            assert_eq!(r.defs.len(), plain.defs.len());
        }),
        port("ext:2939", "dbt_plain_sql_untouched", "SQL", || {
            let r = x(
                "t",
                "schema.sql",
                "CREATE TABLE users (id INTEGER);\nCREATE VIEW active_users AS SELECT * FROM users;\n",
            );
            assert!(has_def(&r, "Table", "users"));
            assert!(has_def(&r, "View", "active_users"));
            assert!(!has_def(&r, "Model", "schema"));
        }),
    ]
}
#[cfg(not(feature = "lang-sql"))]
fn ext_sql_cases() -> Vec<Case> {
    Vec::new()
}

#[cfg(feature = "lang-fortran")]
fn ext_fortran_cases() -> Vec<Case> {
    vec![port("ext:2413", "fortran_function", "Fortran", || {
        // Upstream: "Fortran subroutine name extraction is incomplete - just verify no crash".
        let r = x(
            "t",
            "greet.f90",
            "subroutine greet(name)\n  character(*), intent(in) :: name\n  print *, 'Hello ', name\nend subroutine\n",
        );
        assert!(has_def(&r, "Function", "greet"));
    })]
}
#[cfg(not(feature = "lang-fortran"))]
fn ext_fortran_cases() -> Vec<Case> {
    Vec::new()
}

#[cfg(feature = "lang-cobol")]
fn ext_cobol_cases() -> Vec<Case> {
    vec![port("ext:2635", "cobol_paragraph", "COBOL", || {
        let r = x(
            "t",
            "hello.cbl",
            "IDENTIFICATION DIVISION.\nPROGRAM-ID. HELLO.\nPROCEDURE DIVISION.\n    DISPLAY-GREETING.\n        DISPLAY 'HELLO WORLD'.\n        STOP RUN.\n",
        );
        assert!(!r.defs.is_empty());
    })]
}
#[cfg(not(feature = "lang-cobol"))]
fn ext_cobol_cases() -> Vec<Case> {
    Vec::new()
}

// -------------------------------- grammar_cases.h rows: gr (regression) and lbl (labels)

/// A row of `CBM_GRAMMAR_CASES` (grammar_cases.h) with the golden label histogram of
/// `test_grammar_labels.c`.
struct Fix {
    name: &'static str,
    lang: &'static str,
    path: &'static str,
    src: &'static str,
    min_defs: usize,
    expect: &'static [&'static str],
    /// The line of the golden row in `test_grammar_labels.c`.
    lbl_line: u32,
    hist: &'static str,
    /// `MUST_EXTRACT_DEFS` (test_grammar_labels.c:316): at least one non-Module def.
    must_extract: bool,
}

const FIXES: &[Fix] = &[
    Fix {
        name: "r",
        lang: "R",
        path: "a.R",
        src: "foo <- function() {}\nbar <- function() {}\n",
        min_defs: 1,
        expect: &["foo"],
        lbl_line: 110,
        hist: "Function:2,Module:1",
        must_extract: false,
    },
    Fix {
        name: "julia",
        lang: "Julia",
        path: "a.jl",
        src: "function foo() end\nstruct A end\n",
        min_defs: 1,
        expect: &["foo"],
        lbl_line: 111,
        hist: "Class:1,Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "matlab",
        lang: "MATLAB",
        path: "a.m",
        src: "function foo()\nend\nfunction bar()\nend\n",
        min_defs: 1,
        expect: &["foo"],
        lbl_line: 112,
        hist: "Function:2,Module:1",
        must_extract: false,
    },
    Fix {
        name: "ada",
        lang: "Ada",
        path: "a.adb",
        src: "procedure Foo is\nbegin\n   null;\nend Foo;\n",
        min_defs: 1,
        expect: &[],
        lbl_line: 113,
        hist: "Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "cairo",
        lang: "Cairo",
        path: "a.cairo",
        src: "fn foo() {}\nfn bar() {}\n",
        min_defs: 1,
        expect: &[],
        lbl_line: 117,
        hist: "Function:2,Module:1",
        must_extract: false,
    },
    Fix {
        name: "fortran",
        lang: "Fortran",
        path: "a.f90",
        src: "subroutine foo()\nend subroutine\n",
        min_defs: 1,
        expect: &[],
        lbl_line: 127,
        hist: "Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "pascal",
        lang: "Pascal",
        path: "a.pas",
        src: "procedure Foo;\nbegin\nend;\n",
        min_defs: 1,
        expect: &[],
        lbl_line: 138,
        hist: "Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "sway",
        lang: "Sway",
        path: "a.sw",
        src: "fn foo() {}\nfn bar() {}\n",
        min_defs: 1,
        expect: &[],
        lbl_line: 148,
        hist: "Function:2,Module:1",
        must_extract: false,
    },
    Fix {
        name: "func",
        lang: "FunC",
        path: "a.fc",
        src: "() foo() {\n}\n",
        min_defs: 0,
        expect: &[],
        lbl_line: 152,
        hist: "Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "move",
        lang: "Move",
        path: "a.move",
        src: "module 0x1::m {\n  public fun foo() {}\n}\n",
        min_defs: 1,
        expect: &["foo"],
        lbl_line: 154,
        hist: "Function:1,Module:1",
        must_extract: true,
    },
    Fix {
        name: "mojo",
        lang: "Mojo",
        path: "a.mojo",
        src: "fn foo() -> Int:\n    return 1\n\nstruct A:\n    fn bar(self) -> Int:\n        return foo()\n",
        min_defs: 2,
        expect: &["foo", "A"],
        lbl_line: 155,
        hist: "Class:1,Function:1,Method:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "plsql",
        lang: "PL/SQL",
        path: "emp_pkg.pkb",
        src: "CREATE OR REPLACE PACKAGE BODY emp_pkg AS\n  FUNCTION hire(p_name VARCHAR2) RETURN NUMBER IS\n  BEGIN\n    RETURN util_pkg.calc_salary(p_name);\n  END;\nEND emp_pkg;\n/\n",
        min_defs: 2,
        expect: &["emp_pkg", "hire"],
        lbl_line: 157,
        hist: "Class:1,Function:1,Module:1",
        must_extract: true,
    },
    Fix {
        name: "cobol",
        lang: "COBOL",
        path: "a.cob",
        src: "       IDENTIFICATION DIVISION.\n       PROGRAM-ID. FOO.\n       PROCEDURE DIVISION.\n           MAIN-PARA.\n               STOP RUN.\n",
        min_defs: 1,
        expect: &["FOO"],
        lbl_line: 171,
        hist: "Function:1,Module:1",
        must_extract: true,
    },
    Fix {
        name: "magma",
        lang: "Magma",
        path: "a.magma",
        src: "function foo()\n  return 1;\nend function;\n",
        min_defs: 0,
        expect: &[],
        lbl_line: 173,
        hist: "Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "wolfram",
        lang: "Wolfram",
        path: "a.wl",
        src: "foo[x_] := x + 1\n",
        min_defs: 0,
        expect: &[],
        lbl_line: 175,
        hist: "Function:1,Module:1",
        must_extract: false,
    },
    Fix {
        name: "form",
        lang: "FORM",
        path: "a.frm",
        src: "Symbol x;\nLocal F = x;\n",
        min_defs: 0,
        expect: &[],
        lbl_line: 177,
        hist: "Module:1,Variable:1",
        must_extract: false,
    },
    Fix {
        name: "sql",
        lang: "SQL",
        path: "a.sql",
        src: "CREATE TABLE t (id INT);\nSELECT * FROM t;\n",
        min_defs: 0,
        expect: &[],
        lbl_line: 192,
        hist: "Module:1,Table:1",
        must_extract: false,
    },
    Fix {
        name: "solidity",
        lang: "Solidity",
        path: "a.sol",
        src: "contract A {\n  function foo() public {}\n}\n",
        min_defs: 1,
        expect: &["A"],
        lbl_line: 107,
        hist: "Class:1,Method:1,Module:1",
        must_extract: false,
    },
];

/// Whether the build links the grammar of the language.
#[allow(clippy::match_like_matches_macro)] // the arms depend on features
fn linked(lang: &str) -> bool {
    match lang {
        "SQL" => cfg!(feature = "lang-sql"),
        "COBOL" => cfg!(feature = "lang-cobol"),
        "Fortran" => cfg!(feature = "lang-fortran"),
        _ => true,
    }
}

fn fixture_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for fx in FIXES.iter().filter(|f| linked(f.lang)) {
        // test_grammar_regression.c: `defs >= min_defs` and the expected names.
        v.push(port(
            &format!("gr:{}", fx.name),
            &format!("grammar_regression_all {}", fx.name),
            fx.lang,
            move || {
                let r = x("reg", fx.path, fx.src);
                assert!(
                    r.defs.len() >= fx.min_defs,
                    "defs={} < min={}",
                    r.defs.len(),
                    fx.min_defs
                );
                for e in fx.expect {
                    assert!(has_def_any(&r, e), "missing def '{e}'");
                }
            },
        ));
        // test_grammar_labels.c: the golden label histogram.
        v.push(port(
            &format!("lbl:{}", fx.lbl_line),
            &format!("grammar_label_goldens {}", fx.name),
            fx.lang,
            move || {
                let r = x("lbl", fx.path, fx.src);
                assert_eq!(histogram(&r), fx.hist);
            },
        ));
        if fx.must_extract {
            v.push(port(
                &format!("lbl:code_defs:{}", fx.name),
                &format!("grammar_code_extracts_defs {}", fx.name),
                fx.lang,
                move || {
                    let r = x("cd", fx.path, fx.src);
                    assert!(r.defs.iter().any(|d| d.label != "Module"), "only a Module def");
                },
            ));
        }
    }
    v
}

// --------------------------------------------- test_grammar_imports.c rows

fn import_cases() -> Vec<Case> {
    vec![
        port("gi:form", "grammar_imports_extracted form", "FORM", || {
            let r = x(
                "imp",
                "imports.frm",
                "#include \"procedures.prc\"\n#include \"tables.h\"\n",
            );
            assert!(r.imports.len() >= 2);
        }),
        port("gi:magma", "grammar_imports_extracted magma", "Magma", || {
            let r = x(
                "imp",
                "a.magma",
                "load \"mylib.m\";\nload \"helpers.m\";\n\nfunction foo()\n  return 1;\nend function;\n",
            );
            assert!(r.imports.len() >= 2);
        }),
        port("gi:r", "grammar_imports_extracted r", "R", || {
            let r = x(
                "imp",
                "imports_fixture.R",
                "library(jsonlite)\nrequire(stats)\nsource(\"utils.R\")\n",
            );
            assert!(r.imports.len() >= 3);
        }),
        port("gi:wolfram", "grammar_imports_extracted wolfram", "Wolfram", || {
            let r = x(
                "imp",
                "main.wl",
                "Needs[\"MyPackage`Utils`\"]\n<< \"helpers.wl\"\n\nmain[x_] := process[x] + 1\n",
            );
            assert!(r.imports.len() >= 2);
        }),
    ]
}

// ------------------------------------------------ test_grammar_probe_a.c

fn probe_a_cases() -> Vec<Case> {
    vec![
        port("gpa:196", "probe_ada_functions", "Ada", || {
            let r = x(
                "lc",
                "calc.adb",
                "procedure Calc is\n   function Add(A, B : Integer) return Integer is\n   begin\n      return A + B;\n   end Add;\n   function Sub(A, B : Integer) return Integer is\n   begin\n      return A - B;\n   end Sub;\nbegin\n   null;\nend Calc;\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        port("gpa:216", "probe_ada_package_spec_nodes", "Ada", || {
            let r = x(
                "lc",
                "math.ads",
                "package Math is\n   function Square(X : Float) return Float;\n   function Cube(X : Float) return Float;\n   function Abs_Val(X : Float) return Float;\nend Math;\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        port("gpa:230", "probe_ada_no_crash", "Ada", || {
            let r = x(
                "lc",
                "hello.adb",
                "with Ada.Text_IO;\nprocedure Hello is\nbegin\n   Ada.Text_IO.Put_Line(\"Hello\");\nend Hello;\n",
            );
            assert!(!r.defs.is_empty());
        }),
        na(
            "gpa:245",
            "probe_ada_imports_edge",
            "Ada",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the `with` import facts are ported in the branch tests",
        ),
        port("gpa:322", "probe_cairo_functions", "Cairo", || {
            let r = x(
                "lc",
                "math.cairo",
                "fn add(x: felt252, y: felt252) -> felt252 {\n    x + y\n}\n\nfn mul(x: felt252, y: felt252) -> felt252 {\n    x * y\n}\n",
            );
            assert!(callable_nodes(&r) >= 2);
        }),
        port("gpa:338", "probe_cairo_trait_or_type", "Cairo", || {
            let r = x(
                "lc",
                "iface.cairo",
                "trait IMath {\n    fn add(x: felt252, y: felt252) -> felt252;\n}\n\nfn zero() -> felt252 { 0 }\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("gpa:351", "probe_cairo_three_functions", "Cairo", || {
            let r = x(
                "lc",
                "ops.cairo",
                "fn identity(x: felt252) -> felt252 { x }\nfn negate(x: felt252) -> felt252 { -x }\nfn square(x: felt252) -> felt252 { x * x }\n",
            );
            assert!(callable_nodes(&r) >= 3);
        }),
    ]
}

// ------------------------------------------------ test_grammar_probe_b.c

fn probe_b_cases() -> Vec<Case> {
    vec![
        port("gpb:423", "julia_function_and_struct_nodes", "Julia", || {
            let r = x(
                "lc",
                "geom.jl",
                "struct Point\n    x::Float64\n    y::Float64\nend\n\nfunction distance(a::Point, b::Point)::Float64\n    return sqrt((b.x - a.x)^2 + (b.y - a.y)^2)\nend\n\nfunction midpoint(a::Point, b::Point)::Point\n    return Point((a.x + b.x) / 2, (a.y + b.y) / 2)\nend\n",
            );
            assert!(callable_nodes(&r) >= 1); // distance, midpoint
            assert!(type_nodes(&r) >= 1); // struct Point
        }),
        port("gpb:445", "julia_using_import_extracted", "Julia", || {
            let r = x(
                "lc",
                "vec.jl",
                "using LinearAlgebra\nusing Statistics: mean, std\n\nfunction norm_vec(v::Vector{Float64})::Float64\n    return norm(v)\nend\n",
            );
            assert!(!r.imports.is_empty());
        }),
        port("gpb:462", "julia_import_extracted", "Julia", || {
            let r = x(
                "lc",
                "myvec.jl",
                "import Base: show, length\nimport Random\n\nstruct MyVec\n    data::Vector{Float64}\nend\n\nBase.length(v::MyVec) = length(v.data)\n",
            );
            assert!(!r.imports.is_empty());
        }),
        port("gpb:480", "julia_abstract_subtype_extracted", "Julia", || {
            let r = x(
                "lc",
                "shapes.jl",
                "abstract type Shape end\n\nabstract type Polygon <: Shape end\n\nstruct Triangle <: Polygon\n    a::Float64\n    b::Float64\n    c::Float64\nend\n\nfunction area(t::Triangle)::Float64\n    s = (t.a + t.b + t.c) / 2\n    return sqrt(s * (s-t.a) * (s-t.b) * (s-t.c))\nend\n",
            );
            assert!(r.defs.iter().any(|d| !d.bases.is_empty()));
        }),
        port_note(
            "gpb:511",
            "julia_inherits_edge",
            "Julia",
            "INHERITS edge of the index pipeline omitted (c); the base facts behind it are asserted",
            || {
                let r = x(
                    "lc",
                    "animals.jl",
                    "abstract type Animal end\n\nabstract type Pet <: Animal end\n\nstruct Dog <: Pet\n    name::String\nend\n\nfunction speak(d::Dog)::String\n    return \"Woof: \" * d.name\nend\n",
                );
                let base = |n: &str| r.defs.iter().find(|d| d.name == n).map(|d| d.bases.clone());
                assert_eq!(base("Pet"), Some(vec!["Animal".to_owned()]));
                assert_eq!(base("Dog"), Some(vec!["Pet".to_owned()]));
            },
        ),
        port("gpb:607", "matlab_function_nodes", "MATLAB", || {
            let r = x(
                "lc",
                "stats.m",
                "function result = compute_mean(data)\n    result = sum_values(data) / length(data);\nend\n\nfunction s = sum_values(v)\n    s = 0;\n    for i = 1:length(v)\n        s = s + v(i);\n    end\nend\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        port("gpb:626", "matlab_multiple_functions", "MATLAB", || {
            let r = x(
                "lc",
                "linalg.m",
                "function c = dot_product(a, b)\n    c = sum(a .* b);\nend\n\nfunction n = vec_norm(v)\n    n = sqrt(dot_product(v, v));\nend\n\nfunction u = normalize(v)\n    u = v / vec_norm(v);\nend\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        port("gpb:718", "pascal_function_nodes", "Pascal", || {
            let r = x(
                "lc",
                "arith.pas",
                "unit Arith;\n\ninterface\n\nfunction Add(a, b: Integer): Integer;\nfunction Multiply(a, b: Integer): Integer;\nprocedure PrintResult(val: Integer);\n\nimplementation\n\nfunction Add(a, b: Integer): Integer;\nbegin\n  Result := a + b;\nend;\n\nfunction Multiply(a, b: Integer): Integer;\nbegin\n  Result := a * b;\nend;\n\nprocedure PrintResult(val: Integer);\nbegin\n  Writeln(val);\nend;\n\nend.\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        port("gpb:747", "pascal_record_node", "Pascal", || {
            let r = x(
                "lc",
                "geom.pas",
                "unit Geom;\n\ninterface\n\ntype\n  TPoint = record\n    X, Y: Double;\n  end;\n\n  TRect = record\n    TopLeft: TPoint;\n    BottomRight: TPoint;\n  end;\n\nfunction Distance(P1, P2: TPoint): Double;\n\nimplementation\n\nfunction Distance(P1, P2: TPoint): Double;\nbegin\n  Result := 0.0;\nend;\n\nend.\n",
            );
            assert!(type_nodes(&r) >= 1); // TPoint, TRect
        }),
        port("gpb:774", "pascal_uses_import_extracted", "Pascal", || {
            let r = x(
                "lc",
                "myunit.pas",
                "unit MyUnit;\n\ninterface\n\nuses\n  SysUtils, Classes, Math;\n\nprocedure DoWork;\n\nimplementation\n\nprocedure DoWork;\nbegin\n  Writeln(IntToStr(42));\nend;\n\nend.\n",
            );
            assert!(!r.imports.is_empty());
        }),
        port("gpb:797", "pascal_class_inheritance_extracted", "Pascal", || {
            let r = x(
                "lc",
                "zoo.pas",
                "unit Zoo;\n\ninterface\n\ntype\n  TAnimal = class\n    procedure Speak; virtual;\n  end;\n\n  TDog = class(TAnimal)\n    procedure Speak; override;\n  end;\n\n  TCat = class(TAnimal)\n    procedure Speak; override;\n  end;\n\nimplementation\n\nprocedure TAnimal.Speak; begin end;\nprocedure TDog.Speak; begin Writeln('Woof'); end;\nprocedure TCat.Speak; begin Writeln('Meow'); end;\n\nend.\n",
            );
            assert!(r.defs.iter().any(|d| !d.bases.is_empty()));
        }),
        port_note(
            "gpb:832",
            "pascal_inherits_edge",
            "Pascal",
            "INHERITS edge of the index pipeline omitted (c); the base facts behind it are asserted",
            || {
                let r = x(
                    "lc",
                    "vehicles.pas",
                    "unit Vehicles;\n\ninterface\n\ntype\n  TVehicle = class\n    function GetSpeed: Integer; virtual;\n  end;\n\n  TCar = class(TVehicle)\n    function GetSpeed: Integer; override;\n  end;\n\n  TTruck = class(TVehicle)\n    function GetSpeed: Integer; override;\n  end;\n\nimplementation\n\nfunction TVehicle.GetSpeed: Integer; begin Result := 0; end;\nfunction TCar.GetSpeed: Integer; begin Result := 100; end;\nfunction TTruck.GetSpeed: Integer; begin Result := 80; end;\n\nend.\n",
                );
                let base = |n: &str| r.defs.iter().find(|d| d.name == n).map(|d| d.bases.clone());
                assert_eq!(base("TCar"), Some(vec!["TVehicle".to_owned()]));
                assert_eq!(base("TTruck"), Some(vec!["TVehicle".to_owned()]));
            },
        ),
    ]
}

// ------------------------------------------------ test_grammar_probe_c.c

fn probe_c_cases() -> Vec<Case> {
    vec![
        port("gpc:314", "solidity_contract_node", "Solidity", || {
            let r = x(
                "lc",
                "token.sol",
                "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.0;\n\ncontract Token {\n    mapping(address => uint256) public balances;\n\n    function mint(address to, uint256 amount) public {\n        balances[to] += amount;\n    }\n}\n",
            );
            assert!(type_nodes(&r) >= 1);
        }),
        port("gpc:334", "solidity_interface_node", "Solidity", || {
            let r = x(
                "gpc",
                "IERC20.sol",
                "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.0;\n\ninterface IERC20 {\n    function totalSupply() external view returns (uint256);\n    function transfer(address to, uint256 amount) external returns (bool);\n}\n",
            );
            assert!(r.defs.iter().filter(|d| d.label == "Interface").count() >= 1);
        }),
        port("gpc:350", "solidity_method_nodes", "Solidity", || {
            let r = x(
                "lc",
                "vault.sol",
                "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.0;\n\ncontract Vault {\n    uint256 private balance;\n\n    function deposit(uint256 amount) public {\n        balance += amount;\n    }\n\n    function withdraw(uint256 amount) public {\n        require(balance >= amount);\n        balance -= amount;\n    }\n}\n",
            );
            assert!(nodes(&r, "Method") >= 2);
        }),
        port("gpc:375", "solidity_import_extracted", "Solidity", || {
            let r = x(
                "gpc",
                "a.sol",
                "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.0;\n\nimport \"@openzeppelin/contracts/token/ERC20/ERC20.sol\";\nimport {Ownable} from \"@openzeppelin/contracts/access/Ownable.sol\";\n\ncontract MyToken {\n}\n",
            );
            assert!(r.imports.len() >= 2);
        }),
        port("gpc:395", "solidity_contract_inheritance", "Solidity", || {
            let r = x(
                "gpc",
                "inherit.sol",
                "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.0;\n\ncontract Base {\n    function baseFunc() public virtual {}\n}\n\ncontract Child is Base {\n    function childFunc() public {}\n}\n",
            );
            assert!(r.defs.iter().any(|d| !d.bases.is_empty()));
        }),
        port("gpc:547", "sway_function_nodes", "Sway", || {
            let r = x(
                "lc",
                "contract.sw",
                "fn compute(x: u64) -> u64 {\n    x * x\n}\n\nfn validate(v: u64) -> bool {\n    v > 0\n}\n",
            );
            assert!(nodes(&r, "Function") >= 2);
        }),
        port("gpc:564", "sway_struct_node", "Sway", || {
            let r = x(
                "gpc",
                "geom.sw",
                "struct Point {\n    x: u64,\n    y: u64,\n}\n\nstruct Rectangle {\n    origin: Point,\n    width: u64,\n    height: u64,\n}\n",
            );
            assert!(r.defs.iter().filter(|d| d.label == "Struct").count() >= 2);
        }),
        port("gpc:585", "sway_use_import_extracted", "Sway", || {
            let r = x(
                "gpc",
                "a.sw",
                "use fuel_std::address::Address;\nuse fuel_std::token::transfer;\n\nfn run() {}\n",
            );
            assert!(r.imports.len() >= 2);
        }),
        port("gpc:599", "sway_abi_node", "Sway", || {
            let r = x(
                "gpc",
                "abi.sw",
                "abi MyContract {\n    fn total_supply() -> u64;\n    fn balance_of(addr: b256) -> u64;\n}\n",
            );
            assert!(r.defs.iter().filter(|d| d.label == "Interface").count() >= 1);
        }),
        port("gpc:615", "sway_impl_node", "Sway", || {
            let r = x(
                "gpc",
                "counter.sw",
                "struct Counter { value: u64 }\n\nimpl Counter {\n    fn new() -> Self { Counter { value: 0 } }\n    fn increment(ref mut self) { self.value += 1; }\n}\n",
            );
            assert!(r.defs.iter().filter(|d| d.label == "Class").count() >= 1);
        }),
    ]
}

// ------------------------------------------------ test_grammar_probe_d.c

fn probe_d_cases() -> Vec<Case> {
    vec![
        port("gpd:582", "probe_func_function", "FunC", || {
            let r = x(
                "lc",
                "math.fc",
                "int square(int n) {\n    return n * n;\n}\n\nint cube(int n) {\n    return n * square(n);\n}\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        na(
            "gpd:599",
            "probe_func_imports_edge",
            "FunC",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the include import facts are ported in the branch tests",
        ),
        port("gpd:620", "probe_func_no_type_nodes", "FunC", || {
            let r = x("lc", "noop.fc", "() noop() {\n}\n");
            assert_eq!(type_nodes(&r), 0);
        }),
        port("gpd:804", "probe_magma_function", "Magma", || {
            let r = x(
                "lc",
                "arith.mag",
                "function Square(n)\n    return n * n;\nend function;\n\nfunction Cube(n)\n    return n * Square(n);\nend function;\n",
            );
            assert!(callable_nodes(&r) >= 2);
        }),
        port("gpd:820", "probe_magma_procedure", "Magma", || {
            let r = x(
                "lc",
                "proc.mag",
                "procedure PrintVal(n)\n    print n;\nend procedure;\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        port("gpd:832", "probe_magma_no_type_nodes", "Magma", || {
            let r = x("lc", "simple.mag", "function Id(x)\n    return x;\nend function;\n");
            assert_eq!(type_nodes(&r), 0);
        }),
        port("gpd:854", "probe_move_function", "Move", || {
            let r = x(
                "lc",
                "math.move",
                "module 0x1::math {\n    public fun double(n: u64): u64 {\n        n * 2\n    }\n\n    public fun square(n: u64): u64 {\n        n * n\n    }\n}\n",
            );
            assert!(callable_nodes(&r) >= 1);
        }),
        na(
            "gpd:873",
            "probe_move_imports_edge",
            "Move",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the `use` import facts are ported in the branch tests",
        ),
        port("gpd:897", "probe_move_struct_not_extracted", "Move", || {
            // The grammar models `struct` only as an anonymous token.
            let r = x(
                "lc",
                "types.move",
                "module 0x1::types {\n    struct Point has copy, drop {\n        x: u64,\n        y: u64,\n    }\n\n    public fun origin(): Point {\n        Point { x: 0, y: 0 }\n    }\n}\n",
            );
            assert_eq!(type_nodes(&r), 0);
        }),
        port("gpd:1725", "probe_wolfram_function", "Wolfram", || {
            let r = x("lc", "math.wl", "Square[n_] := n * n\n\nCube[n_] := n * Square[n]\n");
            assert!(callable_nodes(&r) >= 2);
        }),
        port("gpd:1742", "probe_wolfram_set_definition", "Wolfram", || {
            let r = x(
                "lc",
                "const.wl",
                "Pi = 3.14159265\n\nE = 2.71828182\n\nDouble[n_] := n * 2\n",
            );
            assert!(callable_nodes(&r) >= 1);
            assert!(has_def(&r, "Function", "Double"));
        }),
        na(
            "gpd:1764",
            "probe_wolfram_get_import",
            "Wolfram",
            'c',
            "asserts IMPORTS edges of the two-file index pipeline (`m.imports >= 1`), expected RED upstream; the `<<` import facts are ported in the branch tests",
        ),
        port("gpd:1782", "probe_wolfram_no_type_nodes", "Wolfram", || {
            let r = x("lc", "simple.wl", "Id[x_] := x\n");
            assert_eq!(type_nodes(&r), 0);
        }),
    ]
}

fn probe_d_heavy_cases() -> Vec<Case> {
    #[cfg(feature = "lang-cobol")]
    {
        vec![
            port("gpd:470", "probe_cobol_program_node", "COBOL", || {
                let r = x(
                    "lc",
                    "hello.cob",
                    "       IDENTIFICATION DIVISION.\n       PROGRAM-ID. HELLO.\n       PROCEDURE DIVISION.\n           MAIN-PARA.\n               DISPLAY 'Hello, World!'.\n               STOP RUN.\n",
                );
                assert!(callable_nodes(&r) >= 1);
            }),
            port("gpd:485", "probe_cobol_no_crash", "COBOL", || {
                let r = x(
                    "lc",
                    "calc.cob",
                    "       IDENTIFICATION DIVISION.\n       PROGRAM-ID. CALC.\n       DATA DIVISION.\n       WORKING-STORAGE SECTION.\n           01 NUM PIC 9(4) VALUE 0.\n       PROCEDURE DIVISION.\n           COMPUTE NUM = 2 + 2.\n           STOP RUN.\n",
                );
                assert!(!r.defs.is_empty());
            }),
        ]
    }
    #[cfg(not(feature = "lang-cobol"))]
    {
        Vec::new()
    }
}

// ------------------------------------------------ test_grammar_probe_g.c

#[allow(unused_mut)] // a build without the heavy languages adds nothing
fn probe_g_cases() -> Vec<Case> {
    let mut v = vec![
        port("gpg:969", "probe_form_variable_node", "FORM", || {
            let r = x(
                "lc",
                "calc.frm",
                "Symbol x, y, z;\nLocal F = x^2 + y^2 + z^2;\nPrint;\n.end\n",
            );
            assert!(nodes(&r, "Variable") >= 1);
            assert!(nodes(&r, "Module") >= 1);
        }),
        port("gpg:982", "probe_form_procedure", "FORM", || {
            let r = x(
                "lc",
                "proc.frm",
                "#procedure Square(x)\n  id `x'^2 = `x'^2;\n#endprocedure\n\nSymbol a;\nLocal expr = a^2;\n.end\n",
            );
            assert!(!r.defs.is_empty());
        }),
    ];
    #[cfg(feature = "lang-sql")]
    {
        v.push(port("gpg:616", "probe_sql_table_node", "SQL", || {
            let r = x(
                "lc",
                "schema.sql",
                "CREATE TABLE users (\n  id INTEGER PRIMARY KEY,\n  name TEXT NOT NULL\n);\n\nSELECT id, name FROM users WHERE id = 1;\n",
            );
            // CREATE TABLE is a first-class Table, and no longer a generic Variable.
            assert!(nodes(&r, "Table") >= 1);
            assert_eq!(nodes(&r, "Variable"), 0);
            assert!(nodes(&r, "Module") >= 1);
        }));
        v.push(port("gpg:633", "probe_sql_insert_select", "SQL", || {
            // A DML-only file has no table definitions.
            let r = x(
                "lc",
                "queries.sql",
                "INSERT INTO orders (user_id, total) VALUES (1, 99.99);\nSELECT o.id, u.name FROM orders o JOIN users u ON o.user_id = u.id;\n",
            );
            assert_eq!(nodes(&r, "Table"), 0);
            assert_eq!(nodes(&r, "Variable"), 0);
        }));
    }
    v
}

// ------------------------------------- test_node_creation_probe.c, cv tests

#[allow(unused_mut)] // a build without the heavy languages adds nothing
fn ncp_cases() -> Vec<Case> {
    let mut v = vec![port("ncp:1619", "probe_r_functions_calls", "R", || {
        let r = x(
            "ncp",
            "math.R",
            "square <- function(x) {\n  x * x\n}\n\nsum_squares <- function(a, b) {\n  square(a) + square(b)\n}\n\nrun <- function() {\n  cat(sum_squares(3, 4), \"\\n\")\n}\n\nrun()\n",
        );
        assert!(callable_nodes(&r) >= 2);
        assert!(call_in(&r, "square", "sum_squares"));
    })];
    #[cfg(feature = "lang-fortran")]
    v.push(port("ncp:1642", "probe_fortran_functions_calls", "Fortran", || {
        let r = x(
            "ncp",
            "math.f90",
            "function square(x) result(y)\n    integer, intent(in) :: x\n    integer :: y\n    y = x * x\nend function square\n\nfunction sum_sq(a, b) result(total)\n    integer, intent(in) :: a, b\n    integer :: total\n    total = square(a) + square(b)\nend function sum_sq\n",
        );
        assert!(callable_nodes(&r) >= 1);
        assert!(call_in(&r, "square", "sum_sq"));
    }));
    v
}

/// `cv_measure` / `cv_expect` (test_conditional_variants.c:157): one `pick` QN, a span per branch,
/// `pick` calls `alpha` and `beta`, and `caller` calls `pick`.
fn cv_check(path: &str, src: &str) {
    let r = x("t", path, src);
    let picks: Vec<_> = r.defs.iter().filter(|d| d.name == "pick").collect();
    assert_eq!(
        picks.iter().map(|d| d.qn.as_str()).collect::<BTreeSet<_>>().len(),
        1,
        "one pick QN"
    );
    assert!(picks.len() >= 2, "a span per branch: {}", picks.len());
    assert!(call_in(&r, "alpha", "pick"), "pick -> alpha");
    assert!(call_in(&r, "beta", "pick"), "pick -> beta");
    assert!(call_in(&r, "pick", "caller"), "caller -> pick");
}

#[allow(unused_mut)] // a build without the heavy languages adds nothing
fn cv_cases() -> Vec<Case> {
    let mut v = vec![
        port_note(
            "cv:381",
            "cv_pascal_ifdef",
            "Pascal",
            "`variants` property and graph edges omitted (a)",
            || {
                cv_check(
                    "pick.pas",
                    "unit pick;\ninterface\nprocedure caller;\nimplementation\nprocedure alpha; begin end;\nprocedure beta; begin end;\n{$IFDEF WINDOWS}\nprocedure pick; begin alpha(); end;\n{$ELSE}\nprocedure pick; begin beta(); end;\n{$ENDIF}\nprocedure caller; begin pick(); end;\nend.\n",
                );
            },
        ),
        port_note(
            "cv:390",
            "cv_julia_static_if",
            "Julia",
            "`variants` property and graph edges omitted (a)",
            || {
                cv_check(
                    "pick.jl",
                    "alpha() = nothing\nbeta() = nothing\n@static if Sys.iswindows()\n    pick() = alpha()\nelse\n    pick() = beta()\nend\ncaller() = pick()\n",
                );
            },
        ),
    ];
    #[cfg(feature = "lang-fortran")]
    v.push(port_note(
        "cv:371",
        "cv_fortran_preprocessed",
        "Fortran",
        "`variants` property and graph edges omitted (a)",
        || {
            cv_check(
                "pick.F90",
                "module pickmod\ncontains\n  subroutine alpha()\n  end subroutine alpha\n  subroutine beta()\n  end subroutine beta\n#ifdef WINDOWS\n  subroutine pick()\n    call alpha()\n  end subroutine pick\n#else\n  subroutine pick()\n    call beta()\n  end subroutine pick\n#endif\n  subroutine caller()\n    call pick()\n  end subroutine caller\nend module pickmod\n",
            );
        },
    ));
    v
}

// ------------------------------------------------ test_parse_coverage.c cases

/// `PAS_CYRILLIC_MEMBERS` (test_parse_coverage.c:1914): the reporter's snippet of issue 2211.
const PAS_CYRILLIC_MEMBERS: &[u8] = b"unit Demo;\ninterface\nprocedure Demo1C;\nimplementation\nprocedure Demo1C;\nvar\n  v8_Base, v8_dst, NM: Variant;\nbegin\n  v8_dst := v8_Base.\xd0\x94\xd0\xbe\xd0\xba\xd1\x83\xd0\xbc\xd0\xb5\xd0\xbd\xd1\x82\xd1\x8b.\xd0\xa1\xd1\x87\xd0\xb5\xd1\x82\xd0\x9d\xd0\xb0\xd0\x9e\xd0\xbf\xd0\xbb\xd0\xb0\xd1\x82\xd1\x83\xd0\x9f\xd0\xbe\xd1\x81\xd1\x82\xd0\xb0\xd0\xb2\xd1\x89\xd0\xb8\xd0\xba\xd0\xb0.\xd0\x9d\xd0\xb0\xd0\xb9\xd1\x82\xd0\xb8\xd0\x9f\xd0\xbe\xd0\x9d\xd0\xbe\xd0\xbc\xd0\xb5\xd1\x80\xd1\x83('1', Now);\n  if v8_dst.\xd0\x9f\xd1\x83\xd1\x81\xd1\x82\xd0\xb0\xd1\x8f() then Exit;\n  NM := v8_Base.\xd0\xa1\xd0\xbf\xd1\x80\xd0\xb0\xd0\xb2\xd0\xbe\xd1\x87\xd0\xbd\xd0\xb8\xd0\xba\xd0\xb8.\xd0\x9d\xd0\xbe\xd0\xbc\xd0\xb5\xd0\xbd\xd0\xba\xd0\xbb\xd0\xb0\xd1\x82\xd1\x83\xd1\x80\xd0\xb0.\xd0\x9d\xd0\xb0\xd0\xb9\xd1\x82\xd0\xb8\xd0\x9f\xd0\xbe\xd0\x9a\xd0\xbe\xd0\xb4\xd1\x83('123', 0);\n  if not NM.\xd0\x9f\xd1\x83\xd1\x81\xd1\x82\xd0\xb0\xd1\x8f() then\n    NM.\xd0\x9f\xd0\xbe\xd0\xbb\xd1\x83\xd1\x87\xd0\xb8\xd1\x82\xd1\x8c\xd0\x9e\xd0\xb1\xd1\x8a\xd0\xb5\xd0\xba\xd1\x82().\xd0\x97\xd0\xb0\xd0\xbf\xd0\xb8\xd1\x81\xd0\xb0\xd1\x82\xd1\x8c();\nend;\nend.\n";
/// `PAS_CYRILLIC_PROC` (test_parse_coverage.c:1969): a Cyrillic procedure name, parameter, and locals,
/// with keyword-boundary cases (`begin<Value>` is one identifier, `&begin` is escaped).
const PAS_CYRILLIC_PROC: &[u8] = b"unit Kw;\ninterface\nimplementation\nprocedure \xd0\x9e\xd0\xb1\xd1\x80\xd0\xb0\xd0\xb1\xd0\xbe\xd1\x82\xd0\xb0\xd1\x82\xd1\x8c\xd0\x94\xd0\xbe\xd0\xba\xd1\x83\xd0\xbc\xd0\xb5\xd0\xbd\xd1\x82(const \xd0\x98\xd0\xbc\xd1\x8f: string);\nvar\n  begin\xd0\x97\xd0\xbd\xd0\xb0\xd1\x87\xd0\xb5\xd0\xbd\xd0\xb8\xd0\xb5, &begin: Integer;\n  \xd0\xa1\xd1\x87\xd1\x91\xd1\x82\xd1\x87\xd0\xb8\xd0\xba2: Integer;\nbegin\n  BEGIN \xd0\xa1\xd1\x87\xd1\x91\xd1\x82\xd1\x87\xd0\xb8\xd0\xba2 := 1; END;\n  begin\xd0\x97\xd0\xbd\xd0\xb0\xd1\x87\xd0\xb5\xd0\xbd\xd0\xb8\xd0\xb5 := \xd0\xa1\xd1\x87\xd1\x91\xd1\x82\xd1\x87\xd0\xb8\xd0\xba2;\nend;\nprocedure AfterIt;\nbegin\nend;\nend.\n";
const PAS_CYR_PROC_NAME: &str = "ОбработатьДокумент";

#[allow(unused_mut)] // a build without the heavy languages adds nothing
fn parse_coverage_cases() -> Vec<Case> {
    let mut v = vec![
        port_note(
            "pc:1997",
            "pascal_cyrillic_member_calls_not_partial_issue2211",
            "Pascal",
            "`error_region_count` and `error_ranges` omitted (a)",
            || {
                let r = xb("t", "Demo.pas", PAS_CYRILLIC_MEMBERS);
                assert!(!r.parse_incomplete);
                assert!(has_def_any(&r, "Demo1C"));
            },
        ),
        port_note(
            "pc:2008",
            "pascal_cyrillic_procedure_name_extracted_issue2211",
            "Pascal",
            "`error_region_count` omitted (a)",
            || {
                let r = xb("t", "Kw.pas", PAS_CYRILLIC_PROC);
                assert!(!r.parse_incomplete);
                assert!(has_def_any(&r, PAS_CYR_PROC_NAME));
                assert!(has_def_any(&r, "AfterIt"));
            },
        ),
        port_note(
            "pc:2019",
            "pascal_ascii_control_still_clean_issue2211",
            "Pascal",
            "`error_region_count` omitted (a)",
            || {
                let r = x(
                    "t",
                    "Plain.pas",
                    "unit Plain;\ninterface\nprocedure Run;\nimplementation\nprocedure Run;\nvar\n  Base, Doc: Variant;\nbegin\n  Doc := Base.Documents.Invoice.FindByNumber('1', Now);\n  if Doc.IsEmpty() then Exit;\n  Doc.GetObject().Write();\nend;\nend.\n",
                );
                assert!(!r.parse_incomplete);
                assert!(has_def_any(&r, "Run"));
            },
        ),
        port_note(
            "pc:2029",
            "pascal_broken_source_still_flagged_issue2211",
            "Pascal",
            "`error_region_count` omitted (a)",
            || {
                let r = x(
                    "t",
                    "Broken.pas",
                    "unit Broken;\ninterface\nimplementation\nprocedure Bad;\nbegin\n  x := := 1 )) ;\nend;\nprocedure Good;\nbegin\nend;\nend.\n",
                );
                assert!(r.parse_incomplete);
                assert!(has_def_any(&r, "Good"));
            },
        ),
    ];
    v.extend(parse_coverage_sql_cases());
    v
}

/// The SQL cases of `test_parse_coverage.c` run as unit tests of the crate: the full-parse
/// comparison needs a spec without the included ranges (`extract_with` is crate-private).
#[cfg(feature = "lang-sql")]
fn parse_coverage_sql_cases() -> Vec<Case> {
    let sql = |id: &str, name: &str, file: &'static str, test: &'static str, note: &'static str| Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang: "SQL",
        disp: Disp::Unit(file, test),
        note,
    };
    vec![
        sql(
            "pc:1273",
            "sql_dump_literal_rows_leave_the_graph_unchanged_issue1735",
            "src/lang/sql.rs",
            "dump_literal_rows_leave_the_facts_unchanged",
            "the result fingerprint compares the retained facts; `complexity`, `body_tokens`, `rw`, `type_refs`, and the site bytes are dropped (a); the full parse comes from a spec without `parse_ranges`, not from the C env seam",
        ),
        sql(
            "pc:1311",
            "sql_dump_tuple_with_subquery_or_call_is_still_parsed_issue1735",
            "src/lang/sql.rs",
            "dump_tuple_with_subquery_or_call_is_still_parsed",
            "the value usage of `country` omitted (a); the `MAX` call of the subquery row is asserted",
        ),
        sql(
            "pc:1323",
            "sql_dump_parse_does_not_grow_with_the_row_count_issue1735",
            "src/lang/sql.rs",
            "dump_parse_does_not_grow_with_the_row_count",
            "the tree nodes are counted by a walk of the parsed tree (`tree_nodes` is a C field)",
        ),
        sql(
            "pc:1343",
            "sql_dump_of_many_megabytes_is_indexed_not_timed_out_issue1735",
            "src/lang/sql.rs",
            "dump_of_many_megabytes_is_indexed",
            "the value usage of `country` omitted (a); a `MAX` call of the subquery rows is asserted; the tree nodes are counted by a walk of the parsed tree (`tree_nodes` is a C field); the port has no parse budget (G12)",
        ),
        sql(
            "pc:1387",
            "sql_values_scanner_excludes_only_literal_rows_issue1735",
            "src/lang/sql_values.rs",
            "excludes_only_literal_rows",
            "",
        ),
        sql(
            "pc:1431",
            "sql_values_scanner_keeps_positions_of_kept_text_issue1735",
            "src/lang/sql_values.rs",
            "keeps_positions_of_kept_text",
            "the line of the table after the cut is asserted in the unit test `dump_cut_keeps_the_line_of_later_defs`",
        ),
    ]
}
#[cfg(not(feature = "lang-sql"))]
fn parse_coverage_sql_cases() -> Vec<Case> {
    Vec::new()
}

// ----------------------------------------------- test_lang_contract.c rows

/// A same-file caller to callee fact: a call whose enclosing function is a def of the file
/// (`m.calls >= 1 && m.callers >= 1` of `lang_metrics`).
fn caller_call(f: &FileFacts) -> bool {
    f.calls.iter().any(|c| {
        f.defs
            .iter()
            .any(|d| matches!(d.label.as_str(), "Function" | "Method") && d.qn == c.enclosing_func_qn)
    })
}

fn lc_row(id: &str, lang: &'static str, path: &'static str, src: &'static str, note: &'static str) -> Case {
    port_note(
        id,
        &format!("contract_calls_breadth {}", lang.to_lowercase()),
        lang,
        note,
        move || {
            let r = x("lc", path, src);
            assert!(!r.calls.is_empty() && caller_call(&r), "no caller to callee fact");
        },
    )
}

#[allow(unused_mut)] // a build without the heavy languages adds nothing
fn lc_cases() -> Vec<Case> {
    const EDGE: &str = "the CALLS edge of the index pipeline omitted (c); the caller and call facts are asserted";
    let mut v = vec![
        lc_row(
            "lc:834",
            "R",
            "a.R",
            "helper <- function(x) {\n  x * 2\n}\n\nrun <- function() {\n  helper(21)\n}\n",
            EDGE,
        ),
        lc_row(
            "lc:836",
            "Julia",
            "a.jl",
            "function helper(x)\n    return x + 1\nend\n\nfunction run(n)\n    return helper(n)\nend\n",
            EDGE,
        ),
        lc_row(
            "lc:869",
            "Pascal",
            "a.pas",
            "procedure Helper(x: Integer);\nbegin\n  WriteLn(x);\nend;\n\nprocedure Run;\nbegin\n  Helper(1);\nend;\n",
            EDGE,
        ),
        lc_row(
            "lc:877",
            "Solidity",
            "a.sol",
            "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.0;\n\nfunction helper(uint256 x) pure returns (uint256) {\n    return x + 1;\n}\n\nfunction run(uint256 y) pure returns (uint256) {\n    return helper(y);\n}\n",
            "the CALLS edge of the index pipeline omitted (c); upstream marks the row a known gap (`expect_calls=false`)",
        ),
        lc_row(
            "lc:894",
            "Ada",
            "a.adb",
            "procedure Run is\n   procedure Helper is\n   begin\n      null;\n   end Helper;\nbegin\n   Helper;\nend Run;\n",
            "the CALLS edge of the index pipeline omitted (c); upstream marks the row a known gap (`expect_calls=false`)",
        ),
        lc_row(
            "lc:907",
            "Cairo",
            "a.cairo",
            "fn helper(x: felt252) -> felt252 {\n    x + 1\n}\n\nfn run() -> felt252 {\n    helper(41)\n}\n",
            EDGE,
        ),
        lc_row(
            "lc:957",
            "MATLAB",
            "a.m",
            "function run()\n    helper();\nend\n\nfunction helper()\n    disp('hi');\nend\n",
            EDGE,
        ),
        lc_row(
            "lc:980",
            "Sway",
            "a.sw",
            "fn helper() {}\n\nfn run() {\n    helper();\n}\n",
            EDGE,
        ),
    ];
    #[cfg(feature = "lang-fortran")]
    v.push(lc_row(
        "lc:864",
        "Fortran",
        "a.f90",
        "function helper(x) result(y)\n    integer, intent(in) :: x\n    integer :: y\n    y = x + 1\nend function helper\n\nfunction run(n) result(total)\n    integer, intent(in) :: n\n    integer :: total\n    total = helper(n) + helper(n + 1)\nend function run\n",
        EDGE,
    ));
    v.push(na(
        "lc:746",
        "contract_all_grammars_in_graph (rows of the 18 B6 languages)",
        "all B6",
        'c',
        "indexes every `CBM_GRAMMAR_CASES` fixture through the pipeline and counts the graph nodes of each file; the definitions of the same fixtures are asserted in the gr and lbl rows",
    ));
    v
}

// ------------------------------------------------------ test_language.c

/// `cbm_language_for_extension(ext) == lang` over the registry of the port.
fn ext_is(lang: &'static str, exts: &'static [&'static str]) -> impl Fn() + 'static {
    move || {
        for e in exts {
            assert_eq!(lang_of(&format!("a.{e}")), Some(lang), ".{e}");
        }
    }
}

#[allow(unused_mut)] // a build without the heavy languages adds nothing
fn lang_cases() -> Vec<Case> {
    let mut v = vec![
        port("lang:207", "lang_ext_r", "R", ext_is("r", &["r"])),
        port("lang:211", "lang_ext_R", "R", ext_is("r", &["R"])),
        port("lang:241", "lang_ext_julia", "Julia", ext_is("julia", &["jl"])),
        port("lang:315", "lang_ext_matlab", "MATLAB", ext_is("matlab", &["matlab"])),
        port("lang:319", "lang_ext_mlx", "MATLAB", ext_is("matlab", &["mlx"])),
        port("lang:327", "lang_ext_form", "FORM", ext_is("form", &["frm"])),
        port("lang:331", "lang_ext_prc", "FORM", ext_is("form", &["prc"])),
        port("lang:335", "lang_ext_magma", "Magma", ext_is("magma", &["mag"])),
        port("lang:339", "lang_ext_magma2", "Magma", ext_is("magma", &["magma"])),
        port("lang:343", "lang_ext_wolfram", "Wolfram", ext_is("wolfram", &["wl"])),
        port("lang:347", "lang_ext_wls", "Wolfram", ext_is("wolfram", &["wls"])),
        port(
            "lang:880",
            "lang_ext_solidity",
            "Solidity",
            ext_is("solidity", &["sol"]),
        ),
        port(
            "lang:907",
            "lang_ext_pascal",
            "Pascal",
            ext_is("pascal", &["pas", "lpr", "dpr"]),
        ),
        port("lang:966", "lang_ext_ada", "Ada", ext_is("ada", &["adb", "ads"])),
        port("lang:1049", "lang_ext_sway", "Sway", ext_is("sway", &["sw"])),
        port("lang:1225", "lang_ext_cairo", "Cairo", ext_is("cairo", &["cairo"])),
        port("lang:1230", "lang_ext_move", "Move", ext_is("move", &["move"])),
        port("lang:1235", "lang_ext_mojo", "Mojo", ext_is("mojo", &["mojo"])),
        port("lang:1268", "lang_ext_func", "FunC", ext_is("func", &["fc"])),
        port_note(
            "lang:1245",
            "lang_ext_plsql",
            "PL/SQL",
            "`.sql` is asserted with the SQL grammar linked (feature `lang-sql`)",
            || {
                ext_is(
                    "plsql",
                    &[
                        "pks", "pkb", "pck", "pls", "plb", "plsql", "fnc", "trg", "bdy", "tps", "tpb",
                    ],
                )();
                // .prc stays FORM.
                assert_eq!(lang_of("a.prc"), Some("form"));
                #[cfg(feature = "lang-sql")]
                assert_eq!(lang_of("a.sql"), Some("sql"));
            },
        ),
        port_note(
            "lang:1473",
            "lang_classify_unreadable_content_keeps_the_name_default",
            "MATLAB",
            "only the `.m` and `.frm` rows (the default of the name); the other rows belong to other batches and the content probe belongs to discover",
            || {
                assert_eq!(lang_of("a.m"), Some("matlab"));
                assert_eq!(lang_of("a.frm"), Some("form"));
            },
        ),
        na(
            "lang:666",
            "lang_m_magma",
            "Magma",
            'c',
            "asserts `cbm_disambiguate_m` reads a `.m` file and tells Magma from MATLAB and Objective-C; content disambiguation belongs to file discovery, not to the extractor (PORTING.md, LangSpec rows)",
        ),
        na(
            "lang:679",
            "lang_m_matlab",
            "MATLAB",
            'c',
            "asserts `cbm_disambiguate_m` reads a `.m` file and picks MATLAB; content disambiguation belongs to file discovery, not to the extractor",
        ),
        na(
            "lang:692",
            "lang_m_default_on_read_fail",
            "MATLAB",
            'c',
            "asserts `cbm_disambiguate_m` on a file that does not exist; it reads the file system, and the registry keeps the name default `.m` to MATLAB (asserted in lang:1473)",
        ),
        na(
            "lang:771",
            "lang_frm_form_stays_form",
            "FORM",
            'c',
            "asserts `cbm_disambiguate_frm` reads a `.frm` file and tells FORM from Visual Basic; content disambiguation belongs to file discovery, not to the extractor",
        ),
        na(
            "lang:1402",
            "lang_classify_matches_every_content_rule (rows b.m, c.m, d.m, p.frm)",
            "Magma",
            'c',
            "asserts `cbm_language_classify` and the path probes on file content; content disambiguation belongs to file discovery, not to the extractor",
        ),
        na(
            "lang:1512",
            "lang_classify_reads_only_its_probe (late.m)",
            "MATLAB",
            'c',
            "asserts how many leading bytes the `.m` content probe reads; content disambiguation belongs to file discovery, not to the extractor",
        ),
    ];
    #[cfg(feature = "lang-sql")]
    v.push(port("lang:397", "lang_ext_sql", "SQL", ext_is("sql", &["sql"])));
    #[cfg(feature = "lang-fortran")]
    {
        v.push(port(
            "lang:269",
            "lang_ext_fortran",
            "Fortran",
            ext_is("fortran", &["f90"]),
        ));
        v.push(port("lang:273", "lang_ext_f95", "Fortran", ext_is("fortran", &["f95"])));
        v.push(port("lang:277", "lang_ext_f03", "Fortran", ext_is("fortran", &["f03"])));
        v.push(port("lang:281", "lang_ext_f08", "Fortran", ext_is("fortran", &["f08"])));
    }
    #[cfg(feature = "lang-cobol")]
    {
        v.push(port("lang:293", "lang_ext_cobol", "COBOL", ext_is("cobol", &["cob"])));
        v.push(port("lang:297", "lang_ext_cbl", "COBOL", ext_is("cobol", &["cbl"])));
    }
    v
}

// ----------------------- test_pipeline.c, test_test_impact_classify.c: index pipeline

fn pipeline_cases() -> Vec<Case> {
    vec![
        na(
            "tic:70",
            "test_impact_classify_gives_discovery_languages (b.m is MATLAB)",
            "MATLAB",
            'c',
            "asserts the language of a `.m` file in the test-impact ledger, which discovery classifies by content; the extractor selects the grammar from the path (asserted in lang:1473)",
        ),
        na(
            "pl:4463",
            "pipeline_sql_lineage_and_relation_isolation",
            "SQL",
            'c',
            "indexes a repository through the C pipeline and asserts USAGE edges between Table and View nodes and the isolation of relations in the store; the facts behind them (Table, View, and relation usages) are ported in ext:2807, ext:2819, and ext:2838",
        ),
        na(
            "pl:4509",
            "pipeline_dbt_jinja_lineage",
            "SQL",
            'c',
            "indexes a dbt repository through the C pipeline and asserts the lineage edges of the store; the facts behind them (Model def and ref and source usages) are ported in ext:2871 and ext:2887",
        ),
        na(
            "pl:4549",
            "pipeline_incremental_sql_table_rename_drops_stale_lineage",
            "SQL",
            'c',
            "asserts the incremental index of the C store drops stale lineage edges after a table rename; no incremental store in the extractor",
        ),
        na(
            "pl:476",
            "pipeline_sql_dump_graph_matches_the_full_parse_issue1735",
            "SQL",
            'c',
            "indexes a SQL dump twice (with and without the C test seam) and compares the stored nodes and edges; the facts of the cut and the full parse are compared in pc:1273",
        ),
        na(
            "pl:18066",
            "pipeline_form_call_resolution",
            "FORM",
            'c',
            "asserts the CALLS edge of `#call callee(1)` in the index pipeline and store; the call fact is ported in ext:3198",
        ),
    ]
}

fn all_cases() -> Vec<Case> {
    let mut v = ext_cases();
    v.extend(ext_sql_cases());
    v.extend(ext_fortran_cases());
    v.extend(ext_cobol_cases());
    v.extend(fixture_cases());
    v.extend(import_cases());
    v.extend(probe_a_cases());
    v.extend(probe_b_cases());
    v.extend(probe_c_cases());
    v.extend(probe_d_cases());
    v.extend(probe_d_heavy_cases());
    v.extend(probe_g_cases());
    v.extend(ncp_cases());
    v.extend(cv_cases());
    v.extend(parse_coverage_cases());
    v.extend(lc_cases());
    v.extend(lang_cases());
    v.extend(pipeline_cases());
    v
}

#[test]
fn parity_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = &c.disp
            && let Err(e) = run(f.as_ref())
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
    assert!(run(&|| panic!("boom")).is_err());
    assert!(run(&|| assert_eq!(1, 2)).is_err());
    assert!(run(&|| {}).is_ok());
}

/// Every case has a unique id; every N/A names a reason letter of design D4 and a justification;
/// every unit-test case names a test function that exists; `PORTING.md` lists exactly the cases
/// of the suite with the same disposition.
#[test]
fn inventory_matches_porting_md() {
    let cases = all_cases();
    let mut ids = BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id.clone()), "duplicate id {}", c.id);
        match &c.disp {
            Disp::Na(letter, why) => {
                assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
                assert!(why.len() > 20, "{}: justification too short", c.id);
            }
            Disp::Unit(file, test) => {
                let src = match *file {
                    "src/lang/sql.rs" => include_str!("../src/lang/sql.rs"),
                    "src/lang/sql_values.rs" => include_str!("../src/lang/sql_values.rs"),
                    other => panic!("{}: unknown unit-test file {other}", c.id),
                };
                assert!(
                    src.contains(&format!("fn {test}()")),
                    "{}: no unit test `{test}` in {file}",
                    c.id
                );
            }
            Disp::Port(_) => {}
        }
    }
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B6\n")
        .nth(1)
        .expect("`## Batch B6` section in PORTING.md");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .filter(|l| l.split(" | ").count() == 5)
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    for r in &rows {
        let (id, name, lang, disp, note) = (r[0], r[1], r[2], r[3], r[4]);
        let Some(c) = by_id.get(id) else {
            assert!(
                HEAVY.contains(&lang),
                "PORTING.md row {id} ({lang}) has no case in this build"
            );
            continue;
        };
        assert_eq!(c.name, name, "{id}: name");
        assert_eq!(c.lang, lang, "{id}: language");
        let want = match &c.disp {
            Disp::Port(_) | Disp::Unit(..) => "ported".to_owned(),
            Disp::Na(l, _) => format!("N/A({l})"),
        };
        assert_eq!(disp, want, "{id}: disposition");
        if !matches!(c.disp, Disp::Na(..)) {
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
