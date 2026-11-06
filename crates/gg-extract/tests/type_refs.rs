//! `signature-type-edges` D3, D4: the type names of each def, per row.

use gg_extract::{QnCtx, extract};

/// `(label, qn, type_refs)` of every def with at least one name, in def order.
fn refs(path: &str, src: &str) -> Vec<(String, String, Vec<String>)> {
    let f = extract(path, src.as_bytes(), &QnCtx { project: "" }).unwrap();
    f.defs
        .into_iter()
        .filter(|d| !d.type_refs.is_empty())
        .map(|d| (d.label, d.qn, d.type_refs))
        .collect()
}

fn row(label: &str, qn: &str, names: &[&str]) -> (String, String, Vec<String>) {
    (label.into(), qn.into(), names.iter().map(|s| (*s).into()).collect())
}

#[test]
fn rust_type_positions() {
    let src = r#"
use crate::repo::GraphRepo;
pub struct Holder { repo: GraphRepo, n: u32, cb: Box<dyn Sink> }
pub struct Wrap<U>(pub Inner, U);
pub enum Ev { A(Payload), B { at: Stamp }, C }
pub type Alias = Mapping<Key>;
impl<T: Store> W<T> {
    pub fn get(&self, k: T::Key, e: Self::Err, p: &crate::repo::GraphRepo, o: Option<Vec<T>>, f: impl Fn(Arg) -> Out, n: u32) -> Result<Self> where T: Cache { todo!() }
}
pub trait Tr { fn m(&self) -> Self; fn h(&self, x: HashMap<String, Item>); }
fn free<V: Into<Target> + Clone>(v: V, m: my_macro!()) -> io::Error { todo!() }
"#;
    assert_eq!(
        refs("a.rs", src),
        vec![
            row("Field", "a.Holder.repo", &["GraphRepo"]),
            row("Field", "a.Holder.cb", &["Sink"]),
            row("Struct", "a.Wrap", &["Inner"]),
            row("Enum", "a.Ev", &["Payload", "Stamp"]),
            row("Type", "a.Alias", &["Mapping", "Key"]),
            row("Method", "a.W.get", &["GraphRepo", "Arg", "Out", "W", "Cache"]),
            row("Method", "a.Tr.h", &["Item"]),
            row("Function", "a.free", &["Target", "Error"]),
        ]
    );
}

#[test]
fn rustai_reuses_the_rust_hook() {
    assert_eq!(
        refs("a.rai", "fn run(r: &GraphRepo) -> Out { todo!() }\n"),
        vec![row("Function", "a.run", &["GraphRepo", "Out"])]
    );
}

#[test]
fn typescript_type_positions() {
    let src = r#"
import { Repo } from './repo';
export interface Shape<P> { area: Area; scale(f: Factor): Shape<P>; tag: P; }
export class C<V> { x: Field; y = 1; constructor(private r: Repo) {} m(): V { return null as any; } h = (z: Zed): void => {}; }
export type A = { k: Kk } | Ll | Promise<Mm>;
export function draw<T extends Canvas = Board>(s: ns.Shape, p: Promise<Pen[]>, c: string, q: typeof x): T | Frame { return null as any; }
export const g = (y: Why): Ret2 => y;
enum En { A }
"#;
    let want = vec![
        row("Interface", "a.Shape", &["Area", "Factor", "Shape"]),
        row("Class", "a.C", &["Field"]),
        row("Method", "a.C.constructor", &["Repo"]),
        row("Method", "a.C.h", &["Zed"]),
        row("Type", "a.A", &["Kk", "Ll", "Mm"]),
        row("Function", "a.draw", &["Canvas", "Board", "ns.Shape", "Pen", "Frame"]),
        row("Function", "a.g", &["Why", "Ret2"]),
    ];
    assert_eq!(refs("a.ts", src), want);
    assert_eq!(refs("a.tsx", src), want);
}

