//! `python-proof-coverage`: class and decorated bindings (design D1), the
//! receiver rule for `self` and `cls` (D2), the function-scope bindings
//! (D3), the scoped imports (D4), and the probes of a call site (D5).
#![cfg(feature = "lang-python")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gg_extract::{Call, FileFacts, ModuleView, QnCtx, Resolver, extract, linked_rows};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

/// A view over in-memory files that records every probe.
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

/// A call as `(callee, enclosing QN, target QN)`.
type Proof = (String, String, Option<String>);

/// Resolves `files[0]` over the tree `files`: each call, and the probes
/// other than the file itself.
fn resolve(files: &[(&str, &str)]) -> (Vec<Proof>, BTreeSet<String>) {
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
    let calls = f
        .calls
        .iter()
        .zip(res.calls)
        .map(|(c, r)| (c.callee_name.clone(), c.enclosing_func_qn.clone(), r.map(|r| r.key.qn)))
        .collect();
    view.probes.remove(files[0].0);
    (calls, view.probes)
}

/// The target of the first call `callee` from `encl` in `files[0]`.
fn target(files: &[(&str, &str)], encl: &str, callee: &str) -> Option<String> {
    let (calls, _) = resolve(files);
    calls
        .iter()
        .find(|(c, e, _)| c == callee && e == encl)
        .unwrap_or_else(|| panic!("no call {callee} in {encl}: {calls:?}"))
        .2
        .clone()
}

fn some(qn: &str) -> Option<String> {
    Some(qn.to_owned())
}

// ---- D1: class and decorated bindings ----

#[test]
fn class_with_a_base_and_an_attribute() {
    let files = [
        ("a.py", "from b import W\ndef run():\n    W()\n"),
        ("b.py", "class Base:\n    pass\nclass W(Base):\n    n = 1\n"),
    ];
    assert_eq!(target(&files, "a.run", "W"), some("b.W"));
}

#[test]
fn decorated_class() {
    let files = [(
        "b.py",
        "from dataclasses import dataclass\n@dataclass\nclass Plan:\n    n: int = 0\ndef make():\n    return Plan(n=1)\n",
    )];
    assert_eq!(target(&files, "b.make", "Plan"), some("b.Plan"));
}

#[test]
fn decorated_function() {
    let files = [(
        "b.py",
        "import functools\n@functools.lru_cache\ndef f():\n    pass\ndef g():\n    f()\n",
    )];
    assert_eq!(target(&files, "b.g", "f"), some("b.f"));
}

#[test]
fn call_through_the_class_name() {
    let files = [
        ("a.py", "from b import W\ndef run():\n    W.make()\n"),
        (
            "b.py",
            "class W:\n    @classmethod\n    def make(cls):\n        return cls()\n",
        ),
    ];
    assert_eq!(target(&files, "a.run", "W.make"), some("b.W.make"));
}

// ---- D2: receiver calls inside a class ----

#[test]
fn self_and_cls_in_the_same_class() {
    let files = [(
        "m.py",
        "class W:\n    def grow(self):\n        self.bump()\n    def bump(self):\n        pass\n    @classmethod\n    def make(cls):\n        cls.bump()\n",
    )];
    assert_eq!(target(&files, "m.W.grow", "self.bump"), some("m.W.bump"));
    assert_eq!(target(&files, "m.W.make", "cls.bump"), some("m.W.bump"));
    let f = facts(files[0].0, files[0].1);
    assert!(
        f.calls.iter().all(|c| c.self_class_qn.as_deref() == Some("m.W")),
        "{:?}",
        f.calls
    );
}

#[test]
fn self_in_a_proven_base() {
    let files = [
        (
            "a.py",
            "from b import B\nclass D(B):\n    def run(self):\n        self.m()\n",
        ),
        ("b.py", "class B:\n    def m(self):\n        pass\n"),
    ];
    assert_eq!(target(&files, "a.D.run", "self.m"), some("b.B.m"));
}

#[test]
fn self_with_an_unproven_base() {
    let files = [(
        "a.py",
        "import lib\nclass D(lib.Base):\n    def run(self):\n        self.m()\n",
    )];
    assert_eq!(target(&files, "a.D.run", "self.m"), None);
}

