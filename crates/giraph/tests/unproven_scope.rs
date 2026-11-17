//! unproven-match-scope D6 (task 3.1): the language family rule of an
//! unproven match, `cross_language`, the one-batch `impact` walk with its
//! edge budget, and `same_name`. Each call runs on the plain graph, the
//! `memory` and the `sqlite` backends, and an overlay over each, and every
//! answer is byte-equal.

mod graphs;

use gg_extract::{Kind, NodeKey};
use giraph::graph::diff::diff;
use giraph::graph::model::{Edge, EdgeKind, Graph, Node, Records, Target};
use giraph::query::{self, overlay::Overlay};
use giraph::read::GraphRead;
use giraph::serve::tools;
use giraph::store::conformance::{folded, slot};
use giraph::store::memory::MemStore;
use giraph::store::sqlite::SqliteStore;
use giraph::store::url::ConnectOptions;
use giraph::store::{IndexStore, reset};
use graphs::block_on;
use serde_json::{Value, json};

fn node(kind: Kind, file: &str, qn: &str) -> Node {
    let name = match kind {
        Kind::Module => file,
        _ => qn.rsplit('.').next().unwrap(),
    };
    Node::new(
        NodeKey::new(kind, file, qn, "()"),
        name.into(),
        kind.as_str().into(),
        [1, 2],
        [0; 16],
        true,
    )
}

fn func(file: &str, qn: &str) -> Node {
    node(Kind::Function, file, qn)
}

