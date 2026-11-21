//! `slang-first-class`: one test per scenario of the requirement "Slang
//! declarations and imports". The resolver scenarios run the `slang` resolver
//! over an in-memory `ModuleView`; a `None` target is the `USAGE` (call) or
//! name-targeted `IMPORTS` (import) edge of `graph::build`.
#![cfg(feature = "lang-slang")]

use std::collections::BTreeMap;
use std::sync::Arc;

use gg_extract::{FileFacts, ModuleView, QnCtx, Resolution, extract, registry};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

fn def<'a>(f: &'a FileFacts, label: &str, qn: &str) -> &'a gg_extract::Def {
    f.defs
        .iter()
        .find(|d| d.label == label && d.qn == qn)
        .unwrap_or_else(|| {
            panic!(
                "no {label} {qn}: {:?}",
                f.defs.iter().map(|d| (&d.label, &d.qn)).collect::<Vec<_>>()
            )
        })
}

/// The files of a tree, extracted; every probe is recorded.
struct Tree {
    files: BTreeMap<String, Arc<FileFacts>>,
    probes: Vec<String>,
}

impl Tree {
    fn new(files: &[(&str, &str)]) -> Tree {
        Tree {
            files: files
                .iter()
                .map(|(p, s)| (p.to_string(), Arc::new(facts(p, s))))
                .collect(),
            probes: Vec::new(),
        }
    }

    /// As `new`, for sources that parse with an error.
    fn loose(files: &[(&str, &str)]) -> Tree {
        Tree {
            files: files
                .iter()
                .map(|(p, s)| (p.to_string(), Arc::new(extract(p, s.as_bytes(), &QN).unwrap())))
                .collect(),
            probes: Vec::new(),
        }
    }

    fn resolve(&mut self, path: &str) -> (Arc<FileFacts>, Resolution) {
        let f = self.files[path].clone();
        let r = registry().for_path(path).unwrap().resolver().expect("slang resolver");
        let res = r.resolve(&f, self);
        (f, res)
    }
}

impl ModuleView for Tree {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.probes.push(path.to_owned());
        self.files.get(path).cloned()
    }
    fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>> {
        self.probes.push(path.to_owned());
        None
    }
}

/// The proven target QN of the call `callee`, `None` for a `USAGE` edge.
fn call<'a>(f: &FileFacts, res: &'a Resolution, callee: &str) -> Option<&'a str> {
    let i = f.calls.iter().position(|c| c.callee_name == callee).expect("call");
    res.calls[i].as_ref().map(|r| r.key.qn.as_str())
}

#[test]
fn struct_method() {
    let f = facts("a.slang", "struct S { float eval(float x) { return x; } };\n");
    let m = def(&f, "Method", "a.S.eval");
    assert_eq!(m.signature, "(float x)");
    assert_eq!(m.parent.as_deref(), Some("a.S"));
}

#[test]
fn interface_and_namespace() {
    let f = facts(
        "a.slang",
        "interface I { float f(); };\nnamespace N { float g() { return 1.0; } }\n",
    );
    def(&f, "Interface", "a.I");
    def(&f, "Function", "a.N.g");
}

#[test]
fn extension() {
    let f = facts(
        "a.slang",
        "struct S {};\nextension S { float twice() { return k(); } }\n",
    );
    assert_eq!(f.defs.iter().filter(|d| d.qn == "a.S").count(), 1, "one Class a.S");
    def(&f, "Class", "a.S");
    def(&f, "Method", "a.S.twice");
    let k = f.calls.iter().find(|c| c.callee_name == "k").expect("call k");
    // c_family.rs design note: a call scope QN equals the def QN.
    assert_eq!(k.enclosing_func_qn, "a.S.twice");
}

#[test]
fn header_file() {
    assert_eq!(registry().for_path("h.slangh").map(|p| p.name()), Some("slang"));
    let f = facts("h.slangh", "float k() { return 0.0; }\n");
    def(&f, "Function", "h.k");
}

#[test]
fn import_texts_drop_the_keywords() {
    let f = facts("a.slang", "__exported import cam_utils;\nimport a.b;\n");
    let paths: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(paths, ["cam_utils", "a.b"]);
    assert_eq!(f.slang_modules, [0, 1], "indices into `imports`");
    assert!(f.slang_exports_open, "`__exported import`");
    assert!(!f.slang_scope_open);
}