#[test]
fn self_with_two_candidate_bases() {
    let two = [(
        "a.py",
        "class A:\n    def m(self):\n        pass\nclass B:\n    def m(self):\n        pass\nclass D(A, B):\n    def run(self):\n        self.m()\n",
    )];
    assert_eq!(target(&two, "a.D.run", "self.m"), None);
    // A diamond gives one distinct key.
    let diamond = [(
        "a.py",
        "class A:\n    def m(self):\n        pass\nclass B(A):\n    pass\nclass C(A):\n    pass\nclass D(B, C):\n    def run(self):\n        self.m()\n",
    )];
    assert_eq!(target(&diamond, "a.D.run", "self.m"), some("a.A.m"));
}

#[test]
fn assignment_in_a_class_between() {
    let files = [(
        "a.py",
        "def helper():\n    pass\nclass A:\n    def m(self):\n        pass\nclass B(A):\n    m = staticmethod(helper)\nclass C(B):\n    def run(self):\n        self.m()\n",
    )];
    assert_eq!(target(&files, "a.C.run", "self.m"), None);
}

#[test]
fn self_in_a_function_nested_in_a_method() {
    let files = [(
        "m.py",
        "class W:\n    def grow(self):\n        def inner():\n            self.bump()\n        inner()\n    def bump(self):\n        pass\n",
    )];
    assert_eq!(target(&files, "m.W.grow.inner", "self.bump"), some("m.W.bump"));
    assert_eq!(target(&files, "m.W.grow", "inner"), some("m.W.grow.inner"));
}

/// W1: in a static method `self` is a plain argument.
#[test]
fn self_in_a_staticmethod_is_an_argument() {
    let files = [(
        "m.py",
        "class Plain:\n    @staticmethod\n    def st(self):\n        self.m()\n    def m(self):\n        pass\n",
    )];
    assert_eq!(target(&files, "m.Plain.st", "self.m"), None);
}

/// W2: a nested function that binds the name rebinds it.
#[test]
fn nested_function_rebinds_self() {
    let files = [(
        "m.py",
        "class Plain:\n    def outer(self):\n        def helper(self):\n            self.m()\n        def other():\n            self = 1\n            self.m()\n        helper(self)\n    def m(self):\n        pass\n",
    )];
    assert_eq!(target(&files, "m.Plain.outer.helper", "self.m"), None);
    assert_eq!(target(&files, "m.Plain.outer.other", "self.m"), None);
}

/// W3: an assignment of the first parameter is a second binding.
#[test]
fn reassigned_self() {
    let files = [(
        "m.py",
        "class Cls:\n    def r(self, other):\n        self = other\n        self.build()\n    def build(self):\n        pass\n",
    )];
    assert_eq!(target(&files, "m.Cls.r", "self.build"), None);
}

/// The receiver is the first parameter, whatever its name; another
/// parameter is no receiver.
#[test]
fn renamed_first_parameter() {
    let files = [(
        "m.py",
        "class W:\n    def m(this, self):\n        this.n()\n        self.n()\n    def n(this):\n        pass\n",
    )];
    assert_eq!(target(&files, "m.W.m", "this.n"), some("m.W.n"));
    assert_eq!(target(&files, "m.W.m", "self.n"), None);
}

/// A property getter and setter share one QN; each `def` still binds its
/// first parameter once (skinny `PlaybackClock.normalized`).
#[test]
fn property_setter_keeps_self() {
    let files = [(
        "m.py",
        "class C:\n    @property\n    def v(self):\n        return 1\n    @v.setter\n    def v(self, t):\n        self.set_v(t)\n    def set_v(self, t):\n        pass\n",
    )];
    assert_eq!(target(&files, "m.C.v", "self.set_v"), some("m.C.set_v"));
}

