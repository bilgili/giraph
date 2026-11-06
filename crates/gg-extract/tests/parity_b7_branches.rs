//! Batch B7: one test for each special case that no upstream test pins
//! (PORTING.md, "Batch B7", "Special cases by language"). Each test cites the
//! upstream branch it checks.

use gg_extract::{FileFacts, QnCtx, extract};

fn x(path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

fn qns(f: &FileFacts, label: &str) -> Vec<String> {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.qn.clone())
        .collect()
}

fn names(f: &FileFacts, label: &str) -> Vec<String> {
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
        .map(|i| (i.local_name.as_str(), i.module_path.as_str()))
        .collect()
}

// ---------------------------------------------------------------- shell

/// extract_defs.c:10169 (Bash `vars`), helpers.c:1586 (module parent).
#[test]
fn bash_module_variables_only() {
    let f = x("a.sh", "X=1\nf() {\n  Y=2\n}\n");
    assert_eq!(names(&f, "Variable"), ["X"]);
}

/// extract_imports.c:2924: only `source` and `.` import; a quoted path loses its quotes.
#[test]
fn bash_and_zsh_import_sourced_files() {
    for p in ["a.sh", "a.zsh"] {
        let f = x(p, "set -e\nsource \"./a b.sh\"\n. ./c.sh\nls x\n");
        assert_eq!(imports(&f), [("sh", "./a b.sh"), ("sh", "./c.sh")], "{p}");
        // The other commands stay calls.
        assert!(callees(&f).contains(&("ls", "t.a")));
    }
}

/// helpers.c:1556, 1651: Zsh and Fish have no module-parent table.
#[test]
fn zsh_and_fish_mint_no_module_variable() {
    assert!(names(&x("a.zsh", "X=1\n"), "Variable").is_empty());
    assert!(names(&x("a.fish", "set X 1\n"), "Variable").is_empty());
}

// ------------------------------------------------------------ Dockerfile

/// extract_defs.c:10324: `ENV` pairs, `ARG` with and without a default.
#[test]
fn dockerfile_env_and_arg_variables() {
    let f = x("Dockerfile", "FROM a\nENV A=1 B=2\nARG X=3\nARG Y\nRUN echo\n");
    assert_eq!(names(&f, "Variable"), ["A", "B", "X", "Y"]);
}

// -------------------------------------------------------------- Makefile

/// extract_defs.c:6862, 6797: a dot target gives no def; further targets give defs once.
#[test]
fn makefile_targets_and_special_targets() {
    let f = x("Makefile", ".PHONY: all\nup down down .hidden: dep\n\techo\n");
    assert_eq!(names(&f, "Function"), ["up", "down"]);
    let up = f.defs.iter().find(|d| d.name == "up").unwrap();
    let down = f.defs.iter().find(|d| d.name == "down").unwrap();
    assert_eq!((up.start_line, up.end_line), (down.start_line, down.end_line));
    assert_eq!(down.qn, "t.Makefile.down");
}

/// extract_defs.c:6868 (`make_rule_sets_variable`): every assignment operator and keyword.
#[test]
fn makefile_target_specific_variables_are_no_rules() {
    for line in [
        "a: V = 1",
        "a: V := 1",
        "a: V ::= 1",
        "a: V += 1",
        "a: V ?= 1",
        "a: V != 1",
        "a: export V = 1",
        "a: override private V = 1",
    ] {
        let f = x("Makefile", &format!("{line}\n"));
        assert!(names(&f, "Function").is_empty(), "{line}");
    }
    // A prerequisite list is a rule.
    assert_eq!(names(&x("Makefile", "a: b c\n\techo\n"), "Function"), ["a"]);
}

/// extract_calls.c:1453: `$(shell ...)` is `shell`; a builtin is its function name.
#[test]
fn makefile_calls() {
    let f = x(
        "Makefile",
        "X = $(shell ls) $(wildcard *.c)\nall:\n\t@echo $(shell date)\n",
    );
    assert_eq!(
        callees(&f),
        [
            ("shell", "t.Makefile"),
            ("wildcard", "t.Makefile"),
            ("shell", "t.Makefile.all")
        ]
    );
}

