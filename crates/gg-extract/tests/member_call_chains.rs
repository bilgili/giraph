//! `callee-name-chains`: the callee of a member call on a name chain is the
//! chain joined by `.` without white space; on any other receiver it is the
//! method name with the `receiver_is_expression` flag (design D1, D2, D3).
//! A flagged call gives no proof (D4). A Python parameter passed as an
//! argument records no usage (D5).

use std::collections::BTreeMap;
use std::sync::Arc;

use gg_extract::{FileFacts, ModuleView, QnCtx, Resolver, extract, linked_rows};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

fn calls(f: &FileFacts) -> Vec<(&str, &str, bool)> {
    f.calls
        .iter()
        .map(|c| {
            (
                c.callee_name.as_str(),
                c.enclosing_func_qn.as_str(),
                c.receiver_is_expression,
            )
        })
        .collect()
}

/// Design D1 rule 2: a callee text holds only names, `.`, and `::`.
fn no_source_text(f: &FileFacts) {
    for c in &f.calls {
        assert!(
            !c.callee_name.contains(['(', '[', '<', '?']) && !c.callee_name.contains("->"),
            "callee holds source text: {:?}",
            c.callee_name
        );
        assert!(!c.callee_name.contains(char::is_whitespace), "{:?}", c.callee_name);
    }
}

