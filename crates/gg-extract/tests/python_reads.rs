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

/// A read as `(name, reader QN, target "file:qn")`.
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
                r.reader_qn.clone(),
                t.map(|t| format!("{}:{}", t.key.file, t.key.qn)),
            )
        })
        .collect();
    let calls = res.calls.into_iter().map(|c| c.map(|c| c.key.qn)).collect();
    view.probes.remove(files[0].0);
    (reads, calls, view.probes)
}

/// The proven targets of the reads of the reader `reader`.
fn proven(files: &[(&str, &str)], reader: &str) -> BTreeSet<String> {
    resolve(files)
        .0
        .into_iter()
        .filter(|(_, s, _)| s == reader)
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
        .filter(|r| r.name == "LIMIT" && r.reader_qn == "r.f")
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

/// Design D3: a header read (a parameter default, a decorator, a class
/// base) runs in the scope around the definition, so the body bindings of
/// the definition do not hide the module name (review W2 to W5).
#[test]
fn header_reads_use_the_enclosing_scope() {
    let c = ("c.py", "LIMIT = 10\nCX = 11\nX = 12\n");
    let q = "LIMIT = 1\nX = 2\n";
    let case = |body: &str, reader: &str| {
        let s = format!("{q}{body}");
        proven(&[("q.py", s.as_str()), c], reader)
    };
    // W2: the default reads `q.LIMIT`, not the import of the body.
    assert_eq!(
        case("def f(n=LIMIT):\n    from c import LIMIT\n    return n\n", "q.f"),
        one("q.py:q.LIMIT")
    );
    // W3: no module `CX`, so no proof.
    assert!(case("def f(n=CX):\n    from c import CX\n    return n\n", "q.f").is_empty());
    // W4: a method default reads in the class body, then the module.
    assert_eq!(
        case(
            "class K:\n    def m(self, n=X):\n        from c import X\n        return n\n",
            "q.K.m"
        ),
        one("q.py:q.X")
    );
    // W5: a class base reads outside the class body.
    assert!(case("class KB(CX):\n    from c import CX\n", "q.KB").is_empty());
    // A parameter of the same name does not hide its own default.
    assert_eq!(
        case("def f(LIMIT=LIMIT):\n    return LIMIT\n", "q.f"),
        one("q.py:q.LIMIT")
    );
    // A decorator reads outside the definition; the reader is the definition.
    assert_eq!(
        case(
            "def deco(x):\n    return x\n@deco(LIMIT)\ndef g():\n    LIMIT = 3\n",
            "q.g"
        ),
        one("q.py:q.LIMIT")
    );
    // A decorator of a method sees the class binding: no proof.
    assert!(
        case(
            "class D:\n    LIMIT = 5\n    @staticmethod\n    @deco(LIMIT)\n    def m():\n        pass\n",
            "q.D.m"
        )
        .is_empty()
    );
}

/// Review W1: a lambda inside a comprehension sees the comprehension targets.
#[test]
fn a_lambda_in_a_comprehension_sees_its_targets() {
    let s = src(
        "def f():\n    return [lambda: LIMIT for LIMIT in range(3)]\ndef g():\n    return list(lambda: LIMIT for LIMIT in range(3))\n",
    );
    let files = [("r.py", s.as_str())];
    assert!(proven(&files, "r.f").is_empty());
    assert!(proven(&files, "r.g").is_empty());
}

/// The same search for calls: `[lambda: h() for h in hs]` calls no
/// module-level `h`.
#[test]
fn a_call_in_a_lambda_in_a_comprehension_stays_unproven() {
    let s = "def h():\n    pass\ndef f(hs):\n    return [lambda: h() for h in hs]\ndef g():\n    return h()\n";
    let (_, calls, _) = resolve(&[("r.py", s)]);
    assert_eq!(calls, [None, Some("r.h".to_owned())]);
}

/// A `del` target is no read, also in a list, tuple, or parenthesized
/// list of targets, and as an attribute. A subscript target reads its value.
#[test]
fn a_del_target_is_no_read() {
    let f = facts(
        "r.py",
        "def f():\n    del X\ndef g():\n    del A, B\ndef h():\n    del (A, B)\n    del [A, (B, C)]\n    del X.y\n",
    );
    assert!(f.reads.is_empty(), "{:?}", f.reads);
    let f = facts("r.py", "def k():\n    del Z[0]\n    del (W[0], V)\n");
    let names: Vec<&str> = f.reads.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["W", "Z"], "{:?}", f.reads);
}

