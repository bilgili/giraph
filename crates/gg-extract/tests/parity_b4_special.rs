//! Batch B4 special-case tests: one snippet per ported upstream branch (US-006). Each test
//! names the upstream function and line that it exercises. The expected values follow the
//! upstream code (codebase-memory-mcp @ d4980ad7570b), not the port output.

use gg_extract::{FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn def<'a>(f: &'a FileFacts, label: &str, name: &str) -> &'a gg_extract::Def {
    f.defs
        .iter()
        .find(|d| d.label == label && d.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no {label} {name}; defs: {:?}",
                f.defs.iter().map(|d| (&d.label, &d.name)).collect::<Vec<_>>()
            )
        })
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

fn callees(f: &FileFacts) -> Vec<&str> {
    f.calls.iter().map(|c| c.callee_name.as_str()).collect()
}

fn imports(f: &FileFacts) -> Vec<(&str, &str)> {
    f.imports
        .iter()
        .map(|i| (i.local_name.as_str(), i.module_path.as_str()))
        .collect()
}

// ---- Go ----

#[test]
fn go_module_is_the_directory_and_a_root_file_is_the_project() {
    // cbm_fqn_module_source_lang (helpers.c:1844)
    let f = x("a/b/c.go", "package b\nfunc F() {}\ntype T struct{}\nvar V = 1\n");
    assert_eq!(f.module_qn, "t.a.b");
    assert_eq!(def(&f, "Function", "F").qn, "t.a.b.F");
    assert_eq!(def(&f, "Struct", "T").qn, "t.a.b.T");
    assert_eq!(def(&f, "Variable", "V").qn, "t.a.b.V");
    let root = x("main.go", "package main\nfunc F() {}\n");
    assert_eq!(root.module_qn, "t");
    assert_eq!(def(&root, "Function", "F").qn, "t.F");
}

#[test]
fn go_exported_follows_the_first_letter() {
    // cbm_is_exported (helpers.c:347)
    let f = x(
        "a.go",
        "package a\nfunc Pub() {}\nfunc priv() {}\nvar Zed = 1\nvar _y = 2\n",
    );
    assert!(def(&f, "Function", "Pub").exported);
    assert!(!def(&f, "Function", "priv").exported);
    assert!(def(&f, "Variable", "Zed").exported);
    assert!(!def(&f, "Variable", "_y").exported);
}

#[test]
fn go_receiver_makes_a_method_with_the_type_as_parent() {
    // extract_func_def receiver branch (extract_defs.c:6998), go_receiver_type_name (5775)
    let f = x(
        "p/s.go",
        "package p\ntype Stack[T any] struct{}\nfunc (s *Stack[T]) Push(v T) {}\nfunc (Stack[T]) Len() int { return 0 }\nfunc (v Value) Get() {}\n",
    );
    let push = def(&f, "Method", "Push");
    // Upstream: `t.p.Push`. Deliberate deviation (`node-key-collisions` D1,
    // PORTING.md "Batch B4"): the QN holds the receiver type.
    assert_eq!(push.qn, "t.p.Stack.Push");
    assert_eq!(push.parent.as_deref(), Some("t.p.Stack"));
    assert_eq!(def(&f, "Method", "Len").parent.as_deref(), Some("t.p.Stack"));
    assert_eq!(def(&f, "Method", "Get").parent.as_deref(), Some("t.p.Value"));
}

#[test]
fn go_type_labels_and_members() {
    // emit_class_def (extract_defs.c:8189), extract_class_fields (11023)
    let f = x(
        "a.go",
        "package a\ntype S struct {\n\tA, B int\n\tEmbedded\n\tC string `json:\"c\"`\n}\ntype I interface {\n\tM()\n\tfmt.Stringer\n}\ntype N int\ntype Al = S\ntype Fn func()\n",
    );
    assert!(has_def(&f, "Struct", "S"));
    assert!(has_def(&f, "Interface", "I"));
    assert!(has_def(&f, "Class", "N"));
    assert!(has_def(&f, "Type", "Al"));
    // `A, B int` yields the first name only; the embedded field has no name.
    assert!(has_def(&f, "Field", "A"));
    assert!(!has_def(&f, "Field", "B"));
    assert!(has_def(&f, "Field", "C"));
    assert_eq!(def(&f, "Field", "C").qn, "t.S.C");
    assert_eq!(def(&f, "Field", "C").parent.as_deref(), Some("t.S"));
    assert!(has_def(&f, "Method", "M"));
}

