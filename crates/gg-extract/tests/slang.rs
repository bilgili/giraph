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
    assert_eq!(f.slang_modules, ["cam_utils", "a.b"]);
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
