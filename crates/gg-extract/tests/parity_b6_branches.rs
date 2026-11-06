//! Batch B6: one test for each special case of the B6 languages that no upstream test pins
//! (codebase-memory-mcp d4980ad7570b). Each test cites the upstream branch. The SQL, COBOL, and
//! Fortran tests need `--features all-languages` (the three grammars are in `heavy`).

use gg_extract::{FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

fn names(f: &FileFacts, label: &str) -> Vec<String> {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.name.clone())
        .collect()
}

fn callees(f: &FileFacts) -> Vec<String> {
    f.calls.iter().map(|c| c.callee_name.clone()).collect()
}

fn imports(f: &FileFacts) -> Vec<String> {
    f.imports.iter().map(|i| i.module_path.clone()).collect()
}

fn def<'a>(f: &'a FileFacts, name: &str) -> &'a gg_extract::Def {
    f.defs
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no def {name}"))
}

// ------------------------------------------------------------------------------------- R

/// `resolve_r_func_name` (extract_defs.c:596): the left side of the binary operator names the
/// function value; a function value that is no operand of an assignment has no name.
#[test]
fn r_function_is_named_by_its_assignment() {
    let f = x(
        "a.R",
        "f <- function(x) x\ng = function() 1\nh <<- function() 2\nlapply(xs, function(i) i)\n",
    );
    assert_eq!(names(&f, "Function"), ["f", "g", "h"]);
}

/// `extract_r_vars` (extract_defs.c:9901): the left side of an assignment whose value is no
/// function; a string left side counts, and its text keeps the quotes.
#[test]
fn r_variables_skip_function_values() {
    let f = x("a.R", "x <- 5\nf <- function() 1\n\"s\" <- 2\nresult <- f()\n");
    assert_eq!(names(&f, "Variable"), ["x", "\"s\"", "result"]);
}

/// `extract_callee_from_fields` (extract_calls.c:314): `a$b(x)` calls `a.b`.
#[test]
fn r_dollar_call_is_the_dotted_callee() {
    let f = x("a.R", "mod$run(1)\nnested$inner$run(2)\nplain(3)\n");
    assert_eq!(callees(&f), ["mod.run", "nested$inner.run", "plain"]);
}

/// `r_collect_imports` (extract_imports.c:1611): the first positional argument of `library`,
/// `require`, `requireNamespace`, `loadNamespace`, and `source`; one import for each `box::use`
/// argument; no other call.
#[test]
fn r_import_forms() {
    let f = x(
        "a.R",
        "library(a, b)\nrequireNamespace(\"c\")\nloadNamespace('d')\nsource(\"dir/e.R\")\nbox::use(f[g], h)\nother::use(i)\nnotlib(j)\n",
    );
    assert_eq!(imports(&f), ["a", "c", "d", "dir/e.R", "f", "h"]);
}

// ---------------------------------------------------------------------------------- Julia

/// `resolve_func_name_scripting` (extract_defs.c:380, 387): the long form, the short form
/// `name(args) = body`, and no function for a plain assignment.
#[test]
fn julia_function_forms() {
    let f = x("a.jl", "function long(x)\n    x\nend\nshort(a, b) = a + b\nplain = 5\n");
    assert_eq!(names(&f, "Function"), ["long", "short"]);
}

/// `resolve_julia_func_name` (extract_defs.c:277): a qualified name resolves to its first
/// identifier within four levels (`Base.show` gives `Base`).
#[test]
fn julia_qualified_function_name_is_the_first_identifier() {
    let f = x("a.jl", "function Base.show(io, p)\n    print(io, p)\nend\n");
    assert_eq!(names(&f, "Function"), ["Base"]);
}

/// `julia_call_is_definition_head` (extract_calls.c:665): the call in the head of a definition is
/// no call; the body calls stay.
#[test]
fn julia_definition_head_is_no_call() {
    let f = x("a.jl", "function h(a)\n    g(a)\nend\nk(a) = m(a)\nn = p(1)\n");
    assert_eq!(callees(&f), ["g", "m", "p"]);
}