#[test]
fn python_type_positions() {
    let src = r#"
from typing import Optional, Literal
import mod
class C:
    x: Field = 1
    y: int
    z: "Later"
    def m(self, a: 'Zed', b: Optional[mod.Ret] = None, *args: Q, **kw: R) -> list[Out] | None: ...
    def lit(self, mode: Literal["fast", "Slow"]) -> Self: ...
def g[T](t: T, u: Box[T]) -> T: ...
@deco
def h(v: Vee) -> "pkg.Res": ...
"#;
    assert_eq!(
        refs("a.py", src),
        vec![
            row("Class", "a.C", &["Field", "Later"]),
            row("Method", "a.C.m", &["Zed", "mod.Ret", "Q", "R", "Out"]),
            row("Function", "a.g", &["Box"]),
            row("Function", "a.h", &["Vee", "pkg.Res"]),
        ]
    );
}

#[test]
fn rows_without_the_hook_give_no_names() {
    assert!(refs("a.js", "function f(a) { return a; }\nclass K { m(b) {} }\n").is_empty());
}

/// Spec scenario "Rust generics and associated types", plus the binding and
/// qualified-path rules (D4).
#[test]
fn rust_generics_bindings_and_associated_types() {
    let src = "impl<T: Store> W<T> {\n    fn get(&self, k: T::Key, e: Self::Err) -> T where T: Cache { todo!() }\n}\n\
               fn it(x: impl Iterator<Item = Row>, q: <T as Tr>::Assoc) -> &'static [Cell<Col>] { todo!() }\n\
               impl<'a> &'a Ref { fn r(&self) -> Self { todo!() } }\n";
    assert_eq!(
        refs("a.rs", src),
        vec![
            row("Method", "a.W.get", &["Cache"]),
            row("Function", "a.it", &["Row", "Col"])
        ]
    );
}

/// Spec scenario "Python Literal and Annotated".
#[test]
fn python_literal_and_annotated() {
    let src = "import typing\ndef f(m: typing.Literal[\"fast\"], s: Annotated[Session, Depends(get_db)], d: Annotated[float, \"meters\"]) -> None: ...\n";
    assert_eq!(refs("a.py", src), vec![row("Function", "a.f", &["Session"])]);
}

/// Spec scenarios "Rows without the hook" and "TypeScript block of a host
/// file" (D3): ArkTS clears the hook; a Vue `lang="ts"` block keeps it.
#[test]
fn hosts_and_copies_of_the_typescript_hooks() {
    assert!(refs("a.ets", "function g(a: Foo): Bar { return a; }\n").is_empty());
    let vue = "<template><div/></template>\n<script lang=\"ts\">\nfunction load(r: Repo): Page { return r.page(); }\n</script>\n";
    let got = refs("App.vue", vue);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].2, vec!["Repo".to_owned(), "Page".to_owned()]);
}

/// Pre-merge review: `Self` in a struct or enum names it; an associated type
/// of an associated type names nothing.
#[test]
fn rust_self_in_items_and_nested_associated_types() {
    let src = "struct Node { next: Option<Box<Self>> }\nenum Tree { Leaf, Br(Box<Self>) }\n\
               fn f<T: Ix>(a: T::A::Inner, b: std::io::Error) {}\n";
    assert_eq!(
        refs("a.rs", src),
        vec![
            row("Field", "a.Node.next", &["Node"]),
            row("Enum", "a.Tree", &["Tree"]),
            row("Function", "a.f", &["Ix", "Error"]),
        ]
    );
}

/// Pre-merge review: a member's type parameters are scoped to the member;
/// a field that holds an arrow function gives its declared type to the Method.
#[test]
fn typescript_member_scopes_and_arrow_fields() {
    let src = "interface I { a<Repo>(): Repo; b(): Repo }\nclass C { onClick: Handler = (e: Ev) => {}; }\n";
    assert_eq!(
        refs("a.ts", src),
        vec![
            row("Interface", "a.I", &["Repo"]),
            row("Method", "a.C.onClick", &["Handler", "Ev"])
        ]
    );
}
