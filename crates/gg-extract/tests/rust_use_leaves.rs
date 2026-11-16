//! `row-fixes-from-probe` D1, D2: each leaf of a Rust `use` tree is one
//! import with its full path and no visibility prefix, at any depth of the
//! file; an `extern crate` is one import; a call through a top-level alias
//! records the last name of its leaf.
#![cfg(feature = "lang-rust")]

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

/// `(module_path, local_name)` of each import, in order.
fn imports(f: &FileFacts) -> Vec<(&str, &str)> {
    f.imports
        .iter()
        .map(|i| (i.module_path.as_str(), i.local_name.as_str()))
        .collect()
}

fn callees(f: &FileFacts) -> Vec<&str> {
    f.calls.iter().map(|c| c.callee_name.as_str()).collect()
}

fn check(src: &str, want: &[(&str, &str)]) {
    let f = facts("src/main.rs", src);
    assert_eq!(imports(&f), want, "{src}");
}

#[test]
fn the_table_of_d1() {
    check("use a::b;", &[("a::b", "b")]);
    check("use a::{b, c::d};", &[("a::b", "b"), ("a::c::d", "d")]);
    check("use a::b as x;", &[("a::b", "x")]);
    check("use a::*;", &[("a::*", "")]);
    check("use a::{self, b};", &[("a", "a"), ("a::b", "b")]);
    check("use l::{self as m};", &[("l", "m")]);
    check("pub use h::i;", &[("h::i", "i")]);
    check("pub(crate) use j::k;", &[("j::k", "k")]);
    check("use ::std::fmt;", &[("std::fmt", "fmt")]);
    check("extern crate x;", &[("x", "x")]);
    check("extern crate x as y;", &[("x", "y")]);
}

#[test]
fn nested_lists_and_globs() {
    check(
        "use a::{b::{c, d as e}, f::*, g};",
        &[("a::b::c", "c"), ("a::b::d", "e"), ("a::f::*", ""), ("a::g", "g")],
    );
    check("use {a, b::c};", &[("a", "a"), ("b::c", "c")]);
    check(
        "use std::io::{self, Write};",
        &[("std::io", "io"), ("std::io::Write", "Write")],
    );
    check(
        "use crate::a::{self as z, B};",
        &[("crate::a", "z"), ("crate::a::B", "B")],
    );
}

#[test]
fn use_spec_scenarios() {
    check(
        "use util::{helper, Widget};",
        &[("util::helper", "helper"), ("util::Widget", "Widget")],
    );
    check(
        "pub use crate::a::B;\nuse std::io::{self, Write};",
        &[("crate::a::B", "B"), ("std::io", "io"), ("std::io::Write", "Write")],
    );
}

#[test]
fn use_at_any_depth_is_an_import_of_the_file() {
    check(
        "fn f() { use crate::other::helper; helper(); }\nmod tests { use inner::X; pub fn g() { use deep::Y; } }\nuse top::T;",
        &[
            ("crate::other::helper", "helper"),
            ("inner::X", "X"),
            ("deep::Y", "Y"),
            ("top::T", "T"),
        ],
    );
}

#[test]
fn a_call_through_a_top_level_alias_records_the_leaf_name() {
    let f = facts(
        "src/main.rs",
        "use crate::other::helper as h2;\nfn run() { h2(3); h2(4); plain(); }\n",
    );
    assert_eq!(callees(&f), ["helper", "helper", "plain"]);
}

#[test]
fn an_alias_of_a_list_leaf_and_of_self() {
    let f = facts(
        "src/main.rs",
        "use a::{b as c, d};\nuse e::{self as m};\nfn run() { c(); d(); m(); }\n",
    );
    assert_eq!(callees(&f), ["b", "d", "e"]);
}

#[test]
fn a_definition_of_the_alias_name_shadows_the_alias() {
    let f = facts(
        "src/main.rs",
        "use crate::other::helper as h2;\nfn h2() {}\nfn run() { h2(); }\n",
    );
    assert_eq!(callees(&f), ["h2"]);
}

#[test]
fn an_alias_inside_a_block_or_module_gives_no_rewrite() {
    let f = facts(
        "src/main.rs",
        "mod tests { use crate::other::helper as h2; fn t() { h2(1); } }\nfn run() { h2(3); }\nfn g() { use a::b as h3; h3(); }\n",
    );
    assert_eq!(callees(&f), ["h2", "h2", "h3"]);
}

#[test]
fn a_method_or_path_call_is_not_an_alias_call() {
    let f = facts(
        "src/main.rs",
        "use crate::other::helper as h2;\nfn run(w: W) { w.h2(); h2::f(); }\n",
    );
    assert_eq!(callees(&f), ["w.h2", "f"]);
}

#[cfg(feature = "lang-rustai")]
#[test]
fn the_rustai_row_gives_the_same_rows() {
    let f = facts("a.rai", "pub(crate) use j::{k, l as m};\nfn run() { m(); }\n");
    assert_eq!(imports(&f), [("j::k", "k"), ("j::l", "m")]);
    assert_eq!(callees(&f), ["l"]);
}
