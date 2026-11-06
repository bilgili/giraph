//! `declared-implements-edges`: one `Impl` per declared implementation (D1,
//! D3), and the contract that each declared name of a clause-derived language
//! is a base of its def, so the builder join of D2 holds.

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

fn impls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.impls
        .iter()
        .map(|i| (i.type_qn.as_str(), i.trait_name.as_str()))
        .collect()
}

fn bases<'a>(f: &'a FileFacts, qn: &str) -> Vec<&'a str> {
    let d = f
        .defs
        .iter()
        .find(|d| d.qn == qn)
        .unwrap_or_else(|| panic!("no def {qn}"));
    d.bases.iter().map(String::as_str).collect()
}

/// D1 contract: every declared name is a base of a def with the same QN.
fn contract(f: &FileFacts) {
    for i in &f.impls {
        assert!(
            f.defs
                .iter()
                .any(|d| d.qn == i.type_qn && d.bases.contains(&i.trait_name)),
            "{} declares {} but has no such base: {:?}",
            i.type_qn,
            i.trait_name,
            f.defs
                .iter()
                .filter(|d| d.qn == i.type_qn)
                .map(|d| &d.bases)
                .collect::<Vec<_>>()
        );
    }
}

#[cfg(feature = "lang-java")]
#[test]
fn java_interfaces() {
    let f = facts(
        "a.java",
        "interface Store { void get(); }\n\
         interface Big extends Store, Runnable {}\n\
         class Mem extends Base implements Store, a.b.Runnable, Comparable<Mem> {}\n\
         record R(int x) implements Store {}\n\
         enum E implements Store { A }\n\
         class Ann extends B implements @Deprecated Store {}\n",
    );
    contract(&f);
    // A Java module is its directory, so a root file has no QN prefix.
    assert_eq!(
        impls(&f),
        [
            ("Mem", "Store"),
            ("Mem", "a.b.Runnable"),
            ("Mem", "Comparable"),
            ("R", "Store"),
            ("E", "Store"),
            ("Ann", "Store"),
        ]
    );
}

#[cfg(feature = "lang-apex")]
#[test]
fn apex_interfaces() {
    let f = facts("a.cls", "public class Mem extends Base implements Store, Other {}\n");
    contract(&f);
    assert_eq!(impls(&f), [("a.Mem", "Store"), ("a.Mem", "Other")]);
}

#[cfg(feature = "lang-php")]
#[test]
fn php_interfaces() {
    let f = facts(
        "a.php",
        "<?php\ninterface Store {}\ninterface Big extends Store {}\n\
         class Mem extends Base implements Store, \\Countable {}\n\
         enum E: string implements Store { case A = 'a'; }\n",
    );
    contract(&f);
    assert_eq!(
        impls(&f),
        [("a.Mem", "Store"), ("a.Mem", "Countable"), ("a.E", "Store")]
    );
}

#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_implements() {
    let src = "interface Store {}\ntype Shape = { x: number };\n\
               class Mem extends Base implements Store, Shape, Iterable<number> {}\n\
               interface Big extends Store {}\n";
    for path in ["a.ts", "a.tsx"] {
        let f = facts(path, src);
        contract(&f);
        assert_eq!(
            impls(&f),
            [("a.Mem", "Store"), ("a.Mem", "Shape"), ("a.Mem", "Iterable")],
            "{path}"
        );
    }
}

#[cfg(feature = "lang-javascript")]
#[test]
fn javascript_has_no_implements() {
    let f = facts("a.js", "class Mem extends Base {}\n");
    assert!(f.impls.is_empty());
}

#[cfg(feature = "lang-kotlin")]
#[test]
fn kotlin_delegation_specifiers() {
    let f = facts(
        "a.kt",
        "interface Store\n\
         interface Big : Store\n\
         class Mem : Base(), Store, Cache by impl, pkg.IBar\n\
         class Repo : IRepo\n\
         class View : Widget, Store { constructor() : super() }\n\
         object O : Store\n",
    );
    contract(&f);
    assert_eq!(bases(&f, "a.Mem"), ["Base", "Store", "Cache", "pkg.IBar"]);
    assert_eq!(
        impls(&f),
        [
            ("a.Mem", "Store"),
            ("a.Mem", "Cache"),
            ("a.Mem", "pkg.IBar"),
            ("a.Repo", "IRepo"),
            ("a.O", "Store"),
        ]
    );
}

