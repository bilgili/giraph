//! query-answer-economy D2 to D7 (task 4.1): the node reference, the search
//! field default, the `brief` shape, the search order, `total`, the data
//! rule, and the `file_graph` counts and edge files. Each call runs on the
//! plain graph, the `memory` and the `sqlite` backends, and an empty overlay
//! over `sqlite`, and every answer is byte-equal.

mod graphs;

use gg_extract::{Kind, NodeKey};
use giraph::graph::model::{Dep, Edge, EdgeKind, Graph, Node, Records, Target};
use giraph::query::overlay::Overlay;
use giraph::read::GraphRead;
use giraph::serve::tools;
use giraph::store::conformance::{folded, slot};
use giraph::store::memory::MemStore;
use giraph::store::sqlite::SqliteStore;
use giraph::store::url::ConnectOptions;
use giraph::store::{IndexStore, reset};
use graphs::block_on;
use serde_json::{Value, json};

fn node(kind: Kind, file: &str, qn: &str, sig: &str, line: u32) -> Node {
    let name = match kind {
        Kind::Module => file,
        _ => qn.rsplit('.').next().unwrap(),
    };
    Node::new(
        NodeKey::new(kind, file, qn, sig),
        name.into(),
        kind.as_str().into(),
        [line, line + 1],
        [0; 16],
        true,
    )
}

fn func(file: &str, qn: &str, line: u32) -> Node {
    node(Kind::Function, file, qn, "()", line)
}

/// The file module of a Python file: `src/a/b.py` has the QN `src.a.b`.
fn module(file: &str) -> Node {
    let qn = file.trim_end_matches(".py").replace('/', ".");
    node(Kind::Module, file, &qn, "", 1)
}

fn edge(kind: EdgeKind, from: &Node, to: Target) -> Edge {
    Edge {
        kind,
        from: from.id,
        to,
    }
}

fn graph(nodes: &[&Node], edges: Vec<Edge>) -> Graph {
    let mut g = Graph::default();
    for n in nodes {
        g.nodes.insert(n.id, (*n).clone());
    }
    g.edges.extend(edges);
    g
}

type Answer = Result<Value, String>;

async fn run<R: GraphRead>(r: &mut R, calls: &[(&str, Value)]) -> Vec<Answer> {
    let mut out = Vec::new();
    for (tool, args) in calls {
        out.push(tools::call(r, tool, args.as_object().unwrap()).await.map_err(|e| e.0));
    }
    out
}

fn text(v: &[Answer]) -> Vec<String> {
    v.iter()
        .map(|a| match a {
            Ok(v) => serde_json::to_string(v).unwrap(),
            Err(e) => format!("error: {e}"),
        })
        .collect()
}

/// The answers of `calls` on every backend; they must be byte-equal.
fn on_all(g: &Graph, calls: &[(&str, Value)]) -> Vec<Answer> {
    let tmp = tempfile::tempdir().unwrap();
    let mem = MemStore::default();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    block_on(async {
        let mut plain = g;
        let want = run(&mut plain, calls).await;
        reset(&mem, &slot("e"), "g1", &folded(g, 1)).await.unwrap();
        let got = run(&mut mem.read(&slot("e")).await.unwrap(), calls).await;
        assert_eq!(text(&got), text(&want), "memory");
        reset(&sql, &slot("e"), "g1", &folded(g, 1)).await.unwrap();
        let mut r = sql.read(&slot("e")).await.unwrap();
        assert_eq!(text(&run(&mut r, calls).await), text(&want), "sqlite");
        let mut o = Overlay::new(&mut r, Records::default()).await.unwrap();
        assert_eq!(text(&run(&mut o, calls).await), text(&want), "overlay");
        drop(r);
        sql.close().await;
        want
    })
}

fn ok(a: &Answer) -> &Value {
    a.as_ref().unwrap_or_else(|e| panic!("tool error: {e}"))
}

fn err(a: &Answer) -> &str {
    match a {
        Ok(v) => panic!("no error: {v}"),
        Err(e) => e,
    }
}

fn id(n: &Node) -> String {
    n.id.to_string()
}