fn usage(from: &Node, to: &str) -> Edge {
    Edge {
        kind: EdgeKind::Usage,
        from: from.id,
        to: Target::Name(to.into()),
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

async fn run<R: GraphRead>(r: &mut R, calls: &[(&str, Value)]) -> Vec<String> {
    let mut out = Vec::new();
    for (tool, args) in calls {
        out.push(match tools::call(r, tool, args.as_object().unwrap()).await {
            Ok(v) => serde_json::to_string(&v).unwrap(),
            Err(e) => panic!("{tool} {args}: tool error {}", e.0),
        });
    }
    out
}

/// The answers of `calls` at the view `b`: on the plain graph, and on the
/// `memory` and `sqlite` backends that hold `a` under the overlay of
/// `diff(a, b)` (an empty overlay when `a` is `b`). All must be byte-equal.
fn at_view(a: &Graph, b: &Graph, calls: &[(&str, Value)]) -> Vec<Value> {
    let tmp = tempfile::tempdir().unwrap();
    let mem = MemStore::default();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    let delta = || {
        if std::ptr::eq(a, b) {
            Records::default()
        } else {
            diff(a, b)
        }
    };
    let want = block_on(async {
        let mut plain = b;
        let want = run(&mut plain, calls).await;
        reset(&mem, &slot("u"), "g1", &folded(a, 1)).await.unwrap();
        let mut r = mem.read(&slot("u")).await.unwrap();
        if std::ptr::eq(a, b) {
            assert_eq!(run(&mut r, calls).await, want, "memory");
        }
        let mut o = Overlay::new(&mut r, delta()).await.unwrap();
        assert_eq!(run(&mut o, calls).await, want, "memory overlay");
        reset(&sql, &slot("u"), "g1", &folded(a, 1)).await.unwrap();
        let mut r = sql.read(&slot("u")).await.unwrap();
        if std::ptr::eq(a, b) {
            assert_eq!(run(&mut r, calls).await, want, "sqlite");
        }
        let mut o = Overlay::new(&mut r, delta()).await.unwrap();
        assert_eq!(run(&mut o, calls).await, want, "sqlite overlay");
        drop(r);
        sql.close().await;
        want
    });
    want.iter().map(|s| serde_json::from_str(s).unwrap()).collect()
}

fn on_all(g: &Graph, calls: &[(&str, Value)]) -> Vec<Value> {
    at_view(g, g, calls)
}

/// The files of the hits of a `names` result.
fn files(v: &Value) -> Vec<String> {
    let mut f: Vec<String> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["file"].as_str().unwrap().to_owned())
        .collect();
    f.sort();
    f
}

fn id(n: &Node) -> String {
    n.id.to_string()
}

/// Spec scenario "Same method name in two languages".
#[test]
fn same_method_name_in_two_languages() {
    let cpp = node(Kind::Method, "a.cpp", "a.W.bump");
    let java = node(Kind::Method, "B.java", "B.bump");
    let c = func("c.cpp", "c.main");
    let d = node(Kind::Method, "D.java", "D.run");
    let g = graph(&[&cpp, &java, &c, &d], vec![usage(&c, "w.bump"), usage(&d, "w.bump")]);
    let unproven = |n: &Node, cross: Option<bool>| {
        let mut a = json!({"id": id(n), "include_unproven": true, "shape": "names"});
        if let Some(x) = cross {
            a["cross_language"] = json!(x);
        }
        ("callers", a)
    };
    let v = on_all(
        &g,
        &[
            unproven(&cpp, None),
            unproven(&java, None),
            unproven(&cpp, Some(true)),
            unproven(&cpp, Some(false)),
            (
                "impact",
                json!({"id": id(&cpp), "include_unproven": true, "shape": "names"}),
            ),
            (
                "impact",
                json!({"id": id(&cpp), "include_unproven": true, "cross_language": true, "shape": "names"}),
            ),
        ],
    );
    assert_eq!(files(&v[0]), ["c.cpp"]);
    assert_eq!(files(&v[1]), ["D.java"]);
    assert_eq!(files(&v[2]), ["D.java", "c.cpp"]);
    assert_eq!(v[3], v[0], "cross_language false is the default");
    assert_eq!(files(&v[4]), ["c.cpp"]);
    assert_eq!(files(&v[5]), ["D.java", "c.cpp"]);
    // The two `bump` nodes are of two families: no shared name.
    assert!(v[0].get("same_name").is_none(), "{}", v[0]);
}

/// Spec scenario "Limit after the family rule": the store applies the rule
/// before the limit, so `truncated` is exact.
#[test]
fn limit_after_the_family_rule() {
    let target = node(Kind::Method, "a.cpp", "a.W.bump");
    let mut nodes = vec![target.clone()];
    let mut edges = Vec::new();
    for i in 0..60 {
        let n = node(Kind::Method, &format!("j/J{i}.java"), &format!("j.J{i}.run"));
        edges.push(usage(&n, "w.bump"));
        nodes.push(n);
    }
    for i in 0..5 {
        let n = func(&format!("c/c{i}.cpp"), &format!("c.c{i}.main"));
        edges.push(usage(&n, "w.bump"));
        nodes.push(n);
    }
    let refs: Vec<&Node> = nodes.iter().collect();
    let g = graph(&refs, edges);
    let v = on_all(
        &g,
        &[
            (
                "callers",
                json!({"id": id(&target), "include_unproven": true, "limit": 50, "shape": "names"}),
            ),
            (
                "callers",
                json!({"id": id(&target), "include_unproven": true, "limit": 5, "shape": "names"}),
            ),
            (
                "callers",
                json!({"id": id(&target), "include_unproven": true, "limit": 4, "shape": "names"}),
            ),
            (
                "callers",
                json!({"id": id(&target), "include_unproven": true, "cross_language": true, "limit": 50, "shape": "names"}),
            ),
        ],
    );
    assert_eq!(v[0]["items"].as_array().unwrap().len(), 5);
    assert_eq!(v[0]["truncated"], json!(false));
    assert!(files(&v[0]).iter().all(|f| f.ends_with(".cpp")));
    assert_eq!(v[1]["truncated"], json!(false), "exactly the limit");
    assert_eq!(v[2]["truncated"], json!(true));
    assert_eq!(v[3]["items"].as_array().unwrap().len(), 50);
    assert_eq!(v[3]["truncated"], json!(true));
}

/// D6: a working Java call site is not in the answer for the C++ node; the
/// overlay applies the rule with no second predicate.
#[test]
fn working_delta_follows_the_family_rule() {
    let cpp = node(Kind::Method, "a.cpp", "a.W.bump");
    let c = func("c.cpp", "c.main");
    let d = node(Kind::Method, "D.java", "D.run");
    let e = func("e.cpp", "e.more");
    let base = graph(&[&cpp, &c], vec![usage(&c, "w.bump")]);
    // The working delta adds a Java and a C++ call site.
    let work = graph(
        &[&cpp, &c, &d, &e],
        vec![usage(&c, "w.bump"), usage(&d, "w.bump"), usage(&e, "bump")],
    );
    let v = at_view(
        &base,
        &work,
        &[
            (
                "callers",
                json!({"id": id(&cpp), "include_unproven": true, "shape": "names"}),
            ),
            (
                "callers",
                json!({"id": id(&cpp), "include_unproven": true, "cross_language": true, "shape": "names"}),
            ),
            (
                "impact",
                json!({"id": id(&cpp), "include_unproven": true, "shape": "names"}),
            ),
        ],
    );
    assert_eq!(files(&v[0]), ["c.cpp", "e.cpp"]);
    assert_eq!(files(&v[1]), ["D.java", "c.cpp", "e.cpp"]);
    assert_eq!(files(&v[2]), ["c.cpp", "e.cpp"]);
}

/// Spec scenario "Implementors of another language".
#[test]
fn implementors_of_another_language() {
    let shape = node(Kind::Class, "shape.go", "shape.Shape");
    let ts = node(Kind::Class, "w.ts", "w.Widget");
    let go = node(Kind::Class, "sq.go", "sq.Square");
    let g = graph(
        &[&shape, &ts, &go],
        vec![
            Edge {
                kind: EdgeKind::Implements,
                from: ts.id,
                to: Target::Name("Shape".into()),
            },
            Edge {
                kind: EdgeKind::Implements,
                from: go.id,
                to: Target::Name("Shape".into()),
            },
        ],
    );
    let call = |cross: bool| {
        (
            "impact",
            json!({"id": id(&shape), "kinds": ["IMPLEMENTS"], "include_unproven": true, "cross_language": cross, "shape": "names"}),
        )
    };
    let v = on_all(&g, &[call(false), call(true)]);
    assert_eq!(files(&v[0]), ["sq.go"]);
    assert_eq!(files(&v[1]), ["sq.go", "w.ts"]);
}

/// D4: two frontier nodes of one name and two families at one depth give
/// two entries of the name; each edge reaches only a node of its family.
#[test]
fn impact_batch_keeps_each_family() {
    let s = func("s.py", "s.start");
    let p = func("p.py", "p.f");
    let q = func("q.cpp", "q.f");
    let x = func("x.py", "x.caller");
    let y = func("y.cpp", "y.caller");
    let j = node(Kind::Method, "J.java", "J.caller");
    let calls = |from: &Node| Edge {
        kind: EdgeKind::Calls,
        from: from.id,
        to: Target::Node(s.id),
    };
    let g = graph(
        &[&s, &p, &q, &x, &y, &j],
        vec![calls(&p), calls(&q), usage(&x, "f"), usage(&y, "o.f"), usage(&j, "f")],
    );
    let call = |cross: bool| {
        (
            "impact",
            json!({"id": id(&s), "include_unproven": true, "cross_language": cross, "shape": "names"}),
        )
    };
    let v = on_all(&g, &[call(false), call(true)]);
    let depths = |v: &Value| -> Vec<(String, u64)> {
        let mut d: Vec<(String, u64)> = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| (h["file"].as_str().unwrap().to_owned(), h["depth"].as_u64().unwrap()))
            .collect();
        d.sort();
        d
    };
    let want = |java: bool| {
        let mut w = vec![
            ("p.py".to_owned(), 1),
            ("q.cpp".to_owned(), 1),
            ("x.py".to_owned(), 2),
            ("y.cpp".to_owned(), 2),
        ];
        if java {
            w.push(("J.java".to_owned(), 2));
        }
        w.sort();
        w
    };
    assert_eq!(depths(&v[0]), want(false));
    assert_eq!(depths(&v[1]), want(true));
    assert_eq!(v[0]["truncated"], json!(false));
}

