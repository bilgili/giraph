//! `proven-variable-reads`: the read sites of Python (design D3), the proof
//! of a module-level assignment (D2), and the read rule of the resolver
//! (D4) over the scope bindings of `python-proof-coverage`.
#![cfg(feature = "lang-python")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gg_extract::{FileFacts, ModuleView, QnCtx, Resolver, extract, linked_rows};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

struct View {
    files: BTreeMap<String, Arc<FileFacts>>,
    probes: BTreeSet<String>,
}

impl ModuleView for View {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.probes.insert(path.to_owned());
        self.files.get(path).cloned()
    }
    fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>> {
        self.probes.insert(path.to_owned());
        None
    }
}

fn resolver() -> &'static dyn Resolver {
    linked_rows()
        .into_iter()
        .find(|s| s.name == "python")
        .and_then(|s| s.resolver)
        .unwrap()
}

/// A read as `(name, scope QN, target "file:qn")`.
type Proof = (String, String, Option<String>);

/// Resolves `files[0]` over the tree `files`: each read, each call target,
/// and the probes other than the file itself.
fn resolve(files: &[(&str, &str)]) -> (Vec<Proof>, Vec<Option<String>>, BTreeSet<String>) {
    let tree: BTreeMap<String, Arc<FileFacts>> = files
        .iter()
        .map(|(p, s)| (p.to_string(), Arc::new(facts(p, s))))
        .collect();
    let f = tree[files[0].0].clone();
    let mut view = View {
        files: tree,
        probes: BTreeSet::new(),
    };
    let res = resolver().resolve(&f, &mut view);
    assert_eq!(res.reads.len(), f.reads.len(), "parallel vector");
    let reads = f
        .reads
        .iter()
        .zip(res.reads)
        .map(|(r, t)| {
            (
                r.name.clone(),
                r.scope_qn.clone(),
                t.map(|t| format!("{}:{}", t.key.file, t.key.qn)),
            )
        })
        .collect();
    let calls = res.calls.into_iter().map(|c| c.map(|c| c.key.qn)).collect();
    view.probes.remove(files[0].0);
    (reads, calls, view.probes)
}

/// The proven targets of the reads in `scope`.
fn proven(files: &[(&str, &str)], scope: &str) -> BTreeSet<String> {
    resolve(files)
        .0
        .into_iter()
        .filter(|(_, s, _)| s == scope)
        .filter_map(|(_, _, t)| t)
        .collect()
}

fn one(t: &str) -> BTreeSet<String> {
    BTreeSet::from([t.to_owned()])
}

const LIMIT: &str = "LIMIT = 2\n";

fn src(body: &str) -> String {
    format!("{LIMIT}{body}")
}

#[test]
fn read_in_a_comparison_and_as_an_operand() {
    let s = src("def a(n):\n    return n < LIMIT + 1\ndef b(f):\n    return (f + 1) % LIMIT\n");
    let files = [("r.py", s.as_str())];
    assert_eq!(proven(&files, "r.a"), one("r.py:r.LIMIT"));
    assert_eq!(proven(&files, "r.b"), one("r.py:r.LIMIT"));
}

#[test]
fn read_as_a_call_argument_keeps_its_usage() {
    let s = src("def c():\n    return make(LIMIT)\n");
    let files = [("r.py", s.as_str())];
    assert_eq!(proven(&files, "r.c"), one("r.py:r.LIMIT"));
    let f = facts("r.py", &s);
    assert!(
        f.usages
            .iter()
            .any(|u| u.ref_name == "LIMIT" && u.enclosing_func_qn == "r.c"),
        "{:?}",
        f.usages
    );
}

#[test]
fn read_as_a_default_argument() {
    let s = src("def d(n=LIMIT):\n    return n\n");
    assert_eq!(proven(&[("r.py", s.as_str())], "r.d"), one("r.py:r.LIMIT"));
}

#[test]
fn read_through_a_module_level_import() {
    let files = [
        ("d.py", "from c import LIMIT\ndef f():\n    return LIMIT\n"),
        ("c.py", LIMIT),
    ];
    assert_eq!(proven(&files, "d.f"), one("c.py:c.LIMIT"));
}

#[test]
fn read_through_a_function_scope_import() {
    let files = [
        ("d.py", "def f():\n    from c import LIMIT\n    return LIMIT\n"),
        ("c.py", LIMIT),
    ];
    assert_eq!(proven(&files, "d.f"), one("c.py:c.LIMIT"));
}

#[test]
fn read_through_module_dot_name() {
    let files = [("d.py", "import c\ndef f():\n    return c.LIMIT\n"), ("c.py", LIMIT)];
    assert_eq!(proven(&files, "d.f"), one("c.py:c.LIMIT"));
}

/// The probe rule (`python-proof-coverage` D5): a read adds no probe for a
/// path that no import statement names.
#[test]
fn a_read_adds_no_probe_for_an_unnamed_path() {
    let files = [(
        "d.py",
        "import numpy as np\ndef f(n):\n    return n * np.pi + np.linalg.norm\n",
    )];
    let (_, _, probes) = resolve(&files);
    let want: BTreeSet<String> = ["numpy.py", "numpy/__init__.py", "pyproject.toml"]
        .map(String::from)
        .into();
    assert_eq!(probes, want);
}

#[test]
fn a_local_of_the_same_name_gives_no_proof() {
    let s = src("def c():\n    LIMIT = 5\n    return LIMIT\n");
    assert!(proven(&[("r.py", s.as_str())], "r.c").is_empty());
}

#[test]
fn a_parameter_of_the_same_name_gives_no_proof() {
    let s = src("def p(LIMIT):\n    return LIMIT\n");
    assert!(proven(&[("r.py", s.as_str())], "r.p").is_empty());
}