/// Spec scenarios "Callers by name" and "Import path" (D2 step 2).
#[test]
fn reference_by_qn_suffix() {
    let m = module("src/skinny/bringup.py");
    let plan = func("src/skinny/bringup.py", "src.skinny.bringup.plan_bringup", 10);
    let run_ = func("src/skinny/main.py", "src.skinny.main.run", 3);
    let buffer = node(
        Kind::Class,
        "src/skinny/gfx/resources.py",
        "src.skinny.gfx.resources.Buffer",
        "",
        5,
    );
    let g = graph(
        &[&m, &plan, &run_, &buffer],
        vec![edge(EdgeKind::Calls, &run_, Target::Node(plan.id))],
    );
    let a = on_all(
        &g,
        &[
            ("callers", json!({"qn": "plan_bringup"})),
            ("callers", json!({"id": id(&plan)})),
            ("get_node", json!({"qn": "skinny.gfx.resources.Buffer"})),
            ("callers", json!({"qn": "ringup"})),
            ("get_node", json!({"qn": "bringup"})),
        ],
    );
    assert_eq!(ok(&a[0]), ok(&a[1]));
    assert_eq!(ok(&a[0])["items"][0]["node"]["name"], json!("run"));
    assert_eq!(ok(&a[2])["items"][0]["node"]["id"], json!(id(&buffer)), "{:?}", a[2]);
    assert!(
        err(&a[3]).contains("no node for qn ringup"),
        "a suffix needs a . boundary"
    );
    assert_eq!(ok(&a[4])["items"][0]["node"]["id"], json!(id(&m)), "the module QN");
}