#[test]
fn go_package_variables_take_the_first_name_of_each_direct_spec() {
    // extract_vars_mainstream Go case (extract_defs.c:9771)
    let f = x(
        "a.go",
        "package a\nvar A, B = 1, 2\nconst C = 3\nvar (\n\tD = 4\n)\nfunc f() { var local = 1 }\n",
    );
    assert!(has_def(&f, "Variable", "A"));
    assert!(!has_def(&f, "Variable", "B"));
    assert!(has_def(&f, "Variable", "C"));
    // A grouped block keeps its specs in a var_spec_list: not a direct child.
    assert!(!has_def(&f, "Variable", "D"));
    assert!(!has_def(&f, "Variable", "local"));
}

#[test]
fn go_imports_cover_alias_blank_dot_and_cgo() {
    // parse_go_import_spec (extract_imports.c:117)
    let f = x(
        "a.go",
        "package a\nimport (\n\t\"fmt\"\n\th \"net/http\"\n\t_ \"embed\"\n\t. \"math\"\n\t\"C\"\n)\nimport \"os\"\n",
    );
    assert_eq!(
        imports(&f),
        vec![
            ("fmt", "fmt"),
            ("h", "net/http"),
            ("_", "embed"),
            (".", "math"),
            ("os", "os")
        ]
    );
}

#[test]
fn go_callees_use_the_chained_selector_and_skip_builtins() {
    // resolve_chained_selector (extract_calls.c:157), go_keywords (helpers.c:70)
    let f = x(
        "a.go",
        "package a\nfunc f() {\n\tpb.NewClient(c).Get()\n\ta.b.c()\n\tlen(x)\n\tmake([]int, 1)\n\tg()\n\tx.y.Z(1).W(2)\n}\n",
    );
    assert_eq!(
        callees(&f),
        vec!["pb.NewClient.Get", "pb.NewClient", "a.b.c", "g", "x.y.Z.W", "x.y.Z"]
    );
}

#[test]
fn go_call_reference_sites_are_direct_arguments() {
    // call_reference_candidate_site (extract_usages.c:1653, 1737)
    let f = x(
        "a.go",
        "package a\nfunc f(o T) {\n\ttake(helper)\n\ttake(o.Commit)\n\ttake((helper2))\n\ttake(x + y)\n\thelper3()\n}\n",
    );
    let names: Vec<&str> = f.usages.iter().map(|u| u.ref_name.as_str()).collect();
    assert_eq!(names, vec!["helper", "Commit", "helper2"]);
    assert!(f.usages.iter().all(|u| u.enclosing_func_qn == "t.f"));
}

#[test]
fn go_text_without_final_newline_parses_like_terminated_text() {
    // cbm_parse_source virtual newline (cbm.c:539)
    let a = x("a.go", "package a\nfunc F() {}");
    let b = x("a.go", "package a\nfunc F() {}\n");
    assert_eq!(def(&a, "Function", "F").end_line, 2);
    assert_eq!(def(&a, "Function", "F").end_line, def(&b, "Function", "F").end_line);
    assert!(!a.parse_incomplete);
}

// ---- Rust ----

#[test]
fn rust_struct_union_trait_type_labels() {
    // class_label_for_kind (extract_defs.c:4861), emit_class_def (8203)
    let f = x(
        "a.rs",
        "pub struct S { pub x: u8 }\nunion U { a: u32 }\ntrait Tr { fn m(&self); fn d(&self) {} }\ntype Al = u8;\nenum E { A, B }\nstruct T(u8);\n",
    );
    assert!(has_def(&f, "Struct", "S"));
    assert!(has_def(&f, "Class", "U"));
    assert!(has_def(&f, "Interface", "Tr"));
    assert!(has_def(&f, "Type", "Al"));
    assert!(has_def(&f, "Enum", "E"));
    assert!(has_def(&f, "Struct", "T"));
    assert_eq!(def(&f, "Field", "x").qn, "t.a.S.x");
    assert_eq!(def(&f, "Field", "x").return_type.as_deref(), Some("u8"));
    // Trait members are Methods under the trait.
    assert_eq!(def(&f, "Method", "m").qn, "t.a.Tr.m");
    assert_eq!(def(&f, "Method", "d").qn, "t.a.Tr.d");
    // Enum variants are no members: `enum_variant` is not an enum member kind (extract_defs.c:9372).
    assert!(!has_def(&f, "Variable", "A"));
}