#[test]
fn open_scope_and_open_export_flags() {
    // A guarded `__exported import` parses with an ERROR; the flags stay.
    let open = |src: &str| {
        let f = extract("a.slang", src.as_bytes(), &QN).unwrap();
        (f.slang_scope_open, f.slang_exports_open)
    };
    assert_eq!(open("import b;\n"), (false, false));
    assert_eq!(open("#include \"c.slang\"\n"), (true, true));
    assert_eq!(open("import \"c.slang\";\n"), (true, false));
    // A conditional module import is a module import (D4), not an open scope.
    assert_eq!(open("#if X\nimport b;\n#endif\n"), (false, false));
    assert_eq!(open("#if X\n__exported import b;\n#endif\n"), (false, true));
    // Open-scope fallback: the guarded text is not a dotted identifier.
    assert_eq!(open("#if X\nimport \"c.slang\";\n#endif\n"), (true, false));
    assert_eq!(open("__include c;\n"), (true, true));
    assert_eq!(open("__exported import c;\n"), (false, true));
    // An import keyword that no import node holds (error recovery) is an
    // import the resolver cannot see: the scope is open.
    // Error recovery that keeps an `import_statement` stays a module import.
    assert_eq!(open("import b\nfloat g() { return 1.0; }\n"), (false, false));
    assert!(open("float x = import b;\n").0);
    assert_eq!(open("float x = __exported;\n"), (true, true));
    // `slang-member-lookup` D3: `implementing` and `using` open the scope.
    assert_eq!(open("implementing m;\n"), (true, false));
    assert_eq!(open("implementing m;\nfloat g() { return 1.0; }\n"), (true, false));
    assert_eq!(open("using namespace N;\n"), (true, false));
    assert_eq!(open("float g() { using namespace N; return 1.0; }\n"), (true, false));
}

/// `slang-member-lookup` D3: the members without a def and the extensions.
#[test]
fn member_and_extension_facts() {
    let src = "interface I { float pdf(); float twice() { return pdf(); } property float p { get; } associatedtype A; typealias T = float; };\n\
               struct S { float decl(float x); float c<U>(U x); float v; float eval() { return 1.0; } };\n\
               struct C {};\n\
               extension S : C, IFoo<float> { float k() { return 1.0; } }\n\
               extension S { property float q { get { return 1.0; } } }\n";
    // `typealias` parses with an ERROR; the facts stay.
    let f = extract("a.slang", src.as_bytes(), &QN).unwrap();
    let members: Vec<(&str, &str)> = f.slang_members.iter().map(|(q, n)| (q.as_str(), n.as_str())).collect();
    assert_eq!(
        members,
        [
            ("a.I", "pdf"),
            ("a.I", "p"),
            ("a.I", "A"),
            ("a.I", "T"),
            ("a.S", "decl"),
            ("a.S", "c"),
            ("a.S", "v"),
            ("a.S", "q")
        ]
    );
    let exts: Vec<(&str, Vec<&str>)> = f
        .slang_extensions
        .iter()
        .map(|(q, b)| (q.as_str(), b.iter().map(String::as_str).collect()))
        .collect();
    assert_eq!(exts, [("a.S", vec!["C", "IFoo"]), ("a.S", vec![])]);
}

/// `slang-member-lookup` D8: fields, generic parameters, qualified bases.
#[test]
fn field_generic_and_qualified_base_facts() {
    let src = "struct G<T, let N : int, U : IFoo> { F h; static float g, q[2]; T make<V>() { return T(); } }\n\
               T mk<T : IFoo>(T x) { return T(); }\n\
               struct T : N::S, M::P<float> {}\n\
               struct W : S {}\n\
               extension W : N::S {}\n";
    let f = facts("a.slang", src);
    let g = "a.G<T, let N : int, U : IFoo>";
    let members: Vec<(&str, &str)> = f.slang_members.iter().map(|(q, n)| (q.as_str(), n.as_str())).collect();
    assert_eq!(members, [(g, "h"), (g, "g"), (g, "q")]);
    let generics: Vec<(&str, Vec<&str>)> = f
        .slang_generics
        .iter()
        .map(|(q, p)| (q.as_str(), p.iter().map(String::as_str).collect()))
        .collect();
    let make = format!("{g}.make");
    assert_eq!(
        generics,
        [
            (g, vec!["T", "N", "U"]),
            (make.as_str(), vec!["V"]),
            ("a.mk", vec!["T"])
        ]
    );
    assert_eq!(f.slang_qualified_bases, ["a.T", "a.W"]);
    def(&f, "Class", "a.T");
    assert_eq!(def(&f, "Class", "a.T").bases, ["S", "P"], "Def::bases do not change");
}

