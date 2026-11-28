//! `giraph mcp --http` (add-http-mcp-transport D11): the start rules, the
//! gate, the `Host` and `Origin` rules, the same bytes as standard input and
//! output, the project registry, the resources, idle connections, the
//! deadline, a ping during a project open, and the token in git children.
//! The client is raw HTTP/1.1 over a TCP stream, so the test needs no HTTP
//! crate.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::{Env, WAIT, wait_until, write};
use serde_json::{Value, json};

const TOKEN: &str = "test-token-0123456789";
const VERSION: &str = "2025-06-18";
/// The base revision of the MCP Skills extension (add-mcp-served-skill).
const NEW: &str = "2026-07-28";

/// `params` with the `_meta` that every request at [`NEW`] carries.
fn meta(mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": NEW,
        "io.modelcontextprotocol/clientInfo": {"name": "t", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    params
}

/// A source with one commit and its graph repository, at `<root>/<name>`.
fn project(e: &Env, name: &str) -> PathBuf {
    let dir = e.root().join(name);
    std::fs::create_dir(&dir).unwrap();
    e.git(&dir, &["init", "-q", "-b", "main"]);
    write(
        &dir,
        "a.py",
        "def f():\n    return 1\n\nclass C:\n    def m(self):\n        f()\n",
    );
    e.commit(&dir, "one");
    let out = e.giraph(&dir, &["init"], &[]);
    assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
    dir
}

struct Server {
    child: Child,
    addr: SocketAddr,
    log: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `giraph mcp --http 127.0.0.1:0 <args>` in `dir` with the token in the
/// environment; the address comes from the start line.
fn serve(e: &Env, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Server {
    static N: AtomicUsize = AtomicUsize::new(0);
    let log = e.root().join(format!("http-{}.err", N.fetch_add(1, Ordering::Relaxed)));
    let child = e
        .cmd(env!("CARGO_BIN_EXE_giraph"), dir)
        .args(["mcp", "--http", "127.0.0.1:0"])
        .args(args)
        .env("GIRAPH_MCP_TOKEN", TOKEN)
        .envs(env.iter().copied())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap())
        .spawn()
        .unwrap();
    let text = || std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        wait_until(WAIT, || text().contains("/mcp")),
        "no start line: {}",
        text()
    );
    let t = text();
    let at = t.find("serving http://").unwrap() + "serving http://".len();
    let addr = t[at..].split("/mcp").next().unwrap().parse().unwrap();
    Server { child, addr, log }
}

/// The status, the head (lower case), and the body of one request.
fn raw(addr: SocketAddr, head: &str, body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    let req = format!(
        "{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (h, b) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
    (h[9..12].parse().unwrap(), h.to_ascii_lowercase(), b.to_owned())
}

impl Server {
    fn head(&self, path: &str, extra: &str) -> String {
        self.head_at(VERSION, path, extra)
    }

    fn head_at(&self, version: &str, path: &str, extra: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nMCP-Protocol-Version: {version}\r\n{extra}",
            self.addr.port()
        )
    }

    /// One request at protocol `2026-07-28`: `_meta` in the params, and the
    /// headers `Mcp-Method` and, with `name`, `Mcp-Name`.
    fn rpc_new(&self, method: &str, name: Option<&str>, params: Value) -> Value {
        let mut extra = format!("Authorization: Bearer {TOKEN}\r\nMcp-Method: {method}\r\n");
        if let Some(n) = name {
            extra.push_str(&format!("Mcp-Name: {n}\r\n"));
        }
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": meta(params)});
        let (status, head, text) = raw(self.addr, &self.head_at(NEW, "/mcp", &extra), &body.to_string());
        assert_eq!(status, 200, "{head}{text}");
        serde_json::from_str(&text).unwrap_or_else(|_| panic!("not JSON: {head}{text}"))
    }

    fn post(&self, extra: &str, body: &Value) -> (u16, String, String) {
        raw(self.addr, &self.head("/mcp", extra), &body.to_string())
    }

    fn rpc(&self, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let (status, head, text) = self.post(&format!("Authorization: Bearer {TOKEN}\r\n"), &body);
        assert_eq!(status, 200, "{head}{text}");
        serde_json::from_str(&text).unwrap_or_else(|_| panic!("not JSON: {head}{text}"))
    }

    fn call(&self, tool: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name": tool, "arguments": args}))
    }
}

fn status_of(e: &Env, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
    let out = e
        .cmd(env!("CARGO_BIN_EXE_giraph"), dir)
        .arg("mcp")
        .args(args)
        .envs(env.iter().copied())
        .stdout(Stdio::null())
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Spec scenario "Start without a token", and the usage errors of D10.
#[test]
fn start_rules() {
    let e = Env::new();
    let dir = e.root().join("plain");
    std::fs::create_dir(&dir).unwrap();
    let tok = [("GIRAPH_MCP_TOKEN", TOKEN)];
    let (code, err) = status_of(&e, &dir, &["--http", "127.0.0.1:8765"], &[]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("refusing to serve http without a token"), "{err}");
    let (code, err) = status_of(
        &e,
        &dir,
        &["--http", "127.0.0.1:8765"],
        &[("GIRAPH_MCP_TOKEN", "short")],
    );
    assert_eq!(code, 1, "{err}");
    for args in [
        &["--http", "localhost:1"][..],
        &["--http"],
        &["--token-file", "t"],
        &["--allowed-host", "h"],
        &["--project", "a=."],
        &["--http", "127.0.0.1:0", "--project", "a=.", "--project", "b=."],
        &["--http", "127.0.0.1:0", "--project", "a b=."],
    ] {
        let (code, err) = status_of(&e, &dir, args, &tok);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.starts_with("giraph: usage: "), "{args:?}: {err}");
    }
    let (code, err) = status_of(&e, &dir, &["--http", "127.0.0.1:0", "--project", "a=nope"], &tok);
    assert_eq!(code, 1, "{err}");
}

/// Spec scenario "Missing token", and the gate, `Origin`, and `Host` rules.
#[test]
fn gate_origin_and_host() {
    let e = Env::new();
    let src = project(&e, "src");
    let s = serve(&e, &src, &["--store", "memory:"], &[]);
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    let auth = format!("Authorization: Bearer {TOKEN}\r\n");
    let (code, head, body) = s.post("", &ping);
    assert_eq!(code, 401);
    assert!(
        head.contains("www-authenticate: bearer") && head.contains("connection: close"),
        "{head}"
    );
    assert!(body.is_empty(), "{body}");
    let (code, head, _) = s.post("Authorization: Bearer wrong-token-0123456789\r\n", &ping);
    assert_eq!(code, 401, "{head}");
    let (code, head, _) = raw(s.addr, &s.head("/other", &auth), &ping.to_string());
    assert_eq!(code, 404);
    assert!(head.contains("connection: close"), "{head}");
    let (code, head, _) = s.post(&format!("{auth}Origin: http://evil.example\r\n"), &ping);
    assert_eq!(code, 403);
    assert!(head.contains("connection: close"), "{head}");
    let other_host = s
        .head("/mcp", &auth)
        .replace(&format!("Host: 127.0.0.1:{}", s.addr.port()), "Host: evil.example");
    assert_eq!(raw(s.addr, &other_host, &ping.to_string()).0, 403);
    assert_eq!(s.rpc("ping", json!({}))["result"], json!({}));

    let p = serve(
        &e,
        &src,
        &["--store", "memory:", "--allowed-host", "proxy.example"],
        &[],
    );
    let head = |host: &str| {
        p.head("/mcp", &auth)
            .replace(&format!("Host: 127.0.0.1:{}", p.addr.port()), &format!("Host: {host}"))
    };
    assert_eq!(raw(p.addr, &head("proxy.example"), &ping.to_string()).0, 200);
    assert_eq!(raw(p.addr, &head("evil.example"), &ping.to_string()).0, 403);
    let log = std::fs::read_to_string(&s.log).unwrap();
    assert!(!log.contains(TOKEN), "{log}");
}

/// One request over standard input and output: write the lines, read the
/// response with the last id.
fn stdio(e: &Env, dir: &Path, lines: &[Value]) -> Vec<Value> {
    let mut child = e
        .cmd(env!("CARGO_BIN_EXE_giraph"), dir)
        .args(["mcp", "--store", "memory:"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for l in lines {
        writeln!(input, "{l}").unwrap();
    }
    let ids = lines.iter().filter(|l| l.get("id").is_some()).count();
    let mut out = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        out.push(serde_json::from_str::<Value>(&line.unwrap()).unwrap());
        if out.len() == ids {
            break;
        }
    }
    drop(input);
    let _ = child.wait();
    out.sort_by_key(|v| v["id"].as_i64());
    out
}

/// Spec scenarios "Same answer on both transports" and "Read status".
#[test]
fn same_answer_on_both_transports() {
    let e = Env::new();
    let src = project(&e, "src");
    let s = serve(&e, &src, &["--store", "memory:"], &[]);
    let search = json!({"name": "search_nodes", "arguments": {"query": "f", "mode": "exact"}});
    let msg =
        |id: i64, method: &str, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let init = json!({"protocolVersion": VERSION, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}});
    let local = stdio(
        &e,
        &src,
        &[
            msg(0, "initialize", init.clone()),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            msg(1, "tools/list", json!({})),
            msg(2, "tools/call", search.clone()),
            msg(3, "resources/list", json!({})),
        ],
    );
    let remote_init = s.rpc("initialize", init);
    assert_eq!(remote_init["result"]["protocolVersion"], json!(VERSION));
    assert_eq!(
        remote_init["result"]["capabilities"], local[0]["result"]["capabilities"],
        "{remote_init}"
    );
    assert!(
        local[0]["result"]["capabilities"]["resources"].is_object(),
        "{}",
        local[0]
    );
    // The same tools, except that an HTTP session lists no tool that writes
    // (D4, add-work-memory D8).
    let mut want = local[1]["result"].clone();
    want["tools"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t["name"] != json!("record_finding"));
    assert_ne!(want, local[1]["result"], "stdio lists record_finding");
    assert_eq!(s.rpc("tools/list", json!({}))["result"], want);
    let write = s.rpc(
        "tools/call",
        json!({"name": "record_finding", "arguments": {"question": "q", "node_ids": ["0".repeat(32)], "outcome": "useful"}}),
    );
    assert_eq!(write["result"]["isError"], json!(true), "{write}");
    assert!(write.to_string().contains("unknown tool record_finding"), "{write}");
    let remote = s.rpc("tools/call", search);
    assert_eq!(remote["result"]["isError"], json!(false), "{remote}");
    // The text content is the serialized result: byte for byte.
    assert_eq!(
        remote["result"]["content"][0]["text"].as_str().unwrap(),
        local[2]["result"]["content"][0]["text"].as_str().unwrap()
    );
    assert_eq!(remote["result"], local[2]["result"]);
    let uris: Vec<&str> = local[3]["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert_eq!(uris, ["giraph://status", "giraph://tools", "giraph://report"]);

    let status = s.call("graph_status", json!({}));
    let read = s.rpc("resources/read", json!({"uri": "giraph://status"}));
    let text = read["result"]["contents"][0]["text"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        status["result"]["structuredContent"]
    );
    let guide = s.rpc("resources/read", json!({"uri": "giraph://tools"}));
    assert!(
        guide["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("`impact`")
    );
    // add-orientation-report D8: the report resource holds the `text` of the tool.
    let report = s.call("graph_report", json!({}));
    let page = report["result"]["structuredContent"]["text"].as_str().unwrap();
    assert!(page.starts_with("# giraph report\n"), "{report}");
    let read = s.rpc("resources/read", json!({"uri": "giraph://report"}));
    assert_eq!(read["result"]["contents"][0]["text"].as_str().unwrap(), page);
    assert_eq!(read["result"]["contents"][0]["mimeType"], json!("text/markdown"));
    let unknown = s.rpc("resources/read", json!({"uri": "giraph://nope"}));
    assert_eq!(unknown["error"]["code"], json!(-32002), "{unknown}");
}

/// Spec scenarios "Unknown project" and "Absent project with two projects",
/// the per-project resources, and the D6 start checks.
#[test]
fn projects_and_their_resources() {
    let e = Env::new();
    let a = project(&e, "a");
    let b = project(&e, "b");
    let pa = format!("a={}", a.display());
    let pb = format!("b={}", b.display());
    let s = serve(
        &e,
        e.root().as_path(),
        &["--store", "memory:", "--project", &pa, "--project", &pb],
        &[],
    );
    let start = std::fs::read_to_string(&s.log).unwrap();
    assert!(start.contains("/mcp (projects: a, b)"), "{start}");
    let list = s.rpc("tools/list", json!({}));
    let schema = &list["result"]["tools"][0]["inputSchema"];
    assert_eq!(schema["properties"]["project"]["enum"], json!(["a", "b"]), "{list}");
    assert!(schema["required"].as_array().unwrap().contains(&json!("project")));
    let absent = s.call("graph_status", json!({}));
    assert_eq!(absent["result"]["isError"], json!(true), "{absent}");
    let unknown = s.call("graph_status", json!({"project": "other"}));
    assert_eq!(unknown["result"]["isError"], json!(true), "{unknown}");
    for p in ["a", "b"] {
        let st = s.call("graph_status", json!({"project": p}));
        assert_eq!(st["result"]["isError"], json!(false), "{st}");
        let read = s.rpc("resources/read", json!({"uri": format!("giraph://status/{p}")}));
        let text = read["result"]["contents"][0]["text"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(text).unwrap(),
            st["result"]["structuredContent"]
        );
    }
    let rep = s.rpc("resources/read", json!({"uri": "giraph://report/b"}));
    let via_tool = s.call("graph_report", json!({"project": "b"}));
    assert_eq!(
        rep["result"]["contents"][0]["text"], via_tool["result"]["structuredContent"]["text"],
        "{rep}"
    );
    let uris: Vec<String> = s.rpc("resources/list", json!({}))["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        uris,
        [
            "giraph://status",
            "giraph://tools",
            "giraph://report",
            "giraph://status/a",
            "giraph://status/b",
            "giraph://report/a",
            "giraph://report/b"
        ]
    );

    let tok = [("GIRAPH_MCP_TOKEN", TOKEN)];
    let shared = format!("sqlite:{}", e.root().join("one-store").display());
    let (code, err) = status_of(
        &e,
        &e.root(),
        &[
            "--http",
            "127.0.0.1:0",
            "--store",
            &shared,
            "--project",
            &pa,
            "--project",
            &pb,
        ],
        &tok,
    );
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("one store location"), "{err}");
    let (code, err) = status_of(
        &e,
        &e.root(),
        &["--http", "127.0.0.1:0", "--vectors", "memory:", "--project", &pa],
        &tok,
    );
    assert_eq!(code, 1, "{err}");
}

/// Spec scenario "Idle connections": 64 silent peers hold every permit
/// until the header read timeout (1 s here) closes them.
#[test]
fn idle_connections_time_out() {
    let e = Env::new();
    let src = project(&e, "src");
    let s = serve(
        &e,
        &src,
        &["--store", "memory:"],
        &[("GIRAPH_MCP_HEADER_TIMEOUT_MS", "1000")],
    );
    let idle: Vec<TcpStream> = (0..64).map(|_| TcpStream::connect(s.addr).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(200));
    let t0 = Instant::now();
    let st = s.call("graph_status", json!({}));
    assert_eq!(st["result"]["isError"], json!(false), "{st}");
    assert!(
        t0.elapsed() > Duration::from_millis(500),
        "the call did not wait: {:?}",
        t0.elapsed()
    );
    let mut first = &idle[0];
    first.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(
        first.read(&mut [0; 16]).unwrap(),
        0,
        "the server closed the idle connection"
    );
}

/// The deadline over HTTP, and a client that closes its request during a
/// call: the server drops the call and keeps serving.
#[test]
fn deadline_and_closed_request() {
    let e = Env::new();
    let src = project(&e, "src");
    let s = serve(
        &e,
        &src,
        &["--store", "memory:"],
        &[("GIRAPH_MCP_PAUSE_MS", "3000"), ("GIRAPH_MCP_DEADLINE_SECS", "1")],
    );
    let r = s.call("graph_status", json!({}));
    assert_eq!(r["result"]["isError"], json!(true), "{r}");
    assert_eq!(r["result"]["content"][0]["text"], json!("timed out"));
    let body = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
                      "params": {"name": "graph_status", "arguments": {}}})
    .to_string();
    let mut c = TcpStream::connect(s.addr).unwrap();
    let head = s.head("/mcp", &format!("Authorization: Bearer {TOKEN}\r\n"));
    write!(c, "{head}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(c);
    // The close cancels the call (the request token reaches `context.ct`),
    // before the deadline of 1 s could end it as `timed out`.
    let text = || std::fs::read_to_string(&s.log).unwrap_or_default();
    assert!(wait_until(WAIT, || text().contains("call cancelled")), "{}", text());
    assert_eq!(s.rpc("ping", json!({}))["result"], json!({}));
}

/// D2 shutdown: SIGTERM stops the server, an open call still gets its
/// answer, and the process exits with status 0 within one deadline.
#[cfg(unix)]
#[test]
fn sigterm_lets_an_open_call_finish() {
    let e = Env::new();
    let src = project(&e, "src");
    let mut s = serve(
        &e,
        &src,
        &["--store", "memory:"],
        &[("GIRAPH_MCP_PAUSE_MS", "1500"), ("GIRAPH_MCP_DEADLINE_SECS", "5")],
    );
    let (addr, head) = (s.addr, s.head("/mcp", &format!("Authorization: Bearer {TOKEN}\r\n")));
    let call = std::thread::spawn(move || {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": {"name": "graph_status", "arguments": {}}});
        raw(addr, &head, &body.to_string())
    });
    std::thread::sleep(Duration::from_millis(300));
    let t0 = Instant::now();
    let kill = std::process::Command::new("kill")
        .args(["-TERM", &s.child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let (code, _, body) = call.join().unwrap();
    assert_eq!(code, 200, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["result"]["isError"], json!(false), "{v}");
    let mut exit = None;
    assert!(wait_until(Duration::from_secs(10), || {
        exit = s.child.try_wait().unwrap();
        exit.is_some()
    }));
    assert_eq!(exit.unwrap().code(), Some(0));
    assert!(t0.elapsed() < Duration::from_secs(5 + 2), "{:?}", t0.elapsed());
}

/// D6: two source worktrees of one repository share the default `sqlite:`
/// directory, with different slots, so they serve together.
#[test]
fn two_worktrees_of_one_repository() {
    let e = Env::new();
    let a = project(&e, "a");
    let wt = e.root().join("a-wt");
    e.git(&a, &["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "topic"]);
    let (pa, pw) = (format!("a={}", a.display()), format!("w={}", wt.display()));
    let s = serve(&e, e.root().as_path(), &["--project", &pa, "--project", &pw], &[]);
    let slots: Vec<Value> = ["a", "w"]
        .iter()
        .map(|p| {
            let st = s.call("graph_status", json!({"project": p}));
            assert_eq!(st["result"]["isError"], json!(false), "{st}");
            st["result"]["structuredContent"]["view"]["slot"].clone()
        })
        .collect();
    assert_ne!(slots[0], slots[1], "{slots:?}");
}

/// Task 3.4: a ping gets its answer while the first call of a project opens
/// it; the open pauses inside its blocking closure.
#[test]
fn ping_during_a_project_open() {
    let e = Env::new();
    let a = project(&e, "a");
    let pa = format!("a={}", a.display());
    let s = serve(
        &e,
        &e.root(),
        &["--store", "memory:", "--project", &pa],
        &[("GIRAPH_MCP_OPEN_PAUSE_MS", "3000")],
    );
    let (addr, head) = (s.addr, s.head("/mcp", &format!("Authorization: Bearer {TOKEN}\r\n")));
    let call = std::thread::spawn(move || {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": {"name": "graph_status", "arguments": {}}});
        raw(addr, &head, &body.to_string())
    });
    std::thread::sleep(Duration::from_millis(500));
    let t0 = Instant::now();
    assert_eq!(s.rpc("ping", json!({}))["result"], json!({}));
    assert!(
        t0.elapsed() < Duration::from_millis(1500),
        "ping waited for the open: {:?}",
        t0.elapsed()
    );
    let (code, _, body) = call.join().unwrap();
    assert_eq!(code, 200);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["result"]["isError"], json!(false), "{v}");
}

/// D3: no git child process sees `GIRAPH_MCP_TOKEN`. A `git` wrapper first
/// on `PATH` records the environment of each git child.
#[cfg(unix)]
#[test]
fn no_token_in_git_children() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let src = project(&e, "src");
    let real = std::process::Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    let real = String::from_utf8(real.stdout).unwrap().trim().to_owned();
    let bin = e.root().join("wrap");
    std::fs::create_dir(&bin).unwrap();
    let rec = e.root().join("git-env.log");
    let script = bin.join("git");
    std::fs::write(
        &script,
        format!("#!/bin/sh\nenv >> '{}'\nexec '{real}' \"$@\"\n", rec.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let s = serve(&e, &src, &["--store", "memory:"], &[("PATH", &path)]);
    assert_eq!(s.call("graph_status", json!({}))["result"]["isError"], json!(false));
    let seen = std::fs::read_to_string(&rec).unwrap();
    assert!(seen.contains("PATH="), "the wrapper ran");
    assert!(
        !seen.contains("GIRAPH_MCP_TOKEN") && !seen.contains(TOKEN),
        "a git child saw the token"
    );
}

fn sha256(text: &str) -> String {
    use sha2::Digest;
    let hex: String = sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// add-mcp-served-skill: spec scenarios "List the skill", "Digest matches the
/// read", "Unknown skill", "Same bytes as the install", and "Protocol version
/// 2026-07-28", on both transports and both lifecycles.
#[test]
fn skill_on_both_transports_and_lifecycles() {
    const URI: &str = "skill://giraph/SKILL.md";
    let e = Env::new();
    let src = project(&e, "src");
    let msg =
        |id: i64, method: &str, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let init = json!({"protocolVersion": VERSION, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}});
    let ext = json!({"io.modelcontextprotocol/skills": {}});

    // Standard input and output, `initialize` lifecycle.
    let old = stdio(
        &e,
        &src,
        &[
            msg(0, "initialize", init.clone()),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            msg(1, "skills/list", json!({})),
            msg(2, "skills/get", json!({"uri": URI})),
            msg(3, "skills/get", json!({"uri": "skill://other/SKILL.md"})),
            msg(4, "resources/read", json!({"uri": URI})),
            msg(5, "skills/nope", json!({})),
            msg(6, "resources/list", json!({})),
        ],
    );
    assert_eq!(old[0]["result"]["capabilities"]["extensions"], ext, "{}", old[0]);
    let list = &old[1]["result"];
    assert_eq!(list["resultType"], json!("complete"), "{list}");
    assert_eq!(list["cacheScope"], json!("public"), "{list}");
    assert_eq!(list["ttlMs"], json!(300_000), "{list}");
    assert_eq!(list["skills"].as_array().unwrap().len(), 1, "{list}");
    let entry = &list["skills"][0];
    assert_eq!(entry["uri"], json!(URI));
    assert_eq!(entry["frontmatter"]["name"], json!("giraph"));
    assert_eq!(old[2]["result"]["skill"], *entry, "{}", old[2]);
    assert_eq!(old[3]["error"]["code"], json!(-32602), "{}", old[3]);
    let content = &old[4]["result"]["contents"][0];
    assert_eq!(content["mimeType"], json!("text/markdown"), "{}", old[4]);
    let text = content["text"].as_str().unwrap();
    assert_eq!(
        entry["resources"],
        json!([{"uri": URI, "digest": sha256(text), "size": text.len()}])
    );
    assert_eq!(old[5]["error"]["code"], json!(-32601), "{}", old[5]);
    assert!(!old[6].to_string().contains(URI), "listed: {}", old[6]);

    // Standard input and output, inline `_meta` at 2026-07-28.
    let new = stdio(
        &e,
        &src,
        &[
            msg(0, "server/discover", meta(json!({}))),
            msg(1, "skills/list", meta(json!({}))),
            msg(2, "skills/get", meta(json!({"uri": URI}))),
            msg(3, "resources/read", meta(json!({"uri": URI}))),
            msg(4, "resources/read", meta(json!({"uri": "giraph://nope"}))),
            msg(5, "skills/get", meta(json!({"uri": "skill://other/SKILL.md"}))),
        ],
    );
    assert_eq!(new[0]["result"]["capabilities"]["extensions"], ext, "{}", new[0]);
    assert_eq!(new[1]["result"], *list, "{}", new[1]);
    assert_eq!(new[2]["result"], old[2]["result"], "{}", new[2]);
    assert_eq!(new[3]["result"]["contents"], old[4]["result"]["contents"], "{}", new[3]);
    // The modified "MCP resources" rule: -32602 at 2026-07-28.
    assert_eq!(new[4]["error"]["code"], json!(-32602), "{}", new[4]);
    assert_eq!(new[5]["error"]["code"], json!(-32602), "{}", new[5]);

    // A directory with no graph repository serves the skill too.
    let plain = e.root().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let none = stdio(
        &e,
        &plain,
        &[
            msg(0, "initialize", init.clone()),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            msg(1, "skills/list", json!({})),
            msg(2, "resources/read", json!({"uri": URI})),
        ],
    );
    assert_eq!(none[1]["result"], *list, "{}", none[1]);
    assert_eq!(none[2]["result"], old[4]["result"], "{}", none[2]);

    // HTTP, both lifecycles.
    let s = serve(&e, &src, &["--store", "memory:"], &[]);
    assert_eq!(s.rpc("initialize", init)["result"]["capabilities"]["extensions"], ext);
    assert_eq!(s.rpc("skills/list", json!({}))["result"], *list);
    let discover = s.rpc_new("server/discover", None, json!({}));
    assert_eq!(discover["result"]["capabilities"]["extensions"], ext, "{discover}");
    assert_eq!(s.rpc_new("skills/list", None, json!({}))["result"], *list);
    let read = s.rpc_new("resources/read", Some(URI), json!({"uri": URI}));
    assert_eq!(read["result"]["contents"], old[4]["result"]["contents"], "{read}");

    // The same bytes as the installed file.
    let o = e.giraph(&src, &["agent", "install", "--platform", "claude"], &[]);
    assert!(o.status.success(), "install: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        std::fs::read_to_string(src.join(".claude/skills/giraph/SKILL.md")).unwrap(),
        text
    );
}