/// `extract_julia_base_classes` and `extract_class_def` (extract_defs.c:4551, 7952): the left of
/// `<:` names the class, the right is the base; a parametric head keeps its text.
#[test]
fn julia_type_heads() {
    let f = x(
        "a.jl",
        "abstract type Shape end\nabstract type Num <: Number end\nmutable struct Box{T} <: Shape\n    v::T\nend\nprimitive type Byte 8 end\n",
    );
    assert_eq!(names(&f, "Class"), ["Shape", "Num", "Box{T}", "Byte"]);
    assert_eq!(def(&f, "Num").bases, ["Number"]);
    assert_eq!(def(&f, "Box{T}").bases, ["Shape"]);
    assert!(def(&f, "Byte").bases.is_empty());
}

/// `get_module_parents` (helpers.c:1556): Julia has no module-parent table, so no module
/// variable is minted.
#[test]
fn julia_has_no_module_variables() {
    let f = x("a.jl", "x = 5\nconst C = 3\n");
    assert!(names(&f, "Variable").is_empty());
}

// --------------------------------------------------------------------------------- MATLAB

/// `extract_scripting_callee` (extract_calls.c:536): a command-syntax call is named by its first
/// child.
#[test]
fn matlab_command_call() {
    let f = x("a.m", "function f()\n  hold on\n  g(1);\nend\n");
    assert_eq!(callees(&f), ["hold", "g"]);
}

/// `walk_defs` and `extract_class_methods`: a classdef and its methods; the module variables come
/// from the table of the language (`source_file`).
#[test]
fn matlab_class_and_module_variables() {
    let f = x(
        "a.m",
        "classdef Foo < handle\n  methods\n    function obj = Foo(v)\n      obj.p = v;\n    end\n  end\nend\nx = 1;\n",
    );
    assert!(has_def(&f, "Class", "Foo"));
    assert_eq!(names(&f, "Variable"), ["x"]);
}

// -------------------------------------------------------------------------------- Wolfram

/// `resolve_wolfram_func_name` and `compute_wolfram_func_qn` (extract_defs.c:481,
/// extract_unified.c:456): a call inside a definition has the definition as its caller; the left
/// `apply` is no call; a plain symbol on the left is a definition without a scope.
#[test]
fn wolfram_definition_scope_and_left_side() {
    let f = x("a.wl", "f[x_] := g[x]\nk = h[1]\n");
    assert_eq!(names(&f, "Function"), ["f", "k"]);
    assert_eq!(callees(&f), ["g", "h"]);
    assert!(f.calls[0].enclosing_func_qn.ends_with(".f"));
    // `k` has no scope QN: the call of `h` belongs to the module.
    assert_eq!(f.calls[1].enclosing_func_qn, f.module_qn);
}

/// `process_wolfram_get_top` and `process_wolfram_needs` (extract_imports.c:1885, 1909): the
/// string of `<<` and one import for `Needs`, anywhere in the tree.
#[test]
fn wolfram_import_forms() {
    let f = x("a.wl", "<< \"dir/utils.wl\"\nBlock[{}, Needs[\"Pkg`\"]]\n");
    assert_eq!(f.imports.len(), 2);
    assert_eq!(f.imports[0].module_path, "dir/utils.wl");
    // `path_last` cuts at the last `.` (extract_imports.c:85).
    assert_eq!(f.imports[0].local_name, "wl");
    // Upstream quirk (`PORTING.md`, Batch B6): `process_wolfram_needs` reads the second named
    // child of the `apply`, which is the opening bracket, so `Needs` imports `[`.
    assert_eq!(f.imports[1].module_path, "[");
}

// ---------------------------------------------------------------------------------- Magma

/// `cbm_extract_imports` Magma branch (extract_imports.c:3868): `load` statements of the root.
#[test]
fn magma_loads_are_imports() {
    let f = x("a.mag", "load \"a.mag\";\nload \"dir/b.mag\";\n");
    assert_eq!(imports(&f), ["a.mag", "dir/b.mag"]);
}

/// The row functions: `function`, `procedure`, and `intrinsic`; an anonymous function has no name.
#[test]
fn magma_definitions() {
    let f = x(
        "a.mag",
        "function F(x)\n  return x;\nend function;\nprocedure P()\n  print 1;\nend procedure;\nintrinsic I(n::RngIntElt) -> RngIntElt\n  { doc }\n  return n;\nend intrinsic;\ng := func<a | a + 1>;\n",
    );
    assert_eq!(names(&f, "Function"), ["F", "P", "I"]);
    assert_eq!(names(&f, "Variable"), ["g"]);
}

