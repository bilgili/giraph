//! D10: the overlay serves the bytes `git add` would store. The oracle is
//! `git hash-object --path=<p> <file>` (clean filters on) against the hash of
//! the served bytes with `--no-filters`.
#![cfg(unix)]

mod common;

use std::collections::BTreeSet;
use std::io::Write;
use std::process::Stdio;

use common::Env;
use giraph::graph::TreeView;
use giraph::graph::build::Blob;
use giraph::repo::tree::GitTree;
use giraph::watch::overlay::Overlay;

/// Commits `committed` (path, bytes) under `config`, then writes `disk` over
/// `p`. Returns (served bytes, oracle id, id of the served bytes).
fn serve(config: &[(&str, &str)], attrs: &str, committed: &[u8], disk: &[u8]) -> (Vec<u8>, String, String) {
    let e = Env::new();
    let src = e.bare_source();
    for (k, v) in config {
        e.git(&src, &["config", k, v]);
    }
    std::fs::write(src.join(".gitattributes"), attrs).unwrap();
    std::fs::write(src.join("a.txt"), committed).unwrap();
    e.commit(&src, "one");
    std::fs::write(src.join("a.txt"), disk).unwrap();
    std::fs::write(src.join("new.txt"), disk).unwrap();
    let dirty: BTreeSet<String> = ["a.txt", "new.txt"].map(String::from).into();
    let head = GitTree::open(&src, "HEAD").unwrap();
    let o = Overlay::new(src.clone(), head, dirty).unwrap();
    let Some(Blob::Bytes(a)) = o.blob("a.txt").unwrap() else {
        panic!("no blob")
    };
    let Some(Blob::Bytes(n)) = o.blob("new.txt").unwrap() else {
        panic!("no blob")
    };
    let id = |bytes: &[u8]| {
        let mut c = e.cmd("git", &src);
        let mut ch = c
            .args(["hash-object", "--no-filters", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        ch.stdin.take().unwrap().write_all(bytes).unwrap();
        String::from_utf8(ch.wait_with_output().unwrap().stdout)
            .unwrap()
            .trim()
            .to_string()
    };
    let oracle = e.git(&src, &["hash-object", "--path=a.txt", "a.txt"]);
    let oracle_new = e.git(&src, &["hash-object", "--path=new.txt", "new.txt"]);
    assert_eq!(id(&n), oracle_new, "untracked path agrees with git");
    (a.clone(), oracle, id(&a))
}

#[track_caller]
fn check(config: &[(&str, &str)], attrs: &str, committed: &[u8], disk: &[u8], want: &[u8]) {
    let (got, oracle, id) = serve(config, attrs, committed, disk);
    assert_eq!(got, want);
    assert_eq!(id, oracle, "served bytes hash as git add would");
}

const AUTO: &[(&str, &str)] = &[("core.autocrlf", "true")];

#[test]
fn autocrlf_true_converts() {
    check(AUTO, "", b"a\nb\n", b"a\r\nb\r\n", b"a\nb\n");
}

#[test]
fn autocrlf_false_without_attribute_is_unchanged() {
    check(&[("core.autocrlf", "false")], "", b"a\n", b"a\r\n", b"a\r\n");
}

#[test]
fn minus_text_is_unchanged() {
    check(AUTO, "*.txt -text\n", b"a\n", b"a\r\n", b"a\r\n");
}

#[test]
fn text_attribute_converts_with_autocrlf_false() {
    check(&[("core.autocrlf", "false")], "*.txt text\n", b"a\n", b"a\r\n", b"a\n");
}

#[test]
fn eol_attribute_converts() {
    check(&[], "*.txt eol=crlf\n", b"a\n", b"a\r\n", b"a\n");
}

#[test]
fn nul_content_is_unchanged() {
    check(AUTO, "", b"a\n", b"a\0\r\n", b"a\0\r\n");
}

#[test]
fn lone_cr_content_is_unchanged() {
    check(AUTO, "", b"a\n", b"a\rb\r\n", b"a\rb\r\n");
}

#[test]
fn crlf_index_blob_is_unchanged() {
    // `autocrlf=false` while committing keeps the CRLF blob in the index.
    let e = Env::new();
    let src = e.bare_source();
    std::fs::write(src.join("a.txt"), b"a\r\n").unwrap();
    e.commit(&src, "one");
    e.git(&src, &["config", "core.autocrlf", "true"]);
    std::fs::write(src.join("a.txt"), b"a\r\nb\r\n").unwrap();
    let dirty: BTreeSet<String> = ["a.txt".to_string()].into();
    let o = Overlay::new(src.clone(), GitTree::open(&src, "HEAD").unwrap(), dirty).unwrap();
    let Some(Blob::Bytes(a)) = o.blob("a.txt").unwrap() else {
        panic!("no blob")
    };
    assert_eq!(a, b"a\r\nb\r\n");
}

#[test]
fn legacy_crlf_unset_is_unchanged() {
    check(AUTO, "*.txt -crlf\n", b"a\n", b"a\r\n", b"a\r\n");
}

#[test]
fn legacy_crlf_input_converts() {
    check(
        &[("core.autocrlf", "false")],
        "*.txt crlf=input\n",
        b"a\n",
        b"a\r\n",
        b"a\n",
    );
}

#[test]
fn legacy_crlf_set_converts() {
    check(&[("core.autocrlf", "false")], "*.txt crlf\n", b"a\n", b"a\r\n", b"a\n");
}

#[test]
fn text_input_converts() {
    check(
        &[("core.autocrlf", "false")],
        "*.txt text=input\n",
        b"a\n",
        b"a\r\n",
        b"a\n",
    );
}

#[test]
fn mostly_binary_without_nul_is_unchanged() {
    let mut disk: Vec<u8> = (0..400).map(|i| 1 + (i % 8) as u8).collect();
    disk.extend_from_slice(b"ab\r\n");
    check(AUTO, "", b"a\n", &disk, &disk);
}

#[test]
fn mostly_text_with_few_control_bytes_converts() {
    let mut disk = b"x".repeat(400);
    disk.extend_from_slice(b"\x01\x02\r\n");
    let mut want = disk.clone();
    want.truncate(want.len() - 2);
    want.push(b'\n');
    check(AUTO, "", b"a\n", &disk, &want);
}

#[test]
fn mixed_index_blob_is_unchanged() {
    let e = Env::new();
    let src = e.bare_source();
    std::fs::write(src.join("a.txt"), b"a\r\nb\n").unwrap();
    e.commit(&src, "one");
    e.git(&src, &["config", "core.autocrlf", "true"]);
    std::fs::write(src.join("a.txt"), b"a\r\nb\r\nc\r\n").unwrap();
    let dirty: BTreeSet<String> = ["a.txt".to_string()].into();
    let o = Overlay::new(src.clone(), GitTree::open(&src, "HEAD").unwrap(), dirty).unwrap();
    let Some(Blob::Bytes(a)) = o.blob("a.txt").unwrap() else {
        panic!("no blob")
    };
    assert_eq!(a, b"a\r\nb\r\nc\r\n");
}
