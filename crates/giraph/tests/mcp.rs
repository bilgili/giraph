//! The MCP protocol over a pipe to `giraph mcp` (add-mcp-query-server D12,
//! task 6.1): handshake, tool list, malformed and over-long lines, unknown
//! methods, tool results and errors, ping during a call, the deadline, a
//! cancel, and the end of input.

mod common;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use common::{Env, WAIT, wait_until, write};
use serde_json::{Value, json};

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Value>,
    /// Responses read but not asked for yet, by id.
    seen: HashMap<i64, Value>,
}

impl Mcp {
    fn start(e: &Env, src: &Path, env: &[(&str, &str)]) -> Mcp {
        Mcp::spawn(e, src, &["mcp", "--store", "memory:"], env, Stdio::null())
    }

    fn spawn(e: &Env, dir: &Path, args: &[&str], env: &[(&str, &str)], stderr: Stdio) -> Mcp {
        let mut child = e
            .cmd(env!("CARGO_BIN_EXE_giraph"), dir)
            .args(args)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let v = serde_json::from_str(&line).unwrap_or_else(|_| panic!("stdout line is not JSON: {line}"));
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let stdin = child.stdin.take();
        Mcp {
            child,
            stdin,
            lines,
            seen: HashMap::new(),
        }
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        let w = self.stdin.as_mut().unwrap();
        w.write_all(bytes).unwrap();
        w.flush().unwrap();
    }

    fn send(&mut self, v: Value) {
        let mut line = serde_json::to_vec(&v).unwrap();
        line.push(b'\n');
        self.send_raw(&line);
    }

    fn next(&self, timeout: Duration) -> Option<Value> {
        self.lines.recv_timeout(timeout).ok()
    }

    /// The response with `id`, skipping notifications. Responses to other
    /// ids wait in `seen`: the server may answer pipelined calls in any order.
    fn response(&mut self, id: i64) -> Value {
        self.responses(&[id]).remove(&id).unwrap()
    }

    /// The responses with `ids`, in any order of arrival.
    fn responses(&mut self, ids: &[i64]) -> HashMap<i64, Value> {
        while !ids.iter().all(|i| self.seen.contains_key(i)) {
            let v = self
                .next(WAIT)
                .unwrap_or_else(|| panic!("no responses {ids:?}; got {:?}", self.seen));
            if let Some(i) = v["id"].as_i64() {
                self.seen.insert(i, v);
            }
        }
        ids.iter().map(|i| (*i, self.seen.remove(i).unwrap())).collect()
    }

    fn handshake(&mut self) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}));
        let r = self.response(0);
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        r
    }

    fn call(&mut self, id: i64, tool: &str, args: Value) -> Value {
        self.send(
            json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "arguments": args}}),
        );
        self.response(id)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn source(e: &Env) -> PathBuf {
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def f():\n    return 1\n\nclass C:\n    def m(self):\n        f()\n",
    );
    e.commit(&src, "one");
    e.init(&src);
    src
}

/// Spec scenarios "Handshake and tool list", "Malformed line", "Large
/// result"-adjacent line limit, unknown method, tool results and errors.
#[test]
fn handshake_tools_and_line_rules() {
    let e = Env::new();
    let src = source(&e);
    let mut m = Mcp::start(&e, &src, &[]);
    let init = m.handshake();
    assert_eq!(init["result"]["protocolVersion"], json!("2025-06-18"), "{init}");
    assert!(init["result"]["capabilities"]["tools"].is_object(), "{init}");
    assert_eq!(init["result"]["serverInfo"]["name"], json!("giraph"));

    m.send(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let list = m.response(1);
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "graph_status",
            "search_nodes",
            "get_node",
            "get_text",
            "callers",
            "callees",
            "impact",
            "path",
            "file_graph",
            "hubs",
            "cycles",
            "communities",
            "get_community",
            "bridges",
            "graph_report",
            "commit_changes",
            "history",
            "query",
            "branch_impact",
            "findings",
            "record_finding",
            "doc_search",
            "doc_links"
        ]
    );

    m.send_raw(b"this is not json\n");
    let parse = m.next(WAIT).unwrap();
    assert_eq!(parse["error"]["code"], json!(-32700), "{parse}");
    let mut long = vec![b' '; (1 << 20) + 16];
    long.push(b'\n');
    m.send_raw(&long);
    let too_long = m.next(WAIT).unwrap();
    assert_eq!(too_long["error"]["code"], json!(-32600), "{too_long}");

    m.send(json!({"jsonrpc": "2.0", "id": 2, "method": "no/such/method"}));
    assert_eq!(m.response(2)["error"]["code"], json!(-32601));

    let st = m.call(3, "graph_status", json!({}));
    let view = &st["result"]["structuredContent"]["view"];
    assert_eq!(view["exact"], json!(true), "{st}");
    assert_eq!(st["result"]["isError"], json!(false));
    let text = st["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        st["result"]["structuredContent"]
    );

    let bad = m.call(4, "callers", json!({"id": "ee".repeat(16)}));
    assert_eq!(bad["result"]["isError"], json!(true), "{bad}");
    assert!(
        bad["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("unknown node")
    );
}