#[test]
fn rust_impl_methods_are_qualified_by_the_type_without_generics() {
    // extract_rust_impl (extract_defs.c:8767)
    let f = x(
        "src/lib.rs",
        "impl<T> Buf<T> { pub fn new() -> Self { Self::make() } }\nimpl fmt::Display for Point { fn fmt(&self, f: &mut F) -> R { w() } }\nimpl Plain { const K: u8 = 1; fn a(&self, x: u8) -> u8 { x } }\n",
    );
    let new = def(&f, "Method", "new");
    assert_eq!(new.qn, "t.src.lib.Buf.new");
    assert_eq!(new.parent.as_deref(), Some("t.src.lib.Buf"));
    // The impl path records no return type and no decorators.
    assert_eq!(new.return_type, None);
    assert_eq!(def(&f, "Method", "fmt").qn, "t.src.lib.Point.fmt");
    assert_eq!(def(&f, "Method", "a").signature, "(&self, x: u8)");
    // The call scope of an impl method is the QN of its Method def (extract_unified.c:1167).
    // `Self::make()` records `make` (deliberate deviation, PORTING.md "Batch B4").
    let scopes: Vec<(&str, &str)> = f
        .calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(
        scopes,
        vec![("make", "t.src.lib.Buf.new"), ("w", "t.src.lib.Point.fmt")]
    );
}

#[test]
fn rust_consts_statics_imports_and_macros() {
    // extract_vars_mainstream Rust case (9810), parse_rust_imports (1333), rust_keywords (helpers.c:93)
    // Deviation (`row-fixes-from-probe` D1): one import for each `use` leaf, no visibility
    // prefix, and the `use` inside `mod m` is an import too (PORTING.md).
    let f = x(
        "a.rs",
        "use std::io::{self, Write};\npub use crate::a::B;\nconst MAX: u32 = 1;\nstatic mut N: u32 = 0;\nfn f() { println!(\"x\"); vec![1]; foo!(); Some(1); g(h); }\nmod m { use inner::X; pub const Q: u8 = 1; }\n",
    );
    assert_eq!(
        imports(&f),
        vec![
            ("io", "std::io"),
            ("Write", "std::io::Write"),
            ("B", "crate::a::B"),
            ("X", "inner::X")
        ]
    );
    assert!(has_def(&f, "Variable", "MAX"));
    assert!(has_def(&f, "Variable", "N"));
    // A const inside a module is no module-level variable.
    assert!(!has_def(&f, "Variable", "Q"));
    // Macros whose name is a keyword are no calls; other macros and calls are.
    assert_eq!(callees(&f), vec!["vec", "foo", "g"]);
    // `g(h)`: the identifier argument is a call-reference candidate.
    assert_eq!(
        f.usages.iter().map(|u| u.ref_name.as_str()).collect::<Vec<_>>(),
        vec!["h"]
    );
}

#[test]
fn rust_scoped_identifier_argument_is_one_candidate() {
    // call_reference_candidate_site (extract_usages.c:69, 1662). Upstream
    // records `a::b::c`; the port records `c` (deliberate deviation,
    // PORTING.md "Batch B4").
    let f = x("a.rs", "fn f() { run(a::b::c); run(x); run((y)); run(Foo::bar()); }\n");
    let names: Vec<&str> = f.usages.iter().map(|u| u.ref_name.as_str()).collect();
    assert_eq!(names, vec!["c", "x", "y"]);
}

#[test]
fn rust_attributes_are_decorators() {
    // extract_decorators (extract_defs.c:4026), decorator_node_types `attribute_item`
    let f = x(
        "a.rs",
        "#[derive(Debug)]\n#[repr(C)]\npub struct S { #[serde(skip)] pub a: u8 }\n#[test]\nfn t() {}\n",
    );
    assert_eq!(
        def(&f, "Struct", "S").decorators,
        vec!["#[repr(C)]", "#[derive(Debug)]"]
    );
    assert_eq!(def(&f, "Function", "t").decorators, vec!["#[test]"]);
    assert_eq!(def(&f, "Field", "a").decorators, vec!["#[serde(skip)]"]);
}