/// extract_imports.c:2969: includes outside recipes, names with a variable stay out.
#[test]
fn makefile_imports() {
    let f = x(
        "Makefile",
        "include a.mk b/c.mk $(X)/d.mk\nsinclude e.mk\nifeq (1,1)\n-include f.mk\nendif\nall:\n\techo include g.mk\n",
    );
    assert_eq!(
        imports(&f),
        [("a.mk", "a.mk"), ("c.mk", "b/c.mk"), ("e.mk", "e.mk"), ("f.mk", "f.mk")]
    );
}

/// extract_unified.c: a dot rule still opens a call scope (the unified walk has no dot check).
#[test]
fn makefile_dot_rule_scope_keeps_the_name() {
    let f = x("Makefile", ".PHONY: a\n\tfoo $(shell x)\n");
    assert!(
        callees(&f)
            .iter()
            .all(|(_, q)| *q == "t.Makefile..PHONY" || *q == "t.Makefile")
    );
}

// ----------------------------------------------------------------- CMake

/// extract_defs.c:1174: the name of `function` and `macro`, quoted or not.
#[test]
fn cmake_function_and_macro_names() {
    let f = x(
        "CMakeLists.txt",
        "function(foo a)\nendfunction()\nmacro(bar)\nendmacro()\nfunction(\"baz\")\nendfunction()\n",
    );
    assert_eq!(names(&f, "Function"), ["foo", "bar", "\"baz\""]);
}

/// extract_imports.c:3145: the first argument of `include` and `add_subdirectory` only.
#[test]
fn cmake_imports() {
    let f = x(
        "CMakeLists.txt",
        "include(cmake/x.cmake OPTIONAL)\nadd_subdirectory(src build)\ninclude_directories(inc)\nset(A include)\n",
    );
    assert_eq!(imports(&f), [("cmake", "cmake/x.cmake"), ("src", "src")]);
}

// ------------------------------------------------------------------ Just

/// extract_calls.c:1469: a dependency is a call; a recipe parameter is no recipe.
#[test]
fn just_recipes_dependencies_and_imports() {
    let f = x(
        "justfile",
        "import 'common.just'\n\nbuild target='x': start dep\n    echo {{target}}\n\nstart:\n    echo s\n",
    );
    assert_eq!(names(&f, "Function"), ["build", "start"]);
    // The dependency sits in the recipe header, so the recipe scope holds its call.
    assert_eq!(
        callees(&f),
        [("start", "t.justfile.build"), ("dep", "t.justfile.build")]
    );
    assert_eq!(imports(&f), [("just", "common.just")]);
}

// --------------------------------------------------------------- BitBake

/// extract_defs.c:1217: shell and python tasks; `python () {}` has no name.
#[test]
fn bitbake_tasks_and_directives() {
    let f = x(
        "a.bb",
        "inherit cmake\nrequire conf/x.inc\ninclude y.inc\nDESCRIPTION = \"x\"\ndo_compile() {\n  make\n}\npython do_foo() {\n  bb.note(\"x\")\n}\npython () {\n  x = 1\n}\n",
    );
    assert_eq!(names(&f, "Function"), ["do_compile", "do_foo"]);
    // No module-parent table: no Variable.
    assert!(names(&f, "Variable").is_empty());
    assert_eq!(
        imports(&f),
        [
            ("inherit cmake", "inherit cmake"),
            ("inc", "conf/x.inc"),
            ("inc", "y.inc")
        ]
    );
}

// ------------------------------------------------------------------- HCL

/// extract_defs.c:10664: top-level attributes are Variables, nested ones are not.
#[test]
fn hcl_top_level_attributes_are_variables() {
    let f = x(
        "prod.tfvars",
        "region = \"x\"\nresource \"a\" \"b\" {\n  inner = 1\n}\ncount = 3\n",
    );
    assert_eq!(names(&f, "Variable"), ["region", "count"]);
    assert_eq!(names(&f, "Class"), ["resource.a.b"]);
}