// ------------------------------------------------------------------------------------ FORM

/// `cbm_extract_imports` FORM branch (extract_imports.c:3865) and the module variables of the
/// table (helpers.c:1630).
#[test]
fn form_includes_procedures_and_variables() {
    let f = x(
        "a.frm",
        "#include \"p.prc\"\n#procedure calc(a)\n  Print;\n#endprocedure\nSymbols s, t;\n",
    );
    assert_eq!(imports(&f), ["p.prc"]);
    assert!(has_def(&f, "Function", "calc"));
    assert_eq!(names(&f, "Variable"), ["s"]);
}

// ---------------------------------------------------------------------------------- Solidity

/// `extract_solidity_callee` (extract_calls.c:983): the callee unwraps through `expression` to an
/// identifier or a member expression; a call through a call keeps the text of the member.
#[test]
fn solidity_callee_forms() {
    let f = x(
        "a.sol",
        "contract C {\n  function f() public {\n    helper();\n    L.add(1, 2);\n    this.other(3);\n  }\n  function helper() internal {}\n}\n",
    );
    assert_eq!(callees(&f), ["helper", "L.add", "this.other"]);
    assert!(f.calls.iter().all(|c| c.enclosing_func_qn.ends_with("C.f")));
}

/// `find_base_from_children` (extract_defs.c:4191): the first `inheritance_specifier` is the one
/// base.
#[test]
fn solidity_first_inheritance_specifier_is_the_base() {
    let f = x("a.sol", "contract Base {}\ncontract Child is Base, Other {}\n");
    assert_eq!(def(&f, "Child").bases, ["Base"]);
    assert!(def(&f, "Base").bases.is_empty());
}

/// `extract_class_variables` (extract_defs.c:11466): a state variable is one Field, no Variable;
/// the language has no module variables.
#[test]
fn solidity_state_variable_is_one_field() {
    let f = x(
        "a.sol",
        "contract C {\n  uint256 public total;\n  struct S { uint x; }\n}\n",
    );
    // The struct member is a Field as well (`struct_member` is a field kind of the row).
    assert_eq!(names(&f, "Field"), ["total", "x"]);
    assert!(names(&f, "Variable").is_empty());
}

// ------------------------------------------------------------------------------------ FunC

/// `extract_func_callee` (extract_calls.c:1374): the `function` field of a `function_application`.
#[test]
fn func_application_callee() {
    let f = x("a.fc", "int f(int x) {\n  return g(x) + 1;\n}\n");
    assert_eq!(callees(&f), ["g"]);
    assert!(has_def(&f, "Function", "f"));
}

/// `parse_generic_imports` default of the row (extract_imports.c:3995): the `#include` directive.
#[test]
fn func_include_is_an_import() {
    let f = x("a.fc", "#include \"utils.fc\";\nint f() { return 1; }\n");
    assert_eq!(imports(&f), ["utils.fc"]);
}

// ----------------------------------------------------------------------------------- Cairo

/// `cbm_resolve_func_name` (extract_defs.c:808): the `identifier` child names a function without a
/// `name` field; structs, enums, and traits have the `name` field; the `impl` has no name.
#[test]
fn cairo_definitions() {
    let f = x(
        "a.cairo",
        "struct S { x: felt252 }\nenum E { A }\ntrait T { fn t(self: @S) -> felt252; }\nfn helper() -> felt252 { 1 }\nfn main() { helper(); }\n",
    );
    assert_eq!(names(&f, "Function"), ["helper", "main"]);
    assert!(has_def(&f, "Class", "S"));
    assert!(has_def(&f, "Enum", "E"));
    assert!(has_def(&f, "Interface", "T"));
    assert_eq!(callees(&f), ["helper"]);
}

// ------------------------------------------------------------------------------------ Mojo