/// Spec scenario "Standard input closes": exit status 0.
#[test]
fn closing_input_exits_zero() {
    let e = Env::new();
    let src = source(&e);
    let mut m = Mcp::start(&e, &src, &[]);
    m.handshake();
    m.stdin = None;
    let status = m.child.wait().unwrap();
    assert!(status.success(), "{status}");
    let mut early = Mcp::start(&e, &src, &[]);
    early.stdin = None;
    assert!(early.child.wait().unwrap().success(), "input closed before initialize");
}

/// Spec scenarios "Ping during a long call" and "Cancelled call", and the
/// tool deadline (`GIRAPH_MCP_DEADLINE_SECS`).
#[test]
fn ping_during_a_call_cancel_and_deadline() {
    let e = Env::new();
    let src = source(&e);
    let mut m = Mcp::start(
        &e,
        &src,
        &[("GIRAPH_MCP_PAUSE_MS", "3000"), ("GIRAPH_MCP_DEADLINE_SECS", "1")],
    );
    m.handshake();

    m.send(json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "graph_status", "arguments": {}}}));
    m.send(json!({"jsonrpc": "2.0", "id": 11, "method": "ping"}));
    let first = m.next(WAIT).unwrap();
    assert_eq!(first["id"], json!(11), "ping answers before the call ends: {first}");
    let timed_out = m.response(10);
    assert_eq!(timed_out["result"]["isError"], json!(true));
    assert_eq!(timed_out["result"]["content"][0]["text"], json!("timed out"));

    m.send(json!({"jsonrpc": "2.0", "id": 12, "method": "tools/call", "params": {"name": "graph_status", "arguments": {}}}));
    m.send(
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 12, "reason": "test"}}),
    );
    m.send(json!({"jsonrpc": "2.0", "id": 13, "method": "ping"}));
    assert_eq!(m.response(13)["id"], json!(13));
    assert!(!m.seen.contains_key(&12), "a cancelled call gets no response");
    while let Some(v) = m.next(Duration::from_secs(4)) {
        assert_ne!(v["id"], json!(12), "a cancelled call gets no response: {v}");
    }
}

