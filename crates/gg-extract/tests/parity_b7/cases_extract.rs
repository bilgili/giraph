//! `test_extraction.c`, `test_grammar_imports.c`, `test_grammar_regression.c`,
//! and `test_node_creation_probe.c` cases of the B7 languages.

use super::*;

// ------------------------------------------------- test_extraction.c cases

fn ext_powershell_issue35() {
    let r = x(
        "ops",
        "greet.ps1",
        "function Get-Greeting {\n    param($Name)\n    Write-Output \"Hello $Name\"\n}\n\nfunction Set-Config {\n    Get-Greeting -Name 'World'\n}\n",
    );
    assert!(count_defs_with_label(&r, "Function") >= 2);
    assert!(has_call(&r, "Get-Greeting"));
}

fn ext_bash_function() {
    let r = x(
        "t",
        "script.sh",
        "greet() {\n  echo \"Hello $1\"\n}\nmain() {\n  greet \"World\"\n}\n",
    );
    assert!(has_def(&r, "Function", "greet"));
    assert!(has_call(&r, "greet"));
}

fn ext_hcl_blocks() {
    let r = x(
        "t",
        "main.tf",
        "resource \"aws_instance\" \"web\" {\n  ami = \"abc-123\"\n  instance_type = \"t2.micro\"\n}\nvariable \"region\" {\n  default = \"us-east-1\"\n}\n",
    );
    assert!(!r.defs.is_empty());
    // Block labels are folded into the name so blocks are distinguishable (#337).
    assert!(has_def(&r, "Class", "resource.aws_instance.web"));
    assert!(has_def(&r, "Class", "variable.region"));
}

fn ext_dockerfile_stages() {
    let r = x(
        "t",
        "Dockerfile",
        "FROM node:18 AS builder\nRUN npm install\nFROM node:18-slim\nCOPY --from=builder /app .\n",
    );
    assert!(!r.parse_incomplete);
}

fn ext_nix_function() {
    let r = x(
        "t",
        "default.nix",
        "{ pkgs ? import <nixpkgs> {} }:\nlet\n  hello = pkgs.writeShellScriptBin \"hello\" ''echo hello'';\nin { inherit hello; }\n",
    );
    assert!(!r.parse_incomplete);
}

fn ext_nix_defs_in_let_rooted_file() {
    let r = x(
        "t",
        "bare.nix",
        "let\n  alpha = x: x + 1;\n  beta = { a, b }: a + b;\nin\n{ inherit alpha beta; }\n",
    );
    assert!(has_def(&r, "Function", "alpha"));
    assert!(has_def(&r, "Function", "beta"));
}

fn ext_nix_defs_in_attrset_rooted_file() {
    let r = x(
        "t",
        "attrset.nix",
        "{\n  epsilon = x: x + 1;\n  zeta = { a, b }: a + b;\n}\n",
    );
    assert!(has_def(&r, "Function", "epsilon"));
    assert!(has_def(&r, "Function", "zeta"));
}

fn ext_nix_defs_in_nested_let() {
    let r = x(
        "t",
        "nested.nix",
        "let\n  outer =\n    let theta = x: x + 1;\n    in theta;\nin\n{ inherit outer; }\n",
    );
    assert!(has_def(&r, "Function", "theta"));
}

fn ext_nix_defs_survive_function_header_let() {
    let r = x(
        "t",
        "wrapped.nix",
        "{ prelude }:\nlet\n  gamma = x: x + 1;\n  delta = { a, b }: a + b;\nin\n{ inherit gamma delta; }\n",
    );
    assert!(has_def(&r, "Function", "gamma"));
    assert!(has_def(&r, "Function", "delta"));
}

fn ext_nix_defs_survive_function_header_attrset() {
    let r = x("t", "wrapped_attrset.nix", "{ prelude }:\n{\n  eta = x: x + 1;\n}\n");
    assert!(has_def(&r, "Function", "eta"));
}

fn ext_nix_defs_survive_curried_header() {
    let r = x("t", "overlay.nix", "final: prev: {\n  kappa = x: x + 1;\n}\n");
    assert!(has_def(&r, "Function", "kappa"));
}