/// extract_defs.c:7507: bare and quoted labels; a label with white space is slugged in the QN.
#[test]
fn hcl_block_names() {
    let f = x("a.hcl", "variable region {}\ndata \"aws_x\" \"a b\" {}\nlocals {}\n");
    assert_eq!(names(&f, "Class"), ["variable.region", "data.aws_x.a b", "locals"]);
    assert_eq!(qns(&f, "Class")[1], "t.a.data.aws_x.a-b");
}

/// extract_unified.c:2678: only `.tf` and `.tofu` lose their calls.
#[test]
fn hcl_calls_by_extension() {
    let src = "a = upper(\"x\")\n";
    assert!(x("a.tf", src).calls.is_empty());
    assert!(x("a.tofu", src).calls.is_empty());
    assert_eq!(callees(&x("a.hcl", src)), [("upper", "t.a")]);
    assert_eq!(callees(&x("a.tfvars", src)), [("upper", "t.a")]);
}

// ------------------------------------------------------------------- Nix

const NIX: &str = "{ pkgs, ... }:\nlet\n  priv = 42;\n  addOne = x: x + 1;\nin\n{\n  setA = { dup = x: addOne x; };\n  imp = import ./foo.nix;\n  v = builtins.map (x: x) [1];\n}\n";

/// extract_calls.c:1388 and extract_unified.c:1118, 1145, 2523: the call scope is the def QN.
#[test]
fn nix_call_scopes_follow_def_qns() {
    let f = x("a.nix", NIX);
    assert!(qns(&f, "Function").contains(&"t.a.setA.dup".to_owned()));
    assert!(callees(&f).contains(&("addOne", "t.a.setA.dup")));
    // A lambda that is no binding value opens no scope and mints no def.
    assert_eq!(names(&f, "Function"), ["addOne", "dup"]);
}

/// extract_calls.c:1388: curried application names the head in each nested
/// `apply_expression`; a select head names no call; `import` is a generic keyword.
#[test]
fn nix_callee_heads() {
    let f = x("a.nix", "{\n  a = f 1 2 3;\n  b = lib.g 1;\n  c = import ./x.nix;\n}\n");
    let c: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    assert_eq!(c, ["f", "f", "f"]);
}

/// extract_imports.c:3268: the path fragment of the argument; a string gives its content.
#[test]
fn nix_imports() {
    let f = x(
        "a.nix",
        "{\n  a = import ./a.nix;\n  b = import \"b.nix\";\n  c = lib.import 1;\n}\n",
    );
    assert_eq!(imports(&f), [("nix", "./a.nix"), ("nix", "b.nix")]);
}

/// extract_defs.c:6923: a function in a binding of an attrset is scoped by the binding.
#[test]
fn nix_nested_scope_and_interpolation() {
    let f = x("a.nix", "{\n  \"${dyn}\" = a: g a;\n  s = { \"x.y\" = b: b; };\n}\n");
    assert_eq!(qns(&f, "Function"), ["t.a.s.x.y"]);
    // The interpolated function mints no def, yet its body call has a scope named after the text.
    assert_eq!(callees(&f), [("g", "t.a.${dyn}")]);
}

// ---------------------------------------------------------------- Nickel

/// extract_defs.c:875: the lambda of a let; an anonymous lambda gives nothing.
#[test]
fn nickel_functions_and_calls() {
    let f = x(
        "a.ncl",
        "let f = fun x => x + 1 in\nlet g = fun a b => f a in\nlet h = std.array.map (fun x => x) [1] in\n{ out = g 1 2, y = f 3 }\n",
    );
    assert_eq!(names(&f, "Function"), ["f", "g"]);
    // One call for a curried chain, keyed on the leftmost ident; calls in the body of `g` belong to `g`.
    // The chain `std.array.map ...` is deeper than `NICKEL_APPLY_DEPTH` (8) before its first
    // `ident`, so it names no call.
    assert_eq!(callees(&f), [("f", "t.a.g"), ("g", "t.a"), ("f", "t.a")]);
}