#[cfg(feature = "lang-python")]
#[test]
fn python_member_calls() {
    let f = facts(
        "m.py",
        "\
def run(xs, k):
    plain()
    os.path.join(\"a\", \"b\").strip()
    xs[0].upper()
    self.a.b()
    (a.b
        .c())
    x().classMethodValue(\"C\", \"m\")
    df.groupby(k).filter(k)
    super().setup()
    iris.cls(\"P.X\").M()
    classMethodValue(\"C\", \"m\")
",
    );
    // `filter` is a keyword of the row: the dropped receiver records no call
    // (D1 rule 4), and `super` neither.
    assert_eq!(
        calls(&f),
        vec![
            ("plain", "m.run", false),
            ("strip", "m.run", true),
            ("os.path.join", "m.run", false),
            ("upper", "m.run", true),
            ("self.a.b", "m.run", false),
            ("a.b.c", "m.run", false),
            ("classMethodValue", "m.run", true),
            ("C.m", "m.run", false),
            ("x", "m.run", false),
            ("df.groupby", "m.run", false),
            ("setup", "m.run", true),
            // The IRIS rewrite names the class: the flag is clear again.
            ("P.X.M", "m.run", false),
            ("iris.cls", "m.run", false),
            // A bare call has no dropped receiver: no dispatch call `C.m`.
            ("classMethodValue", "m.run", false),
        ]
    );
    no_source_text(&f);
}

const TS_SRC: &str = "\
class K extends B {
  run(xs) {
    plain();
    path.join(\"a\", \"b\").trim();
    xs[0].trim();
    this.a.b();
    a.b
      .c();
    a?.b();
    a!.b();
    super.m();
    new Foo().bar();
  }
}
";

fn ts_rows(f: &FileFacts, run: &str) {
    assert_eq!(
        calls(f),
        vec![
            ("plain", run, false),
            ("trim", run, true),
            ("path.join", run, false),
            ("trim", run, true),
            ("this.a.b", run, false),
            ("a.b.c", run, false),
            ("a.b", run, false),
            ("a.b", run, false),
            ("super.m", run, false),
            ("bar", run, true),
            ("Foo", run, false),
        ]
    );
    no_source_text(f);
}

#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_member_calls() {
    ts_rows(&facts("a.ts", TS_SRC), "a.K.run");
}

#[cfg(feature = "lang-tsx")]
#[test]
fn tsx_member_calls() {
    ts_rows(&facts("a.tsx", TS_SRC), "a.K.run");
}

#[cfg(feature = "lang-arkts")]
#[test]
fn arkts_member_calls() {
    ts_rows(&facts("a.ets", TS_SRC), "a.K.run");
}

#[cfg(feature = "lang-javascript")]
#[test]
fn javascript_member_calls() {
    // JavaScript has no non-null assertion.
    let f = facts("a.js", &TS_SRC.replace("    a!.b();\n", ""));
    let run = "a.K.run";
    assert_eq!(
        calls(&f),
        vec![
            ("plain", run, false),
            ("trim", run, true),
            ("path.join", run, false),
            ("trim", run, true),
            ("this.a.b", run, false),
            ("a.b.c", run, false),
            ("a.b", run, false),
            ("super.m", run, false),
            ("bar", run, true),
            ("Foo", run, false),
        ]
    );
    no_source_text(&f);
}

#[cfg(feature = "lang-java")]
#[test]
fn java_member_calls() {
    let f = facts(
        "A.java",
        "\
class A extends B {
  void run(String[] xs) {
    plain();
    Paths.get(\"a\", \"b\").toString().trim();
    xs[0].trim();
    this.a.b();
    a.b
      .c();
    A.this.m();
    super.m();
  }
}
",
    );
    let run = "A.run";
    assert_eq!(
        calls(&f),
        vec![
            ("plain", run, false),
            ("trim", run, true),
            ("toString", run, true),
            ("Paths.get", run, false),
            ("trim", run, true),
            ("this.a.b", run, false),
            ("a.b.c", run, false),
            ("A.this.m", run, false),
            ("super.m", run, false),
        ]
    );
    no_source_text(&f);
}

#[cfg(feature = "lang-c")]
#[test]
fn c_member_calls() {
    let f = facts(
        "a.c",
        "\
void run(struct S *s, struct S v, struct S *xs) {
    plain();
    s->ops->read();
    get(v).m();
    xs[0].m();
    v.a.b();
    v.a
        .c();
    a.b->c();
    (*s).m();
}
",
    );
    assert_eq!(
        calls(&f),
        vec![
            ("plain", "a.run", false),
            ("s.ops.read", "a.run", false),
            ("m", "a.run", true),
            ("get", "a.run", false),
            ("m", "a.run", true),
            ("v.a.b", "a.run", false),
            ("v.a.c", "a.run", false),
            ("a.b.c", "a.run", false),
            ("m", "a.run", true),
        ]
    );
    no_source_text(&f);
}

const CPP_SRC: &str = "\
struct W { void bump(); void run(); };
void W::run() { this->bump(); }
void run(W *p, W obj, W *xs) {
    plain();
    std::string(\"a\").append(\"b\").substr(1);
    xs[0].bump();
    p->bump();
    obj.a.b();
    obj.a
        .c();
    a.b->c();
    ns::obj.m();
    a.b<int>();
    obj.template get<int>();
    std::vector<int>::x.m();
    p->~W();
    p->operator->();
    obj.operator()();
    ns:: /* c */ obj.m();
}
";

fn cpp_rows(f: &FileFacts) {
    assert_eq!(
        calls(f),
        vec![
            ("this.bump", "a.W.run", false),
            ("plain", "a.run", false),
            ("substr", "a.run", true),
            ("append", "a.run", true),
            ("string", "a.run", false),
            ("bump", "a.run", true),
            ("p.bump", "a.run", false),
            ("obj.a.b", "a.run", false),
            ("obj.a.c", "a.run", false),
            ("a.b.c", "a.run", false),
            ("ns::obj.m", "a.run", false),
            ("a.b", "a.run", false),
            ("obj.get", "a.run", false),
            ("m", "a.run", true),
            // A destructor or an operator member records no call; a path
            // terminal drops its comment.
            ("ns::obj.m", "a.run", false),
        ]
    );
    no_source_text(f);
}

#[cfg(feature = "lang-cpp")]
#[test]
fn cpp_member_calls() {
    cpp_rows(&facts("a.cpp", CPP_SRC));
}

#[cfg(feature = "lang-cuda")]
#[test]
fn cuda_member_calls() {
    // tree-sitter-cuda 0.21.1 does not parse an operator member call
    // (`p->operator->()`), so the CUDA source leaves out those two lines.
    let src = CPP_SRC
        .replace("    p->operator->();\n", "")
        .replace("    obj.operator()();\n", "");
    cpp_rows(&facts("a.cu", &src));
}

#[cfg(feature = "lang-kotlin")]
#[test]
fn kotlin_member_calls() {
    let f = facts(
        "a.kt",
        "\
fun run(xs: List<W>) {
    plain()
    f().g()
    xs[0].h()
    w?.bump()
    a.b.c()
    a.b
        .d()
    a!!.b()
    a!!.b!!.c()
    super.m()
    f()()
    xs[0]()
}
",
    );
    assert_eq!(
        calls(&f),
        vec![
            ("plain", "a.run", false),
            ("g", "a.run", true),
            ("f", "a.run", false),
            ("h", "a.run", true),
            ("w.bump", "a.run", false),
            ("a.b.c", "a.run", false),
            ("a.b.d", "a.run", false),
            ("a.b", "a.run", false),
            ("a.b.c", "a.run", false),
            ("super.m", "a.run", false),
            // `f()()` and `xs[0]()` record no source text: only `f`.
            ("f", "a.run", false),
        ]
    );
    no_source_text(&f);
}

/// A view over in-memory files (no manifests).
struct View(BTreeMap<String, Arc<FileFacts>>);

impl ModuleView for View {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.0.get(path).cloned()
    }
    fn manifest(&mut self, _path: &str) -> Option<Arc<[u8]>> {
        None
    }
}

/// The proven target of each call of `f`, as the QN of the target.
fn proofs(f: &FileFacts, lang: &str) -> Vec<(String, Option<String>)> {
    let spec = linked_rows().into_iter().find(|s| s.name == lang).unwrap();
    let resolver: &dyn Resolver = spec.resolver.unwrap();
    let mut view = View(BTreeMap::from([(f.path.clone(), Arc::new(f.clone()))]));
    let res = resolver.resolve(f, &mut view);
    f.calls
        .iter()
        .zip(res.calls)
        .map(|(c, r)| (c.callee_name.clone(), r.map(|r| r.key.qn)))
        .collect()
}

/// Design D4: a dropped receiver proves nothing, though the module defines
/// the bare name. The bare call proves it.
#[cfg(feature = "lang-python")]
#[test]
fn python_dropped_receiver_gives_no_proof() {
    let f = facts(
        "m.py",
        "\
def strip(x):
    pass

def run(a, b):
    os.path.join(a, b).strip()
    strip(a)
",
    );
    assert_eq!(
        proofs(&f, "python"),
        vec![
            ("strip".into(), None),
            ("os.path.join".into(), None),
            ("strip".into(), Some("m.strip".into())),
        ]
    );
}

#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_dropped_receiver_gives_no_proof() {
    let f = facts(
        "m.ts",
        "\
function bar() {}
function run() {
  new Foo().bar();
  bar();
}
",
    );
    assert_eq!(
        proofs(&f, "typescript"),
        vec![
            ("bar".into(), None),
            ("Foo".into(), None),
            ("bar".into(), Some("m.bar".into())),
        ]
    );
}