/// P1: the base walk visits each class once. A lattice of two classes per
/// level, 16 levels deep, over one root that defines `m`.
#[test]
fn base_lattice_is_linear() {
    let mut src = String::from("class Root:\n    def m(self):\n        pass\n");
    src.push_str("class L15a(Root):\n    pass\nclass L15b(Root):\n    pass\n");
    for k in (0..15).rev() {
        let n = k + 1;
        src.push_str(&format!(
            "class L{k}a(L{n}a, L{n}b):\n    pass\nclass L{k}b(L{n}a, L{n}b):\n    pass\n"
        ));
    }
    src.push_str("class Top(L0a, L0b):\n    def run(self):\n        self.m()\n");
    for i in 0..20 {
        src.push_str(&format!("        self.missing{i}()\n"));
    }
    let start = std::time::Instant::now();
    let files = [("m.py", src.as_str())];
    let (calls, _) = resolve(&files);
    // Top is at distance 17 from Root: past `MAX_DEPTH` (16), no proof.
    assert!(calls.iter().all(|c| c.2.is_none()), "{calls:?}");
    let within = src.replace("class Top(L0a, L0b)", "class Top(L1a, L1b)");
    let files = [("m.py", within.as_str())];
    let (calls, _) = resolve(&files);
    assert_eq!(calls[0], ("self.m".into(), "m.Top.run".into(), some("m.Root.m")));
    assert!(calls[1..].iter().all(|c| c.2.is_none()), "{calls:?}");
    assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
}

#[test]
fn self_outside_a_method_has_no_class() {
    let f = facts(
        "m.py",
        "class W:\n    x = self.m()\n    f = lambda self: self.m()\ndef g(self):\n    self.m()\n    self.a.m()\n",
    );
    assert!(f.calls.iter().all(|c| c.self_class_qn.is_none()), "{:?}", f.calls);
}

// ---- D3: function-scope bindings ----

#[test]
fn import_inside_a_function() {
    let files = [
        ("a.py", "def run():\n    from b import f\n    f()\n"),
        ("b.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.run", "f"), some("b.f"));
    let f = facts(files[0].0, files[0].1);
    assert!(f.imports.is_empty());
    let scoped: Vec<(&str, &str)> = f
        .scoped_imports
        .iter()
        .map(|i| (i.local_name.as_str(), i.module_path.as_str()))
        .collect();
    assert_eq!(scoped, [("f", "b.f")]);
}

#[test]
fn alias_inside_a_function() {
    let files = [
        (
            "a.py",
            "def run():\n    from b import f as g\n    g()\ndef run2():\n    import b as bb\n    bb.f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.run", "g"), some("b.f"));
    assert_eq!(target(&files, "a.run2", "bb.f"), some("b.f"));
}

