//! Batch B10 branch tests (US-006): one test per upstream per-language special
//! case that no upstream test pins. Each test cites the upstream branch. The
//! expected facts follow from reading the branch. The upstream cases are in
//! `parity_b10.rs`.

use gg_extract::{FileFacts, QnCtx, registry};

fn xl(lang: &str, path: &str, src: &str) -> FileFacts {
    let p = registry().plugins().iter().find(|p| p.name() == lang).expect("linked");
    p.extract(path, src.as_bytes(), &QnCtx { project: "t" }).unwrap()
}
fn names(f: &FileFacts, label: &str) -> Vec<String> {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.name.clone())
        .collect()
}
fn calls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect()
}
fn imports(f: &FileFacts) -> Vec<&str> {
    f.imports.iter().map(|i| i.module_path.as_str()).collect()
}

#[test]
fn wgsl_constructor_call_head_and_struct_label() {
    // extract_calls.c:1024, extract_defs.c:8177.
    let f = xl(
        "wgsl",
        "a.wgsl",
        "struct S { x: f32, }\nfn h() -> f32 { return 1.0; }\nfn r() -> f32 { return h(); }\n",
    );
    assert_eq!(names(&f, "Struct"), ["S"]);
    assert!(calls(&f).contains(&("h", "t.a.r")));
}

#[test]
fn glsl_c_declarator_names_and_void_params() {
    // extract_defs.c:723, 5511: the name sits under the declarator; `(void)` is the params text.
    let f = xl("glsl", "a.glsl", "void f(void) { g(); }\n");
    assert_eq!(names(&f, "Function"), ["f"]);
    assert!(calls(&f).contains(&("g", "t.a.f")));
}

#[test]
fn hlsl_and_slang_look_through_conditional_blocks_of_a_class() {
    // lang_specs.c:2764: a struct member inside `#if` is still a member.
    for lang in ["hlsl", "slang"] {
        let f = xl(lang, "a.x", "struct S {\n#if A\n  float x;\n#endif\n};\nvoid f() {}\n");
        assert_eq!(names(&f, "Function"), ["f"], "{lang}");
        assert_eq!(names(&f, "Class"), ["S"], "{lang}");
    }
}

#[test]
fn systemverilog_names_functions_classes_and_calls_by_descendant() {
    // extract_defs.c:1116, 8035; extract_calls.c:1296.
    let f = xl(
        "systemverilog",
        "a.sv",
        "module m;\n  function int add(int a, int b);\n    return a;\n  endfunction\n  initial begin\n    int r;\n    r = add(1, 2);\n  end\nendmodule\ntypedef enum {A, B} e_t;\n",
    );
    assert_eq!(names(&f, "Function"), ["add"]);
    assert!(names(&f, "Class").contains(&"m".to_owned()) && names(&f, "Class").contains(&"e_t".to_owned()));
    assert!(calls(&f).iter().any(|c| c.0 == "add"));
}

#[test]
fn vhdl_subprogram_entity_architecture_package_names() {
    // extract_defs.c:1128, 8008.
    let f = xl(
        "vhdl",
        "a.vhd",
        "package p is\n  function f(x : integer) return integer;\nend package;\nentity e is\nend entity;\narchitecture a of e is\nbegin\nend architecture;\n",
    );
    assert_eq!(names(&f, "Function"), ["f"]);
    assert_eq!(names(&f, "Class"), ["p", "e", "a"]);
}

#[test]
fn vhdl_call_is_the_name_before_the_parenthesis_group() {
    // extract_calls.c:1308.
    let f = xl(
        "vhdl",
        "a.vhd",
        "package body p is\n  function f(x : integer) return integer is\n  begin\n    return g(x, 1);\n  end function;\nend package body;\n",
    );
    assert!(calls(&f).iter().any(|c| c.0 == "g"), "{:?}", calls(&f));
}

#[test]
fn vhdl_imports_the_package_of_a_use_clause_and_skips_library() {
    // extract_imports.c:3647.
    let f = xl(
        "vhdl",
        "a.vhd",
        "library ieee;\nuse ieee.std_logic_1164.all;\nuse work.math_pkg.all;\n",
    );
    assert_eq!(imports(&f), ["std_logic_1164", "math_pkg"]);
}

