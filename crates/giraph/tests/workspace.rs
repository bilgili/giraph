//! `giraph mcp --workspace` (add-multi-repo-graph test plan): the open
//! rules at the start, the default repository, the routing, the fan-out and
//! its parts, the cross-repository links, the size cut, and isolation. The
//! fixtures are Python, because an `IMPORTS` link needs `.` module paths.
#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};

use common::{Daemon, Env, WAIT, wait_until, write};
use giraph::serve::registry::Registry;
use giraph::serve::{self, Session, Writes};
use serde_json::{Map, Value, json};

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// A source repository `<root>/<name>` with `files`, one commit, and
/// `giraph init` (graph repository `<root>/<name>-graph`).
fn repo(e: &Env, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = e.root().join(name);
    std::fs::create_dir(&dir).unwrap();
    e.git(&dir, &["init", "-q", "-b", "main"]);
    for (p, t) in files {
        write(&dir, p, t);
    }
    e.commit(&dir, "one");
    let out = e.giraph(&dir, &["init"], &[]);
    assert!(
        out.status.success(),
        "init {name}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    dir
}

const CORE: &[(&str, &str)] = &[
    ("core/__init__.py", ""),
    (
        "core/parser.py",
        "def parse(x):\n    return x\n\ndef c1():\n    return 1\n\ndef c2():\n    return c1()\n\ndef c3():\n    return c2()\n",
    ),
    // `core` names `app.main.run`, but does not depend on `app`.
    (
        "core/back.py",
        "import app.main\n\ndef back():\n    return app.main.run()\n",
    ),
];

const APP: &[(&str, &str)] = &[
    ("app/__init__.py", ""),
    (
        "app/main.py",
        "from core.parser import parse, c1, c3\n\ndef run():\n    return parse(1)\n\ndef a1():\n    return c1()\n\ndef a2():\n    c3()\n    return a1()\n",
    ),
    ("app/x.js", "function go() {\n  parse(1);\n}\n"),
];

const CLI: &[(&str, &str)] = &[
    ("cli/__init__.py", ""),
    (
        "cli/main.py",
        "from app.main import run\nfrom core.parser import parse\n\ndef main():\n    return run()\n\ndef extra():\n    return parse(2)\n",
    ),
];

/// The workspace file `<root>/ws/w.toml`: `cli -> app -> core`.
fn three(e: &Env) -> PathBuf {
    repo(e, "core", CORE);
    repo(e, "app", APP);
    repo(e, "cli", CLI);
    ws(
        e,
        "[[repo]]\nname = \"core\"\npath = \"../core\"\n\n[[repo]]\nname = \"app\"\npath = \"../app\"\ndepends_on = [\"core\"]\n\n[[repo]]\nname = \"cli\"\npath = \"../cli\"\ndepends_on = [\"app\"]\n",
    )
}

fn ws(e: &Env, text: &str) -> PathBuf {
    let dir = e.root().join("ws");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("w.toml");
    std::fs::write(&f, text).unwrap();
    f
}

async fn open(file: &Path, cwd: &Path) -> Session {
    Session::workspace(file, cwd, Some("memory:"), None, None, Writes::No)
        .await
        .unwrap()
}

async fn call(s: &Session, tool: &str, args: Value) -> Value {
    s.call(tool, &obj(args))
        .await
        .unwrap_or_else(|e| panic!("{tool}: {}", e.0))
}

async fn fail(s: &Session, tool: &str, args: Value) -> String {
    match s.call(tool, &obj(args.clone())).await {
        Ok(v) => panic!("{tool} {args} did not fail: {v}"),
        Err(e) => e.0,
    }
}

/// `[name, depth]` of each item of a `names` part.
fn names(part: &Value) -> Vec<(String, u64)> {
    part["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no items: {part}"))
        .iter()
        .map(|i| (i["name"].as_str().unwrap().to_owned(), i["depth"].as_u64().unwrap_or(0)))
        .collect()
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

/// Spec scenarios "Call into a dependency", "Undeclared dependency",
/// "Transitive impact", "No transitive link", "Shorter path inside a
/// dependent", "Dependent with no hit", and the `IMPORTS` link, the
/// language family, and the argument rules (tests 7, 9 to 12, 16).
#[test]
fn links_follow_declared_dependencies() {
    let e = Env::new();
    let file = three(&e);
    rt().block_on(async {
        let s = open(&file, &e.root()).await;
        let parse = json!({"qn": "parse", "file": "core/parser.py", "repo": "core", "include_unproven": true, "dependents": true});
        let mut a = parse.clone();
        a["shape"] = json!("names");
        let callers = call(&s, "callers", a.clone()).await;
        assert_eq!(keys(&callers["repos"]), ["app", "core"], "no part for cli: {callers}");
        assert_eq!(keys(&callers["view"]), ["app", "core"]);
        let app: Vec<String> = names(&callers["repos"]["app"]).into_iter().map(|(n, _)| n).collect();
        assert!(app.contains(&"run".to_owned()) && !app.contains(&"go".to_owned()), "{callers}");
        let full = call(&s, "callers", parse.clone()).await;
        let run = full["repos"]["app"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["node"]["name"] == json!("run"))
            .unwrap_or_else(|| panic!("{full}"));
        assert_eq!(run["strength"], json!("unproven"), "{run}");
        // The language family: a JavaScript caller only with cross_language.
        a["cross_language"] = json!(true);
        let cross = call(&s, "callers", a).await;
        assert!(names(&cross["repos"]["app"]).iter().any(|(n, _)| n == "go"), "{cross}");
        // A dependent with no hit gives an empty page.
        let c2 = call(
            &s,
            "callers",
            json!({"qn": "c2", "file": "core/parser.py", "repo": "core", "include_unproven": true, "dependents": true}),
        )
        .await;
        assert_eq!(c2["repos"]["app"], json!({"items": [], "truncated": false}), "{c2}");

        // Transitive impact: run at depth 1 in app, main at depth 2 in cli;
        // extra names core.parser.parse, but cli lists only app.
        let mut i = parse.clone();
        i["shape"] = json!("names");
        let imp = call(&s, "impact", i).await;
        assert_eq!(keys(&imp["repos"]), ["app", "cli", "core"], "{imp}");
        let app = names(&imp["repos"]["app"]);
        assert!(app.contains(&("run".into(), 1)), "{imp}");
        let cli = names(&imp["repos"]["cli"]);
        assert!(cli.contains(&("main".into(), 2)), "{imp}");
        assert!(!cli.iter().any(|(n, _)| n == "extra"), "{imp}");
        // The IMPORTS link: the Module node of app/main.py, kinds absent.
        let modules: Vec<&Value> = imp["repos"]["app"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == json!("Module"))
            .collect();
        assert!(modules.iter().any(|m| m["file"] == json!("app/main.py")), "{imp}");

        // Shorter path inside a dependent: a1 names c1, a2 names c3 and calls a1.
        let c1 = call(
            &s,
            "impact",
            json!({"qn": "c1", "file": "core/parser.py", "repo": "core", "include_unproven": true,
                   "dependents": true, "depth": 3, "shape": "names"}),
        )
        .await;
        let app = names(&c1["repos"]["app"]);
        assert!(app.contains(&("a1".into(), 1)) && app.contains(&("a2".into(), 2)), "{c1}");

        // Undeclared dependency: core names app.main.run, but no part for core.
        let run = call(
            &s,
            "impact",
            json!({"qn": "run", "file": "app/main.py", "repo": "app", "include_unproven": true, "dependents": true}),
        )
        .await;
        assert_eq!(keys(&run["repos"]), ["app", "cli"], "{run}");

        // The argument rules.
        let mut no = parse.clone();
        no["include_unproven"] = json!(false);
        assert!(fail(&s, "callers", no).await.contains("dependents needs include_unproven"));
        let star = fail(&s, "callers", json!({"qn": "parse", "repo": "*"})).await;
        assert!(star.contains("repo \"*\" is valid only for graph_status and search_nodes"), "{star}");
        let unknown = fail(&s, "search_nodes", json!({"query": "x", "repo": "nope"})).await;
        assert_eq!(unknown, "unknown repo nope; valid: app, cli, core");
        let dep = fail(&s, "callees", json!({"qn": "run", "repo": "app", "dependents": true})).await;
        assert!(dep.starts_with("unknown argument dependents"), "{dep}");
        let typed = fail(&s, "impact", json!({"qn": "parse", "repo": "core", "include_unproven": "true", "dependents": true})).await;
        assert_eq!(typed, "include_unproven must be a boolean");
        // A failure of the home repository is a tool error, not a part.
        for tool in ["callers", "impact"] {
            let home = json!({"qn": "nope", "repo": "core", "include_unproven": true, "dependents": true});
            fail(&s, tool, home).await;
        }
        // No default repository: the server starts outside each repository.
        let none = fail(&s, "search_nodes", json!({"query": "parse"})).await;
        assert!(none.starts_with("repo is required: ") && none.ends_with("valid: app, cli, core"), "{none}");

        // A routed call: the view map has only the routed repository.
        let routed = call(&s, "search_nodes", json!({"query": "parse", "repo": "core"})).await;
        assert_eq!(keys(&routed["view"]), ["core"], "{routed}");
        assert!(routed["items"].as_array().is_some_and(|v| !v.is_empty()), "{routed}");

        // Determinism: the same fan-out twice gives the same bytes.
        let star = json!({"query": "parse", "repo": "*"});
        let one = serde_json::to_vec(&call(&s, "search_nodes", star.clone()).await).unwrap();
        let two = serde_json::to_vec(&call(&s, "search_nodes", star).await).unwrap();
        assert_eq!(one, two);

        // The schemas: repo with the names, "*" only where valid, dependents.
        let tools = s.tools();
        let schema = |n: &str| tools.iter().find(|t| t.0 == n).unwrap().2.clone();
        assert_eq!(schema("search_nodes")["properties"]["repo"]["enum"], json!(["app", "cli", "core", "*"]));
        assert_eq!(schema("callers")["properties"]["repo"]["enum"], json!(["app", "cli", "core"]));
        assert!(schema("impact")["properties"]["dependents"].is_object());
        assert!(schema("callees")["properties"].get("dependents").is_none());
        let desc = tools.iter().find(|t| t.0 == "impact").unwrap().1;
        assert!(desc.contains("8,000 of these name edges in each repository"), "{desc}");
        s.close().await;
    });
}

/// Spec scenarios "Search in all repositories", "Part equals a
/// single-repository answer", "View map", and "No workspace" (tests 5, 6).
#[test]
fn parts_equal_single_repository_answers() {
    let e = Env::new();
    repo(&e, "core", &[("core/parser.py", "def parse(x):\n    return x\n")]);
    repo(&e, "app", &[("app/main.py", "def parse(y):\n    return y\n")]);
    let file = ws(
        &e,
        "[[repo]]\nname = \"app\"\npath = \"../app\"\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\n",
    );
    rt().block_on(async {
        let s = open(&file, &e.root()).await;
        let args = json!({"query": "parse", "repo": "*"});
        let all = call(&s, "search_nodes", args).await;
        assert_eq!(keys(&all["repos"]), ["app", "core"]);
        assert_eq!(keys(&all["view"]), ["app", "core"]);
        let single = serve::open(&e.root().join("core"), Some("memory:")).await.unwrap();
        let mut one = call(&single, "search_nodes", json!({"query": "parse"})).await;
        one.as_object_mut().unwrap().remove("view");
        assert_eq!(all["repos"]["core"], one);
        let st = call(&s, "graph_status", json!({"repo": "*"})).await;
        for r in ["app", "core"] {
            assert_eq!(st["view"][r].as_object().unwrap().len(), 8, "{st}");
            assert!(st["repos"][r]["counts"].is_object(), "{st}");
        }
        // No workspace: repo is an unknown argument, and no schema has it.
        let e2 = single
            .call("search_nodes", &obj(json!({"query": "x", "repo": "*"})))
            .await
            .unwrap_err();
        assert!(e2.0.starts_with("unknown argument repo; valid arguments: "), "{}", e2.0);
        assert!(single.tools().iter().all(|t| t.2["properties"].get("repo").is_none()));
        // D13: the single-mode tool list is the list of `tools::list`.
        let mut want = serve::tools::list();
        want.retain(|t| t.0 != "record_finding");
        let got: Vec<_> = single
            .tools()
            .into_iter()
            .filter(|t| t.0 != "semantic_search")
            .collect();
        assert_eq!(got, want);
        // D13: single-mode `impact` resolves the node before the later arguments.
        let plain = single.call("impact", &obj(json!({"qn": "nope"}))).await.unwrap_err();
        for bad in [
            json!({"qn": "nope", "depth": "x"}),
            json!({"qn": "nope", "include_unproven": 1}),
        ] {
            let e = single.call("impact", &obj(bad)).await.unwrap_err();
            assert_eq!(e.0, plain.0);
        }
        // The status resource reads every repository.
        assert_eq!(s.status_args(), obj(json!({"repo": "*"})));
        assert!(single.status_args().is_empty());
        let reg = Registry::single(s);
        let (_, body) = reg.read("giraph://status").await.unwrap().unwrap();
        let status: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(keys(&status["repos"]), ["app", "core"], "{status}");
        assert_eq!(keys(&status["view"]), ["app", "core"], "{status}");
    });
}

/// `graph_report` and `giraph://report/<repo>` (add-orientation-report on
/// a workspace): `repo` selects the repository, through `on_view`, and the
/// page equals the single-repository page.
#[test]
fn graph_report_takes_repo() {
    let e = Env::new();
    repo(&e, "core", &[("core/parser.py", "def parse(x):\n    return x\n")]);
    repo(&e, "app", &[("app/main.py", "def run(y):\n    return y\n")]);
    let file = ws(
        &e,
        "[[repo]]\nname = \"app\"\npath = \"../app\"\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\n",
    );
    rt().block_on(async {
        let s = open(&file, &e.root()).await;
        let schema = s.tools().into_iter().find(|t| t.0 == "graph_report").unwrap().2;
        assert_eq!(schema["properties"]["repo"]["enum"], json!(["app", "core"]), "{schema}");
        let core = call(&s, "graph_report", json!({"repo": "core"})).await;
        assert_eq!(keys(&core["view"]), ["core"], "{core}");
        assert_eq!(core["view"]["core"]["working"], json!("ignored"), "{core}");
        let single = serve::open(&e.root().join("core"), Some("memory:")).await.unwrap();
        let one = call(&single, "graph_report", json!({})).await;
        assert_eq!(core["text"], one["text"]);
        let app = call(&s, "graph_report", json!({"repo": "app"})).await;
        assert_ne!(app["text"], core["text"]);
        let e1 = fail(&s, "graph_report", json!({})).await;
        assert!(e1.contains("valid: app, core"), "{e1}");
        assert!(
            fail(&s, "graph_report", json!({"repo": "*"}))
                .await
                .contains("repo \"*\"")
        );
        let reg = Registry::single(s);
        let uris: Vec<String> = reg.resources().into_iter().map(|r| r.0).collect();
        assert!(uris.contains(&"giraph://report/app".to_owned()), "{uris:?}");
        assert!(uris.contains(&"giraph://report/core".to_owned()), "{uris:?}");
        let (mime, body) = reg.read("giraph://report/core").await.unwrap().unwrap();
        assert_eq!((mime, body.as_str()), ("text/markdown", one["text"].as_str().unwrap()));
        // No default repository: the bare URI fails as the tool does.
        assert!(reg.read("giraph://report").await.unwrap().is_err());
        assert!(reg.read("giraph://report/nope").await.is_none());
        assert!(reg.read("giraph://status/core").await.is_none());
    });
}

/// Spec scenario "Linked worktree as default" (test 4).
#[test]
fn linked_worktree_is_the_default_repository() {
    let e = Env::new();
    let app = repo(&e, "app", &[("app/main.py", "def run():\n    return 1\n")]);
    repo(&e, "core", &[("core/parser.py", "def parse(x):\n    return x\n")]);
    let wt = e.root().join("app-wt");
    e.git(&app, &["worktree", "add", "-q", "-b", "other", wt.to_str().unwrap()]);
    write(
        &wt,
        "app/main.py",
        "def run():\n    return 2\n\ndef more():\n    return 3\n",
    );
    let head = e.commit(&wt, "two");
    let file = ws(
        &e,
        "[[repo]]\nname = \"app\"\npath = \"../app\"\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\n",
    );
    rt().block_on(async {
        let s = open(&file, &wt).await;
        let st = call(&s, "graph_status", json!({})).await;
        assert_eq!(st["view"]["app"]["source_head"], json!(head), "{st}");
        assert_eq!(st["view"]["app"]["exact"], json!(true), "{st}");
    });
}

/// Spec scenarios "Commit in one repository", "Watcher in one
/// repository", and "Failed repository in the walk", and a part that fails
/// (tests 8, 13, 14). The walk is `core -> bad -> app`.
#[test]
fn repositories_stay_apart() {
    let e = Env::new();
    let core = repo(&e, "core", &[("core/parser.py", "def parse(x):\n    return x\n")]);
    let app = repo(&e, "app", &[("app/main.py", "def run():\n    return 1\n")]);
    // A repository whose HEAD has no graph commit on its first-parent chain.
    let bad = repo(&e, "bad", &[("bad.py", "def b():\n    return 1\n")]);
    e.git(&bad, &["checkout", "-q", "--orphan", "lone"]);
    write(&bad, "bad.py", "def c():\n    return 2\n");
    e.commit_nohook(&bad, "lone");
    let file = ws(
        &e,
        "[[repo]]\nname = \"app\"\npath = \"../app\"\ndepends_on = [\"bad\"]\n\n[[repo]]\nname = \"bad\"\npath = \"../bad\"\ndepends_on = [\"core\"]\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\n",
    );
    let d = Daemon::start(&e, &core, &[]);
    write(
        &core,
        "core/parser.py",
        "def parse(x):\n    return x\n\ndef added():\n    return 2\n",
    );
    let working = e.root().join("core-graph/deltas/WORKING.jsonl");
    assert!(wait_until(WAIT, || working.exists()), "no WORKING.jsonl:\n{}", d.log());
    rt().block_on(async {
        let s = Session::workspace(&file, &e.root(), None, None, None, Writes::No)
            .await
            .unwrap();
        let st = call(&s, "graph_status", json!({"repo": "*"})).await;
        assert_eq!(keys(&st["view"]), ["app", "core"], "no view for the failed part: {st}");
        assert!(st["repos"]["bad"]["error"].is_string(), "{st}");
        assert_eq!(st["view"]["core"]["working"], json!("applied"), "{st}");
        assert_eq!(st["view"]["app"]["working"], json!("absent"), "{st}");
        // The overlay edit of the watcher is in the core part.
        let added = call(&s, "search_nodes", json!({"query": "added", "repo": "*"})).await;
        assert!(added["repos"]["core"]["items"].as_array().is_some_and(|v| !v.is_empty()), "{added}");
        // A dependent that fails is an error part; the part after it in the
        // walk got no targets from it, so it is a lower bound.
        let a = json!({"qn": "parse", "file": "core/parser.py", "repo": "core", "include_unproven": true, "dependents": true});
        let cal = call(&s, "callers", a.clone()).await;
        assert!(cal["repos"]["bad"]["error"].is_string(), "{cal}");
        let imp = call(&s, "impact", a).await;
        assert!(imp["repos"]["bad"]["error"].is_string(), "{imp}");
        assert_eq!(imp["repos"]["app"]["truncated"], json!(true), "{imp}");
        assert_eq!(imp["repos"]["core"]["truncated"], json!(false), "{imp}");
        let core_rev = st["view"]["core"]["graph_rev"].clone();
        let slot = e.root().join("core-graph/.git/giraph/index/main.sqlite");
        let before = std::fs::read(&slot).unwrap();
        write(&app, "app/main.py", "def run():\n    return 2\n");
        let head = e.commit(&app, "two");
        let st = call(&s, "graph_status", json!({"repo": "*"})).await;
        assert_eq!(st["view"]["app"]["source_head"], json!(head), "{st}");
        assert_eq!(st["view"]["core"]["graph_rev"], core_rev, "{st}");
        assert_eq!(std::fs::read(&slot).unwrap(), before, "the slot of core is unchanged");
        s.close().await;
    });
    drop(d);
}

/// Spec scenario "Large fan-out" (test 15).
#[test]
fn a_large_fan_out_fits_the_limit() {
    let e = Env::new();
    let long = "x".repeat(2500);
    let body: String = (0..300)
        .map(|i| format!("def f{long}{i}():\n    return {i}\n\n"))
        .collect();
    repo(&e, "core", &[("core/big.py", &body)]);
    repo(&e, "app", &[("app/big.py", &body)]);
    let file = ws(
        &e,
        "[[repo]]\nname = \"app\"\npath = \"../app\"\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\n",
    );
    rt().block_on(async {
        let s = open(&file, &e.root()).await;
        let v = call(
            &s,
            "search_nodes",
            json!({"query": "fxxx", "repo": "*", "shape": "brief", "limit": 500}),
        )
        .await;
        let size = serde_json::to_vec(&v).unwrap().len();
        assert!(size <= 1 << 20, "{size} bytes");
        for r in ["app", "core"] {
            assert_eq!(v["repos"][r]["truncated"], json!(true), "{r}");
            assert!(!v["repos"][r]["groups"].as_array().unwrap().is_empty(), "{r}");
        }
    });
}

fn mcp(e: &Env, dir: &Path, args: &[&str]) -> std::process::Output {
    let mut all = vec!["mcp"];
    all.extend_from_slice(args);
    e.giraph(dir, &all, &[])
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Spec scenarios "Unknown dependency", "Dependency cycle", "Unknown key",
/// "Shared store slot", "Shared store directory and a linked worktree",
/// "Relative path", and "Workspace start" (tests 1 to 3).
#[test]
fn start_rules() {
    let e = Env::new();
    let root = e.root();
    let core = repo(&e, "core", &[("core/parser.py", "def parse(x):\n    return x\n")]);
    repo(&e, "app", &[("app/main.py", "def run():\n    return 1\n")]);
    std::fs::create_dir(root.join("plain")).unwrap();
    e.git(&root.join("plain"), &["init", "-q"]);
    let two = "[[repo]]\nname = \"app\"\npath = \"../app\"\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\n";
    let cases: &[(&str, &str)] = &[
        (
            "[[repo]]\nname = \"app\"\npath = \"../app\"\ndepends_on = [\"core\"]\n",
            "workspace ws/w.toml: repo \"app\": depends_on names unknown repo \"core\"",
        ),
        (
            "[[repo]]\nname = \"app\"\npath = \"../app\"\ndepends_on = [\"core\"]\n\n[[repo]]\nname = \"core\"\npath = \"../core\"\ndepends_on = [\"app\"]\n",
            "workspace ws/w.toml: dependency cycle app -> core -> app",
        ),
        (
            "[[repo]]\nname = \"app\"\npath = \"../app\"\ndepend_on = []\n",
            "workspace ws/w.toml: repo \"app\": unknown key \"depend_on\"",
        ),
        (
            "[[repo]]\nname = \"app\"\npath = \"../app\"\n\n[[repo]]\nname = \"again\"\npath = \"../app/app\"\n",
            "workspace ws/w.toml: repo \"again\" and repo \"app\" are one repository",
        ),
    ];
    for (text, want) in cases {
        ws(&e, text);
        let o = mcp(&e, &root, &["--workspace", "ws/w.toml", "--store", "memory:"]);
        assert_eq!(o.status.code(), Some(1), "{text}");
        assert!(stderr(&o).contains(want), "{want}\n{}", stderr(&o));
    }
    // A path without `giraph init`: the exact message of D3 rule 1.
    ws(&e, "[[repo]]\nname = \"plain\"\npath = \"../plain\"\n");
    let o = mcp(&e, &root, &["--workspace", "ws/w.toml"]);
    assert_eq!(o.status.code(), Some(1));
    let want = format!(
        "workspace ws/w.toml: repo \"plain\": no graph repository at {}: run \"giraph init\" there (no giraph.graphRepo key)",
        root.join("plain").display()
    );
    assert!(stderr(&o).contains(&want), "{}", stderr(&o));
    // One SQLite directory for two repositories.
    ws(&e, two);
    let dir = root.join("index");
    let store = format!("sqlite:{}", dir.display());
    let o = mcp(&e, &root, &["--workspace", "ws/w.toml", "--store", &store]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains("repo \"app\" and repo \"core\" use one store location"),
        "{}",
        stderr(&o)
    );
    // The same directory from a linked worktree of core: no slot file drops.
    let wt = root.join("core-wt");
    e.git(&core, &["worktree", "add", "-q", "-b", "w1", wt.to_str().unwrap()]);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("w1.sqlite"), b"").unwrap();
    let o = mcp(&e, &wt, &["--workspace", "../ws/w.toml", "--store", &store]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(stderr(&o).contains("repo \"app\" and repo \"core\""), "{}", stderr(&o));
    assert!(dir.join("w1.sqlite").exists(), "no slot file of the directory drops");
    // --workspace with --project is a usage error.
    let o = mcp(
        &e,
        &root,
        &[
            "--workspace",
            "ws/w.toml",
            "--http",
            "127.0.0.1:0",
            "--project",
            "a=app",
        ],
    );
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    // Relative paths: the file against the working directory, each path
    // against the directory of the file. Standard input is closed, so the
    // server exits 0 after its start lines.
    let o = mcp(&e, &core, &["--workspace", "../ws/w.toml", "--store", "memory:"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("giraph mcp: serving workspace ../ws/w.toml: app, core (default core)"),
        "{}",
        stderr(&o)
    );
    assert!(stderr(&o).contains(&format!("giraph mcp: opened {}", root.join("app-graph").display())));
}