/// D4: the edge budget of one `impact` call. Past it the walk stops with
/// `truncated` true and an answer, not a deadline error; at it, nothing is
/// cut.
#[test]
fn impact_edge_budget() {
    let hub = func("h.py", "h.hub");
    let u = func("u.py", "u.user");
    let with = |n: usize| {
        let edges = (0..n).map(|i| usage(&u, &format!("m{i}.hub"))).collect();
        graph(&[&hub, &u], edges)
    };
    for (n, cut) in [(query::IMPACT_NAME_EDGES, false), (query::IMPACT_NAME_EDGES + 1, true)] {
        let v = on_all(
            &with(n),
            &[(
                "impact",
                json!({"id": id(&hub), "include_unproven": true, "shape": "names"}),
            )],
        );
        assert_eq!(files(&v[0]), ["u.py"], "{n}");
        assert_eq!(v[0]["truncated"], json!(cut), "{n}");
    }
}

/// Spec requirement "Shared names in an unproven answer": the scenarios
/// "Two functions of one name", "Unique name", and "Same name in another
/// family"; no field for a Module target or without `include_unproven`.
#[test]
fn same_name_counts_the_family() {
    let a = func("backend_select.py", "backend_select.select_backend");
    let b = func("gfx/__init__.py", "gfx.select_backend");
    let c = node(Kind::Class, "k.py", "k.select_backend");
    let plan = func("bringup.py", "bringup.plan_bringup");
    let hp = func("util.py", "util.helper");
    let hg = func("util.go", "util.helper");
    let m = node(Kind::Module, "util.py", "util");
    let g = graph(&[&a, &b, &c, &plan, &hp, &hg, &m], vec![]);
    let callers = |n: &Node, shape: &str| {
        (
            "callers",
            json!({"id": id(n), "include_unproven": true, "shape": shape}),
        )
    };
    let impact = |n: &Node, shape: &str| ("impact", json!({"id": id(n), "include_unproven": true, "shape": shape}));
    let v = on_all(
        &g,
        &[
            callers(&a, "full"),
            callers(&a, "names"),
            callers(&a, "brief"),
            impact(&a, "full"),
            impact(&a, "names"),
            impact(&a, "files"),
            impact(&a, "brief"),
            callers(&plan, "full"),
            callers(&hp, "full"),
            callers(&m, "full"),
            impact(&m, "full"),
            ("callers", json!({"id": id(&a)})),
            ("impact", json!({"id": id(&a)})),
        ],
    );
    for (i, r) in v[..7].iter().enumerate() {
        assert_eq!(r["same_name"], json!(1), "{i}: {r}");
    }
    for (i, r) in v[7..].iter().enumerate() {
        assert!(r.get("same_name").is_none(), "{i}: {r}");
    }
}