/// add-cli-queries D4 step 9 for `giraph mcp`: a blocking task of a timed-out
/// call does not hold the process after the input closes.
#[test]
fn exit_does_not_wait_for_a_blocking_call() {
    let e = Env::new();
    let src = source(&e);
    let mut m = Mcp::start(
        &e,
        &src,
        &[("GIRAPH_MCP_BLOCK_MS", "20000"), ("GIRAPH_MCP_DEADLINE_SECS", "1")],
    );
    m.handshake();
    m.send(json!({"jsonrpc": "2.0", "id": 30, "method": "tools/call", "params": {"name": "graph_status", "arguments": {}}}));
    assert_eq!(m.response(30)["result"]["content"][0]["text"], json!("timed out"));
    m.stdin = None;
    let t0 = std::time::Instant::now();
    while m.child.try_wait().unwrap().is_none() {
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "the process waited for the blocking task"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Task 6.3: a commit during a server call gets its tag at once. The server
/// takes no graph lock, so the hook never waits for it (D2).
#[test]
fn hook_is_not_blocked_by_a_call() {
    let e = Env::new();
    let src = source(&e);
    let graph = e.root().join("src-graph");
    let mut m = Mcp::start(&e, &src, &[("GIRAPH_MCP_PAUSE_MS", "15000")]);
    m.handshake();
    m.send(json!({"jsonrpc": "2.0", "id": 20, "method": "tools/call", "params": {"name": "graph_status", "arguments": {}}}));
    std::thread::sleep(Duration::from_millis(300));
    write(&src, "b.py", "def g():\n    pass\n");
    let t0 = std::time::Instant::now();
    let sha = e.commit(&src, "during a call");
    // A blocked hook waits at least 14.7 s, so the 10 s cap still catches it.
    assert!(
        t0.elapsed() < Duration::from_secs(10),
        "the commit waited: {:?}",
        t0.elapsed()
    );
    assert!(e.tag(&graph, &sha).is_some(), "post-commit tagged the commit");
    assert_eq!(m.response(20)["result"]["isError"], json!(false));
}

/// add-branch-impact-tool D3, D11: a `branch_impact` call that holds the
/// apart fold cache does not make a call at a new view wait, because the
/// slot advance folds through its own cache.
#[test]
fn apart_call_does_not_block_the_slot_advance() {
    let e = Env::new();
    let src = source(&e);
    let mut m = Mcp::spawn(
        &e,
        &src,
        &["mcp", "--store", "memory:"],
        &[("GIRAPH_MCP_APART_PAUSE_MS", "8000")],
        Stdio::piped(),
    );
    let (tx, marks) = channel();
    let err = m.child.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            if line.contains("giraph mcp: apart pause") && tx.send(()).is_err() {
                break;
            }
        }
    });
    m.handshake();
    write(&src, "b.py", "def g():\n    pass\n");
    e.commit(&src, "new view");
    // base HEAD~1, head HEAD: the call folds both under the apart lock.
    m.send(json!({"jsonrpc": "2.0", "id": 30, "method": "tools/call",
                  "params": {"name": "branch_impact", "arguments": {"base": "HEAD~1", "head": "HEAD"}}}));
    // Call 31 goes out only once call 30 holds the apart lock.
    marks.recv_timeout(WAIT).expect("the apart call took the lock");
    let t0 = std::time::Instant::now();
    let v = m.call(
        31,
        "search_nodes",
        json!({"query": "g", "field": "name", "mode": "exact"}),
    );
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "the call waited: {:?}",
        t0.elapsed()
    );
    let items = &v["result"]["structuredContent"]["items"];
    assert_eq!(items.as_array().map(Vec::len), Some(1), "{v}");
    assert!(!m.seen.contains_key(&30), "the apart call still holds its lock");
    assert_eq!(m.response(30)["result"]["isError"], json!(false));
}

/// Task 6.3, static: no server module names the graph lock (D2).
#[test]
fn server_modules_never_take_the_graph_lock() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![root.join("view.rs"), root.join("read.rs")];
    // Recursive: `store/vector/` (add-embedding-store) is a subdirectory.
    let mut dirs: Vec<_> = ["serve", "store", "query"].iter().map(|d| root.join(d)).collect();
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap().flatten() {
            let p = f.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                files.push(p);
            }
        }
    }
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        for word in ["GraphLock", "repo.lock(", "LOCK_TIMEOUT", "run_write"] {
            assert!(!text.contains(word), "{} names {word}", f.display());
        }
    }
}

/// Task 6.8: only `giraph mcp` and `giraph q` (add-cli-queries D4) build an
/// async runtime; the hooks, the watcher, and the other commands keep the v1
/// start path.
#[test]
fn only_the_mcp_commands_build_a_runtime() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let main = std::fs::read_to_string(root.join("main.rs")).unwrap();
    assert_eq!(main.matches("runtime::Builder").count(), 2);
    let body = |name: &str| {
        let at = main.find(name).unwrap_or_else(|| panic!("{name}"));
        let next = main[at + 1..].find("\nfn ").map_or(main.len(), |i| at + 1 + i);
        &main[at..next]
    };
    for f in ["fn mcp(", "fn q("] {
        assert_eq!(
            body(f).matches("runtime::Builder").count(),
            1,
            "the runtime is built inside {f}"
        );
    }
    for f in ["hook.rs", "supervise.rs", "backfill.rs", "init.rs", "install.rs"] {
        let text = std::fs::read_to_string(root.join(f)).unwrap();
        assert!(!text.contains("tokio"), "{f} uses tokio");
    }
    for f in std::fs::read_dir(root.join("watch")).unwrap().flatten() {
        assert!(
            !std::fs::read_to_string(f.path()).unwrap().contains("tokio"),
            "{}",
            f.path().display()
        );
    }
}