/// The row has no `CBM_LANG_MOJO` branch: struct and trait are classes, and the language has no
/// module-parent table (helpers.c:1556), so the top-level assignment is no variable.
#[test]
fn mojo_generic_row() {
    let f = x(
        "a.mojo",
        "x = 1\ntrait Shape:\n    fn area(self) -> Float64: ...\nstruct P(Copyable):\n    fn d(self) -> Int:\n        return h(1)\nfn h(a: Int) -> Int:\n    return a\n",
    );
    assert!(names(&f, "Variable").is_empty());
    assert!(has_def(&f, "Interface", "Shape"));
    assert!(has_def(&f, "Class", "P"));
    assert_eq!(def(&f, "P").bases, ["Copyable"]);
    assert!(has_def(&f, "Function", "h"));
}

// ------------------------------------------------------------------------------------ Move

/// `parse_move_imports` (extract_imports.c:3537): the `argument` field of every `use`, anywhere in
/// the tree (the hex address is an error node).
#[test]
fn move_use_imports() {
    let f = x(
        "a.move",
        "module 0x1::m {\n    use 0x1::signer;\n    use std::vector;\n    public fun f() {}\n}\n",
    );
    assert_eq!(imports(&f), ["signer", "std::vector"]);
    assert!(
        f.imports
            .iter()
            .all(|i| i.local_name == i.module_path.rsplit("::").next().unwrap())
    );
}

// ------------------------------------------------------------------------------------ Sway

/// `extract_class_def` and `emit_class_def` (extract_defs.c:8063, 8177): an `impl` is named by its
/// type, a struct is a `Struct`, an `abi` is an `Interface`.
#[test]
fn sway_type_items() {
    let f = x(
        "a.sw",
        "abi A { fn a(); }\nstruct S { x: u64 }\nenum E { V: () }\ntrait T { fn t(); }\nimpl S { fn m(self) -> u64 { 1 } }\nfn f() -> u64 { helper() }\nfn helper() -> u64 { 1 }\n",
    );
    assert!(has_def(&f, "Interface", "A"));
    assert!(has_def(&f, "Struct", "S"));
    assert!(has_def(&f, "Enum", "E"));
    assert!(has_def(&f, "Interface", "T"));
    // The impl has the name of its type and the label of a class.
    assert!(f.defs.iter().any(|d| d.label == "Class" && d.name == "S"));
    assert_eq!(callees(&f), ["helper"]);
}

// ------------------------------------------------------------------------------------ PL/SQL

/// `extract_class_def` (extract_defs.c:8022): the package name, type name, and trigger name fields;
/// `cbm_resolve_func_name` (extract_defs.c:1091): `prc_name` and `fnc_name`.
#[test]
fn plsql_package_with_procedure_and_function() {
    let f = x(
        "a.pkb",
        "CREATE OR REPLACE PACKAGE BODY emp_pkg AS\n  FUNCTION calc(p NUMBER) RETURN NUMBER IS\n  BEGIN\n    RETURN util.base(p) + bonus(p);\n  END calc;\n  PROCEDURE raise_it(p NUMBER) IS\n  BEGIN\n    NULL;\n  END raise_it;\nEND emp_pkg;\n/\n",
    );
    assert!(has_def(&f, "Class", "emp_pkg"));
    assert_eq!(names(&f, "Function"), ["calc", "raise_it"]);
    // `extract_plsql_callee` (extract_calls.c:957): the package qualifies the callee.
    assert_eq!(callees(&f), ["util.base", "bonus"]);
}

// ----------------------------------------------------------------------------------- Pascal

/// `parse_pascal_imports` (extract_imports.c:2498): every `uses`, in the interface and in the
/// implementation.
#[test]
fn pascal_uses_clauses() {
    let f = x(
        "a.pas",
        "unit U;\ninterface\nuses SysUtils, Classes;\nimplementation\nuses Math;\nend.\n",
    );
    assert_eq!(imports(&f), ["SysUtils", "Classes", "Math"]);
}

/// `extract_base_classes` (extract_defs.c:4746): every `parent` of a class; a record has none.
#[test]
fn pascal_class_parents() {
    let f = x(
        "a.pas",
        "unit U;\ninterface\ntype\n  TBase = class\n  end;\n  TZoo = class(TBase, IFoo)\n  end;\n  TRec = record\n    a: Integer;\n  end;\nimplementation\nend.\n",
    );
    assert_eq!(def(&f, "TZoo").bases, ["TBase", "IFoo"]);
    assert!(def(&f, "TBase").bases.is_empty());
    assert!(has_def(&f, "Class", "TRec"));
}

