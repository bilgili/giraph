//! `rust-qualified-calls-and-impls`: the callee of a path call is its last
//! segment (design D1), a path passed as a value names its last segment (D2),
//! and `impl Trait for Type` records an `Impl` fact (D3). The `rustai` row
//! gives the same rows (D5).
#![cfg(feature = "lang-rust")]

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

const SRC: &str = "\
use std::fmt;

pub trait Store { fn get(&self) -> u8; }
pub struct Mem;
pub struct Buffer<T>(Vec<T>);
pub enum Any { A }

impl Mem {
    pub fn make() -> Mem { Mem }
    pub fn twice() -> Mem { Self::make() }
}
impl Store for Mem { fn get(&self) -> u8 { 1 } }
impl<T> From<Vec<T>> for Buffer<T> { fn from(v: Vec<T>) -> Buffer<T> { Buffer(v) } }
impl fmt::Display for Any {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(\"a\") }
}
impl Store for crate::other::Foreign { fn get(&self) -> u8 { 3 } }
impl !Send for Mem {}
unsafe impl Sync for Mem {}
impl<T: Clone> Store for T { fn get(&self) -> u8 { 4 } }
impl Store for Any { fn get(&self) -> u8 { 2 } }

fn run(xs: Vec<u8>, s: &str) -> usize {
    plain(1);
    supervise::cancel_on_signals();
    crate::sync::fold_at(&xs, 2);
    Mem::make();
    Vec::<u8>::new();
    <Mem as Store>::get(&Mem);
    parse::<u32>(s);
    Mem::make::<u8>();
    s.parse::<u32>();
    xs.iter().map(Self::conv);
    xs.iter().map(a::b::conv2);
    xs.iter().map(Option::Some);
    io::write(s);
    xs.len()
}
";

/// `(callee, enclosing)` of the calls whose callee has no `.`: the path and
/// bare calls, and the method calls on a call result (`xs.iter().map` is
/// `map`, `rust-method-chain-callees`). Method calls on a name (`xs.iter`,
/// `f.write_str`, `s.parse`) are the `recv.method` text and are checked apart.
fn plain_calls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.calls
        .iter()
        .filter(|c| !c.callee_name.contains('.'))
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect()
}

fn usages(f: &FileFacts) -> Vec<(&str, &str)> {
    f.usages
        .iter()
        .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
        .collect()
}

fn impls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.impls
        .iter()
        .map(|i| (i.type_qn.as_str(), i.trait_name.as_str()))
        .collect()
}

fn check(f: &FileFacts) {
    assert!(!f.parse_incomplete, "the source parses");
    // D1: every path call is its last segment; a turbofish call is the call
    // without it; a keyword segment (`io::write`) records nothing.
    assert_eq!(
        plain_calls(f),
        vec![
            ("make", "a.Mem.twice"),
            ("Buffer", "a.Buffer.from"),
            ("plain", "a.run"),
            ("cancel_on_signals", "a.run"),
            ("fold_at", "a.run"),
            ("make", "a.run"),
            ("new", "a.run"),
            ("get", "a.run"),
            ("parse", "a.run"),
            ("make", "a.run"),
            ("map", "a.run"),
            ("map", "a.run"),
            ("map", "a.run"),
        ]
    );
    assert!(
        f.calls
            .iter()
            .any(|c| c.callee_name == "s.parse" && c.enclosing_func_qn == "a.run"),
        "`s.parse::<u32>()` records the method text: {:?}",
        f.calls
    );
    assert!(f.calls.iter().all(|c| !c.callee_name.contains("::")), "{:?}", f.calls);
    // D2: a path argument names its last segment; `Option::Some` is a keyword.
    assert_eq!(
        usages(f),
        vec![
            ("v", "a.Buffer.from"),
            ("s", "a.run"),
            ("conv", "a.run"),
            ("conv2", "a.run"),
            ("s", "a.run"),
        ]
    );
    // D3: one fact per `impl Trait for Type`, `unsafe impl` included; none for
    // the inherent impl, the negative impl, and the blanket impl over a type
    // parameter. The type of another file is a fact without a node.
    assert_eq!(
        impls(f),
        vec![
            ("a.Mem", "Store"),
            ("a.Buffer", "From"),
            ("a.Any", "Display"),
            ("a.crate::other::Foreign", "Store"),
            ("a.Mem", "Sync"),
            ("a.Any", "Store"),
        ]
    );
}

#[test]
fn rust_path_calls_usages_and_impls() {
    check(&extract("a.rs", SRC.as_bytes(), &QN).unwrap());
}

#[cfg(feature = "lang-rustai")]
#[test]
fn rustai_gives_the_same_rows() {
    check(&extract("a.rai", SRC.as_bytes(), &QN).unwrap());
}