fn ext_nix_attrset_scope_disambiguates_leaf_names() {
    let r = x(
        "t",
        "collide.nix",
        "{\n  setA = { dup = x: x + 1; };\n  setB = { dup = y: y + 2; };\n}\n",
    );
    assert_eq!(count_defs_with_label(&r, "Function"), 2);
    assert!(has_def_qn(&r, "t.collide.setA.dup"));
    assert!(has_def_qn(&r, "t.collide.setB.dup"));
}

fn ext_nix_dotted_attrpath_qualifies_like_nested() {
    let r = x("t", "d.nix", "{\n  wrap.deep.fn = z: z + 1;\n}\n");
    assert!(has_def(&r, "Function", "fn"));
    assert!(has_def_qn(&r, "t.d.wrap.deep.fn"));
    let n = x("t", "d.nix", "{\n  wrap = { deep = { fn = z: z + 1; }; };\n}\n");
    assert!(has_def_qn(&n, "t.d.wrap.deep.fn"));
}

fn ext_nix_quoted_attr_name_strips_quotes() {
    let r = x(
        "t",
        "q.nix",
        "{\n  \"kebab-case\" = a: a;\n  svc.\"my.name\" = b: b;\n}\n",
    );
    assert!(has_def(&r, "Function", "kebab-case"));
    assert!(!has_def_any(&r, "\"kebab-case\""));
    assert!(has_def_qn(&r, "t.q.kebab-case"));
    assert!(has_def(&r, "Function", "my.name"));
}

fn ext_nix_interpolated_attr_mints_no_def() {
    let r = x("t", "i.nix", "{\n  \"${dynamic}\" = a: a;\n  fixed = b: b;\n}\n");
    assert!(has_def(&r, "Function", "fixed"));
    assert_eq!(count_defs_with_label(&r, "Function"), 1);
}

fn ext_nix_module_level_bindings_mint_variables() {
    let r = x(
        "t",
        "mod.nix",
        "{ pkgs, lib, ... }:\nlet\n  privateConst = 42;\nin\n{\n  exported = \"value\";\n  services.nginx.enable = true;\n}\n",
    );
    assert!(has_def(&r, "Variable", "privateConst"));
    assert!(has_def(&r, "Variable", "exported"));
    assert!(has_def(&r, "Variable", "enable"));
    assert!(has_def_qn(&r, "t.mod.services.nginx.enable"));
}

fn ext_nix_nested_bindings_are_not_module_level() {
    let r = x(
        "t",
        "deep.nix",
        "{ pkgs }:\n{\n  topLevel = 1;\n  deep = {\n    nested = {\n      shouldNotAppear = 2;\n    };\n  };\n}\n",
    );
    assert!(has_def(&r, "Variable", "topLevel"));
    assert!(!has_def_any(&r, "shouldNotAppear"));
    assert!(!has_def(&r, "Variable", "deep"));
    assert!(!has_def(&r, "Variable", "nested"));
}

fn ext_nix_lambda_binding_is_function_not_variable() {
    let r = x("t", "mix.nix", "{\n  fn = x: x + 1;\n  val = 7;\n}\n");
    assert!(has_def(&r, "Function", "fn"));
    assert!(!has_def(&r, "Variable", "fn"));
    assert!(has_def(&r, "Variable", "val"));
    assert!(!has_def(&r, "Function", "val"));
}

fn ext_nix_curried_lambda_mints_one_def() {
    let r = x(
        "t",
        "curried.nix",
        "{ prelude }:\nlet\n  iota = a: b: a + b;\nin\n{ inherit iota; }\n",
    );
    assert!(has_def(&r, "Function", "iota"));
    assert_eq!(count_defs_with_label(&r, "Function"), 1);
}

fn ext_meson_project() {
    let r = x(
        "t",
        "meson.build",
        "project('myapp', 'c', version: '1.0.0')\nexecutable('myapp', 'main.c', install: true)\n",
    );
    assert!(!r.defs.is_empty());
    assert!(has_call(&r, "executable"));
}