/// extract_imports.c:3328.
#[test]
fn nickel_imports() {
    let f = x(
        "a.ncl",
        "let c = import \"lib.ncl\" in\nlet d = import \"x/y.ncl\" in c\n",
    );
    assert_eq!(imports(&f), [("ncl", "lib.ncl"), ("ncl", "x/y.ncl")]);
}

// ------------------------------------------------------------ PowerShell

const PS: &str = "using module ./MyModule\nusing namespace System.IO\nclass Dog : Animal, IFoo {\n  [string]$Name\n}\nenum Color { Red }\nfunction Get-Greeting {\n  Write-Output \"Hi\"\n  Other-Thing -Name x\n}\n[System.IO.File]::Exists($p)\n";

/// extract_defs.c:799, 7937, 4710; extract_calls.c:920; extract_imports.c:2530.
#[test]
fn powershell_defs_bases_calls_imports() {
    let f = x("a.ps1", PS);
    assert_eq!(names(&f, "Class"), ["Dog", "Color"]);
    assert_eq!(names(&f, "Function"), ["Get-Greeting"]);
    let dog = f.defs.iter().find(|d| d.name == "Dog").unwrap();
    assert_eq!(dog.bases, ["Animal", "IFoo"]);
    assert!(f.defs.iter().find(|d| d.name == "Color").unwrap().bases.is_empty());
    assert_eq!(
        callees(&f),
        [
            ("using", "t.a"),
            ("using", "t.a"),
            ("Write-Output", "t.a.Get-Greeting"),
            ("Other-Thing", "t.a.Get-Greeting")
        ]
    );
    assert_eq!(imports(&f), [("MyModule", "./MyModule"), ("IO", "System.IO")]);
    // No module-parent table.
    assert!(names(&f, "Variable").is_empty());
}

// ---------------------------------------------------------------- Puppet

const PP: &str = "class base::foo ($x = 1) inherits other {\n  include bar\n  file { '/tmp/x': ensure => present }\n  $y = lookup('a')\n}\nnode 'web' { include web }\ndefine mydef ($n) {\n}\nfunction myfn($a) { $a }\ntype Foo = String\n";

/// extract_defs.c:1193, 7993; extract_calls.c:1483.
#[test]
fn puppet_defs_and_calls() {
    let f = x("a.pp", PP);
    assert_eq!(names(&f, "Function"), ["myfn"]);
    // `base::foo` is a `class_identifier`; the resource keyword is the first `identifier` child.
    let cls = names(&f, "Class");
    assert!(cls.contains(&"file".to_owned()), "{cls:?}");
    assert!(cls.contains(&"Foo".to_owned()), "{cls:?}");
    // The scope QN has no Puppet branch: the calls in the class body belong to the module.
    assert_eq!(callees(&f), [("include", "t.a"), ("lookup", "t.a"), ("include", "t.a")]);
}

/// helpers.c:160: `puppet_keywords` filter the callee (`default`, `define`, `class`).
#[test]
fn puppet_keywords_are_no_calls() {
    let f = x("a.pp", "$a = default(1)\n$b = foo(2)\n");
    let c: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    assert_eq!(c, ["foo"]);
}

// ------------------------------------------------------------------ NASM

/// extract_calls.c:1329 and extract_unified.c:2285: calls and jumps belong to the preceding label.
#[test]
fn nasm_instruction_calls_belong_to_their_label() {
    let f = x(
        "a.nasm",
        "section .text\nglobal main\nmain:\n    mov eax, 1\n    call helper\n    jmp done\n    ret\nhelper:\n    je main\n    add eax, ebx\ndone:\n    jnz helper\n    ret\n",
    );
    assert_eq!(
        callees(&f),
        [
            ("helper", "t.a.main"),
            ("done", "t.a.main"),
            ("main", "t.a.helper"),
            ("helper", "t.a.done")
        ]
    );
}