/// Spec scenario "Two matches" (D2 steps 2 and 3).
#[test]
fn reference_with_two_matches() {
    let a_file = "src/skinny/backend_select.py";
    let b_file = "src/skinny/gfx/__init__.py";
    let a = func(a_file, "src.skinny.backend_select.select_backend", 4);
    let b = func(b_file, "src.skinny.gfx.select_backend", 7);
    let key = node(
        Kind::Variable,
        "config/backends.json",
        "config.backends.select_backend",
        "",
        2,
    );
    let caller = func("src/skinny/app.py", "src.skinny.app.main", 1);
    let g = graph(
        &[&a, &b, &key, &caller],
        vec![edge(EdgeKind::Calls, &caller, Target::Node(a.id))],
    );
    let r = on_all(
        &g,
        &[
            ("callers", json!({"qn": "select_backend"})),
            ("callers", json!({"qn": "select_backend", "file": a_file})),
            ("callers", json!({"id": id(&a)})),
            ("get_node", json!({"qn": "select_backend"})),
            ("get_node", json!({"qn": "select_backend", "kind": "Variable"})),
        ],
    );
    let e = err(&r[0]);
    assert!(e.contains("qn select_backend matches 2 nodes"), "{e}");
    assert!(e.contains(a_file) && e.contains(b_file), "{e}");
    assert!(e.contains(r#""line":4"#) && e.contains(r#""kind":"Function""#), "{e}");
    assert!(!e.contains("backends.json"), "a data node is no candidate: {e}");
    assert_eq!(ok(&r[1]), ok(&r[2]));
    assert_eq!(ok(&r[1])["items"].as_array().unwrap().len(), 1);
    let all = ok(&r[3])["items"].as_array().unwrap();
    assert_eq!(all.len(), 2, "get_node returns every candidate");
    assert_eq!(all[0]["node"]["file"], json!(a_file), "QN order");
    assert_eq!(
        ok(&r[4])["items"][0]["node"]["file"],
        json!("config/backends.json"),
        "kind shows data"
    );
}

/// Spec scenarios "Root file with a shared name", "Two nodes of one name in
/// one file", and "Edge kind in place of a node kind" (D2).
#[test]
fn reference_filters_inside_each_step() {
    let ts = func("index.ts", "f", 1);
    let py = func("pkg/__init__.py", "f", 3);
    let callee = func("pkg/__init__.py", "pkg.g", 9);
    let getter = node(Kind::Method, "widget.py", "widget.Widget.x", "(self)", 8);
    let setter = node(Kind::Method, "widget.py", "widget.Widget.x", "(self, v)", 12);
    let user = func("main.py", "main.use", 1);
    let g = graph(
        &[&ts, &py, &callee, &getter, &setter, &user],
        vec![
            edge(EdgeKind::Calls, &py, Target::Node(callee.id)),
            edge(EdgeKind::Calls, &user, Target::Node(setter.id)),
        ],
    );
    let r = on_all(
        &g,
        &[
            ("callees", json!({"qn": "f", "file": "pkg/__init__.py"})),
            ("callees", json!({"id": id(&py)})),
            ("callers", json!({"qn": "Widget.x", "file": "widget.py", "line": 12})),
            ("callers", json!({"id": id(&setter)})),
            ("callers", json!({"qn": "Widget.x", "file": "widget.py"})),
            ("callers", json!({"qn": "f", "kind": "CALLS"})),
            ("get_node", json!({"qn": "Widget.x", "line": 8})),
            ("callees", json!({"qn": "f"})),
        ],
    );
    assert_eq!(ok(&r[0]), ok(&r[1]));
    assert_eq!(ok(&r[0])["items"][0]["node"]["name"], json!("g"));
    assert_eq!(ok(&r[2]), ok(&r[3]));
    assert_eq!(ok(&r[2])["items"][0]["node"]["name"], json!("use"));
    assert!(err(&r[4]).contains("matches 2 nodes"), "{:?}", r[4]);
    assert!(err(&r[5]).contains("kinds"), "{:?}", r[5]);
    let got = ok(&r[6])["items"].as_array().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["node"]["id"], json!(id(&getter)));
    assert!(err(&r[7]).contains("qn f matches 2 nodes"), "{:?}", r[7]);
}

/// Spec scenario "Module reference" (D2 form 3), and the File form.
#[test]
fn reference_by_file_module() {
    let file = "src/skinny/backend_select.py";
    let m = module(file);
    let f = node(Kind::File, file, "src/skinny/backend_select.py.__file__", "", 1);
    let user = module("src/skinny/app.py");
    let other = module("src/skinny/other.py");
    let g = graph(
        &[&m, &f, &user, &other],
        vec![
            edge(EdgeKind::Imports, &user, Target::Node(m.id)),
            edge(EdgeKind::Imports, &other, Target::Node(user.id)),
        ],
    );
    let r = on_all(
        &g,
        &[
            (
                "impact",
                json!({"file": file, "kind": "Module", "kinds": ["IMPORTS"], "depth": 1}),
            ),
            ("impact", json!({"id": id(&m), "kinds": ["IMPORTS"], "depth": 1})),
            ("get_node", json!({"id": id(&f)})),
            ("callers", json!({"file": file, "kind": "File"})),
            ("callers", json!({"id": id(&f)})),
            ("impact", json!({"file": "nope.py", "kind": "Module"})),
            ("impact", json!({"file": file, "kind": "Function"})),
            ("impact", json!({"file": file, "kind": "Module", "line": 1})),
        ],
    );
    assert_eq!(ok(&r[0]), ok(&r[1]));
    assert_eq!(ok(&r[0])["items"].as_array().unwrap().len(), 1, "depth 1: {:?}", r[0]);
    assert_eq!(ok(&r[3]), ok(&r[4]));
    assert!(err(&r[5]).contains("no Module node for file nope.py"), "{:?}", r[5]);
    assert!(err(&r[6]).contains("give one node reference"), "{:?}", r[6]);
    assert!(err(&r[7]).contains("give one node reference"), "{:?}", r[7]);
}

/// Spec scenario "Exact bare name" (D3), and `field` keeps one field.
#[test]
fn search_field_default() {
    let buffer = node(
        Kind::Class,
        "src/skinny/gfx/resources.py",
        "src.skinny.gfx.resources.Buffer",
        "",
        5,
    );
    let usage = node(
        Kind::Class,
        "src/skinny/gfx/resources.py",
        "src.skinny.gfx.resources.BufferUsage",
        "",
        9,
    );
    let g = graph(&[&buffer, &usage], vec![]);
    let r = on_all(
        &g,
        &[
            ("search_nodes", json!({"query": "Buffer", "mode": "exact"})),
            (
                "search_nodes",
                json!({"query": "Buffer", "mode": "exact", "field": "qn"}),
            ),
            ("search_nodes", json!({"query": "Buffer", "mode": "prefix"})),
            (
                "search_nodes",
                json!({"query": "src.skinny.gfx.resources.Buffer", "mode": "exact"}),
            ),
        ],
    );
    let ids = |a: &Answer| -> Vec<String> {
        ok(a)["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ids(&r[0]), [id(&buffer)]);
    assert!(ids(&r[1]).is_empty(), "field qn: no bare name");
    assert_eq!(ids(&r[2]), [id(&buffer), id(&usage)], "the exact name first");
    assert_eq!(ids(&r[3]), [id(&buffer)]);
}

/// Spec scenarios "Brief callers", "Follow-up call", and "Caller at module
/// level" (D4).
#[test]
fn brief_callers_and_follow_up() {
    let target = func("src/skinny/gfx/buffers.py", "src.skinny.gfx.buffers.make_buffer", 3);
    let h_mod = module("src/skinny/headless.py");
    let init = node(
        Kind::Method,
        "src/skinny/headless.py",
        "src.skinny.headless.HeadlessRenderer.__init__",
        "(self)",
        156,
    );
    let p_mod = module("src/skinny/pbrt/parity.py");
    let render = func("src/skinny/pbrt/parity.py", "src.skinny.pbrt.parity.render_linear", 90);
    let run_mod = node(Kind::Module, "tools/run.py", "tools.run", "", 1);
    let t_mod = module("src/skinny/gfx/buffers.py");
    let g = graph(
        &[&target, &t_mod, &h_mod, &init, &p_mod, &render, &run_mod],
        vec![
            edge(EdgeKind::Calls, &init, Target::Node(target.id)),
            edge(EdgeKind::Usage, &render, Target::Name("make_buffer".into())),
            edge(EdgeKind::Calls, &run_mod, Target::Node(target.id)),
            edge(EdgeKind::Usage, &init, Target::Name("os.getenv".into())),
        ],
    );
    let r = on_all(
        &g,
        &[
            (
                "callers",
                json!({"id": id(&target), "include_unproven": true, "shape": "brief"}),
            ),
            (
                "callees",
                json!({"qn": "HeadlessRenderer.__init__", "file": "src/skinny/headless.py"}),
            ),
            ("callees", json!({"id": id(&init)})),
            ("callees", json!({"id": id(&init), "shape": "brief"})),
            (
                "callers",
                json!({"id": id(&target), "include_unproven": true, "shape": "names"}),
            ),
        ],
    );
    let brief = ok(&r[0]);
    assert_eq!(
        brief,
        &json!({"groups": [
            {"file": "src/skinny/headless.py", "hits": [["HeadlessRenderer.__init__", 156]]},
            {"file": "src/skinny/pbrt/parity.py", "hits": [["render_linear", 90, "?"]]},
            {"file": "tools/run.py", "hits": [["<module>", 1]]},
        ], "truncated": false})
    );
    let s = serde_json::to_string(brief).unwrap();
    for n in [&target, &init, &render, &run_mod] {
        assert!(!s.contains(&id(n)), "no node id in brief: {s}");
    }
    assert_eq!(ok(&r[1]), ok(&r[2]));
    assert_eq!(
        ok(&r[3]),
        &json!({"groups": [{"file": "src/skinny/gfx/buffers.py", "hits": [["make_buffer", 3]]}],
                "names": ["os.getenv"], "truncated": false})
    );
    assert_eq!(
        ok(&r[4])["items"].as_array().unwrap().len(),
        3,
        "limit counts the same hits"
    );
}

/// Spec scenario "Impact brief shape" (D4), and the search `brief` hit.
#[test]
fn brief_impact_and_search() {
    let m = module("a.py");
    let z = func("a.py", "a.z", 1);
    let y = func("a.py", "a.y", 4);
    let x = func("a.py", "a.x", 9);
    let g = graph(
        &[&m, &z, &y, &x],
        vec![
            edge(EdgeKind::Calls, &y, Target::Node(z.id)),
            edge(EdgeKind::Calls, &x, Target::Node(y.id)),
        ],
    );
    let r = on_all(
        &g,
        &[
            ("impact", json!({"id": id(&z), "shape": "brief"})),
            ("search_nodes", json!({"query": "a", "shape": "brief", "limit": 2})),
            ("impact", json!({"id": id(&z), "shape": "other"})),
            ("search_nodes", json!({"query": "a", "shape": "other"})),
        ],
    );
    assert_eq!(
        ok(&r[0]),
        &json!({"groups": [{"file": "a.py", "hits": [["y", 4, 1], ["x", 9, 2]]}], "truncated": false})
    );
    // Rank: no name equals or starts with `a` but the module `a.py`.
    assert_eq!(
        ok(&r[1]),
        &json!({"groups": [{"file": "a.py", "hits": [["<module>", 1, "Module"], ["x", 9, "Function"]]}],
                "truncated": true, "total": 4})
    );
    assert!(err(&r[2]).contains("shape must be full, names, files, or brief: other"));
    assert!(err(&r[3]).contains("shape must be full, names, or brief: other"));
}

/// Spec scenarios "Exact name first" and "Kinds before the order" (D6).
#[test]
fn search_order_and_total() {
    let mut nodes: Vec<Node> = (0..59)
        .map(|i| {
            let name = if i % 2 == 0 {
                format!("restir_{i:02}")
            } else {
                format!("x_restir_{i:02}")
            };
            func("r.py", &format!("a.{name}"), i + 1)
        })
        .collect();
    nodes.push(func("z.py", "zz.restir", 1));
    let plan_f = func("p.py", "p.Plan", 1);
    let plan_c = node(Kind::Class, "q.py", "q.Plan", "", 1);
    nodes.extend([plan_f.clone(), plan_c.clone()]);
    let g = graph(&nodes.iter().collect::<Vec<_>>(), vec![]);
    let r = on_all(
        &g,
        &[
            ("search_nodes", json!({"query": "restir"})),
            ("search_nodes", json!({"query": "restir", "limit": 60})),
            ("search_nodes", json!({"query": "Plan", "kinds": ["Class"]})),
        ],
    );
    let v = ok(&r[0]);
    let items = v["items"].as_array().unwrap();
    assert_eq!(items[0]["name"], json!("restir"), "{v}");
    assert!(
        items[1]["name"].as_str().unwrap().starts_with("restir_"),
        "then the name prefix"
    );
    assert_eq!((v["truncated"].clone(), v["total"].clone()), (json!(true), json!(60)));
    assert!(ok(&r[1]).get("total").is_none(), "no cut, no total");
    let plan = ok(&r[2])["items"].as_array().unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0]["id"], json!(id(&plan_c)));
}

/// Spec scenarios "Data file left out" and "Data nodes do not empty a page" (D7).
#[test]
fn search_leaves_out_data_files() {
    let key = node(
        Kind::Variable,
        "tests/assets/snapshot.json",
        "tests.assets.snapshot.helper",
        "",
        3,
    );
    let helper = func("util.py", "util.helper", 1);
    let json_file = node(
        Kind::File,
        "tests/assets/snapshot.json",
        "tests/assets/snapshot.json.__file__",
        "",
        1,
    );
    let mut nodes = vec![key.clone(), helper.clone(), json_file];
    nodes.extend((0..60).map(|i| {
        node(
            Kind::Variable,
            &format!("data/k{i:02}.json"),
            &format!("data.k{i:02}.cfg_{i:02}"),
            "",
            1,
        )
    }));
    nodes.extend((0..5).map(|i| func("cfg.py", &format!("cfg.cfg_fn{i}"), i + 1)));
    let g = graph(&nodes.iter().collect::<Vec<_>>(), vec![]);
    let r = on_all(
        &g,
        &[
            ("search_nodes", json!({"query": "helper", "mode": "exact"})),
            (
                "search_nodes",
                json!({"query": "helper", "mode": "exact", "include_data": true}),
            ),
            ("search_nodes", json!({"query": "cfg_", "limit": 50})),
            (
                "search_nodes",
                json!({"query": "cfg_", "limit": 50, "include_data": true}),
            ),
            (
                "search_nodes",
                json!({"query": "helper", "mode": "exact", "kinds": ["Variable"]}),
            ),
            ("search_nodes", json!({"query": "snapshot.json"})),
        ],
    );
    let ids = |a: &Answer| -> Vec<String> {
        ok(a)["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ids(&r[0]), [id(&helper)]);
    let mut both = ids(&r[1]);
    both.sort();
    let mut want = vec![id(&helper), id(&key)];
    want.sort();
    assert_eq!(both, want);
    let page = ok(&r[2]);
    assert_eq!(page["items"].as_array().unwrap().len(), 5, "{page}");
    assert_eq!(page["truncated"], json!(false));
    assert!(page.get("total").is_none());
    assert_eq!(ok(&r[3])["total"], json!(65));
    assert_eq!(ids(&r[4]), [id(&key)], "kinds shows data");
    assert_eq!(ok(&r[5])["items"].as_array().unwrap().len(), 1, "a File node stays");
}

/// Spec scenarios "File graph names shape", "File graph edges shape", and
/// "File graph outline shape" (D5): `deps` as its count, the edge files.
#[test]
fn file_graph_dep_count_and_edge_files() {
    let a = module("a.py");
    let h = func("a.py", "a.h", 4);
    let b = module("b.py");
    let g_ = func("b.py", "b.g", 1);
    let c = func("c.py", "c.k", 1);
    let mut g = graph(
        &[&a, &h, &b, &g_, &c],
        vec![
            edge(EdgeKind::Imports, &a, Target::Node(b.id)),
            edge(EdgeKind::Imports, &a, Target::Name("os".into())),
            edge(EdgeKind::Calls, &h, Target::Node(g_.id)),
            edge(EdgeKind::Calls, &c, Target::Node(h.id)),
        ],
    );
    g.deps.insert(Dep {
        file: "a.py".into(),
        path: "b.py".into(),
    });
    let r = on_all(
        &g,
        &[
            ("file_graph", json!({"path": "a.py"})),
            (
                "file_graph",
                json!({"path": "a.py", "shape": "edges", "edge_kinds": ["IMPORTS"]}),
            ),
            ("file_graph", json!({"path": "a.py", "shape": "edges"})),
            ("file_graph", json!({"path": "a.py", "shape": "names"})),
            ("file_graph", json!({"path": "a.py", "shape": "outline"})),
        ],
    );
    let full = ok(&r[0]);
    assert_eq!(full["deps"]["items"].as_array().unwrap().len(), 1, "full is unchanged");
    let imports = ok(&r[1]);
    let out = imports["out_edges"]["items"].as_array().unwrap();
    let to_b = out.iter().find(|e| e["to"] == json!(id(&b))).unwrap();
    assert_eq!(to_b["to_file"], json!("b.py"));
    let os = out.iter().find(|e| e["to_name"] == json!("os")).unwrap();
    assert!(os.get("to_file").is_none(), "{os}");
    let all = ok(&r[2]);
    let inn = all["in_edges"]["items"].as_array().unwrap();
    assert_eq!(inn.len(), 1);
    assert_eq!(inn[0]["from_file"], json!("c.py"));
    let calls = all["out_edges"]["items"].as_array().unwrap();
    assert!(
        calls
            .iter()
            .any(|e| e["to_file"] == json!("b.py") && e["kind"] == json!("CALLS"))
    );
    for v in [imports, all, ok(&r[3]), ok(&r[4])] {
        assert_eq!(v["deps"], json!({"count": 1}), "{v}");
    }
}

/// The failures of the follow-up loop over `calls`: each hit of the `brief`
/// answer, as `get_node {qn: name, file: group, line}` (`<module>` and
/// `<file>` as the form `{file, kind}`), must name exactly one node, and
/// that node must be a node of the `full` answer at that partition and line.
async fn follow_up<R: GraphRead>(r: &mut R, calls: &[(&str, Value)]) -> Vec<String> {
    let mut bad = Vec::new();
    for (tool, args) in calls {
        let mut a = args.clone();
        a["shape"] = json!("brief");
        let brief = tools::call(r, tool, a.as_object().unwrap()).await.unwrap();
        a["shape"] = json!("full");
        let full = tools::call(r, tool, a.as_object().unwrap()).await.unwrap();
        let nodes: Vec<Value> = full["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i.get("node").cloned().or_else(|| i.get("qn").map(|_| i.clone())))
            .collect();
        let part = |n: &Value| match n["kind"].as_str() {
            Some("Folder") => format!("{}/", n["file"].as_str().unwrap()),
            _ => n["file"].as_str().unwrap().to_owned(),
        };
        for g in brief["groups"].as_array().unwrap() {
            let file = g["file"].as_str().unwrap();
            for h in g["hits"].as_array().unwrap() {
                let (name, line) = (h[0].as_str().unwrap(), h[1].as_u64().unwrap());
                let got: Vec<String> = match name {
                    "<module>" | "<file>" => {
                        let kind = if name == "<module>" { Kind::Module } else { Kind::File };
                        let rf = giraph::query::NodeRef::File {
                            file: file.to_owned(),
                            kind,
                        };
                        match giraph::query::node_ref(r, rf).await {
                            Ok(id) => vec![id.to_string()],
                            Err(e) => vec![format!("error: {e}")],
                        }
                    }
                    _ => {
                        let q = json!({"qn": name, "file": file, "line": line});
                        match tools::call(r, "get_node", q.as_object().unwrap()).await {
                            Ok(v) => v["items"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|i| i["node"]["id"].as_str().unwrap().to_owned())
                                .collect(),
                            Err(e) => vec![format!("error: {}", e.0)],
                        }
                    }
                };
                let fits = |id: &String| {
                    nodes
                        .iter()
                        .any(|n| n["id"] == json!(id) && part(n) == file && n["span"][0] == json!(line))
                };
                if got.len() != 1 || !fits(&got[0]) {
                    bad.push(format!("{tool} {args}: hit {h} of {file} -> {got:?}"));
                }
            }
        }
    }
    bad
}

/// Spec scenario "Every hit names its node" (D2 with `file`, D4): a Folder
/// hit, a function `run` next to `A.run` and `B.A.run`, a getter and a
/// setter of one name, a test function with the name of its module, a root
/// file whose definition scope is empty, `<module>`, and `<file>`; on the
/// plain graph, `memory`, and `sqlite`.
#[test]
fn every_brief_hit_names_its_node() {
    let helper = func("util.py", "util.helper", 1);
    let u_mod = module("util.py");
    let jobs = module("app/jobs.py");
    let jobs_file = node(Kind::File, "app/jobs.py", "app/jobs.py.__file__", "", 1);
    let a_run = node(Kind::Method, "app/jobs.py", "app.jobs.A.run", "(self)", 5);
    let ba_run = node(Kind::Method, "app/jobs.py", "app.jobs.B.A.run", "(self)", 12);
    let run_f = func("app/jobs.py", "app.jobs.run", 20);
    let w_mod = module("widget.py");
    let getter = node(Kind::Method, "widget.py", "widget.Widget.x", "(self)", 8);
    let setter = node(Kind::Method, "widget.py", "widget.Widget.x", "(self, v)", 12);
    let t_mod = module("tests/test_x.py");
    let t_fn = func("tests/test_x.py", "tests.test_x.test_x", 4);
    let ts_mod = node(Kind::Module, "index.ts", "index", "", 1);
    let ts_f = func("index.ts", "f", 2);
    let folder = node(Kind::Folder, "go/widget", "go.widget", "", 0);
    let go_f = func("go/widget/w.go", "go.widget.Run", 3);
    let callers = [&a_run, &ba_run, &run_f, &getter, &setter, &t_mod, &t_fn, &ts_f, &go_f];
    let mut edges: Vec<Edge> = callers
        .iter()
        .map(|n| edge(EdgeKind::Calls, n, Target::Node(helper.id)))
        .collect();
    edges.push(edge(EdgeKind::Contains, &folder, Target::Node(go_f.id)));
    edges.push(edge(EdgeKind::Contains, &jobs_file, Target::Node(run_f.id)));
    edges.push(edge(EdgeKind::Usage, &jobs, Target::Name("helper".into())));
    let mut all = vec![&helper, &u_mod, &jobs, &jobs_file, &w_mod, &ts_mod, &folder];
    all.extend(callers);
    let g = graph(&all, edges);
    let calls = [
        ("search_nodes", json!({"query": "", "mode": "prefix", "limit": 500})),
        (
            "callers",
            json!({"id": id(&helper), "include_unproven": true, "limit": 500}),
        ),
        ("callees", json!({"id": id(&run_f)})),
        (
            "impact",
            json!({"id": id(&helper), "kinds": [], "include_unproven": true, "depth": 2}),
        ),
    ];
    // Without `line`: the name inside the file wins over a QN suffix.
    let r = on_all(
        &g,
        &[
            ("get_node", json!({"qn": "run", "file": "app/jobs.py"})),
            ("get_node", json!({"qn": "test_x", "file": "tests/test_x.py"})),
            ("get_node", json!({"qn": "go.widget", "file": "go/widget/"})),
            ("get_node", json!({"qn": "A.run", "file": "app/jobs.py"})),
        ],
    );
    for (a, n) in r.iter().zip([&run_f, &t_fn, &folder, &a_run]) {
        let items = ok(a)["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{:?}", a);
        assert_eq!(items[0]["node"]["id"], json!(id(n)));
    }
    let tmp = tempfile::tempdir().unwrap();
    let mem = MemStore::default();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    block_on(async {
        let mut plain = &g;
        assert_eq!(follow_up(&mut plain, &calls).await, Vec::<String>::new(), "plain");
        reset(&mem, &slot("f"), "g1", &folded(&g, 1)).await.unwrap();
        let bad = follow_up(&mut mem.read(&slot("f")).await.unwrap(), &calls).await;
        assert_eq!(bad, Vec::<String>::new(), "memory");
        reset(&sql, &slot("f"), "g1", &folded(&g, 1)).await.unwrap();
        let mut r = sql.read(&slot("f")).await.unwrap();
        assert_eq!(follow_up(&mut r, &calls).await, Vec::<String>::new(), "sqlite");
        // The File node is `<file>`, the file module `<module>` (m5).
        let i = tools::call(
            &mut r,
            "impact",
            json!({"id": id(&helper), "kinds": [], "include_unproven": true, "depth": 2, "shape": "brief"})
                .as_object()
                .unwrap(),
        )
        .await
        .unwrap();
        let jobs_hits = &i["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["file"] == json!("app/jobs.py"))
            .unwrap()["hits"];
        assert_eq!(jobs_hits[0], json!(["<file>", 1, 2]), "{i}");
        assert_eq!(jobs_hits[1], json!(["<module>", 1, 1]), "{i}");
        drop(r);
        sql.close().await;
    });
}

/// Spec scenario "Suffix with many similar names" (D2 step 2 as a store
/// suffix match): nodes that only contain `.f` do not fill the read.
#[test]
fn suffix_read_ignores_names_that_only_contain_it() {
    let a = func("a.py", "a.f", 1);
    let caller = func("c.py", "c.go", 1);
    let mut nodes: Vec<Node> = (0..10_001)
        .map(|i| func("big.py", &format!("big.f_{i}"), i + 1))
        .collect();
    nodes.extend([a.clone(), caller.clone()]);
    let g = graph(
        &nodes.iter().collect::<Vec<_>>(),
        vec![edge(EdgeKind::Calls, &caller, Target::Node(a.id))],
    );
    let r = on_all(
        &g,
        &[
            ("callers", json!({"qn": "f"})),
            ("callers", json!({"id": id(&a)})),
            ("callers", json!({"qn": "f", "kind": "Function"})),
            ("get_node", json!({"qn": "f"})),
        ],
    );
    assert_eq!(ok(&r[0]), ok(&r[1]));
    assert_eq!(ok(&r[2]), ok(&r[1]));
    assert_eq!(ok(&r[3])["items"].as_array().unwrap().len(), 1);
}

/// Spec scenario "Brief answer over the size cap" (D4): `cap` cuts a
/// `brief` answer at the last whole hit and sets `truncated`.
#[test]
fn brief_answer_over_the_cap() {
    let long = "x".repeat(2_500);
    let nodes: Vec<Node> = (0..500)
        .map(|i| func("l.py", &format!("l.L{i:03}{long}"), i + 1))
        .collect();
    let g = graph(&nodes.iter().collect::<Vec<_>>(), vec![]);
    block_on(async {
        let mut r = &g;
        let args = json!({"query": "L", "mode": "prefix", "limit": 500, "shape": "brief"});
        let mut v = tools::call(&mut r, "search_nodes", args.as_object().unwrap())
            .await
            .unwrap();
        assert!(
            serde_json::to_vec(&v).unwrap().len() > tools::MAX_RESULT,
            "the fixture is over the cap"
        );
        assert_eq!(v["truncated"], json!(false));
        tools::cap(&mut v, tools::MAX_RESULT);
        assert!(serde_json::to_vec(&v).unwrap().len() <= tools::MAX_RESULT);
        assert_eq!(v["truncated"], json!(true));
        let hits = v["groups"][0]["hits"].as_array().unwrap();
        assert!(hits.len() > 300 && hits.len() < 500, "{}", hits.len());
        assert!(hits.iter().all(|h| h.as_array().unwrap().len() == 3), "whole hits");
        assert_eq!(hits.last().unwrap()[1], json!(hits.len()), "cut from the end");
    });
}