/// D5: files with no plugin form the family `""`. Their nodes count each
/// other, and no node of a language row.
#[test]
fn same_name_in_the_family_with_no_plugin() {
    let a = func("a.unknownext", "a.run");
    let b = func("b.unknownext", "b.run");
    let p = func("p.py", "p.run");
    let g = graph(&[&a, &b, &p], vec![]);
    let v = on_all(
        &g,
        &[
            ("callers", json!({"id": id(&a), "include_unproven": true})),
            ("callers", json!({"id": id(&p), "include_unproven": true})),
        ],
    );
    assert_eq!(v[0]["same_name"], json!(1), "{}", v[0]);
    assert!(v[1].get("same_name").is_none(), "{}", v[1]);
}

/// D5: the count stops at 100.
#[test]
fn same_name_stops_at_100() {
    let nodes: Vec<Node> = (0..120)
        .map(|i| func(&format!("p{i}.py"), &format!("p{i}.run")))
        .collect();
    let refs: Vec<&Node> = nodes.iter().collect();
    let g = graph(&refs, vec![]);
    let v = on_all(
        &g,
        &[("callers", json!({"id": id(&nodes[0]), "include_unproven": true}))],
    );
    assert_eq!(v[0]["same_name"], json!(100));
}

/// Review fix: `same_name` filters the family in the store, before the
/// limit of 1,001 cuts. 1,001 TypeScript nodes sort before the two Python
/// ones, so a filter after the cut would count 0.
#[test]
fn same_name_after_the_cut() {
    let ts: Vec<Node> = (0..1_001)
        .map(|i| func(&format!("a{i:04}.ts"), &format!("a{i:04}.get")))
        .collect();
    let p1 = func("z1.py", "z1.get");
    let p2 = func("z2.py", "z2.get");
    let mut refs: Vec<&Node> = ts.iter().collect();
    refs.extend([&p1, &p2]);
    let g = graph(&refs, vec![]);
    let v = on_all(&g, &[("callers", json!({"id": id(&p1), "include_unproven": true}))]);
    assert_eq!(v[0]["same_name"], json!(1), "{}", v[0]);
}