/// `cbm_resolve_func_name` (extract_defs.c:836): a `defProc` is named by its header; a method
/// implementation keeps the qualified name.
#[test]
fn pascal_proc_names() {
    let f = x(
        "a.pas",
        "unit U;\ninterface\nimplementation\nprocedure TZoo.Feed(n: Integer);\nbegin\n  Helper(n);\nend;\nprocedure Helper(n: Integer);\nbegin\nend;\nend.\n",
    );
    assert_eq!(names(&f, "Function"), ["TZoo.Feed", "Helper"]);
    assert_eq!(callees(&f), ["Helper"]);
}

// -------------------------------------------------------------------------------------- Ada

/// `cbm_resolve_func_name`, `walk_defs`, and `parse_ada_imports` (extract_defs.c:821, 12619,
/// extract_imports.c:3472): a nested subprogram is found; `with` clauses give imports, `use` clauses
/// give none; the callee is the `name` field.
#[test]
fn ada_nested_subprograms_and_with_clauses() {
    let f = x(
        "a.adb",
        "with Ada.Text_IO; use Ada.Text_IO;\nwith Utils;\nprocedure Run is\n   procedure Helper is\n   begin\n      null;\n   end Helper;\nbegin\n   Helper;\n   Put_Line (\"x\");\nend Run;\n",
    );
    assert_eq!(names(&f, "Function"), ["Run", "Helper"]);
    assert_eq!(imports(&f), ["Ada.Text_IO", "Utils"]);
    assert_eq!(callees(&f), ["Helper", "Put_Line"]);
    // The nested call belongs to its own scope, the outer call to the outer one.
    assert!(f.calls.iter().all(|c| c.enclosing_func_qn.ends_with(".Run")));
}

// ---------------------------------------------------------------------------------- Fortran

/// `cbm_resolve_func_name` and `extract_callee_lang_specific` (extract_defs.c:918,
/// extract_calls.c:1501): the name sits in the inner statement; a `call` names its subroutine.
#[cfg(feature = "lang-fortran")]
#[test]
fn fortran_subroutines_functions_and_calls() {
    let f = x(
        "a.f90",
        "module m\ncontains\n  subroutine s()\n    call helper()\n  end subroutine s\n  function g(a) result(b)\n    b = a\n  end function g\nend module m\n",
    );
    assert_eq!(names(&f, "Function"), ["s", "g"]);
    assert_eq!(callees(&f), ["helper"]);
}

/// Upstream has no Fortran class-name branch: a derived type has no `name` field, so there is no
/// class (`PORTING.md`, Batch B6).
#[cfg(feature = "lang-fortran")]
#[test]
fn fortran_derived_type_is_no_class() {
    let f = x(
        "a.f90",
        "module m\n  type :: point\n    real :: x\n  end type point\nend module m\n",
    );
    assert!(names(&f, "Class").is_empty());
}

// ------------------------------------------------------------------------------------ COBOL

/// `extract_cobol_callee` (extract_calls.c:1094): the `x` field of a `CALL`, one pair of quotes
/// off; an unquoted name stays as it is; the program name is the definition.
#[cfg(feature = "lang-cobol")]
#[test]
fn cobol_call_statement() {
    let f = x(
        "a.cbl",
        "       IDENTIFICATION DIVISION.\n       PROGRAM-ID. HELLO.\n       PROCEDURE DIVISION.\n           CALL \"HELPER\" USING X.\n           CALL SUB1.\n           STOP RUN.\n",
    );
    assert!(has_def(&f, "Function", "HELLO"));
    assert_eq!(callees(&f), ["HELPER", "SUB1"]);
}

// -------------------------------------------------------------------------------------- SQL