/// Design D5: a bare parameter passed as an argument records no usage; a
/// module function and a member of the same name as a parameter do.
#[cfg(feature = "lang-python")]
#[test]
fn python_parameters_as_arguments() {
    let f = facts(
        "m.py",
        "\
def helper():
    pass

def run(args, prog):
    check(args)
    apply(helper)
    apply(key=prog)

def run2(cb, obj):
    apply(obj.cb)
    apply(key=cb)
    apply((cb))
    cb(1)
",
    );
    let usages: Vec<(&str, &str)> = f
        .usages
        .iter()
        .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(usages, vec![("helper", "m.run"), ("cb", "m.run2")]);
    // A call of a parameter keeps its call (a USAGE edge `cb`).
    assert!(
        f.calls
            .iter()
            .any(|c| c.callee_name == "cb" && c.enclosing_func_qn == "m.run2" && c.callee_is_locally_bound),
        "{:?}",
        f.calls
    );
}

/// Review item 1: the chain walk has no depth bound. A 50,000-link chain
/// gives one callee and no stack overflow.
#[cfg(feature = "lang-python")]
#[test]
fn python_deep_chain_does_not_overflow() {
    let src = format!("def run():\n    a{}()\n", ".b".repeat(50_000));
    let f = facts("m.py", &src);
    let want = format!("a{}", ".b".repeat(50_000));
    assert_eq!(calls(&f), vec![(want.as_str(), "m.run", false)]);
}

/// The embedded JavaScript of a host row uses the JS-family rule, so the
/// host rows `html`, `vue`, `svelte`, and `astro` changed version too.
#[cfg(feature = "lang-vue")]
#[test]
fn vue_script_member_calls() {
    let f = facts(
        "a.vue",
        "<script>\nfunction run() { path.join(\"a\").trim(); }\n</script>\n",
    );
    let got: Vec<(&str, bool)> = f
        .calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.receiver_is_expression))
        .collect();
    assert_eq!(got, vec![("trim", true), ("path.join", false)]);
    no_source_text(&f);
}