/// extract_calls.c:1329: `call_syntax_expression` is named by the `base` leaf.
#[test]
fn nasm_instructions_before_a_label_have_no_scope() {
    let f = x("a.nasm", "call early\nmain:\n    ret\n");
    assert_eq!(callees(&f), [("early", "t.a")]);
}

// ----------------------------------------------------------------- Bicep

/// extract_defs.c:8057: the identifier child names resource, module, and type.
#[test]
fn bicep_class_names() {
    let f = x(
        "a.bicep",
        "resource r 'T@1' = {\n  name: 'x'\n}\nmodule m './m.bicep' = {\n  name: 'x'\n}\ntype T = string\nfunc f(a string) string => a\nparam p string\n",
    );
    assert_eq!(names(&f, "Class"), ["r", "m", "T"]);
    assert_eq!(names(&f, "Function"), ["f"]);
    assert!(names(&f, "Variable").is_empty());
}

// ----------------------------------------------------------- Tcl, Starlark

/// extract_defs.c:8100: the name after `eval`; a namespace without one gives no class.
#[test]
fn tcl_namespace_names_and_imports() {
    let f = x(
        "a.tcl",
        "namespace eval Outer {\n  proc a {} {}\n}\nnamespace eval {\n}\nsource \"lib/x.tcl\"\npackage require http\nset x 1\n",
    );
    assert_eq!(names(&f, "Class"), ["Outer"]);
    assert_eq!(names(&f, "Function"), ["a"]);
    assert_eq!(imports(&f), [("tcl", "lib/x.tcl")]);
}

/// extract_imports.c:2812: only the first string of `load`; a call of another name is no import.
#[test]
fn starlark_load_imports() {
    let f = x(
        "BUILD.bzl",
        "load(\"@a//b:c.bzl\", \"x\")\nload('//d:e.bzl', 'y')\nnot_load(\"//f:g.bzl\")\n",
    );
    assert_eq!(imports(&f), [("bzl", "@a//b:c.bzl"), ("bzl", "//d:e.bzl")]);
    assert!(names(&f, "Variable").is_empty());
}

// ----------------------------------------------------- Meson, GN, Kconfig

/// extract_calls.c:1264, extract_imports.c:3192.
#[test]
fn meson_calls_and_subdir() {
    let f = x(
        "meson.build",
        "project('a', 'c')\nsubdir('src')\nx = executable('a', 'b')\nsubdir(get_option('d'))\n",
    );
    let c: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    assert_eq!(c, ["project", "subdir", "executable", "subdir", "get_option"]);
    assert_eq!(imports(&f), [("src", "src"), ("d", "d")]);
}

/// extract_imports.c:3238.
#[test]
fn gn_imports() {
    let f = x("a.gn", "import(\"//build/a.gni\")\nimport(\"//build/b.gni\")\nx = 1\n");
    assert_eq!(imports(&f), [("gni", "//build/a.gni"), ("gni", "//build/b.gni")]);
}

/// extract_imports.c:3224.
#[test]
fn kconfig_imports() {
    let f = x(
        "Kconfig",
        "config A\n\tbool \"a\"\nsource \"drivers/Kconfig\"\nsource \"net/Kconfig\"\n",
    );
    assert_eq!(
        imports(&f),
        [("Kconfig", "drivers/Kconfig"), ("Kconfig", "net/Kconfig")]
    );
}

// -------------------------------------------------------------- Assembly

/// extract_defs.c:1206: every label is a Function; no module variable.
#[test]
fn assembly_labels() {
    let f = x("a.s", ".global foo\nfoo:\n  ret\nbar:\n  ret\n");
    assert_eq!(names(&f, "Function"), ["foo", "bar"]);
    assert!(names(&f, "Variable").is_empty());
}