// ---- requirement "Slang member lookup" (`slang-member-lookup`) ----

/// The proven target `file:qn` of the call `callee` in `path`.
fn target(t: &mut Tree, path: &str, callee: &str) -> Option<String> {
    let (f, res) = t.resolve(path);
    let i = f.calls.iter().position(|c| c.callee_name == callee).expect("call");
    res.calls[i].as_ref().map(|r| format!("{}:{}", r.key.file, r.key.qn))
}

#[test]
fn method_calls_an_imported_free_function() {
    let mut t = Tree::new(&[
        (
            "a.slang",
            "import b;\nstruct S { float eval() { return helper(); } };\n",
        ),
        ("b.slang", "float helper() { return 0.0; }\n"),
    ]);
    assert_eq!(target(&mut t, "a.slang", "helper").as_deref(), Some("b.slang:b.helper"));
}

#[test]
fn method_calls_a_free_function_of_its_own_file() {
    let mut t = Tree::new(&[(
        "a.slang",
        "float helper() { return 0.0; }\nstruct S { float eval() { return helper(); } };\n",
    )]);
    assert_eq!(target(&mut t, "a.slang", "helper").as_deref(), Some("a.slang:a.helper"));
}

#[test]
fn member_and_free_function_of_one_name() {
    let mut t = Tree::new(&[
        (
            "a.slang",
            "import b;\nstruct S { float helper(int x) { return 1.0; } float eval() { return helper(1.0); } };\n",
        ),
        ("b.slang", "float helper(float x) { return 0.0; }\n"),
    ]);
    assert_eq!(
        target(&mut t, "a.slang", "helper"),
        None,
        "USAGE: a.S.helper and b.helper"
    );
}

#[test]
fn own_file_and_import_of_one_name() {
    let mut t = Tree::new(&[
        (
            "a.slang",
            "import b;\nfloat f() { return 1.0; }\nfloat main() { return f(); }\n",
        ),
        ("b.slang", "float f() { return 2.0; }\n"),
    ]);
    assert_eq!(target(&mut t, "a.slang", "f"), None, "USAGE: a.f and b.f");
}

#[test]
fn member_of_a_base() {
    let mut t = Tree::new(&[
        ("a.slang", "import b;\nstruct S : B { float eval() { return k(); } };\n"),
        ("b.slang", "struct B { float k() { return 1.0; } };\n"),
    ]);
    assert_eq!(target(&mut t, "a.slang", "k").as_deref(), Some("b.slang:b.B.k"));
    assert!(t.probes.iter().any(|p| p == "b.slang"), "the file of the base");
}

#[test]
fn interface_requirement() {
    let a = "import b;\nstruct S : I { float eval() { return pdf(); } };\n";
    for (i, want) in [
        ("interface I { };\n", Some("b.slang:b.pdf")),
        ("interface I { float pdf(); };\n", None),
    ] {
        let b = format!("{i}float pdf() {{ return 0.0; }}\n");
        let mut t = Tree::new(&[("a.slang", a), ("b.slang", &b)]);
        assert_eq!(target(&mut t, "a.slang", "pdf").as_deref(), want, "{i}");
    }
}

#[test]
fn extension_of_an_imported_type() {
    let mut t = Tree::new(&[
        ("c.slang", "struct S {};\n"),
        ("b.slang", "import c;\nextension S { float k() { return 1.0; } }\n"),
        (
            "a.slang",
            "import b;\nimport c;\nextension S { float twice() { return k(); } }\n",
        ),
    ]);
    assert_eq!(target(&mut t, "a.slang", "k").as_deref(), Some("b.slang:b.S.k"));
}

#[test]
fn extension_adds_a_base() {
    let a = "import d;\nstruct S { float eval() { return h(); } };\nstruct C { float h() { return 1.0; } };\n";
    for (ext, want) in [("", Some("d.slang:d.h")), ("extension S : C {}\n", None)] {
        let a = format!("{a}{ext}");
        let mut t = Tree::new(&[("a.slang", &a), ("d.slang", "float h() { return 0.0; }\n")]);
        let (f, res) = t.resolve("a.slang");
        let i = f
            .calls
            .iter()
            .position(|c| c.enclosing_func_qn == "a.S.eval")
            .expect("call");
        let got = res.calls[i].as_ref().map(|r| format!("{}:{}", r.key.file, r.key.qn));
        assert_eq!(got.as_deref(), want, "{ext}");
    }
}