fn ext_cmake_function() {
    let r = x(
        "t",
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.16)\nproject(MyApp VERSION 1.0)\nadd_executable(myapp main.cpp)\ntarget_compile_features(myapp PRIVATE cxx_std_17)\n",
    );
    assert!(!r.defs.is_empty());
}

fn ext_makefile_rule_as_function() {
    let r = x("test", "Makefile", "all:\n\t@echo hello\n");
    assert!(has_def(&r, "Function", "all"));
}

fn ext_makefile_multiple_targets() {
    let r = x(
        "test",
        "Makefile",
        "all: main.o\n\tgcc -o all main.o\n\nbuild:\n\tgo build ./...\n",
    );
    assert!(has_def(&r, "Function", "all"));
    assert!(has_def(&r, "Function", "build"));
}

fn ext_makefile_variable_extraction() {
    let r = x("test", "Makefile", "CC := gcc\nCFLAGS := -Wall\n");
    // The grammar names the variable by its `name` field.
    assert!(has_def(&r, "Variable", "CC"));
    assert!(has_def(&r, "Variable", "CFLAGS"));
}

fn ext_bash_imports_are_sourced_files_only() {
    let r = x(
        "t",
        "run.sh",
        "#!/usr/bin/env bash\nset -euo pipefail\nsource ./lib/util.sh\n. \"$DIR/other.sh\"\ncd build\nmake all\nif true; then\n  source nested.sh\nfi\n",
    );
    assert_eq!(r.imports.len(), 3);
    assert!(has_import(&r, "lib/util.sh"));
    assert!(has_import(&r, "other.sh"));
    assert!(has_import(&r, "nested.sh"));
    for i in &r.imports {
        for c in ["set", "source", ".", "cd", "make"] {
            assert_ne!(i.module_path, c);
        }
    }
}

// -------------------------------------------- test_grammar_imports.c cases

fn gi_bash() {
    let r = x(
        "imp",
        "a.sh",
        "#!/usr/bin/env bash\nsource ./lib/util.sh\n. ./lib/other.sh\n",
    );
    assert!(r.imports.len() >= 2);
}

// ----------------------------------------- test_grammar_regression.c rows

fn gr_bash() {
    gr("a.sh", "foo() {\n  echo hi\n}\nbar() {\n  foo\n}\n", 2, &["foo", "bar"]);
}
fn gr_zsh() {
    gr("a.zsh", "foo() {\n  echo hi\n}\nbar() {\n  foo\n}\n", 1, &["foo"]);
}
fn gr_tcl() {
    gr("a.tcl", "proc foo {} {}\nproc bar {} {}\n", 1, &["foo"]);
}
fn gr_powershell() {
    gr(
        "a.ps1",
        "function Get-Foo {\n}\nfunction Get-Bar {\n}\n",
        1,
        &["Get-Foo"],
    );
}
fn gr_awk() {
    gr(
        "a.awk",
        "function foo() { print 1 }\nfunction bar() { print 2 }\n",
        1,
        &[],
    );
}
fn gr_fish() {
    gr("a.fish", "function foo\n  echo hi\nend\n", 1, &[]);
}
fn gr_starlark() {
    gr("a.bzl", "def foo():\n    pass\ndef bar():\n    pass\n", 1, &[]);
}
fn gr_puppet() {
    gr("a.pp", "class foo {\n}\n", 0, &[]);
}
fn gr_assembly() {
    gr("a.s", ".global foo\nfoo:\n  ret\n", 0, &[]);
}
fn gr_nasm() {
    gr("a.nasm", "global foo\nfoo:\n  ret\n", 0, &[]);
}
fn gr_dockerfile() {
    gr("Dockerfile", "FROM alpine\nRUN echo hi\n", 0, &[]);
}
fn gr_makefile() {
    gr("Makefile", "all:\n\techo hi\n", 0, &[]);
}
fn gr_cmake() {
    gr("CMakeLists.txt", "function(foo)\nendfunction()\n", 0, &[]);
}
fn gr_meson() {
    gr("meson.build", "project('x', 'c')\n", 0, &[]);
}
fn gr_gn() {
    gr("a.gn", "executable(\"foo\") {\n}\n", 0, &[]);
}
fn gr_just() {
    gr("justfile", "foo:\n\techo hi\n", 0, &[]);
}
fn gr_hcl() {
    gr("a.hcl", "resource \"x\" \"y\" {\n  a = 1\n}\n", 0, &[]);
}
fn gr_nix() {
    gr("a.nix", "{ foo = 1; bar = 2; }\n", 0, &[]);
}
fn gr_nickel() {
    gr("a.ncl", "{ foo = 1, bar = 2 }\n", 0, &[]);
}
fn gr_bicep() {
    gr("a.bicep", "param foo string\n", 0, &[]);
}
fn gr_bitbake() {
    gr("a.bb", "DESCRIPTION = \"x\"\n", 0, &[]);
}
fn gr_kconfig() {
    gr("Kconfig", "config FOO\n  bool \"foo\"\n", 0, &[]);
}
fn gr_jinja2() {
    gr("a.j2", "{% if x %}{{ y }}{% endif %}\n", 0, &[]);
}