/// `resolve_sql_func_name` (extract_defs.c:312, 1051): a schema-qualified function is named by the
/// `name` field; a procedure has no name branch and no def.
#[cfg(feature = "lang-sql")]
#[test]
fn sql_function_names() {
    let f = x(
        "a.sql",
        "CREATE FUNCTION app.f2(a int) RETURNS int AS $$ SELECT 1 $$ LANGUAGE sql;\nCREATE PROCEDURE p1() LANGUAGE sql AS $$ SELECT 1 $$;\n",
    );
    assert_eq!(names(&f, "Function"), ["f2"]);
}

/// `extract_sql_ddl_class_def` (extract_defs.c:7609): the table, the view, and the materialized
/// view; one usage for each relation of the query, joins included; the table of a schema-qualified
/// name is the last identifier.
#[cfg(feature = "lang-sql")]
#[test]
fn sql_ddl_defs_and_lineage() {
    let f = x(
        "a.sql",
        "CREATE TABLE app.users (id INTEGER);\nCREATE VIEW v AS SELECT * FROM app.users u JOIN orders o ON o.uid = u.id;\nCREATE MATERIALIZED VIEW mv AS SELECT * FROM v;\n",
    );
    assert_eq!(names(&f, "Table"), ["users"]);
    assert_eq!(names(&f, "View"), ["v", "mv"]);
    let usages: Vec<_> = f
        .usages
        .iter()
        .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(usages.len(), 3);
    assert!(usages[0].0 == "users" && usages[0].1.ends_with(".v"));
    assert!(usages[1].0 == "orders" && usages[1].1.ends_with(".v"));
    assert!(usages[2].0 == "v" && usages[2].1.ends_with(".mv"));
    // The defs are module-level whatever the scope: the QN is the file and the name.
    assert!(def(&f, "users").qn.ends_with(".a.users"));
}

/// `qn_safe_segment` (extract_defs.c:7140): a run of whitespace in a name becomes one `-` in the QN.
#[cfg(feature = "lang-sql")]
#[test]
fn sql_quoted_name_is_a_safe_qn_segment() {
    let f = x("a.sql", "CREATE TABLE \"my  table\" (id INTEGER);\n");
    let t = f.defs.iter().find(|d| d.label == "Table").expect("a table");
    assert!(t.name.contains("my  table"), "{}", t.name);
    assert!(t.qn.ends_with("my-table\""), "{}", t.qn);
}

/// `extract_sql_callee` (extract_calls.c:1080): the name of the `object_reference` of an
/// `invocation`; a call in a function body has the function as its caller.
#[cfg(feature = "lang-sql")]
#[test]
fn sql_invocation_callee() {
    let f = x(
        "a.sql",
        "CREATE FUNCTION f() RETURNS int AS $$ SELECT COUNT(*) FROM t $$ LANGUAGE sql;\nSELECT upper(name) FROM t;\n",
    );
    assert_eq!(callees(&f), ["COUNT", "upper"]);
    assert!(f.calls[0].enclosing_func_qn.ends_with(".f"));
    assert_eq!(f.calls[1].enclosing_func_qn, f.module_qn);
}

/// `dbt_unquote` and `dbt_name_from_path` (extract_dbt.c:58, 128): double quotes work, the model
/// is the file stem, the usage is scoped to the model, and the def spans the file.
#[cfg(feature = "lang-sql")]
#[test]
fn sql_dbt_model_identity() {
    let f = x("models/a/b.v2.sql", "SELECT * FROM {{ ref(\"m\") }}\n");
    let model = f.defs.iter().find(|d| d.label == "Model").expect("a model");
    assert_eq!(model.name, "b.v2");
    assert_eq!((model.start_line, model.end_line), (1, 2));
    assert!(model.exported);
    let u = f.usages.iter().find(|u| u.ref_name == "m").expect("the ref");
    assert_eq!(u.enclosing_func_qn, model.qn);
}

/// A file without a Jinja expression opener is no dbt model, and neither is a Jinja `ref` with no
/// string argument.
#[cfg(feature = "lang-sql")]
#[test]
fn sql_dbt_gate() {
    assert!(
        !x("m.sql", "SELECT ref('a') FROM t\n")
            .defs
            .iter()
            .any(|d| d.label == "Model")
    );
    assert!(
        !x("m.sql", "SELECT {{ ref(x) }} FROM t\n")
            .defs
            .iter()
            .any(|d| d.label == "Model")
    );
}