/// Each binding form of a function scope stops the walk with no proof.
#[test]
fn binding_forms_stop_the_read() {
    let bodies = [
        "def f(xs):\n    for LIMIT in xs:\n        pass\n    return LIMIT\n",
        "def f():\n    with open('x') as LIMIT:\n        return LIMIT\n",
        "def f():\n    try:\n        pass\n    except OSError as LIMIT:\n        return LIMIT\n",
        "def f(v):\n    if (LIMIT := v):\n        return LIMIT\n",
        "def f(v):\n    match v:\n        case [LIMIT]:\n            return LIMIT\n",
        "def f():\n    del LIMIT\n    return LIMIT\n",
        "def f():\n    def LIMIT():\n        pass\n    return LIMIT\n",
        "def f():\n    import LIMIT\n    return LIMIT\n",
        "def f():\n    LIMIT += 1\n    return LIMIT\n",
        "def f(xs):\n    return (lambda LIMIT: LIMIT)(xs)\n",
        "def f(xs):\n    return [LIMIT for LIMIT in xs]\n",
        "def f():\n    global LIMIT\n    LIMIT = 3\n    return LIMIT\n",
    ];
    for body in bodies {
        let s = src(body);
        let files = [("r.py", s.as_str()), ("c.py", "x = 1\n")];
        assert!(proven(&files, "r.f").is_empty(), "{body}");
    }
    // An import of the same name gives the target of the import.
    let s = src("def f():\n    from c import x as LIMIT\n    return LIMIT\n");
    let files = [("r.py", s.as_str()), ("c.py", "x = 1\n")];
    assert_eq!(proven(&files, "r.f"), one("c.py:c.x"));
}

#[test]
fn a_global_statement_reads_the_module_name() {
    let s = src("def g():\n    global LIMIT\n    return LIMIT\n");
    assert_eq!(proven(&[("r.py", s.as_str())], "r.g"), one("r.py:r.LIMIT"));
}

#[test]
fn read_in_a_nested_function() {
    let s = src("def outer():\n    def inner():\n        return LIMIT\n    return inner\n");
    let files = [("r.py", s.as_str())];
    assert_eq!(proven(&files, "r.outer.inner"), one("r.py:r.LIMIT"));
    assert!(proven(&files, "r.outer").is_empty());
    // A binding of the outer function stops the walk.
    let s = src("def outer():\n    LIMIT = 1\n    def inner():\n        return LIMIT\n    return inner\n");
    assert!(proven(&[("r.py", s.as_str())], "r.outer.inner").is_empty());
}

#[test]
fn read_in_a_class_body() {
    let s = src("class K:\n    x = LIMIT\n");
    assert_eq!(proven(&[("r.py", s.as_str())], "r.K"), one("r.py:r.LIMIT"));
}

/// D4: the class scope comes first for a read in the class body; a method
/// does not see it.
#[test]
fn a_class_attribute_of_the_same_name() {
    let s = src("class K:\n    LIMIT = 5\n    x = LIMIT\n    def m(self):\n        return LIMIT\n");
    let files = [("r.py", s.as_str())];
    assert!(proven(&files, "r.K").is_empty());
    assert_eq!(proven(&files, "r.K.m"), one("r.py:r.LIMIT"));
}

/// A parameter default runs in the class body: a class binding of the name
/// gives no proof.
#[test]
fn a_method_default_sees_the_class_binding() {
    let s = src(
        "class K:\n    LIMIT = 5\n    def m(self, n=LIMIT):\n        return n\nclass J:\n    def m(self, n=LIMIT):\n        return n\n",
    );
    let files = [("r.py", s.as_str())];
    assert!(proven(&files, "r.K.m").is_empty());
    assert_eq!(proven(&files, "r.J.m"), one("r.py:r.LIMIT"));
}

/// D2: only a module-level assignment of one identifier proves its variable.
#[test]
fn only_one_identifier_assignment_proves() {
    for s in [
        "LIMIT: int\ndef f():\n    return LIMIT\n",
        "LIMIT, B = 1, 2\ndef f():\n    return LIMIT\n",
        "class K:\n    LIMIT = 5\ndef f():\n    return LIMIT\n",
    ] {
        assert!(proven(&[("r.py", s)], "r.f").is_empty(), "{s}");
    }
}

/// The hooks record no fact for a callee, a keyword-argument name, an
/// attribute member alone, a definition name, an assignment target, an
/// import name, an annotation, a `self` attribute, or a module-level read.
#[test]
fn positions_that_are_no_read() {
    let s = src(
        "import config\nx = LIMIT\ndef f(o, n: LIMIT) -> LIMIT:\n    LIMIT()\n    g(LIMIT=1)\n    o.LIMIT\n    config.LIMIT = 3\n    return n\nclass LIMIT2:\n    def m(self):\n        return self.LIMIT\n",
    );
    let f = facts("r.py", &s);
    assert!(!f.reads.iter().any(|r| r.name.ends_with("LIMIT")), "{:?}", f.reads);
}

#[test]
fn two_reads_give_one_fact() {
    let s = src("def f():\n    a = LIMIT\n    return LIMIT + a\n");
    let f = facts("r.py", &s);
    let n = f
        .reads
        .iter()
        .filter(|r| r.name == "LIMIT" && r.scope_qn == "r.f")
        .count();
    assert_eq!(n, 1, "{:?}", f.reads);
}

/// A call does not change: `run` keeps only callable targets for a call.
#[test]
fn a_call_of_a_variable_stays_unproven() {
    let s = src("def c():\n    return LIMIT()\n");
    let (_, calls, _) = resolve(&[("r.py", s.as_str())]);
    assert_eq!(calls, [None]);
}
