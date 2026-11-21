//! `giraph q` (add-cli-queries D10): the same result as the server, each exit
//! status, the value rule, a closed pipe, the deadline, `--list`, no graph.
#![cfg(unix)]

mod common;

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::{Env, write};
use serde_json::{Map, Value, json};

fn source(e: &Env) -> PathBuf {
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def parse():\n    return 1\n\nclass C:\n    def m(self):\n        parse()\n",
    );
    e.commit(&src, "one");
    e.init(&src);
    src
}

fn q(e: &Env, dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    q_env(e, dir, args, &[])
}

fn q_env(e: &Env, dir: &std::path::Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut a = vec!["q"];
    a.extend_from_slice(args);
    let o = e.giraph(dir, &a, env);
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn same_result_as_the_server_and_statuses() {
    let e = Env::new();
    let src = source(&e);
    let (code, out, _) = q(&e, &src, &["search_nodes", "query=parse", "--format", "json"]);
    assert_eq!(code, 0);
    let got: Value = serde_json::from_str(out.trim()).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let want = rt.block_on(async {
        let s = giraph::serve::Session::start(&src, None, None, None, giraph::serve::Writes::Local)
            .await
            .unwrap();
        let args: Map<String, Value> = json!({"query": "parse"}).as_object().unwrap().clone();
        s.call("search_nodes", &args).await.unwrap()
    });
    assert_eq!(got, want);
    assert!(!got["items"].as_array().unwrap().is_empty());

    let (code, out, _) = q(&e, &src, &["search_nodes", "query=zzz_none", "--format", "json"]);
    assert_eq!((code, out.contains("\"items\":[]")), (3, true));
    // The status comes from the result: text gives the same one.
    assert_eq!(
        q(&e, &src, &["search_nodes", "query=zzz_none", "--format", "text"]).0,
        3
    );
    let (code, out, _) = q(&e, &src, &["search_nodes", "query=parse", "--format", "text"]);
    assert_eq!(code, 0);
    assert!(out.contains("a.py:1\t") && out.contains("parse"), "{out}");
    // --json is the other source of the arguments.
    assert_eq!(q(&e, &src, &["search_nodes", "--json", r#"{"query":"parse"}"#]).0, 0);
}

#[test]
fn error_statuses() {
    let e = Env::new();
    let src = source(&e);
    // A tool error: an id that names no node.
    let (code, _, err) = q(&e, &src, &["get_node", "id=12345678901234567890123456789012"]);
    assert_eq!(code, 1, "{err}");
    // The id stays a string: the tool, not the argument layer, rejects it.
    assert!(!err.contains("must be a string"), "{err}");
    for bad in [
        &["nope"][..],
        &["search_nodes", "query"],
        &["search_nodes", "query=a", "query=b"],
        &["search_nodes", "--json", "{}", "query=a"],
        &["search_nodes", "bogus=1"],
        &[],
    ] {
        let (code, _, err) = q(&e, &src, bad);
        assert_eq!(code, 2, "{bad:?}: {err}");
        assert!(err.lines().any(|l| l.starts_with("usage: ")), "{bad:?}: {err}");
    }
    let (_, _, err) = q(&e, &src, &["nope"]);
    assert!(err.contains("search_nodes"), "the tools are listed: {err}");
    // A repeated --format is a usage error, like a repeated --json.
    let (code, _, err) = q(&e, &src, &["graph_status", "--format", "json", "--format", "text"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn no_graph_repository_and_list() {
    let e = Env::new();
    let dir = e.root().join("plain");
    std::fs::create_dir(&dir).unwrap();
    let (code, _, err) = q(&e, &dir, &["search_nodes", "query=a"]);
    assert_eq!(code, 1);
    assert!(err.contains("giraph init"), "{err}");
    let (code, out, _) = q(&e, &dir, &["--list"]);
    assert_eq!(code, 0);
    assert!(out.lines().any(|l| l.starts_with("search_nodes\tquery ")), "{out}");
}

#[test]
fn closed_pipe_is_success() {
    let e = Env::new();
    let src = source(&e);
    // A closed pipe keeps the status of the result: 0 for a match, 3 for none.
    for (args, want) in [
        (vec!["q", "--list"], 0),
        (vec!["q", "search_nodes", "query=parse", "--format", "json"], 0),
        (vec!["q", "search_nodes", "query=zzz_none", "--format", "json"], 3),
    ] {
        let mut c = e.cmd(env!("CARGO_BIN_EXE_giraph"), &src);
        c.args(&args).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = c.spawn().unwrap();
        drop(child.stdout.take());
        assert_eq!(child.wait().unwrap().code(), Some(want), "{args:?}");
    }
}

#[test]
fn brief_names_only_callees_are_a_match() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "b.py", "def only_ext():\n    print(1)\n");
    e.commit(&src, "one");
    e.init(&src);
    let (code, out, err) = q(&e, &src, &["callees", "qn=only_ext", "shape=brief", "--format", "json"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"names\":[\"print\"]"), "{out}");
    let (code, out, _) = q(&e, &src, &["callees", "qn=only_ext", "shape=brief", "--format", "text"]);
    assert_eq!(code, 0);
    assert!(out.lines().any(|l| l == "\tprint"), "{out}");
}

#[test]
fn text_of_callers_in_both_shapes() {
    let e = Env::new();
    let src = source(&e);
    let (code, out, err) = q(&e, &src, &["callers", "qn=parse", "shape=brief", "--format", "text"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.lines().any(|l| l.starts_with("a.py:") && l.ends_with("\tC.m")),
        "{out}"
    );
    let (code, out, err) = q(&e, &src, &["callers", "qn=parse", "--format", "text"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.lines().any(|l| l.starts_with("a.py:") && l.contains("CALLS")),
        "{out}"
    );
}

#[test]
fn deadline_bounds_the_command() {
    let e = Env::new();
    let src = source(&e);
    let t = Instant::now();
    let (code, _, err) = q_env(
        &e,
        &src,
        &["graph_status"],
        &[("GIRAPH_MCP_BLOCK_MS", "20000"), ("GIRAPH_MCP_DEADLINE_SECS", "1")],
    );
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("giraph q: timed out"), "{err}");
    // A blocking task is live at the deadline: only shutdown_background bounds the exit.
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

/// add-community-detection spec scenario "Two runs": two processes give
/// byte-identical `communities` and `bridges` results.
#[test]
fn communities_are_equal_in_two_processes() {
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def a0():\n    a1()\n\ndef a1():\n    a2()\n\ndef a2():\n    a0()\n    b0()\n\ndef b0():\n    b1()\n\ndef b1():\n    b2()\n\ndef b2():\n    b0()\n",
    );
    e.commit(&src, "one");
    e.init(&src);
    for tool in ["communities", "bridges"] {
        let one = q(&e, &src, &[tool, "--format", "json"]);
        let two = q(&e, &src, &[tool, "--format", "json"]);
        assert_eq!(one.0, 0, "{}", one.2);
        assert!(one.1.contains("\"working\":\"ignored\""), "{}", one.1);
        assert_eq!(one.1, two.1);
    }
}