/// Review fix: the unlimited read of `edges_to_last` keeps an edge for the
/// last segment of a name; the post-check keeps only an edge to the whole
/// dotted name (D13). The expected answer, on every backend.
#[test]
fn dotted_name_post_check() {
    // A node named `Foo.f`: `x.Foo.f` and `Foo.f` hit; `g.f` and `f` miss.
    let t = Node::new(
        NodeKey::new(Kind::Function, "t.py", "t.Foo.f", "()"),
        "Foo.f".into(),
        Kind::Function.as_str().into(),
        [1, 2],
        [0; 16],
        true,
    );
    let (a, b, c, d) = (
        func("a.py", "a.a"),
        func("b.py", "b.b"),
        func("c.py", "c.c"),
        func("d.py", "d.d"),
    );
    let g = graph(
        &[&t, &a, &b, &c, &d],
        vec![
            usage(&a, "Foo.f"),
            usage(&b, "x.Foo.f"),
            usage(&c, "g.f"),
            usage(&d, "f"),
        ],
    );
    let call = |n: &Node| {
        (
            "impact",
            json!({"id": id(n), "include_unproven": true, "shape": "names"}),
        )
    };
    let v = on_all(&g, &[call(&t)]);
    let mut got = files(&v[0]);
    got.sort();
    assert_eq!(got, ["a.py", "b.py"], "{}", v[0]);
    // A node named `f`: a name equal to `f` or ending in `.f` hits.
    let f = func("f.py", "f.f");
    let g = graph(
        &[&f, &a, &b, &c, &d],
        vec![usage(&a, "Foo.f"), usage(&b, "g.f"), usage(&c, "f"), usage(&d, "ff")],
    );
    let v = on_all(&g, &[call(&f)]);
    let mut got = files(&v[0]);
    got.sort();
    assert_eq!(got, ["a.py", "b.py", "c.py"], "{}", v[0]);
}

// ---- `add-schema-and-package-nodes` D7: the schema and package kinds ----

fn pkg(file: &str, name: &str, eco: &str) -> Node {
    Node::new(
        NodeKey::new(Kind::Package, file, name, ""),
        name.into(),
        eco.into(),
        [1, 2],
        [0; 16],
        true,
    )
}

fn edge(kind: EdgeKind, from: &Node, to: Target) -> Edge {
    Edge {
        kind,
        from: from.id,
        to,
    }
}

fn impact_files(g: &Graph, start: &Node, kinds: Value, unproven: bool) -> Vec<String> {
    let v = on_all(
        g,
        &[(
            "impact",
            json!({"id": id(start), "kinds": kinds, "include_unproven": unproven, "shape": "names"}),
        )],
    );
    files(&v[0])
}

/// Spec scenarios "Packages that depend on a package" and "A dependency of
/// another ecosystem does not match", and no `.` suffix rule.
#[test]
fn dependents_of_a_package() {
    let core = pkg("core/Cargo.toml", "core", "cargo");
    let app = pkg("app/Cargo.toml", "app", "cargo");
    let cli = pkg("cli/Cargo.toml", "cli", "cargo");
    let named = pkg("x/Cargo.toml", "x", "cargo");
    let py = pkg("py/pyproject.toml", "svc", "python");
    let zope = pkg("z/pyproject.toml", "zope-user", "python");
    let iface = pkg("i/pyproject.toml", "interface", "python");
    let zi = pkg("zi/pyproject.toml", "zope.interface", "python");
    let spell = pkg("s/pyproject.toml", "spell", "python");
    let g = graph(
        &[&core, &app, &cli, &named, &py, &zope, &iface, &zi, &spell],
        vec![
            edge(EdgeKind::DependsOn, &app, Target::Node(core.id)),
            edge(EdgeKind::DependsOn, &cli, Target::Node(core.id)),
            edge(EdgeKind::DependsOn, &named, Target::Name("core".into())),
            edge(EdgeKind::DependsOn, &py, Target::Name("core".into())),
            edge(EdgeKind::DependsOn, &zope, Target::Name("zope.interface".into())),
            edge(EdgeKind::DependsOn, &spell, Target::Name("Zope.interface".into())),
        ],
    );
    assert_eq!(
        impact_files(&g, &core, json!(["DEPENDS_ON"]), false),
        ["app/Cargo.toml", "cli/Cargo.toml"]
    );
    // By name: the Cargo `x` only, not the Python `svc`.
    assert_eq!(
        impact_files(&g, &core, json!(["DEPENDS_ON"]), true),
        ["app/Cargo.toml", "cli/Cargo.toml", "x/Cargo.toml"]
    );
    // `zope.interface` is not `interface`; `Zope.interface` has the PEP 503
    // key of `zope.interface`.
    assert!(impact_files(&g, &iface, json!(["DEPENDS_ON"]), true).is_empty());
    assert_eq!(
        impact_files(&g, &zi, json!(["DEPENDS_ON"]), true),
        ["s/pyproject.toml", "z/pyproject.toml"]
    );
    // A PEP 503 variant with another last segment still matches (D7).
    let fb = pkg("fb/pyproject.toml", "foo-bar", "python");
    let user = pkg("u/pyproject.toml", "user", "python");
    let dotted = pkg("d/pyproject.toml", "dotted", "python");
    let g2 = graph(
        &[&fb, &user, &dotted],
        vec![
            edge(EdgeKind::DependsOn, &user, Target::Name("Foo_Bar".into())),
            edge(EdgeKind::DependsOn, &dotted, Target::Name("foo.bar".into())),
        ],
    );
    assert_eq!(
        impact_files(&g2, &fb, json!(["DEPENDS_ON"]), true),
        ["d/pyproject.toml", "u/pyproject.toml"]
    );
    // An absent `kinds` keeps its meaning: no DEPENDS_ON.
    let v = on_all(&g, &[("impact", json!({"id": id(&core), "shape": "names"}))]);
    assert!(files(&v[0]).is_empty());
}