/// The extension of a base in the file of the base adds a base, also when
/// `a` does not import that file: its methods are facet members, so its
/// bases join the facets.
#[test]
fn extension_in_the_file_of_a_base_adds_a_base() {
    let a = "import b;\nfloat h() { return 0.0; }\nstruct S : B { float eval() { return h(); } };\n";
    for (ext, want) in [("", Some("a.slang:a.h")), ("extension C : D {}\n", None)] {
        let c = format!("struct C {{}};\nstruct D {{ float h() {{ return 1.0; }} }};\n{ext}");
        let mut t = Tree::new(&[
            ("a.slang", a),
            ("b.slang", "import c;\nstruct B : C {};\n"),
            ("c.slang", &c),
        ]);
        let (f, res) = t.resolve("a.slang");
        let i = f
            .calls
            .iter()
            .position(|c| c.enclosing_func_qn == "a.S.eval")
            .expect("call");
        let got = res.calls[i].as_ref().map(|r| format!("{}:{}", r.key.file, r.key.qn));
        assert_eq!(got.as_deref(), want, "{ext}");
    }
}

#[test]
fn generic_extension() {
    let a = "import b;\nstruct S : I { float eval() { return h(); } };\n";
    for (ext, want) in [
        ("", Some("b.slang:b.h")),
        ("extension<T : I> T { float h() { return 1.0; } }\n", None),
    ] {
        let b = format!("interface I {{ }};\n{ext}float h() {{ return 0.0; }}\n");
        // The grammar gives an ERROR for the generic extension.
        let mut t = Tree::loose(&[("a.slang", a), ("b.slang", &b)]);
        assert_eq!(target(&mut t, "a.slang", "h").as_deref(), want, "{ext}");
    }
}

#[test]
fn unknown_base() {
    let src = |base: &str| {
        format!("float helper() {{ return 0.0; }}\nstruct S{base} {{ float eval() {{ return helper(); }} }};\n")
    };
    let mut t = Tree::new(&[("a.slang", &src(""))]);
    assert_eq!(target(&mut t, "a.slang", "helper").as_deref(), Some("a.slang:a.helper"));
    let mut t = Tree::new(&[("a.slang", &src(" : IDifferentiable"))]);
    assert_eq!(target(&mut t, "a.slang", "helper"), None, "USAGE: unknown base");
}

#[test]
fn implementing_and_using() {
    for (open, want) in [
        ("", Some("a.slang:a.f")),
        ("implementing m;\n", None),
        ("using namespace N;\n", None),
    ] {
        let a = format!("{open}float f() {{ return 0.0; }}\nstruct S {{ float eval() {{ return f(); }} }};\n");
        let mut t = Tree::new(&[("a.slang", &a)]);
        assert_eq!(target(&mut t, "a.slang", "f").as_deref(), want, "{open}");
    }
}

#[test]
fn base_cycle() {
    for (b, want) in [
        ("struct B : A {};\n", None),
        ("struct B : A { float k() { return 1.0; } };\n", Some("a.slang:a.B.k")),
    ] {
        let a = format!("struct A : B {{ float eval() {{ return k(); }} }};\n{b}");
        let mut t = Tree::new(&[("a.slang", &a)]);
        assert_eq!(target(&mut t, "a.slang", "k").as_deref(), want, "{b}");
    }
}

/// D4: conditional imports in every branch, dotted texts included, are
/// module imports with the text without the keywords.
#[test]
fn conditional_imports_are_module_imports() {
    let src = "#if defined(X)\nimport integrators.path; // c\n#elif Y\nimport c;\n#else\n__exported import a_b.c;\n#endif\n#ifdef Z\nimport d;\n#endif\nimport e;\n";
    // The grammar gives an ERROR for a guarded dotted import; the facts stay.
    let f = extract("a.slang", src.as_bytes(), &QN).unwrap();
    let modules: Vec<&str> = f
        .slang_modules
        .iter()
        .map(|&i| f.imports[i].module_path.as_str())
        .collect();
    assert_eq!(modules, ["integrators.path", "c", "a_b.c", "d", "e"]);
    assert!(!f.slang_scope_open);
    assert!(f.slang_exports_open);
}