#[test]
fn llvm_call_strips_the_sigil_and_the_body_keeps_the_header_scope() {
    // extract_calls.c:1355, extract_unified.c:2572. A `call` is in the call set, an `invoke` is not.
    let f = xl(
        "llvm_ir",
        "a.ll",
        "define i32 @inner(i32 %x) {\n  ret i32 %x\n}\ndefine i32 @outer(i32 %a) {\n  %r = call i32 @inner(i32 %a)\n  ret i32 %r\n}\n",
    );
    assert_eq!(calls(&f), [("inner", "t.a.@outer")]);
}

#[test]
fn linkerscript_builtin_call_is_the_function_symbol() {
    // extract_calls.c:907.
    let f = xl("linkerscript", "a.ld", "SECTIONS\n{\n  . = ALIGN(4);\n}\n");
    assert_eq!(calls(&f), [("ALIGN", "t.a")]);
}

#[test]
fn tablegen_includes_are_found_at_any_depth() {
    // extract_imports.c:3415.
    let f = xl(
        "tablegen",
        "a.td",
        "include \"llvm/IR/Intrinsics.td\"\ninclude \"Base.td\"\n",
    );
    assert_eq!(imports(&f), ["llvm/IR/Intrinsics.td", "Base.td"]);
}

#[test]
fn tlaplus_extends_and_instance_import_each_module() {
    // extract_imports.c:3615.
    let f = xl(
        "tlaplus",
        "a.tla",
        "---- MODULE M ----\nEXTENDS Naturals, Sequences\nINSTANCE Other\n====\n",
    );
    assert_eq!(imports(&f), ["Naturals", "Sequences", "Other"]);
}

#[test]
fn pine_method_form_is_named_by_the_method_field() {
    // extract_defs.c:1079.
    let f = xl("pine", "a.pine", "f(x) =>\n    x + 1\nmethod m(float p) =>\n    p\n");
    assert_eq!(names(&f, "Function"), ["f", "m"]);
}

#[test]
fn cfml_function_tag_has_a_module_level_scope_for_its_calls() {
    // extract_defs.c:12521, extract_unified.c:978.
    let f = xl(
        "cfml",
        "a.cfm",
        "<cffunction name=\"foo\">\n  <cfset x = bar(1)>\n</cffunction>\n",
    );
    assert_eq!(names(&f, "Function"), ["foo"]);
    assert_eq!(calls(&f), [("bar", "t.a.foo")]);
}

#[cfg(feature = "lang-objectscript_udl")]
#[test]
fn objectscript_udl_scopes_members_and_resets_the_type_map_per_method() {
    // extract_unified.c:948, 1138, 2465, 2517.
    let f = xl(
        "objectscript_udl",
        "A.cls",
        "Class P.A Extends (P.B, %Persistent)\n{\nProperty Pr As Q.R;\nMethod M1(a As X.Y)\n{\n    Do a.Go()\n    Set o = ##class(Z.W).%New()\n    Do o.Run()\n}\nMethod M2()\n{\n    Do o.Run()\n    Do ..Pr.Use()\n}\n}\n",
    );
    let c = calls(&f);
    assert!(c.contains(&("X.Y.Go", "t.A.P.A.M1")));
    assert!(c.contains(&("Z.W.Run", "t.A.P.A.M1")));
    assert!(
        !c.iter().any(|x| x.0 == "Z.W.Run" && x.1.ends_with(".M2")),
        "local type survived the reset"
    );
    assert!(c.contains(&("Q.R.Use", "t.A.P.A.M2")), "class property type survives");
    assert_eq!(
        f.defs.iter().find(|d| d.name == "P.A").unwrap().bases,
        ["P.B", "%Persistent"]
    );
}

#[cfg(feature = "lang-objectscript_routine")]
#[test]
fn objectscript_routine_flat_statements_belong_to_the_preceding_tag() {
    // extract_unified.c:2300 (flat tag scope), extract_calls.c:1704.
    let f = xl(
        "objectscript_routine",
        "R.mac",
        "A\n    Do B()\n    Quit\nB()\n    Do A^R\n    Quit $$C^R(1)\n",
    );
    let c = calls(&f);
    assert!(c.contains(&("B", "t.R.A")), "{c:?}");
    assert!(c.contains(&("C^R", "t.R.B")), "{c:?}");
}
