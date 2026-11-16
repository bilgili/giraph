//! `row-fixes-from-probe` D3: the first base of a C# class or record is a
//! declared implementation when the same file defines exactly one type of
//! that name and it is an interface, in either order of the two declarations.
#![cfg(feature = "lang-csharp")]

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

fn facts(src: &str) -> FileFacts {
    let f = extract("a.cs", src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "parses");
    f
}

fn impls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.impls
        .iter()
        .map(|i| (i.type_qn.as_str(), i.trait_name.as_str()))
        .collect()
}

/// The contract of `declared-implements-edges` D2: each declared name is a
/// base of its def, so the builder types that base edge as IMPLEMENTS.
fn contract(f: &FileFacts) {
    for i in &f.impls {
        assert!(
            f.defs
                .iter()
                .any(|d| d.qn == i.type_qn && d.bases.contains(&i.trait_name)),
            "{i:?} is no base: {:?}",
            f.defs
        );
    }
}

#[test]
fn interface_before_the_class() {
    let f = facts("interface IShape { void Draw(); }\nclass Widget : IShape { public void Draw() {} }\n");
    assert_eq!(impls(&f), [("a.Widget", "IShape")]);
    contract(&f);
}

#[test]
fn interface_after_the_class() {
    let f = facts("class Widget : IShape { public void Draw() {} }\ninterface IShape { void Draw(); }\n");
    assert_eq!(impls(&f), [("a.Widget", "IShape")]);
    contract(&f);
}

#[test]
fn interface_in_another_file() {
    let f = facts("class Widget : IShape { }\n");
    assert_eq!(impls(&f), []);
}

#[test]
fn base_class_in_the_same_file() {
    let f = facts("class Base { }\nclass Widget : Base { }\n");
    assert_eq!(impls(&f), []);
}

#[test]
fn qualified_base_uses_its_last_name() {
    let f = facts("class Outer { public interface INested { } }\nclass Widget : Outer.INested { }\n");
    assert_eq!(impls(&f), [("a.Widget", "Outer.INested")]);
    contract(&f);
}

#[test]
fn one_name_in_two_types_is_no_implementation() {
    let f =
        facts("namespace A { interface IShape { } }\nnamespace B { class IShape { } }\nclass Widget : IShape { }\n");
    assert_eq!(impls(&f), []);
}

#[test]
fn record_and_later_bases_and_no_duplicates() {
    // A record takes the same rule; a later base was already declared; a
    // struct declares every base once.
    let f =
        facts("interface IA { }\ninterface IB { }\nrecord R : IA, IB;\nstruct S : IA, IB { }\nclass C : IB, IA { }\n");
    let mut got = impls(&f);
    got.sort();
    assert_eq!(
        got,
        [
            ("a.C", "IA"),
            ("a.C", "IB"),
            ("a.R", "IA"),
            ("a.R", "IB"),
            ("a.S", "IA"),
            ("a.S", "IB")
        ]
    );
    contract(&f);
}

#[test]
fn an_interface_base_of_an_interface_is_untouched() {
    let f = facts("interface IA { }\ninterface IB : IA { }\n");
    assert_eq!(impls(&f), []);
}