/// Scenario "Conditional import": the union of the branches, exactly one.
#[test]
fn conditional_import() {
    let a = "#if defined(X)\nimport b;\n#else\nimport c;\n#endif\nfloat main() { return f(); }\n";
    for (c, want) in [
        ("float g() { return 2.0; }\n", Some("b.f")),
        ("float f() { return 2.0; }\n", None),
    ] {
        let mut t = Tree::new(&[
            ("a.slang", a),
            ("b.slang", "float f() { return 1.0; }\n"),
            ("c.slang", c),
        ]);
        let (af, res) = t.resolve("a.slang");
        let modules: Vec<Option<&str>> = af
            .imports
            .iter()
            .zip(&res.imports)
            .map(|(_, r)| r.as_ref().map(|m| m.key.file.as_str()))
            .collect();
        assert_eq!(modules, [Some("b.slang"), Some("c.slang")], "IMPORTS to both Modules");
        assert_eq!(call(&af, &res, "f"), want, "c.slang: {c}");
    }
}

#[test]
fn import_of_an_ancestor_module() {
    let mut t = Tree::new(&[
        ("shaders/cam/p.slang", "import common;\nfloat main() { return f(); }\n"),
        ("shaders/common.slang", "float f() { return 1.0; }\n"),
    ]);
    let (p, res) = t.resolve("shaders/cam/p.slang");
    let i = p.imports.iter().position(|i| i.module_path == "common").unwrap();
    let m = res.imports[i].as_ref().expect("IMPORTS to a Module");
    assert_eq!(
        (m.key.file.as_str(), m.label.as_str()),
        ("shaders/common.slang", "Module")
    );
    assert_eq!(call(&p, &res, "f"), Some("shaders.common.f"));
    let i = p.calls.iter().position(|c| c.callee_name == "f").unwrap();
    assert_eq!(res.calls[i].as_ref().unwrap().key.file, "shaders/common.slang");
    // The absent nearer path is a recorded probe.
    assert!(
        t.probes.iter().any(|p| p == "shaders/cam/common.slang"),
        "{:?}",
        t.probes
    );
}

#[test]
fn ambiguous_imported_name() {
    let mut t = Tree::new(&[
        ("a.slang", "import b;\nimport c;\nfloat main() { return f(); }\n"),
        ("b.slang", "float f() { return 1.0; }\n"),
        ("c.slang", "float f() { return 2.0; }\n"),
    ]);
    let (a, res) = t.resolve("a.slang");
    assert_eq!(call(&a, &res, "f"), None, "USAGE with the callee text f");
}

#[test]
fn unresolved_import() {
    let mut t = Tree::new(&[
        ("a.slang", "import b;\nimport missing;\nfloat main() { return f(); }\n"),
        ("b.slang", "float f() { return 1.0; }\n"),
    ]);
    let (a, res) = t.resolve("a.slang");
    assert_eq!(call(&a, &res, "f"), None, "USAGE with the callee text f");
}

#[test]
fn include_is_not_a_module_import() {
    let mut t = Tree::new(&[
        ("a.slang", "#include \"b.slang\"\nfloat main() { return 0.0; }\n"),
        ("b.slang", "float f() { return 1.0; }\n"),
    ]);
    let (a, res) = t.resolve("a.slang");
    let i = a
        .imports
        .iter()
        .position(|i| i.module_path == "b.slang")
        .expect("include import");
    assert!(res.imports[i].is_none(), "IMPORTS targets the name b.slang");
    assert!(a.slang_modules.is_empty());
}

/// Finding C2: the module gate is the import fact, not its text.
#[test]
fn include_and_import_of_one_text_stay_apart() {
    let mut t = Tree::new(&[
        ("a.slang", "#include \"b\"\nimport b;\nfloat main() { return 0.0; }\n"),
        ("b.slang", "float f() { return 1.0; }\n"),
    ]);
    let (a, res) = t.resolve("a.slang");
    assert_eq!(a.imports.len(), 2);
    assert_eq!(a.slang_modules.len(), 1);
    let imp = a.slang_modules[0];
    let inc = 1 - imp;
    assert_eq!(a.imports[inc].module_path, "b");
    assert!(res.imports[inc].is_none(), "the include targets the name b");
    assert_eq!(res.imports[imp].as_ref().map(|m| m.key.file.as_str()), Some("b.slang"));
}