#[test]
fn two_imports_of_one_name() {
    let files = [
        (
            "a.py",
            "def run(c):\n    if c:\n        from b import f\n    else:\n        from c import f\n    f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
        ("c.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.run", "f"), None);
}

#[test]
fn assignment_in_the_function() {
    let files = [
        (
            "a.py",
            "from b import f\ndef shadow(flag):\n    f = None\n    return f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.shadow", "f"), None);
}

/// Every binding form of D3 hides the module binding of `f`.
#[test]
fn each_binding_form_hides_the_module_name() {
    let forms = [
        "def run(f):\n    g(f())\n",
        "def run(*f):\n    f()\n",
        "def run(**f):\n    f()\n",
        "def run(x: int, f: int = 1):\n    f()\n",
        "def run():\n    f += 1\n    f()\n",
        "def run():\n    a, *f = x\n    f()\n",
        "def run():\n    f: int\n    f()\n",
        "def run():\n    for f in xs:\n        f()\n",
        "def run():\n    with o as f:\n        f()\n",
        "def run():\n    try:\n        pass\n    except E as f:\n        f()\n",
        "def run():\n    if (f := g()):\n        f()\n",
        "def run():\n    [f := 1 for x in xs]\n    f()\n",
        "def run(v):\n    match v:\n        case [f]:\n            f()\n",
        "def run(v):\n    match v:\n        case P(x=f):\n            f()\n",
        "def run():\n    del f\n    f()\n",
        "def run[f]():\n    f()\n",
        "def run():\n    import f\n    f()\n",
        // W8: a `global` name that the scope also assigns is a binding.
        "def run():\n    global f\n    f = g\n    f()\n",
        // W7: a comprehension target is the callee of the comprehension.
        "def run(fs):\n    return [f() for f in fs]\n",
        "def run(fs):\n    return list(f() for f in fs)\n",
        "def run(fs):\n    return {f: f() for f in fs}\n",
        "def run(fs):\n    return {f() for f in fs}\n",
    ];
    for src in forms {
        let a = format!("from b import f\n{src}");
        let files = [("a.py", a.as_str()), ("b.py", "def f():\n    pass\n")];
        let (calls, _) = resolve(&files);
        let fs: Vec<_> = calls.iter().filter(|c| c.1 == "a.run" && c.0 == "f").collect();
        assert!(!fs.is_empty(), "{src}: {calls:?}");
        assert!(fs.iter().all(|c| c.2.is_none()), "{src}: {calls:?}");
    }
    // A comprehension variable outside its comprehension, a lambda
    // parameter, a `global` name that the scope only reads, and a call in a
    // comprehension whose head is no target are no bindings of the function.
    let free = [
        "def run():\n    [f for f in xs]\n    f()\n",
        "def run():\n    g = lambda f: f\n    f()\n",
        "def run():\n    global f\n    f()\n",
        "def run(xs):\n    return [f(x) for x in xs]\n",
    ];
    for src in free {
        let a = format!("from b import f\n{src}");
        let files = [("a.py", a.as_str()), ("b.py", "def f():\n    pass\n")];
        assert_eq!(target(&files, "a.run", "f"), some("b.f"), "{src}");
    }
}

// ---- one scope owner for every site (branch review M1, m1, m2) ----

/// A parameter default runs in the scope around the `def`: the nested
/// `helper` of the body is no binding of the default.
#[test]
fn header_call_uses_the_enclosing_scope() {
    let s = "LIMIT = 1\ndef helper():\n    return 1\ndef g(a=helper(), b=LIMIT):\n    LIMIT = 3\n    def helper():\n        return 2\n    return a\n";
    assert_eq!(target(&[("r.py", s)], "r.g", "helper"), some("r.helper"));
}

/// A call directly in a class body sees the class scope first. The source
/// of the edge stays the enclosing function, here the module.
#[test]
fn class_body_call_sees_the_class_scope() {
    let s = "def f():\n    return 1\nclass C:\n    def f():\n        return 2\n    y = f()\n";
    assert_eq!(target(&[("r.py", s)], "r", "f"), some("r.C.f"));
    let s = "def f():\n    return 1\ndef outer():\n    class K:\n        def f():\n            return 2\n        y = f()\n    return K\n";
    assert_eq!(target(&[("r.py", s)], "r.outer", "f"), some("r.outer.K.f"));
}

/// A lambda, or a comprehension except its first iterable, does not see
/// the class scope.
#[test]
fn class_scope_ends_at_a_lambda_and_a_comprehension() {
    let a = "def f():\n    return 0\nclass C:\n    from m import f\n    a = f()\n    g = lambda: f()\n    h = [f() for _ in range(2)]\n    i = [x for x in f()]\n";
    let files = [("r.py", a), ("m.py", "def f():\n    return 1\n")];
    let (calls, _) = resolve(&files);
    let fs: Vec<Option<String>> = calls.into_iter().filter(|c| c.0 == "f").map(|c| c.2).collect();
    assert_eq!(fs, [some("m.f"), some("r.f"), some("r.f"), some("m.f")]);
}

/// A property getter and its setter share one QN but are two scopes: the
/// nested `helper` of the getter is no binding of the setter.
#[test]
fn getter_and_setter_scopes_stay_apart() {
    let s = "def helper():\n    return 0\nclass C:\n    @property\n    def x(self):\n        def helper():\n            return 1\n        return helper()\n    @x.setter\n    def x(self, v):\n        return helper()\n";
    let (calls, _) = resolve(&[("r.py", s)]);
    let hs: Vec<Option<String>> = calls
        .into_iter()
        .filter(|c| c.0 == "helper" && c.1 == "r.C.x")
        .map(|c| c.2)
        .collect();
    assert_eq!(hs, [some("r.C.x.helper"), some("r.helper")]);
}

/// The proven bases of `files[0]` as `(class QN, base, target QN)`.
fn bases(files: &[(&str, &str)]) -> Vec<(String, String, Option<String>)> {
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
    f.defs
        .iter()
        .zip(res.bases)
        .flat_map(|(d, bs)| {
            d.bases
                .iter()
                .zip(bs)
                .map(|(b, r)| (d.qn.clone(), b.clone(), r.map(|r| r.key.qn)))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Re-check B1: a base of a class in a class body runs in that class body,
/// so a sibling class is the base, and the receiver rule follows it.
#[test]
fn a_base_in_a_class_body_sees_the_class_scope() {
    let s = "class Base:\n    def m(self):\n        pass\nclass Outer:\n    class Base:\n        def m(self):\n            pass\n    class D(Base):\n        def run(self):\n            self.m()\n";
    let files = [("r.py", s)];
    assert_eq!(
        bases(&files),
        [("r.Outer.D".to_owned(), "Base".to_owned(), some("r.Outer.Base"))]
    );
    assert_eq!(target(&files, "r.Outer.D.run", "self.m"), some("r.Outer.Base.m"));
    // A decorated class has the same header site.
    let s = "class Base:\n    pass\nclass Outer:\n    class Base:\n        pass\n    @deco\n    class D(Base):\n        pass\n";
    assert_eq!(
        bases(&[("r.py", s)]),
        [("r.Outer.D".to_owned(), "Base".to_owned(), some("r.Outer.Base"))]
    );
}

/// Re-check B2: a lambda default runs in the context around the lambda, so
/// in a class body it sees the class scope; the lambda body does not.
#[test]
fn a_lambda_default_in_a_class_body_sees_the_class_scope() {
    let s = "def k():\n    return 0\nclass C:\n    def k():\n        return 1\n    f = lambda b=k(): k()\n";
    let (calls, _) = resolve(&[("r.py", s)]);
    let ks: Vec<Option<String>> = calls.into_iter().filter(|c| c.0 == "k").map(|c| c.2).collect();
    assert_eq!(ks, [some("r.C.k"), some("r.k")]);
}

/// Re-check m1: a class body reads a class binding only after the binding
/// runs. Before it, Python reads the module (`LOAD_NAME`), also for a class
/// in a function.
#[test]
fn a_class_binding_after_the_site_is_the_module_name() {
    let s = "def q():\n    return 1\nclass E:\n    y = q()\n    def q():\n        pass\n    z = q()\n";
    let (calls, _) = resolve(&[("r.py", s)]);
    let qs: Vec<Option<String>> = calls.into_iter().filter(|c| c.0 == "q").map(|c| c.2).collect();
    assert_eq!(qs, [some("r.q"), some("r.E.q")]);
    let s = "def q():\n    return 1\ndef f():\n    def q():\n        return 2\n    class E:\n        y = q()\n        def q():\n            pass\n    return E\n";
    assert_eq!(target(&[("r.py", s)], "r.f", "q"), some("r.q"));
}

/// Re-check N1: a `def`, a `class`, or an assignment binds its name after
/// its header or its value runs, also over several lines. A site in the
/// header reads the module; a site after the statement reads the class.
#[test]
fn a_binding_starts_after_its_statement() {
    let s = "def r():\n    pass\nclass H:\n    def r(self,\n          a=r()):\n        pass\n    y = r()\n";
    let (calls, _) = resolve(&[("r.py", s)]);
    let rs: Vec<Option<String>> = calls.into_iter().filter(|c| c.0 == "r").map(|c| c.2).collect();
    assert_eq!(rs, [some("r.r"), some("r.H.r")]);
    let s = "def mk():\n    return type\nclass O:\n    class mk(\n            metaclass=mk()):\n        pass\n";
    assert_eq!(target(&[("r.py", s)], "r", "mk"), some("r.mk"));
    let s = "class B:\n    pass\nclass A:\n    class B(\n            B):\n        pass\n";
    assert_eq!(
        bases(&[("r.py", s)]),
        [("r.A.B".to_owned(), "B".to_owned(), some("r.B"))]
    );
    let s = "def q():\n    pass\nclass C:\n    q = (\n        q()\n    )\n";
    assert_eq!(target(&[("r.py", s)], "r", "q"), some("r.q"));
    // The binding takes effect on the line of the site: no proof.
    let s = "def q():\n    pass\nclass C:\n    q = (\n        q())\n";
    assert_eq!(target(&[("r.py", s)], "r", "q"), None);
}

/// Re-check N2: a binding under an `if`, a loop, a `match`, or a `with` of
/// a class body may not run, and the class body falls back to the module,
/// so it proves nothing for the class body. A `try` binding still counts;
/// a function scope does not change.
#[test]
fn a_conditional_class_binding_proves_nothing() {
    let m = ("m.py", "def t():\n    pass\n");
    let calls_of = |s: &str| {
        let (calls, _) = resolve(&[("r.py", s), m]);
        calls
            .into_iter()
            .filter(|c| c.0 == "t" || c.0 == "q")
            .map(|c| c.2)
            .collect::<Vec<_>>()
    };
    let head = "X = True\ndef t():\n    pass\n";
    assert_eq!(
        calls_of(&format!(
            "{head}class K:\n    if not X:\n        from m import t\n    b = t()\n"
        )),
        [None]
    );
    assert_eq!(
        calls_of(&format!(
            "{head}class K:\n    with o:\n        from m import t\n    b = t()\n"
        )),
        [None]
    );
    assert_eq!(
        calls_of(
            "def q():\n    pass\nclass C:\n    for i in range(2):\n        if i:\n            q()\n        def q():\n            pass\n"
        ),
        [None]
    );
    assert_eq!(
        calls_of(&format!(
            "{head}class K:\n    try:\n        from m import t\n    except ImportError:\n        pass\n    c = t()\n"
        )),
        [some("m.t")]
    );
    // A binding that only an except clause makes is conditional.
    assert_eq!(
        calls_of(&format!(
            "{head}class K:\n    try:\n        pass\n    except ImportError:\n        from m import t\n    b = t()\n"
        )),
        [None]
    );
    assert_eq!(
        calls_of(&format!(
            "{head}def f():\n    if not X:\n        from m import t\n    return t()\n"
        )),
        [some("m.t")]
    );
}

/// Re-check m3: a class and a function with one QN are two scopes; the
/// class scope is no scope of its methods.
#[test]
fn a_class_and_a_function_of_one_qn_stay_apart() {
    let s = "import os\nif os.name:\n    class X:\n        def helper(self):\n            pass\n        def m(self):\n            helper()\nelse:\n    def X():\n        pass\ndef helper():\n    pass\n";
    assert_eq!(target(&[("r.py", s)], "r.X.m", "helper"), some("r.helper"));
}

/// Re-check m4: a parameter does not bind a call in its own default.
#[test]
fn a_parameter_does_not_hide_a_call_in_its_own_default() {
    let s = "def helper():\n    pass\ndef g(helper, a=helper()):\n    return helper()\n";
    let (calls, _) = resolve(&[("r.py", s)]);
    let hs: Vec<Option<String>> = calls.into_iter().filter(|c| c.0 == "helper").map(|c| c.2).collect();
    assert_eq!(hs, [some("r.helper"), None]);
}

#[test]
fn import_in_an_inner_function() {
    let files = [
        (
            "a.py",
            "def outer():\n    def f():\n        pass\n    def g():\n        from b import f\n        f()\n    f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.outer.g", "f"), some("b.f"));
    assert_eq!(target(&files, "a.outer", "f"), some("a.outer.f"));
}

#[test]
fn nonlocal_name_is_the_outer_binding() {
    let files = [
        (
            "a.py",
            "def outer():\n    from b import f\n    def inner():\n        nonlocal f\n        f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.outer.inner", "f"), some("b.f"));
}

#[test]
fn function_import_differs_from_the_module_import() {
    let files = [
        (
            "a.py",
            "from impl import f\ndef run():\n    from b import f\n    f()\ndef other():\n    f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
        ("impl.py", "def f():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.run", "f"), some("b.f"));
    assert_eq!(target(&files, "a.other", "f"), some("impl.f"));
}

#[test]
fn import_in_a_class_body_inside_a_function() {
    let files = [
        (
            "a.py",
            "def outer():\n    class C:\n        from b import f\n        def m(self):\n            f()\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ];
    // A method does not see the class scope.
    assert_eq!(target(&files, "a.outer.C.m", "f"), None);
    let f = facts(files[0].0, files[0].1);
    assert_eq!(f.scoped_imports.len(), 1);
}

#[test]
fn imports_of_compound_statements_are_scoped() {
    let f = facts(
        "a.py",
        "import os\ntry:\n    import ujson as json\nexcept ImportError:\n    import json\nif TYPE_CHECKING:\n    from t import T\n    if x:\n        from u import U\n",
    );
    let top: Vec<&str> = f.imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(top, ["os", "t.T"]);
    let scoped: Vec<&str> = f.scoped_imports.iter().map(|i| i.module_path.as_str()).collect();
    assert_eq!(scoped, ["ujson", "json", "u.U"]);
}

// ---- D5: the probes of a call site ----

const PKG_SUB: (&str, &str) = ("pkg/sub.py", "def g():\n    pass\ndef h():\n    pass\n");

#[test]
fn submodule_that_an_import_of_the_file_names() {
    let files = [
        ("a.py", "import pkg.sub\ndef run():\n    pkg.sub.g()\n"),
        ("pkg/__init__.py", ""),
        PKG_SUB,
    ];
    assert_eq!(target(&files, "a.run", "pkg.sub.g"), some("pkg.sub.g"));
}

#[test]
fn submodule_that_the_package_imports() {
    let files = [
        ("a.py", "import pkg\ndef run():\n    pkg.sub.h()\n"),
        ("pkg/__init__.py", "from .sub import h\n"),
        PKG_SUB,
    ];
    assert_eq!(target(&files, "a.run", "pkg.sub.h"), some("pkg.sub.h"));
}

#[test]
fn submodule_that_no_import_names() {
    let files = [
        ("a.py", "import pkg\ndef run():\n    pkg.sub.g()\n"),
        ("pkg/__init__.py", ""),
        PKG_SUB,
    ];
    let (calls, probes) = resolve(&files);
    assert_eq!(calls, [("pkg.sub.g".into(), "a.run".into(), None)]);
    assert!(!probes.iter().any(|p| p.starts_with("pkg/sub")), "{probes:?}");
}

#[test]
fn package_that_imports_its_own_submodule() {
    let files = [
        ("a.py", "from pkg import sub\ndef run():\n    sub.g()\n"),
        ("pkg/__init__.py", "from . import sub\n"),
        PKG_SUB,
    ];
    assert_eq!(target(&files, "a.run", "sub.g"), some("pkg.sub.g"));
}

#[test]
fn method_call_on_a_call_result() {
    let files = [
        ("a.py", "from util import update\ndef run(d):\n    d.items().update()\n"),
        ("util.py", "def update():\n    pass\n"),
    ];
    assert_eq!(target(&files, "a.run", "update"), None);
}

#[test]
fn call_chain_on_an_external_module() {
    let files = [(
        "a.py",
        "import numpy as np\ndef run(n):\n    return np.array(n, dtype=np.float32).copy()\n",
    )];
    let (calls, probes) = resolve(&files);
    assert!(calls.iter().all(|c| c.2.is_none()), "{calls:?}");
    let want: BTreeSet<String> = ["numpy/__init__.py", "numpy.py", "pyproject.toml"]
        .map(String::from)
        .into();
    assert_eq!(probes, want);
}

/// D5 rule 1: a callee that holds call text gives no proof and no probe.
#[test]
fn callee_with_call_text_gives_no_probe() {
    let mut f = facts("a.py", "import numpy as np\n");
    f.calls.push(Call {
        callee_name: "np.array(n, dtype=np.float32).copy".into(),
        enclosing_func_qn: "a".into(),
        is_method: true,
        callee_is_locally_bound: false,
        receiver_is_self_attribute: false,
        receiver_is_expression: false,
        self_class_qn: None,
        scope_qn: "a".into(),
        scope_line: 0,
        class_first: false,
        site_line: 0,
        local_def_qn: None,
    });
    let mut view = View {
        files: BTreeMap::new(),
        probes: BTreeSet::new(),
    };
    let res = resolver().resolve(&f, &mut view);
    assert_eq!(res.calls, [None]);
    assert!(view.probes.iter().all(|p| !p.contains(['(', ' '])), "{:?}", view.probes);
    // Only the import statement probes (the IMPORTS edge of `numpy`).
    assert!(!view.probes.iter().any(|p| p.contains("array")), "{:?}", view.probes);
}