/// A class the grammar loses inside an `ERROR` node is recovered with its
/// bases and its declared implementations.
#[cfg(feature = "lang-kotlin")]
#[test]
fn kotlin_recovered_class() {
    let f = extract(
        "a.kt",
        b"class Mem : Base(), Store { override fun get() = 1; companion object { fun make() = Mem() } }\n",
        &QN,
    )
    .unwrap();
    contract(&f);
    assert!(
        f.impls.iter().any(|i| i.trait_name == "Store"),
        "{:?} {:?}",
        f.impls,
        f.defs
    );
    assert!(!f.impls.iter().any(|i| i.trait_name == "Base"), "{:?}", f.impls);
}

#[cfg(feature = "lang-csharp")]
#[test]
fn csharp_base_list_positions() {
    let f = facts(
        "a.cs",
        "interface IStore {}\ninterface IBig : IStore {}\n\
         class Mem : Base, IStore, IEquatable<Mem> {}\n\
         struct Pt : IStore, IEquatable<Pt> {}\n\
         record Rec : BaseRec, IStore;\n\
         class P1(int x) : B(x), IStore {}\n\
         record struct RS(int X) : IStore, IOther;\n",
    );
    contract(&f);
    assert_eq!(
        impls(&f),
        [
            ("a.Mem", "IStore"),
            ("a.Mem", "IEquatable"),
            ("a.Pt", "IStore"),
            ("a.Pt", "IEquatable"),
            ("a.Rec", "IStore"),
            ("a.P1", "IStore"),
            ("a.RS", "IStore"),
            ("a.RS", "IOther"),
        ]
    );
    // The constructor arguments of `B(x)` are no base.
    assert_eq!(bases(&f, "a.P1"), ["B", "IStore"]);
}

#[cfg(feature = "lang-swift")]
#[test]
fn swift_inheritance_positions() {
    let f = facts(
        "a.swift",
        "protocol Store {}\nprotocol Big: Store {}\n\
         class A: Base, P, Q<Int> {}\n\
         struct S: Store, Equatable {}\n\
         extension Mem: Hashable {}\n\
         enum E: Int, Codable { case a }\n\
         struct NC: ~Copyable {}\n",
    );
    contract(&f);
    assert_eq!(bases(&f, "a.A"), ["Base", "P", "Q"]);
    assert_eq!(
        impls(&f),
        [
            ("a.A", "P"),
            ("a.A", "Q"),
            ("a.S", "Store"),
            ("a.S", "Equatable"),
            ("a.Mem", "Hashable"),
            ("a.E", "Int"),
            ("a.E", "Codable"),
        ]
    );
}

#[cfg(feature = "lang-scala")]
#[test]
fn scala_mixins() {
    let f = facts(
        "a.scala",
        "trait Store\n\
         trait T extends Base with Store\n\
         class Mem extends Base with Store with Other[Int]\n\
         object O extends Base with Store\n\
         class C(x: Int) extends Base(x) with Store\n",
    );
    contract(&f);
    assert_eq!(bases(&f, "a.Mem"), ["Base", "Store", "Other"]);
    assert_eq!(bases(&f, "a.T"), ["Base", "Store"]);
    assert_eq!(bases(&f, "a.C"), ["Base", "Store"]);
    assert_eq!(
        impls(&f),
        [
            ("a.Mem", "Store"),
            ("a.Mem", "Other"),
            ("a.O", "Store"),
            ("a.C", "Store")
        ]
    );
}

#[cfg(feature = "lang-ruby")]
#[test]
fn ruby_include_and_prepend() {
    let f = facts(
        "a.rb",
        "module Store; end\n\
         class Mem < ActiveRecord::Base\n  include ActiveSupport::Concern\n  prepend Store\n  extend Util\nend\n\
         module M\n  include Store\nend\n",
    );
    // A Ruby `include` is no base, so the D1 contract does not apply.
    assert_eq!(bases(&f, "a.Mem"), ["Base"]);
    assert_eq!(impls(&f), [("a.Mem", "Concern"), ("a.Mem", "Store"), ("a.M", "Store")]);
}
