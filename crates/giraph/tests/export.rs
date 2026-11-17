//! `giraph export` (add-graph-exports D9): the command, its exit codes, and
//! the rule that it never writes the graph repository.
#![cfg(unix)]

mod common;

use std::fs;

use common::{Env, write};

fn fixture(e: &Env) -> (std::path::PathBuf, std::path::PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "from b import g\n\ndef f():\n    g()\n    missing()\n");
    write(&src, "b.py", "def g():\n    return 1\n");
    e.commit(&src, "c0");
    let graph = e.init(&src);
    (src, graph)
}

fn run(e: &Env, src: &std::path::Path, args: &[&str]) -> std::process::Output {
    let mut a = vec!["export"];
    a.extend_from_slice(args);
    e.giraph(src, &a, &[])
}

#[test]
fn every_format_is_deterministic_and_marks_strength() {
    let e = Env::new();
    let (src, _) = fixture(&e);
    for f in ["json", "graphml", "cypher", "html"] {
        let (a, b) = (run(&e, &src, &[f]), run(&e, &src, &[f]));
        assert!(a.status.success(), "{f}: {}", String::from_utf8_lossy(&a.stderr));
        assert_eq!(a.stdout, b.stdout, "{f}");
        assert!(!a.stdout.is_empty());
    }
    let json = String::from_utf8(run(&e, &src, &["json"]).stdout).unwrap();
    assert!(json.contains("\"strength\":\"proven\""), "{json}");
    assert!(json.contains("\"strength\":\"unproven\""), "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let defines = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "DEFINES")
        .unwrap();
    assert!(defines.get("strength").is_none());
    let m = run(&e, &src, &["mermaid", "--path", "a.py"]);
    assert!(m.status.success(), "{}", String::from_utf8_lossy(&m.stderr));
    let m = String::from_utf8(m.stdout).unwrap();
    assert!(
        m.starts_with("flowchart LR\n") && m.contains("-->|CALLS|") && m.contains("-.->|USAGE|"),
        "{m}"
    );
}

#[test]
fn errors_have_the_right_status() {
    let e = Env::new();
    let (src, _) = fixture(&e);
    let o = run(&e, &src, &["dot"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("json, graphml, cypher, mermaid, html"));
    assert_eq!(run(&e, &src, &["mermaid"]).status.code(), Some(2));
    assert_eq!(run(&e, &src, &["json", "--node", "x"]).status.code(), Some(2));
    assert_eq!(run(&e, &src, &["mermaid", "--node", "nope"]).status.code(), Some(1));
    // A second commit that no hook sees has no accepted tag.
    write(&src, "c.py", "x = 1\n");
    e.commit_nohook(&src, "c1");
    let o = run(&e, &src, &["json"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("giraph backfill"));
    assert_eq!(run(&e, &src, &["json", "--rev", "HEAD~1"]).status.code(), Some(0));
    assert_eq!(run(&e, &src, &["json", "--rev", "nope"]).status.code(), Some(1));
}

#[test]
fn the_graph_repository_is_untouched_and_o_is_guarded() {
    let e = Env::new();
    let (src, graph) = fixture(&e);
    let state = |g: &std::path::Path| {
        (
            e.git(g, &["for-each-ref"]),
            e.git(g, &["status", "--porcelain"]),
            e.git(g, &["rev-parse", "HEAD"]),
        )
    };
    let before = state(&graph);
    let out = src.join("out.graphml");
    assert!(
        run(&e, &src, &["graphml", "-o", out.to_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(fs::read(&out).unwrap(), run(&e, &src, &["graphml"]).stdout);
    assert!(!src.join("out.graphml.giraph-tmp").exists());
    let bad = graph.join("out.json");
    let o = run(&e, &src, &["json", "-o", bad.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!bad.exists());
    assert_eq!(before, state(&graph));
}

#[test]
fn path_and_kinds_filter() {
    let e = Env::new();
    let (src, _) = fixture(&e);
    let all = String::from_utf8(run(&e, &src, &["json"]).stdout).unwrap();
    let only = String::from_utf8(run(&e, &src, &["json", "--path", "b.py", "--kinds", "Function"]).stdout).unwrap();
    let v: serde_json::Value = serde_json::from_str(&only).unwrap();
    assert!(
        v["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|n| n["kind"] == "Function" && n["file"] == "b.py")
    );
    assert!(only.len() < all.len());
}
