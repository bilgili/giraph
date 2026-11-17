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

fn assert_no_tmp(dir: &std::path::Path) {
    let left: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|d| d.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".giraph-tmp"))
        .collect();
    assert!(left.is_empty(), "temporary files left: {left:?}");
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
    assert_no_tmp(&src);
    let bad = graph.join("out.json");
    let o = run(&e, &src, &["json", "-o", bad.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!bad.exists());
    assert_no_tmp(&graph);
    assert_eq!(before, state(&graph));
}

#[test]
fn o_is_refused_under_the_worktrees_dir_and_through_a_symlinked_parent() {
    let e = Env::new();
    let (src, graph) = fixture(&e);
    // `<graph>.worktrees/`
    let mut w = graph.as_os_str().to_owned();
    w.push(".worktrees");
    let w = std::path::PathBuf::from(w);
    fs::create_dir_all(&w).unwrap();
    let target = w.join("out.json");
    let o = run(&e, &src, &["json", "-o", target.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!target.exists());
    assert_no_tmp(&w);
    // A symlinked parent that points into the graph repository.
    let link = src.join("into-graph");
    std::os::unix::fs::symlink(&graph, &link).unwrap();
    let via = link.join("out.json");
    let o = run(&e, &src, &["json", "-o", via.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!graph.join("out.json").exists());
    assert_no_tmp(&graph);
    // A link at `-o` itself: `write_atomic` follows it, so its target counts.
    let inner = graph.join("victim.json");
    fs::write(&inner, "keep").unwrap();
    let file_link = src.join("out-link.json");
    std::os::unix::fs::symlink(&inner, &file_link).unwrap();
    let o = run(&e, &src, &["json", "-o", file_link.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(fs::read_to_string(&inner).unwrap(), "keep");
    // A dangling link names a new file in the graph repository.
    let dangling = src.join("dangling.json");
    std::os::unix::fs::symlink(graph.join("new.json"), &dangling).unwrap();
    let o = run(&e, &src, &["json", "-o", dangling.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!graph.join("new.json").exists());
}

#[test]
fn mermaid_node_succeeds_and_bad_selectors_give_status_2() {
    let e = Env::new();
    let (src, _) = fixture(&e);
    let v: serde_json::Value = serde_json::from_slice(&run(&e, &src, &["json"]).stdout).unwrap();
    let id = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "f")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let m = run(&e, &src, &["mermaid", "--node", &id]);
    assert!(m.status.success(), "{}", String::from_utf8_lossy(&m.stderr));
    assert!(String::from_utf8(m.stdout).unwrap().starts_with("flowchart LR\n"));
    assert_eq!(run(&e, &src, &["json", "--kinds", "Nope"]).status.code(), Some(2));
    assert_eq!(
        run(&e, &src, &["mermaid", "--path", "a.py", "--node", &id])
            .status
            .code(),
        Some(2)
    );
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