// mcp-serve-without-graph D5: the start with no graph repository.

/// `giraph mcp <args>` in `dir`, after the handshake, with its standard
/// error in `<tmp>/mcp.err`.
fn started(e: &Env, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (Mcp, PathBuf) {
    let log = e.root().join("mcp.err");
    let err = std::fs::File::create(&log).unwrap();
    let mut a = vec!["mcp"];
    a.extend_from_slice(args);
    let mut m = Mcp::spawn(e, dir, &a, env, err.into());
    m.handshake();
    (m, log)
}

fn opened_lines(log: &Path) -> usize {
    let text = std::fs::read_to_string(log).unwrap();
    text.lines().filter(|l| l.starts_with("giraph mcp: opened ")).count()
}

fn error_text(r: &Value) -> &str {
    assert_eq!(r["result"]["isError"], json!(true), "{r}");
    r["result"]["content"][0]["text"].as_str().unwrap()
}

fn assert_names_init(r: &Value, dir: &Path) {
    let text = error_text(r);
    assert!(
        text.contains(dir.to_str().unwrap()) && text.contains("giraph init"),
        "{text}"
    );
}

fn status_call(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": "graph_status", "arguments": {}}})
}

/// A source with one commit and no graph repository.
fn uninitialized(e: &Env) -> PathBuf {
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    src
}

/// Spec scenario "Not a git worktree".
#[test]
fn closed_in_a_directory_that_is_not_a_git_worktree() {
    let e = Env::new();
    let dir = e.root().join("plain");
    std::fs::create_dir(&dir).unwrap();
    let (mut m, log) = started(&e, &dir, &["--store", "memory:"], &[]);
    m.send(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let list = m.response(1);
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"graph_status") && !names.contains(&"semantic_search"),
        "{list}"
    );
    assert_names_init(&m.call(2, "graph_status", json!({})), &dir);
    assert!(m.child.try_wait().unwrap().is_none(), "the server still runs");
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("giraph mcp: no graph repository for "), "{text}");
}

/// Spec scenarios "Directory with no graph repository" and "Init during the
/// session".
#[test]
fn init_during_the_session_opens_the_graph() {
    let e = Env::new();
    let src = uninitialized(&e);
    let (mut m, log) = started(&e, &src, &["--store", "memory:"], &[]);
    m.send(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    assert!(m.response(1)["result"]["tools"].is_array());
    assert_names_init(&m.call(2, "graph_status", json!({})), &src);
    assert!(m.child.try_wait().unwrap().is_none(), "the server still runs");
    e.init(&src);
    let st = m.call(3, "graph_status", json!({}));
    assert_eq!(st["result"]["isError"], json!(false), "{st}");
    let out = &st["result"]["structuredContent"];
    assert_eq!(out["view"]["exact"], json!(true), "{st}");
    assert!(out["counts"]["nodes"].as_u64().unwrap() > 0, "{st}");
    assert_eq!(opened_lines(&log), 1);
}

/// Spec scenario "Two calls at the same time": the open pauses, so the
/// second call arrives while the first one holds the cell.
#[test]
fn two_calls_share_one_open() {
    let e = Env::new();
    let src = uninitialized(&e);
    let pause = [("GIRAPH_MCP_OPEN_PAUSE_MS", "1500")];
    let (mut m, log) = started(&e, &src, &["--store", "memory:"], &pause);
    e.init(&src);
    m.send(status_call(1));
    m.send(status_call(2));
    for (id, r) in m.responses(&[1, 2]) {
        assert_eq!(r["result"]["isError"], json!(false), "{id}: {r}");
    }
    assert_eq!(opened_lines(&log), 1);
}

/// Spec requirement: `ping` gets its answer while an open runs. The pause
/// sleeps inside the blocking closure of the open (D2 step 9), so this test
/// fails when that work runs on the runtime thread.
#[test]
fn ping_during_a_paused_open() {
    let e = Env::new();
    let src = uninitialized(&e);
    let pause = [("GIRAPH_MCP_OPEN_PAUSE_MS", "3000")];
    let (mut m, _log) = started(&e, &src, &["--store", "memory:"], &pause);
    e.init(&src);
    m.send(status_call(1));
    std::thread::sleep(Duration::from_millis(500));
    let t0 = std::time::Instant::now();
    m.send(json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}));
    let first = m.next(WAIT).unwrap();
    assert_eq!(first["id"], json!(2), "ping answers before the open ends: {first}");
    assert!(
        t0.elapsed() < Duration::from_millis(1500),
        "ping waited for the open: {:?}",
        t0.elapsed()
    );
    assert_eq!(m.response(1)["result"]["isError"], json!(false));
}

