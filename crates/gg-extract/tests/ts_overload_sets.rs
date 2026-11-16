//! `node-key-collisions` D2: the overload signatures of one function name in
//! one scope and the implementation of that name give one definition. It has
//! the signature of the implementation (else of the first overload), the
//! first line of the set, the union of the spans, and the type names of every
//! member. An `export` or a `declare` keyword and a comment do not split a
//! set; another statement does.

use gg_extract::{Def, FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

fn named<'f>(f: &'f FileFacts, name: &str) -> Vec<&'f Def> {
    f.defs.iter().filter(|d| d.name == name).collect()
}

/// The one def of `name`: `(label, qn, signature, start, end)`.
fn one<'f>(f: &'f FileFacts, name: &str) -> (&'f str, &'f str, &'f str, u32, u32) {
    let d = named(f, name);
    assert_eq!(d.len(), 1, "{name}: {:?}", f.defs);
    let d = d[0];
    (
        d.label.as_str(),
        d.qn.as_str(),
        d.signature.as_str(),
        d.start_line,
        d.end_line,
    )
}

fn type_refs<'f>(f: &'f FileFacts, name: &str) -> Vec<&'f str> {
    named(f, name)[0].type_refs.iter().map(String::as_str).collect()
}

const UTIL: &str = "\
export function over(a: number): number;
export function over(a: string): string;
export function over(a: any): any {
  return wrap(a);
}
function load(p: Plan): Result;
// The string form.
function load(p: string): Result;
function load(p: any): any { return p; }
";

#[test]
fn overloaded_function_is_one_def() {
    let f = facts("util.ts", UTIL);
    assert_eq!(one(&f, "over"), ("Function", "util.over", "(a: any)", 1, 5));
    assert_eq!(one(&f, "load"), ("Function", "util.load", "(p: any)", 6, 9));
    // A call inside the implementation names the one def.
    let encl: Vec<(&str, &str)> = f
        .calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(encl, [("wrap", "util.over")]);
}

/// The body hash of the one def of `name`.
fn hash(f: &FileFacts, name: &str) -> [u8; 16] {
    let d = named(f, name);
    assert_eq!(d.len(), 1, "{name}: {:?}", f.defs);
    d[0].body_hash
}

#[test]
fn edit_of_a_signature_changes_the_def() {
    // The body hash covers the whole set: an edit of a member that is not
    // the kept one changes the def, with the same signature and span.
    let before = facts("util.ts", UTIL);
    let edited = UTIL.replace(
        "function load(p: string): Result;",
        "function load(p: number, q: Extra): Result;",
    );
    let after = facts("util.ts", &edited);
    assert_eq!(one(&before, "load"), one(&after, "load"));
    assert_ne!(hash(&before, "load"), hash(&after, "load"));
    // `over` is untouched and keeps its hash.
    assert_eq!(hash(&before, "over"), hash(&after, "over"));
    // An ambient set: the kept member is the first signature.
    let amb = "declare function amb(a: number): void;\ndeclare function amb(a: string): void;\n";
    let amb2 = amb.replace("(a: string)", "(a: boolean)");
    let (b, a) = (facts("t.d.ts", amb), facts("t.d.ts", &amb2));
    assert_eq!(one(&b, "amb"), one(&a, "amb"));
    assert_ne!(hash(&b, "amb"), hash(&a, "amb"));
}

#[test]
fn type_refs_are_the_union_of_the_members() {
    let f = facts("util.ts", UTIL);
    // The implementation `(p: any): any` names no type.
    assert_eq!(type_refs(&f, "load"), ["Plan", "Result"]);
    assert!(type_refs(&f, "over").is_empty());
}

#[test]
fn namespace_set_is_one_def() {
    let f = facts(
        "ns.ts",
        "namespace N {\n  export function f(a: Alpha): void;\n  export function f(a: Beta): void;\n  \
export function f(a: any) { run(a); }\n}\n",
    );
    assert_eq!(one(&f, "f"), ("Function", "ns.N.f", "(a: any)", 2, 4));
    assert_eq!(type_refs(&f, "f"), ["Alpha", "Beta"]);
}

