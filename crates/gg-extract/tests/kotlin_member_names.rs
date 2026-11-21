//! `row-fixes-from-probe` D4: the member name of a Kotlin member access is a
//! usage site only when the access is a direct call argument, so a member
//! call records one edge (its callee), not a second one for its name.
#![cfg(feature = "lang-kotlin")]

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

fn facts(src: &str) -> FileFacts {
    let f = extract("K.kt", src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "parses");
    f
}

fn callees(f: &FileFacts) -> Vec<&str> {
    f.calls.iter().map(|c| c.callee_name.as_str()).collect()
}

fn usages(f: &FileFacts) -> Vec<&str> {
    f.usages.iter().map(|u| u.ref_name.as_str()).collect()
}

#[test]
fn member_calls_record_one_edge() {
    let f = facts("class A { fun bump() {}\n fun run(w: A) { this.bump(); w.bump(); a.b.c(); m() } }\n");
    assert_eq!(callees(&f), ["this.bump", "w.bump", "a.b.c", "m"]);
    assert_eq!(usages(&f), Vec::<&str>::new());
}

#[test]
fn a_member_as_an_argument_is_a_usage() {
    let f = facts("fun f() { other(x.y); other(a.b.c); other(p.q()) }\n");
    assert_eq!(usages(&f), ["y", "c"]);
    assert_eq!(callees(&f), ["other", "other", "other", "p.q"]);
}

#[test]
fn a_member_outside_a_call_is_no_usage() {
    let f = facts("fun f() { val a = x.y; val b = x?.z; run(h) }\n");
    assert_eq!(usages(&f), ["h"]);
}

#[test]
fn a_parenthesised_member_argument_is_a_usage() {
    let f = facts("fun f() { other((x9.y9)); other(((a.b))) }\n");
    assert_eq!(usages(&f), ["y9", "b"]);
}