/// A deadline during a late open drops only the calls; the open finishes,
/// and a later call runs on it (D2 step 7).
#[test]
fn deadline_during_a_late_open() {
    let e = Env::new();
    let src = uninitialized(&e);
    let env = [("GIRAPH_MCP_OPEN_PAUSE_MS", "3000"), ("GIRAPH_MCP_DEADLINE_SECS", "1")];
    let (mut m, log) = started(&e, &src, &["--store", "memory:"], &env);
    e.init(&src);
    m.send(status_call(1));
    m.send(status_call(2));
    for (id, r) in m.responses(&[1, 2]) {
        assert_eq!(error_text(&r), "timed out", "{id}");
    }
    assert!(wait_until(WAIT, || opened_lines(&log) == 1), "the open finished");
    let st = m.call(3, "graph_status", json!({}));
    assert_eq!(st["result"]["isError"], json!(false), "{st}");
    assert_eq!(opened_lines(&log), 1);
}

/// D2 step 8: a closed standard error does not fail a late open.
#[test]
fn late_open_with_a_closed_stderr() {
    let e = Env::new();
    let src = uninitialized(&e);
    let mut m = Mcp::spawn(&e, &src, &["mcp", "--store", "memory:"], &[], Stdio::piped());
    m.handshake();
    drop(m.child.stderr.take());
    e.init(&src);
    for id in [1, 2] {
        let st = m.call(id, "graph_status", json!({}));
        assert_eq!(st["result"]["isError"], json!(false), "{st}");
    }
}

/// A log line never panics on a closed standard error: a bad
/// `WORKING.jsonl` takes the "not applied" path, and the call still answers.
#[test]
fn not_applied_working_delta_with_a_closed_stderr() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "one");
    let graph = e.init(&src);
    std::fs::create_dir_all(graph.join("deltas/WORKING.jsonl")).unwrap();
    let mut m = Mcp::spawn(&e, &src, &["mcp", "--store", "memory:"], &[], Stdio::piped());
    drop(m.child.stderr.take());
    m.handshake();
    let st = m.call(1, "graph_status", json!({}));
    assert_eq!(st["result"]["isError"], json!(false), "{st}");
}

/// D4: a start with a graph repository logs `serving` and one `opened`.
#[test]
fn start_with_a_graph_logs_serving() {
    let e = Env::new();
    let src = source(&e);
    let (mut m, log) = started(&e, &src, &["--store", "memory:"], &[]);
    assert_eq!(m.call(1, "graph_status", json!({}))["result"]["isError"], json!(false));
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.contains(&format!("giraph mcp: serving {}", src.display())),
        "{text}"
    );
    assert_eq!(opened_lines(&log), 1);
}

/// Spec scenario "Failed open": the marker exists, but the store URL in the
/// git config holds a password, so the open fails; then the cause goes away.
#[test]
fn failed_open_is_tried_again() {
    let e = Env::new();
    let src = uninitialized(&e);
    let (mut m, log) = started(&e, &src, &[], &[]);
    let graph = e.init(&src);
    e.git(&src, &["config", "giraph.indexUrl", "postgres://u:secret@localhost/db"]);
    let text = error_text(&m.call(1, "graph_status", json!({}))).to_owned();
    let want = format!("graph repository {} did not open: ", graph.display());
    assert!(
        text.starts_with(&want) && text.contains("password") && text.ends_with("; call the tool again"),
        "{text}"
    );
    assert!(!text.contains("giraph init"), "{text}");
    e.git(&src, &["config", "--unset", "giraph.indexUrl"]);
    let st = m.call(2, "graph_status", json!({}));
    assert_eq!(st["result"]["isError"], json!(false), "{st}");
    assert_eq!(opened_lines(&log), 1);
}