#[test]
fn ambient_set_keeps_the_first_signature() {
    let f = facts(
        "types.d.ts",
        "declare function dd(a: number): void;\ndeclare function dd(a: string): void;\n\
export declare function ed(a: One): void;\nexport declare function ed(a: Two): void;\n\
function plain(a: A): void;\nfunction plain(b: B): void;\n\
function same(a: number): void;\nfunction same(a: number): void;\n\
declare module \"m\" {\n  function inner(a: number): void;\n  function inner(a: string): void;\n}\n",
    );
    assert_eq!(one(&f, "dd"), ("Function", "types.d.dd", "(a: number)", 1, 2));
    assert_eq!(one(&f, "ed"), ("Function", "types.d.ed", "(a: One)", 3, 4));
    assert_eq!(type_refs(&f, "ed"), ["One", "Two"]);
    // A `.d.ts` set without `declare`.
    assert_eq!(one(&f, "plain"), ("Function", "types.d.plain", "(a: A)", 5, 6));
    assert_eq!(type_refs(&f, "plain"), ["A", "B"]);
    // Two signatures with equal text.
    assert_eq!(one(&f, "same"), ("Function", "types.d.same", "(a: number)", 7, 8));
    // An ambient module block.
    assert_eq!(one(&f, "inner"), ("Function", "types.d.inner", "(a: number)", 10, 11));
}

#[test]
fn another_statement_splits_a_set() {
    let f = facts(
        "split.ts",
        "function s(a: number): void;\nconst x = 1;\nfunction s(a: any) {}\n\
function t(a: number): void;\nfunction u(): void;\nfunction t(a: any) {}\n",
    );
    assert_eq!(named(&f, "s").len(), 2, "{:?}", f.defs);
    assert_eq!(named(&f, "t").len(), 2, "{:?}", f.defs);
}

#[test]
fn class_method_overloads_stay_one_method() {
    let f = facts(
        "c.ts",
        "class C {\n  m(a: number): void;\n  m(a: string): void;\n  m(a: any) {}\n}\n",
    );
    assert_eq!(one(&f, "m"), ("Method", "c.C.m", "(a: any)", 4, 4));
}

#[test]
fn tsx_and_arkts_use_the_same_rule() {
    let src =
        "function over(a: number): number;\nfunction over(a: Two): string;\nfunction over(a: any): any { return a; }\n";
    let tsx = facts("v.tsx", src);
    assert_eq!(one(&tsx, "over"), ("Function", "v.over", "(a: any)", 1, 3));
    assert_eq!(type_refs(&tsx, "over"), ["Two"]);
    let ets = facts("v.ets", src);
    assert_eq!(one(&ets, "over"), ("Function", "v.over", "(a: any)", 1, 3));
    // ArkTS has no type names hook (`signature-type-edges` D3).
    assert!(type_refs(&ets, "over").is_empty());
}

#[test]
fn embedded_typescript_script_uses_the_rule() {
    let script = "\nfunction over(a: number): number;\nfunction over(a: string): string;\nfunction over(a: any): any { return a; }\n";
    for (path, src, span) in [
        ("a.vue", format!("<script lang=\"ts\">{script}</script>\n"), (2, 4)),
        ("a.svelte", format!("<script lang=\"ts\">{script}</script>\n"), (2, 4)),
        ("a.html", format!("<script lang=\"ts\">{script}</script>\n"), (2, 4)),
        // The front matter takes lines 1 and 2.
        (
            "a.astro",
            format!("---\n---\n<script lang=\"ts\">{script}</script>\n"),
            (4, 6),
        ),
    ] {
        let f = facts(path, &src);
        let d = named(&f, "over");
        assert_eq!(d.len(), 1, "{path}: {:?}", f.defs);
        assert_eq!((d[0].start_line, d[0].end_line), span, "{path}");
    }
}