/// Branch review m2: a class scope is visible only to code directly in the
/// class body. A lambda, or a comprehension except its first iterable,
/// reads the module name.
#[test]
fn a_lambda_or_comprehension_in_a_class_body_skips_the_class() {
    let body = |stmt: &str| format!("V = 0\nclass C:\n    from m import V\n    {stmt}\n");
    let m = ("m.py", "V = 1\n");
    for (stmt, want) in [
        ("f = lambda: V", "r.py:r.V"),
        ("g = [V for _ in range(2)]", "r.py:r.V"),
        ("h = [x for x in V]", "m.py:m.V"),
        ("k = V", "m.py:m.V"),
    ] {
        let s = body(stmt);
        assert_eq!(proven(&[("r.py", s.as_str()), m], "r.C"), one(want), "{stmt}");
    }
}

/// Re-check B2: a lambda default in a class body reads the class binding,
/// so it gives no edge to the module variable.
#[test]
fn a_lambda_default_in_a_class_body_reads_the_class() {
    let s = src("class C:\n    LIMIT = 1\n    f = lambda a=LIMIT: a\n");
    assert!(proven(&[("r.py", s.as_str())], "r.C").is_empty());
}

/// Re-check m1: a class binding after the read is not run yet.
#[test]
fn a_class_binding_after_the_read_is_the_module_name() {
    let s = src("class E:\n    z = LIMIT\n    LIMIT = 3\n");
    assert_eq!(proven(&[("r.py", s.as_str())], "r.E"), one("r.py:r.LIMIT"));
}

/// Re-check N1, N2: a class binding over several lines starts after its
/// statement; a conditional class import proves nothing.
#[test]
fn class_binding_lines_and_conditions() {
    let s = src("class E:\n    LIMIT = (\n        LIMIT + 1\n    )\n");
    assert_eq!(proven(&[("r.py", s.as_str())], "r.E"), one("r.py:r.LIMIT"));
    let c = ("c.py", "LIMIT = 10\n");
    let s = src("class K:\n    if X:\n        from c import LIMIT\n    z = LIMIT\n");
    assert!(proven(&[("r.py", s.as_str()), c], "r.K").is_empty());
    let s = src("class K:\n    from c import LIMIT\n    z = LIMIT\n");
    assert_eq!(proven(&[("r.py", s.as_str()), c], "r.K"), one("c.py:c.LIMIT"));
}

/// Re-check m2: a walrus in a default, a lambda default, a decorator, or a
/// class base binds the enclosing function.
#[test]
fn a_walrus_in_a_header_binds_the_enclosing_function() {
    for body in [
        "def f():\n    def g(a=(LIMIT := 1)):\n        pass\n    return LIMIT\n",
        "def f():\n    k = lambda b=(LIMIT := 2): b\n    return LIMIT\n",
        "def f():\n    @deco(LIMIT := 3)\n    def g():\n        pass\n    return LIMIT\n",
        "def f():\n    class K(base(LIMIT := 4)):\n        pass\n    return LIMIT\n",
    ] {
        let s = src(body);
        assert!(proven(&[("r.py", s.as_str())], "r.f").is_empty(), "{body}");
    }
}

/// The first iterable of a comprehension runs in the enclosing scope, so a
/// target of the same name does not hide it.
#[test]
fn the_first_iterable_is_no_comprehension_read() {
    let s = src("def f():\n    return [LIMIT for LIMIT in LIMIT]\n");
    assert_eq!(proven(&[("r.py", s.as_str())], "r.f"), one("r.py:r.LIMIT"));
}

/// Branch review M3: the read and call hooks cost O(1) for each node, so a
/// deep expression extracts in linear time. A walk that scans the ancestors
/// for each identifier takes minutes in a debug build here.
/// ponytail: wall-clock bound calibrated in a debug build; raise it if CI
/// machines are slower.
#[test]
fn a_deep_expression_extracts_in_linear_time() {
    let n = 20_000;
    let mut s = String::from("X0 = 1\ndef f(o):\n    return 0");
    for i in 0..n {
        s.push_str(&format!(" + X{}", i % 7));
    }
    s.push_str("\ndef g(o):\n    return ");
    let calls = 2_000;
    for _ in 0..calls {
        s.push_str("o.m(");
    }
    s.push('0');
    for _ in 0..calls {
        s.push(')');
    }
    s.push('\n');
    let t = std::time::Instant::now();
    let f = facts("deep.py", &s);
    let took = t.elapsed();
    assert_eq!(f.reads.iter().filter(|r| r.reader_qn == "deep.f").count(), 7);
    assert_eq!(f.calls.len(), calls);
    assert!(took < std::time::Duration::from_secs(5), "took {took:?}");
}