/// Scenario "Call in a type body" (`slang-member-lookup` D1): the candidate
/// set merges the members, the namespaces and the module scopes, so a member
/// and a free function of one name give USAGE; one candidate proves.
#[test]
fn call_in_a_type_body() {
    let mut t = Tree::new(&[
        (
            "a.slang",
            "import b;\n\
             struct S { float helper() { return 1.0; } float eval() { return helper(); } };\n\
             struct T { float eval() { return helper(); } };\n\
             struct U {};\n\
             extension U { float k() { return 2.0; } float twice() { return k(); } }\n\
             namespace N { float g() { return 3.0; } float h() { return g(); } }\n\
             float top() { return helper(); }\n",
        ),
        (
            "b.slang",
            "float helper() { return 0.0; }\nfloat k() { return 0.0; }\nfloat g() { return 0.0; }\n",
        ),
    ]);
    let (a, res) = t.resolve("a.slang");
    let by_scope = |encl: &str| {
        let i = a.calls.iter().position(|c| c.enclosing_func_qn == encl).expect(encl);
        res.calls[i].as_ref().map(|r| format!("{}:{}", r.key.file, r.key.qn))
    };
    assert_eq!(by_scope("a.S.eval"), None, "USAGE: a.S.helper and b.helper");
    assert_eq!(
        by_scope("a.T.eval").as_deref(),
        Some("b.slang:b.helper"),
        "T has no base and no member helper"
    );
    assert_eq!(by_scope("a.U.twice"), None, "USAGE: a.U.k and b.k");
    assert_eq!(by_scope("a.N.h"), None, "USAGE: a.N.g and b.g");
    assert_eq!(
        by_scope("a.top").as_deref(),
        Some("b.slang:b.helper"),
        "top level: scope"
    );
}

/// Scenario "Open scope or open exports" (finding C1).
#[test]
fn open_scope_or_open_exports() {
    for (a, extra) in [
        ("import d;\n#include \"c.slang\"\nfloat main() { return f(); }\n", None),
        ("import d;\nimport \"c.slang\";\nfloat main() { return f(); }\n", None),
        (
            "import d;\nimport b;\nfloat main() { return f(); }\n",
            Some(("b.slang", "__exported import c;\n")),
        ),
    ] {
        let mut files = vec![
            ("a.slang", a),
            ("c.slang", "float f() { return 2.0; }\n"),
            ("d.slang", "float f() { return 1.0; }\n"),
        ];
        files.extend(extra);
        let mut t = Tree::new(&files);
        let (af, res) = t.resolve("a.slang");
        assert_eq!(call(&af, &res, "f"), None, "USAGE: {a}");
    }
}

// ---- design D8 (pre-merge review) ----

#[test]
fn callable_field() {
    let a = "struct F { float operator()() { return 1.0; } };\nfloat h() { return 0.0; }\nstruct S { F h; float e() { return h(); } };\n";
    let mut t = Tree::loose(&[("a.slang", a)]);
    assert_eq!(target(&mut t, "a.slang", "h"), None, "USAGE: the field h hides a.h");
}

#[test]
fn dotted_callee_with_a_type_head() {
    let mut t = Tree::new(&[
        ("c.slang", "struct S { static float k(float x) { return x; } };\n"),
        (
            "b.slang",
            "import c;\nextension S { static float k(int x) { return 1.0; } }\n",
        ),
        (
            "a.slang",
            "import b;\nimport c;\nstruct T { float e() { return S.k(1); } };\n",
        ),
    ]);
    assert_eq!(target(&mut t, "a.slang", "S.k"), None, "USAGE: c.S.k and b.S.k");
}

#[test]
fn generic_parameter() {
    for a in [
        "import b;\nstruct G<T> { T make() { return T(); } };\n",
        "import b;\nT make<T>() { return T(); }\n",
    ] {
        let mut t = Tree::new(&[("a.slang", a), ("b.slang", "struct T {};\n")]);
        assert_eq!(target(&mut t, "a.slang", "T"), None, "USAGE: the parameter T: {a}");
    }
}