// ----------------------------------- test_node_creation_probe.c cases

fn ncp_bash_functions_calls() {
    let r = x(
        "lc",
        "deploy.sh",
        "#!/usr/bin/env bash\n\nlog() {\n    echo \"[INFO] $*\"\n}\n\nbuild() {\n    log \"building...\"\n    make all\n}\n\ndeploy() {\n    log \"deploying...\"\n    build\n}\n\nmain() {\n    deploy \"$@\"\n}\n\nmain \"$@\"\n",
    );
    assert!(nodes(&r, "Function") >= 3);
    assert!(!r.calls.is_empty());
}

fn ncp_bash_function_keyword() {
    let r = x(
        "lc",
        "lib.sh",
        "function helper {\n    echo \"help: $1\"\n}\n\nfunction runner {\n    helper \"start\"\n    helper \"stop\"\n}\n",
    );
    assert!(nodes(&r, "Function") >= 2);
    assert!(!r.calls.is_empty());
}

pub fn cases() -> Vec<Case> {
    vec![
        port(
            "ext:397",
            "extract_powershell_issue35",
            "PowerShell",
            ext_powershell_issue35,
        ),
        port("ext:1691", "bash_function", "Bash", ext_bash_function),
        port("ext:1821", "hcl_blocks", "HCL", ext_hcl_blocks),
        port("ext:1848", "dockerfile_stages", "Dockerfile", ext_dockerfile_stages),
        port("ext:2170", "nix_function", "Nix", ext_nix_function),
        port(
            "ext:2186",
            "nix_defs_in_let_rooted_file",
            "Nix",
            ext_nix_defs_in_let_rooted_file,
        ),
        port(
            "ext:2198",
            "nix_defs_in_attrset_rooted_file",
            "Nix",
            ext_nix_defs_in_attrset_rooted_file,
        ),
        port("ext:2209", "nix_defs_in_nested_let", "Nix", ext_nix_defs_in_nested_let),
        port(
            "ext:2223",
            "nix_defs_survive_function_header_let",
            "Nix",
            ext_nix_defs_survive_function_header_let,
        ),
        port(
            "ext:2235",
            "nix_defs_survive_function_header_attrset",
            "Nix",
            ext_nix_defs_survive_function_header_attrset,
        ),
        port(
            "ext:2248",
            "nix_defs_survive_curried_header",
            "Nix",
            ext_nix_defs_survive_curried_header,
        ),
        port(
            "ext:2262",
            "nix_attrset_scope_disambiguates_leaf_names",
            "Nix",
            ext_nix_attrset_scope_disambiguates_leaf_names,
        ),
        port(
            "ext:2279",
            "nix_dotted_attrpath_qualifies_like_nested",
            "Nix",
            ext_nix_dotted_attrpath_qualifies_like_nested,
        ),
        port(
            "ext:2300",
            "nix_quoted_attr_name_strips_quotes",
            "Nix",
            ext_nix_quoted_attr_name_strips_quotes,
        ),
        port(
            "ext:2318",
            "nix_interpolated_attr_mints_no_def",
            "Nix",
            ext_nix_interpolated_attr_mints_no_def,
        ),
        port(
            "ext:2337",
            "nix_module_level_bindings_mint_variables",
            "Nix",
            ext_nix_module_level_bindings_mint_variables,
        ),
        port(
            "ext:2361",
            "nix_nested_bindings_are_not_module_level",
            "Nix",
            ext_nix_nested_bindings_are_not_module_level,
        ),
        port(
            "ext:2385",
            "nix_lambda_binding_is_function_not_variable",
            "Nix",
            ext_nix_lambda_binding_is_function_not_variable,
        ),
        port(
            "ext:2401",
            "nix_curried_lambda_mints_one_def",
            "Nix",
            ext_nix_curried_lambda_mints_one_def,
        ),
        port("ext:2955", "meson_project", "Meson", ext_meson_project),
        port("ext:3007", "cmake_function", "CMake", ext_cmake_function),
        port(
            "ext:3631",
            "makefile_rule_as_function",
            "Makefile",
            ext_makefile_rule_as_function,
        ),
        port(
            "ext:3640",
            "makefile_multiple_targets",
            "Makefile",
            ext_makefile_multiple_targets,
        ),
        port(
            "ext:3651",
            "makefile_variable_extraction",
            "Makefile",
            ext_makefile_variable_extraction,
        ),
        port(
            "ext:3957",
            "bash_imports_are_sourced_files_only",
            "Bash",
            ext_bash_imports_are_sourced_files_only,
        ),
        port("gi:bash", "grammar_imports_extracted bash", "Bash", gi_bash),
        port("gr:bash", "grammar_regression_all bash", "Bash", gr_bash),
        port("gr:zsh", "grammar_regression_all zsh", "Zsh", gr_zsh),
        port("gr:tcl", "grammar_regression_all tcl", "Tcl", gr_tcl),
        port(
            "gr:powershell",
            "grammar_regression_all powershell",
            "PowerShell",
            gr_powershell,
        ),
        port("gr:awk", "grammar_regression_all awk", "AWK", gr_awk),
        port("gr:fish", "grammar_regression_all fish", "Fish", gr_fish),
        port(
            "gr:starlark",
            "grammar_regression_all starlark",
            "Starlark",
            gr_starlark,
        ),
        port("gr:puppet", "grammar_regression_all puppet", "Puppet", gr_puppet),
        port(
            "gr:assembly",
            "grammar_regression_all assembly",
            "Assembly",
            gr_assembly,
        ),
        port("gr:nasm", "grammar_regression_all nasm", "NASM", gr_nasm),
        port(
            "gr:dockerfile",
            "grammar_regression_all dockerfile",
            "Dockerfile",
            gr_dockerfile,
        ),
        port(
            "gr:makefile",
            "grammar_regression_all makefile",
            "Makefile",
            gr_makefile,
        ),
        port("gr:cmake", "grammar_regression_all cmake", "CMake", gr_cmake),
        port("gr:meson", "grammar_regression_all meson", "Meson", gr_meson),
        port("gr:gn", "grammar_regression_all gn", "GN", gr_gn),
        port("gr:just", "grammar_regression_all just", "Just", gr_just),
        port("gr:hcl", "grammar_regression_all hcl", "HCL", gr_hcl),
        port("gr:nix", "grammar_regression_all nix", "Nix", gr_nix),
        port("gr:nickel", "grammar_regression_all nickel", "Nickel", gr_nickel),
        port("gr:bicep", "grammar_regression_all bicep", "Bicep", gr_bicep),
        port("gr:bitbake", "grammar_regression_all bitbake", "BitBake", gr_bitbake),
        port("gr:kconfig", "grammar_regression_all kconfig", "Kconfig", gr_kconfig),
        port("gr:jinja2", "grammar_regression_all jinja2", "Jinja2", gr_jinja2),
        port_note(
            "ncp:1279",
            "probe_bash_functions_calls",
            "Bash",
            ncp_bash_functions_calls,
            "the CALLS edge is the resolver's; the call facts are asserted (a)",
        ),
        port_note(
            "ncp:1303",
            "probe_bash_function_keyword",
            "Bash",
            ncp_bash_function_keyword,
            "the CALLS edge is the resolver's; the call facts are asserted (a)",
        ),
    ]
}