// ---- Zig ----

#[test]
fn zig_tests_containers_and_imports() {
    // resolve_zig_test_name (extract_defs.c:338), extract_class_def Zig (8125), parse_zig_imports (1855)
    let f = x(
        "a.zig",
        "const std = @import(\"std\");\nconst c = @cImport({ @cInclude(\"x.h\"); });\nconst P = struct { x: u8, fn m(self: P) void {} };\nconst E = enum { a };\nconst U = union { a: u8 };\ntest \"does it\" { _ = f(); }\nfn f() void {}\nvar g: u8 = 0;\n",
    );
    assert_eq!(imports(&f), vec![("std", "std"), ("h", "x.h")]);
    assert!(has_def(&f, "Class", "P"));
    assert!(has_def(&f, "Enum", "E"));
    assert!(has_def(&f, "Class", "U"));
    // A struct member function is a free Function: the container has no class body.
    assert_eq!(def(&f, "Function", "m").qn, "t.a.m");
    assert!(has_def(&f, "Function", "does it"));
    assert_eq!(
        f.calls.iter().find(|c| c.callee_name == "f").unwrap().enclosing_func_qn,
        "t.a.does it"
    );
    // The variable_declaration of a container is a Variable of the same name.
    assert!(has_def(&f, "Variable", "P"));
    assert!(has_def(&f, "Variable", "g"));
}

// ---- Elixir ----

#[test]
fn elixir_modules_functions_and_visibility() {
    // extract_elixir_call (extract_defs.c:9171), compute_elixir_func_qn (extract_unified.c:586)
    let f = x(
        "a.ex",
        "defmodule A.B do\n  def pub(x), do: x\n  defp priv, do: nil\n  defmacro mac(q) do\n    q\n  end\n  if cond do\n    def one, do: 1\n  else\n    def two, do: 2\n  end\n  unless c do\n    def three, do: 3\n  end\n  def run do\n    helper(1)\n    A.fun(2)\n    x |> g()\n    y = 3\n  end\nend\n",
    );
    assert!(has_def(&f, "Class", "A.B"));
    assert!(def(&f, "Function", "pub").exported);
    assert!(!def(&f, "Function", "priv").exported);
    assert!(def(&f, "Function", "mac").exported);
    for n in ["one", "two", "three"] {
        assert!(has_def(&f, "Function", n));
    }
    // The else branch is read before the do branch (the stack pops the later push first).
    let names: Vec<&str> = f
        .defs
        .iter()
        .filter(|d| d.label == "Function")
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, vec!["pub", "priv", "mac", "two", "one", "three", "run"]);
    // Definition heads are no calls; calls and operators are. `unless` is no keyword; the binding
    // `y = 3` has no operator callee, and the generic fallback names its first identifier child
    // (extract_calls.c:2296).
    assert_eq!(callees(&f), vec!["unless", "helper", "A.fun", "|>", "g", "y"]);
    assert!(f.calls.iter().skip(1).all(|c| c.enclosing_func_qn == "t.a.run"));
}

#[test]
fn elixir_imports_are_the_root_calls() {
    // parse_generic_imports "call" (extract_imports.c:1716)
    let f = x(
        "a.ex",
        "import Enum\nalias MyApp.Accounts.User\nrequire Logger\nuse GenServer\n",
    );
    assert_eq!(
        imports(&f),
        vec![
            ("Enum", "Enum"),
            ("User", "MyApp.Accounts.User"),
            ("Logger", "Logger"),
            ("GenServer", "GenServer")
        ]
    );
}

#[test]
fn elixir_top_level_variables_use_the_first_identifier() {
    // default extract_var_names (extract_defs.c:10379)
    let f = x("a.exs", "x = 1\ny = x\n");
    assert!(has_def(&f, "Variable", "x"));
    assert!(has_def(&f, "Variable", "y"));
}

// ---- Erlang ----