#[test]
fn qualified_base() {
    let a = "float k() { return 0.0; }\nnamespace N { struct S { float k(int x) { return 1.0; } }; }\nstruct T : N::S { float e() { return k(1); } };\n";
    let mut t = Tree::new(&[("a.slang", a)]);
    assert_eq!(target(&mut t, "a.slang", "k"), None, "USAGE");
    // The base text `N::S` reads as `S`; another visible `S` must not join
    // the facets in its place.
    let a = "import d;\nnamespace N { struct S { float k(int x) { return 1.0; } }; }\nstruct T : N::S { float e() { return k(1); } };\n";
    let mut t = Tree::new(&[("a.slang", a), ("d.slang", "struct S {};\nfloat k() { return 0.0; }\n")]);
    assert_eq!(target(&mut t, "a.slang", "k"), None, "USAGE, not d.k");
}

// ---- review mutants (task 5.6): each test names the member source it pins ----

/// The call `h()` in `a.S.eval`, `a` with a free `h`, `struct S{base}`.
fn pin(base: &str, files: &[(&str, &str)]) -> Option<String> {
    let a = format!("import b;\nfloat h() {{ return 0.0; }}\nstruct S{base} {{ float eval() {{ return h(); }} }};\n");
    let mut all = vec![("a.slang", a.as_str())];
    all.extend_from_slice(files);
    let mut t = Tree::new(&all);
    target(&mut t, "a.slang", "h")
}

/// M2: an open scope in the file of a facet that `a` does not import.
#[test]
fn open_scope_in_the_file_of_a_base_of_a_base() {
    let b = ("b.slang", "import c;\nstruct B : C {};\n");
    assert_eq!(
        pin(" : B", &[b, ("c.slang", "struct C {};\n")]).as_deref(),
        Some("a.slang:a.h")
    );
    assert_eq!(
        pin(" : B", &[b, ("c.slang", "using namespace Q;\nstruct C {};\n")]),
        None
    );
}

/// M3: a requirement reached only through a base of a base.
#[test]
fn requirement_of_a_base_of_a_base() {
    let b = ("b.slang", "import c;\nstruct B : C {};\n");
    assert_eq!(
        pin(" : B", &[b, ("c.slang", "interface C { };\n")]).as_deref(),
        Some("a.slang:a.h")
    );
    assert_eq!(pin(" : B", &[b, ("c.slang", "interface C { float h(); };\n")]), None);
}

/// The call `h()` in `a`'s `extension S` of `c.S`, `a` with a free `h`.
fn pin_ext(b: &str) -> Option<String> {
    let a = "import b;\nimport c;\nfloat h() { return 0.0; }\nextension S { float eval() { return h(); } }\n";
    let mut t = Tree::new(&[("a.slang", a), ("b.slang", b), ("c.slang", "struct S {};\n")]);
    target(&mut t, "a.slang", "h")
}

/// M4: an extension in a visible module adds a base with the member.
#[test]
fn visible_extension_adds_a_base() {
    let d = "struct D { float h() { return 1.0; } };\n";
    assert_eq!(pin_ext(&format!("import c;\n{d}")).as_deref(), Some("a.slang:a.h"));
    assert_eq!(pin_ext(&format!("import c;\n{d}extension S : D {{}}\n")), None);
}

/// M9: a member without a def in a visible extension.
#[test]
fn property_in_a_visible_extension() {
    assert_eq!(
        pin_ext("import c;\nextension S { property float g { get { return 1.0; } } }\n").as_deref(),
        Some("a.slang:a.h")
    );
    assert_eq!(
        pin_ext("import c;\nextension S { property float h { get { return 1.0; } } }\n"),
        None
    );
}

/// M10: a Method `h` of an extension whose target does not resolve.
#[test]
fn method_of_an_unknown_extension_target() {
    assert_eq!(
        pin("", &[("b.slang", "extension U { float g() { return 1.0; } }\n")]).as_deref(),
        Some("a.slang:a.h")
    );
    assert_eq!(
        pin("", &[("b.slang", "extension U { float h() { return 1.0; } }\n")]),
        None
    );
}

/// M12: an extension with bases whose target does not resolve.
#[test]
fn extension_with_bases_of_an_unknown_target() {
    let d = "struct D { float h() { return 1.0; } };\n";
    assert_eq!(pin("", &[("b.slang", d)]).as_deref(), Some("a.slang:a.h"));
    assert_eq!(pin("", &[("b.slang", &format!("{d}extension U : D {{}}\n"))]), None);
}