/// D7: the DEPENDS_ON edges of the Python Package nodes are read once per
/// `impact` call, not once per depth level, so a deep walk over many Python
/// packages stays within the name budget.
#[test]
fn python_package_read_once_per_call() {
    let chain: Vec<Node> = (0..4)
        .map(|i| pkg(&format!("c{i}/pyproject.toml"), &format!("p{i}"), "python"))
        .collect();
    let filler: Vec<Node> = (0..150)
        .map(|i| pkg(&format!("f{i}/pyproject.toml"), &format!("f{i}"), "python"))
        .collect();
    let mut edges: Vec<Edge> = (1..4)
        .map(|i| edge(EdgeKind::DependsOn, &chain[i], Target::Name(format!("p{}", i - 1))))
        .collect();
    for f in &filler {
        edges.extend((0..20).map(|j| edge(EdgeKind::DependsOn, f, Target::Name(format!("dep{j}")))));
    }
    let nodes: Vec<&Node> = chain.iter().chain(&filler).collect();
    let g = graph(&nodes, edges);
    let v = on_all(
        &g,
        &[(
            "impact",
            json!({"id": id(&chain[0]), "kinds": ["DEPENDS_ON"], "include_unproven": true, "depth": 3, "shape": "names"}),
        )],
    );
    assert_eq!(
        files(&v[0]),
        ["c1/pyproject.toml", "c2/pyproject.toml", "c3/pyproject.toml"]
    );
    assert_eq!(v[0]["truncated"], json!(false));
}

/// Spec scenario "Tables that reference a table of another file".
#[test]
fn tables_that_reference_a_table() {
    let customers = node(Kind::Table, "001_customers.sql", "001_customers.customers");
    let orders = node(Kind::Table, "002_orders.sql", "002_orders.orders");
    let view = node(Kind::View, "views.sql", "views.open_orders");
    let g = graph(
        &[&customers, &orders, &view],
        vec![
            edge(EdgeKind::References, &orders, Target::Name("customers".into())),
            edge(EdgeKind::Usage, &view, Target::Name("orders".into())),
        ],
    );
    assert_eq!(
        impact_files(&g, &customers, json!(["REFERENCES"]), true),
        ["002_orders.sql"]
    );
    assert!(impact_files(&g, &customers, json!(["REFERENCES"]), false).is_empty());
    assert_eq!(impact_files(&g, &orders, json!(["CALLS"]), true), ["views.sql"]);
    // The kinds are in the tool schemas, and Table and View share a name class.
    let v = on_all(
        &g,
        &[
            ("search_nodes", json!({"query": "orders", "kinds": ["Table", "View"]})),
            (
                "file_graph",
                json!({"path": "002_orders.sql", "edge_kinds": ["REFERENCES"], "shape": "edges"}),
            ),
        ],
    );
    assert_eq!(v[0]["items"].as_array().unwrap().len(), 2, "{}", v[0]);
    assert!(v[1].to_string().contains("REFERENCES"), "{}", v[1]);
}
