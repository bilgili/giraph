//! `cpp-qualified-calls-and-bases`: the callee of a path call is its innermost
//! name (design D1), a path passed as a value names its innermost name (D2),
//! and a qualified base is its innermost name (D3). The `cuda` row gives the
//! same rows.
#![cfg(feature = "lang-cpp")]

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

const SRC: &str = "\
namespace ns { void f(int); struct Base {}; template <class T> struct Foo {}; }
struct IFace { virtual void g() = 0; };
template <class T> struct Box { static T make(); };
struct Mem { void m(); };
struct D : public ns::Base, public IFace {};
struct V : public std::vector<int> {};
template <class T> struct W : Box<T>, ns::Foo<T> {};
struct N : ns::Outer<int>::Inner {};

void run(Mem *p, Mem obj, int a) {
    plain();
    ns::f(1);
    ns::Base::m();
    ::top();
    Box<int>::make();
    std::make_unique<Mem>();
    ns::g<int>();
    gen<int>();
    obj.m();
    p->m();
    apply(ns::f);
    apply(a);
    apply(ns::Base::cb);
    apply((ns::h));
    T::template get<0>();
    ns::operator+(a);
    sizeof(a);
}
";

fn calls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect()
}

fn usages(f: &FileFacts) -> Vec<(&str, &str)> {
    f.usages
        .iter()
        .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
        .collect()
}

fn bases<'a>(f: &'a FileFacts, name: &str) -> Vec<&'a str> {
    let d = f
        .defs
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no def {name}"));
    d.bases.iter().map(String::as_str).collect()
}

fn check(f: &FileFacts, stem: &str) {
    assert!(!f.parse_incomplete, "the source parses");
    let run = format!("{stem}.run");
    let run = run.as_str();
    // D1: a path call is its innermost name, without template arguments; a
    // bare template call and a member call keep the generic text (`p->m`
    // too: the arrow is upstream spelling, out of scope here).
    assert_eq!(
        calls(f),
        vec![
            ("plain", run),
            ("f", run),
            ("m", run),
            ("top", run),
            ("make", run),
            ("make_unique", run),
            ("g", run),
            ("gen", run),
            ("obj.m", run),
            ("p->m", run),
            ("apply", run),
            ("apply", run),
            ("apply", run),
            ("apply", run),
            ("get", run),
            ("operator+", run),
        ]
    );
    assert!(f.calls.iter().all(|c| !c.callee_name.contains("::")), "{:?}", f.calls);
    // D2: a path argument names its innermost name; the scope parts are no
    // sites.
    // A bracketed path is a site too, as a bracketed bare name is.
    assert_eq!(
        usages(f),
        vec![("f", run), ("a", run), ("cb", run), ("h", run), ("a", run)]
    );
    // D3: a qualified base is its innermost name; a template base its name.
    assert_eq!(bases(f, "D"), vec!["Base", "IFace"]);
    assert_eq!(bases(f, "V"), vec!["vector"]);
    assert_eq!(bases(f, "W"), vec!["Box", "Foo"]);
    assert_eq!(bases(f, "N"), vec!["Inner"]);
}

#[test]
fn cpp_path_calls_usages_and_bases() {
    check(&extract("a.cpp", SRC.as_bytes(), &QN).unwrap(), "a");
}

/// D3 reaches the rows that use only `def_hook` and whose grammar has a
/// `base_class_clause`.
#[cfg(feature = "lang-hlsl")]
#[test]
fn hlsl_qualified_bases() {
    let src = "struct D : ns::Base, ns::Foo<int> {};\n";
    let f = extract("a.hlsl", src.as_bytes(), &QN).unwrap();
    assert_eq!(bases(&f, "D"), vec!["Base", "Foo"]);
}

#[cfg(feature = "lang-cuda")]
#[test]
fn cuda_gives_the_same_rows() {
    check(&extract("a.cu", SRC.as_bytes(), &QN).unwrap(), "a");
}