#[test]
fn erlang_functions_records_macros_and_calls() {
    // extract_vars_config Erlang (extract_defs.c:10157), extract_erlang_callee (extract_calls.c:563)
    let f = x(
        "m.erl",
        "-module(m).\n-define(MAX, 10).\n-record(pt, {x, y}).\n-type t() :: integer().\nadd(X) -> helper(X) + lists:sum([X]).\nhelper(X) -> X.\n",
    );
    assert!(has_def(&f, "Function", "add"));
    assert!(has_def(&f, "Variable", "MAX"));
    assert!(has_def(&f, "Variable", "pt"));
    assert!(has_def(&f, "Type", "t()"));
    assert_eq!(imports(&f), vec![("m", "m")]);
    let in_add: Vec<&str> = f
        .calls
        .iter()
        .filter(|c| c.enclosing_func_qn == "t.m.add")
        .map(|c| c.callee_name.as_str())
        .collect();
    assert_eq!(in_add, vec!["helper", "lists:sum"]);
}

// ---- Gleam ----

#[test]
fn gleam_types_functions_and_imports() {
    // extract_class_def Gleam (extract_defs.c:8068), parse_spec_imports (extract_imports.c:2149)
    let f = x(
        "a.gleam",
        "import gleam/io\nimport gleam/list.{map}\npub type Shape {\n  Circle(r: Float)\n}\npub type Id = Int\nconst max = 1\npub fn area(s) { io.println(\"x\") helper(s) }\nfn helper(x) { x }\n",
    );
    assert_eq!(imports(&f), vec![("io", "gleam/io"), ("list", "gleam/list")]);
    assert!(has_def(&f, "Type", "Shape"));
    assert!(has_def(&f, "Type", "Id"));
    assert!(has_def(&f, "Function", "area"));
    // Gleam has no module-parent table: no module variable (helpers.c:1556).
    assert!(!has_def(&f, "Variable", "max"));
    assert_eq!(callees(&f), vec!["helper"]);
}

// ---- Hare ----

#[test]
fn hare_types_functions_and_imports() {
    // extract_class_def Hare (extract_defs.c:8055), parse_hare_imports (extract_imports.c:2466)
    let f = x(
        "a.ha",
        "use fmt;\nuse strings::{foo, bar};\nuse io = io;\ntype point = struct { x: int };\ntype e = enum { A };\nfn add(a: int) int = a;\nlet g: int = 0;\n",
    );
    assert_eq!(imports(&f), vec![("fmt", "fmt"), ("strings", "strings"), ("io", "io")]);
    assert!(has_def(&f, "Class", "point"));
    assert!(has_def(&f, "Class", "e"));
    assert!(has_def(&f, "Function", "add"));
    assert!(!f.defs.iter().any(|d| d.label == "Variable"));
}

// ---- Odin ----

#[test]
fn odin_procedures_types_and_imports() {
    // cbm_resolve_func_name Odin (extract_defs.c:808), extract_class_def Odin (8056)
    let f = x(
        "a.odin",
        "package main\nimport \"core:fmt\"\nimport str \"core:strings\"\nS :: struct { x: int }\nE :: enum { A }\nU :: union { int }\nadd :: proc(a: int) -> int { return a }\ncounter := 0\n",
    );
    assert!(has_def(&f, "Class", "main"));
    assert!(has_def(&f, "Class", "S"));
    assert!(has_def(&f, "Enum", "E"));
    assert!(has_def(&f, "Class", "U"));
    assert!(has_def(&f, "Function", "add"));
    assert!(!f.defs.iter().any(|d| d.label == "Variable"));
    // The text fallback of the generic import parser (extract_imports.c:1672): an aliased import keeps its alias.
    assert_eq!(
        imports(&f),
        vec![("fmt", "core:fmt"), ("strings\"", "str \"core:strings\"")]
    );
}

// ---- Pony ----