/// Spec scenario "Bad store URL".
#[test]
fn bad_store_url_ends_the_process_at_the_start() {
    let e = Env::new();
    let dir = e.root().join("plain");
    std::fs::create_dir(&dir).unwrap();
    let out = e.giraph(&dir, &["mcp", "--store", "bogus:"], &[]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("bogus:"), "{err}");
    let out = e.giraph(&dir, &["mcp"], &[("GIRAPH_INDEX_URL", "bogus:")]);
    assert!(!out.status.success(), "a bad GIRAPH_INDEX_URL ends the start");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("bogus:"), "{err}");
}

/// The id of the function `f` of [`source`].
fn f_id(m: &mut Mcp, id: i64) -> String {
    let r = m.call(
        id,
        "search_nodes",
        json!({"query": "f", "field": "name", "mode": "exact"}),
    );
    r["result"]["structuredContent"]["items"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{r}"))
        .to_owned()
}

fn finding_lines(src: &Path) -> Vec<String> {
    std::fs::read_to_string(src.join(".git/giraph/findings.jsonl"))
        .unwrap_or_default()
        .split('\n')
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// add-work-memory spec scenario "Retry after a corrupt store": the seam
/// fails the first try after the finding is built; the file gets one line.
#[test]
fn record_finding_appends_once_after_a_corrupt_retry() {
    let e = Env::new();
    let src = source(&e);
    let seam = [("GIRAPH_MCP_CORRUPT_FINDING", "1")];
    let (mut m, log) = started(&e, &src, &["--store", "memory:"], &seam);
    let f = f_id(&mut m, 1);
    let r = m.call(
        2,
        "record_finding",
        json!({"question": "q", "node_ids": [f], "outcome": "useful"}),
    );
    assert_eq!(r["result"]["isError"], json!(false), "{r}");
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("test seam; rebuilding slot"), "the seam fired: {text}");
    assert_eq!(finding_lines(&src).len(), 1);
}

/// add-work-memory D8 on the late open: `giraph mcp` starts before
/// `giraph init`, so the server opens in `open_late`, and it keeps the
/// `Writes::Local` rule of the stdio transport.
#[test]
fn late_open_keeps_local_writes() {
    let e = Env::new();
    let src = uninitialized(&e);
    let (mut m, _log) = started(&e, &src, &["--store", "memory:"], &[]);
    let names = |r: &Value| -> Vec<String> {
        let tools = r["result"]["tools"].as_array().unwrap_or_else(|| panic!("{r}"));
        tools.iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
    };
    m.send(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    assert!(names(&m.response(1)).iter().any(|n| n == "record_finding"), "closed");
    e.init(&src);
    let f = f_id(&mut m, 2);
    m.send(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}));
    assert!(names(&m.response(3)).iter().any(|n| n == "record_finding"), "open");
    let r = m.call(
        4,
        "record_finding",
        json!({"question": "q", "node_ids": [f], "outcome": "useful"}),
    );
    assert_eq!(r["result"]["isError"], json!(false), "{r}");
    assert_eq!(finding_lines(&src).len(), 1);
}

/// Spec scenario "Two servers append": two `giraph mcp` processes on one
/// worktree each record 200 findings at the same time.
#[test]
fn two_servers_append_at_the_same_time() {
    let e = Env::new();
    let src = source(&e);
    let mut servers = [Mcp::start(&e, &src, &[]), Mcp::start(&e, &src, &[])];
    let mut f = String::new();
    for m in &mut servers {
        m.handshake();
        f = f_id(m, 1);
    }
    let ids: Vec<i64> = (10..210).collect();
    for &id in &ids {
        for m in &mut servers {
            m.send(
                json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": "record_finding",
                "arguments": {"question": format!("q{id}"), "node_ids": [f], "outcome": "dead_end"}}}),
            );
        }
    }
    for m in &mut servers {
        for (id, r) in m.responses(&ids) {
            assert_eq!(r["result"]["isError"], json!(false), "{id}: {r}");
        }
    }
    let got = servers[0].call(300, "findings", json!({"limit": 500}));
    let items = got["result"]["structuredContent"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 400, "{got}");
    let lines = finding_lines(&src);
    assert_eq!(lines.len(), 400);
    for line in lines {
        let got: giraph::findings::Finding = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!((got.v, got.node_ids), (1, vec![f.clone()]), "{line}");
    }
}