#[test]
fn pony_methods_are_promoted_inside_a_class() {
    // extract_func_def Pony branch (extract_defs.c:7049)
    let f = x(
        "a.pony",
        "use \"collections\"\nactor Main\n  new create(env: Env) => None\n  be run() => None\n  fun ref f(): U8 => 1\nprimitive P\n  fun g() => None\ntrait T\n  fun h()\ntype Al is (U8 | None)\n",
    );
    assert_eq!(imports(&f), vec![("collections", "collections")]);
    assert!(has_def(&f, "Class", "Main"));
    let create = def(&f, "Method", "create");
    assert_eq!(create.parent.as_deref(), Some("t.a.Main"));
    assert_eq!(create.qn, "t.a.create");
    assert_eq!(def(&f, "Method", "f").parent.as_deref(), Some("t.a.Main"));
    // `be` is a `behavior` node: not a function kind of the row.
    assert!(!has_def(&f, "Method", "run"));
    assert_eq!(def(&f, "Method", "g").parent.as_deref(), Some("t.a.P"));
    assert_eq!(def(&f, "Method", "h").parent.as_deref(), Some("t.a.T"));
    assert!(has_def(&f, "Interface", "T"));
    assert!(has_def(&f, "Type", "Al"));
}

// ---- go.mod ----

#[test]
fn gomod_requires_and_replaces_are_variables() {
    // extract_var_names go.mod case (extract_defs.c:10362)
    let f = x(
        "go.mod",
        "module example.com/m\n\ngo 1.21\n\nrequire (\n\tgithub.com/a/b v1.0.0\n\tgithub.com/c/d v2.0.0\n)\n\nrequire github.com/e/f v0.1.0\n\nreplace github.com/a/b => ../b\n",
    );
    let vars: Vec<&str> = f
        .defs
        .iter()
        .filter(|d| d.label == "Variable")
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(
        vars,
        vec!["github.com/a/b", "github.com/c/d", "github.com/e/f", "github.com/a/b"]
    );
    assert!(!f.parse_incomplete);
}

// ---- Go templates ----

#[test]
fn gotemplate_defines_and_template_calls() {
    // extract_gotemplate_define (extract_defs.c:12110), gotemplate_callee (extract_calls.c:2351)
    let f = x(
        "t.tpl",
        "{{- define \"a.b\" -}}x{{- end -}}\n{{ define \"c\" }}{{ template \"a.b\" . }}{{ include \"a.b\" . }}{{ tpl \"v\" . }}{{ printf \"%s\" .X }}{{ end }}\n{{ define `raw` }}{{ end }}\n",
    );
    assert!(has_def(&f, "Function", "a.b"));
    assert!(has_def(&f, "Function", "c"));
    // A raw (backtick) name is a `raw_string_literal`: upstream reads `interpreted_string_literal` only.
    assert!(!has_def(&f, "Function", "raw"));
    assert_eq!(callees(&f), vec!["a.b", "a.b", "v", "printf"]);
    assert!(f.calls.iter().all(|c| c.enclosing_func_qn == "t.t.c"));
}

// ---- templ ----

#[test]
fn templ_uses_the_generic_go_like_paths() {
    // extract_func_def receiver branch (6998), emit_class_def type_spec label (8189): both ungated upstream
    let f = x(
        "a.templ",
        "package p\nimport \"fmt\"\ntempl Hello(n string) {\n\t<div>{ n }</div>\n}\ntype T struct{}\ntype I interface{}\nfunc (t T) m() {}\nfunc f() { fmt.Println(1) }\n",
    );
    assert!(has_def(&f, "Class", "Hello"));
    assert!(has_def(&f, "Struct", "T"));
    assert!(has_def(&f, "Interface", "I"));
    assert_eq!(def(&f, "Method", "m").parent.as_deref(), Some("t.a.T"));
    // templ keeps the filename-stem module: only Java and Go use the directory (helpers.c:1841).
    assert_eq!(f.module_qn, "t.a");
    assert_eq!(imports(&f), vec![("fmt", "fmt")]);
}

// ---- Crystal (heavy, opt-in) ----

#[cfg(feature = "lang-crystal")]
#[test]
fn crystal_requires_and_defaults() {
    // parse_crystal_imports (extract_imports.c:3432)
    let f = x(
        "a.cr",
        "require \"./foo\"\nrequire \"json\"\nclass Dog < Animal\n  def bark\n  end\nend\nx = 1\n",
    );
    assert_eq!(imports(&f), vec![("foo", "./foo"), ("json", "json")]);
    let dog = def(&f, "Class", "Dog");
    assert_eq!(dog.bases, vec!["Animal"]);
    assert_eq!(def(&f, "Method", "bark").parent.as_deref(), Some("t.a.Dog"));
    // No module-parent table: no module variable.
    assert!(!has_def(&f, "Variable", "x"));
}
