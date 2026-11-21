use super::*;
use crate::graph::model::Node;
use gg_extract::{Kind, NodeKey};

fn node(kind: Kind, qn: &str) -> Node {
    let file = format!("{}.py", qn.split('.').next().unwrap_or(""));
    Node::new(
        NodeKey::new(kind, &file, qn, ""),
        qn.rsplit('.').next().unwrap_or(qn).into(),
        "python".into(),
        [1, 2],
        [0; 16],
        true,
    )
}

fn f(qn: &str) -> Node {
    node(Kind::Function, qn)
}

fn edge(kind: EdgeKind, a: &Node, b: &Node) -> Edge {
    Edge {
        kind,
        from: a.id,
        to: Target::Node(b.id),
    }
}

fn calls(a: &Node, b: &Node) -> Edge {
    edge(EdgeKind::Calls, a, b)
}

/// A clique of four functions `<m>.c0` to `<m>.c3`: one call for each pair.
fn clique(m: &str) -> (Vec<Node>, Vec<Edge>) {
    let n: Vec<Node> = (0..4).map(|i| f(&format!("{m}.c{i}"))).collect();
    let mut e = Vec::new();
    for i in 0..4 {
        for j in i + 1..4 {
            e.push(calls(&n[i], &n[j]));
        }
    }
    (n, e)
}

fn two_cliques() -> (Vec<Node>, Vec<Edge>) {
    let (mut a, mut ea) = clique("a");
    let (b, eb) = clique("b");
    ea.extend(eb);
    ea.push(calls(&a[0], &b[0]));
    a.extend(b);
    (a, ea)
}

fn qns(p: &Projection, c: &Community) -> BTreeSet<String> {
    c.members
        .iter()
        .map(|id| p.nodes[p.index(id).unwrap() as usize].qn.clone())
        .collect()
}

#[test]
fn two_cliques_two_communities_one_bridge() {
    let (n, e) = two_cliques();
    let p = Projection::new(n, e);
    let c = detect(&p);
    assert_eq!(c.list.len(), 2, "{c:?}");
    // equal sizes: the lower id first
    assert!(c.list[0].id < c.list[1].id);
    let labels: BTreeSet<&str> = c.list.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(labels, BTreeSet::from(["a", "b"]));
    for k in &c.list {
        assert_eq!(k.members.len(), 4);
        assert!(qns(&p, k).iter().all(|q| q.starts_with(&k.label)), "{k:?}");
        assert_eq!(k.cohesion, 0.5);
        assert_eq!(k.internal_edges.len(), 6);
        assert!(k.internal_edges.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(k.id, *k.members.iter().min().unwrap());
    }
    assert_eq!(c.bridges.len(), 1);
    let b = &c.bridges[0];
    assert_eq!((b.pair_edges, b.score), (1, 16));
    assert_eq!(c.get(&b.from_community).unwrap().label, "a");
    assert_eq!(c.get(&b.to_community).unwrap().label, "b");
}

#[test]
fn label_rule() {
    assert_eq!(
        common_prefix(&["store.sqlite.open", "store.sqlite.read"]),
        "store.sqlite"
    );
    assert_eq!(common_prefix(&["store.sqlite_x.f", "store.sqlite.g"]), "store");
    assert_eq!(common_prefix(&["a.f", "b.g"]), "");
    // through `detect`: no common segment gives the name of the member with
    // the highest degree
    let (hub, x, y) = (f("a.hub"), f("b.x"), f("c.y"));
    let p = Projection::new(
        vec![hub.clone(), x.clone(), y.clone()],
        vec![calls(&hub, &x), calls(&hub, &y), calls(&x, &y)],
    );
    let c = detect(&p);
    assert_eq!(c.list.len(), 1, "{c:?}");
    let p2 = Projection::new(
        vec![hub.clone(), x.clone(), y.clone()],
        vec![calls(&hub, &x), calls(&y, &hub)],
    );
    let c2 = detect(&p2);
    assert_eq!(c2.list.len(), 1, "{c2:?}");
    assert_eq!(c2.list[0].label, "hub");
    assert_eq!(c2.list[0].members[0], hub.id);
}

#[test]
fn equal_labels_get_the_name_suffix() {
    let n = |s: &str| f(&format!("store.sqlite.{s}"));
    let (open, a1, a2, read, b1, b2) = (n("open"), n("a1"), n("a2"), n("read"), n("b1"), n("b2"));
    let p = Projection::new(
        vec![
            open.clone(),
            a1.clone(),
            a2.clone(),
            read.clone(),
            b1.clone(),
            b2.clone(),
        ],
        vec![
            calls(&open, &a1),
            calls(&open, &a2),
            calls(&read, &b1),
            calls(&read, &b2),
        ],
    );
    let c = detect(&p);
    let labels: BTreeSet<&str> = c.list.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(
        labels,
        BTreeSet::from(["store.sqlite (open)", "store.sqlite (read)"]),
        "{c:?}"
    );
}

/// A level-0 graph of unit-weight undirected links.
fn level(n: usize, links: &[(u32, u32)]) -> Level {
    let mut rows: Vec<BTreeMap<u32, u64>> = vec![BTreeMap::new(); n];
    let mut deg = vec![0u64; n];
    for &(a, b) in links {
        for (x, y) in [(a, b), (b, a)] {
            *rows[x as usize].entry(y).or_default() += 1;
            deg[x as usize] += 1;
        }
    }
    let adj = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    Level { adj, deg }
}

/// A level-2 graph from `aggregate`: the triangle {0, 1, 2} becomes vertex
/// A with a self-loop of weight 3 (degree 7), and vertex 3 becomes B
/// (degree 1). `2m = 8`. Hand-computed: A moves to B (gain 8 * 1 - 7 * 1 =
/// 1 over 0), B stays (1 over 0), so `[1, 1]`. If the self-loop counted in
/// `k_i,C`, A would stay (8 * 3 = 24 over 1) and B would move: `[0, 0]`.
/// Refinement then merges A into B (A: 8 * 1 >= 7 * 1; B: 8 * 1 >= 1 * 7).
#[test]
fn self_loops_count_in_the_degree_only() {
    let g0 = level(4, &[(0, 1), (0, 2), (1, 2), (2, 3)]);
    let comm0 = [0, 0, 0, 3];
    let (g, map, start) = aggregate(&g0, &comm0, &comm0);
    assert_eq!(map, [0, 0, 0, 1]);
    assert_eq!(start, [0, 1]);
    assert_eq!(g.adj, [vec![(1, 1)], vec![(0, 1)]], "no self-loop entry");
    assert_eq!(g.deg, [7, 1], "the member degree sum");
    let mut comm = start;
    local_moving(&g, &mut comm, 8);
    assert_eq!(comm, [1, 1]);
    assert_eq!(refine(&g, &comm, 8), [1, 1]);
}

/// The `(v, c)` of a vertex whose single move raises modularity, if any.
fn improving_move(g: &Level, comm: &[u32]) -> Option<(usize, u32)> {
    let m2: i128 = g.deg.iter().map(|&d| d as i128).sum();
    let n = g.adj.len();
    let mut tot = vec![0i128; n];
    let mut size = vec![0usize; n];
    for v in 0..n {
        tot[comm[v] as usize] += g.deg[v] as i128;
        size[comm[v] as usize] += 1;
    }
    for v in 0..n {
        let (cur, kv) = (comm[v], g.deg[v] as i128);
        let mut w: BTreeMap<u32, i128> = BTreeMap::new();
        for &(u, x) in &g.adj[v] {
            *w.entry(comm[u as usize]).or_default() += x as i128;
        }
        let stay = m2 * w.get(&cur).copied().unwrap_or(0) - kv * (tot[cur as usize] - kv);
        if size[cur as usize] > 1 && stay < 0 {
            return Some((v, u32::MAX));
        }
        for (&c, &wc) in &w {
            if c != cur && m2 * wc - kv * tot[c as usize] > stay {
                return Some((v, c));
            }
        }
    }
    None
}

/// Each community is connected inside the level-0 graph.
fn connected(g: &Level, comm: &[u32]) -> bool {
    let mut seen = vec![false; comm.len()];
    let mut roots = BTreeSet::new();
    for s in 0..comm.len() {
        if seen[s] {
            continue;
        }
        if !roots.insert(comm[s]) {
            return false;
        }
        let mut stack = vec![s];
        seen[s] = true;
        while let Some(v) = stack.pop() {
            for &(u, _) in &g.adj[v] {
                let u = u as usize;
                if !seen[u] && comm[u] == comm[v] {
                    seen[u] = true;
                    stack.push(u);
                }
            }
        }
    }
    true
}

/// D3: the iterated run ends node-optimal. Random planted partitions from a
/// fixed LCG (no crate, same graphs on each target): no single move of a
/// level-0 vertex raises modularity, and each community stays connected.
#[test]
fn iterated_run_is_node_optimal() {
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rnd = |m: u64| {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (s >> 33) % m
    };
    for case in 0..300 {
        let n = 20 + rnd(60) as usize;
        let k = 2 + rnd(6);
        let (p_in, p_out) = (20 + rnd(60), 1 + rnd(10));
        let mut links = Vec::new();
        for a in 0..n as u32 {
            for b in a + 1..n as u32 {
                let p = if a as u64 % k == b as u64 % k { p_in } else { p_out };
                if rnd(100) < p {
                    links.push((a, b));
                }
            }
        }
        let g = level(n, &links);
        // isolated vertices are no vertex of `detect` (D2)
        if g.deg.contains(&0) {
            continue;
        }
        let comm = leiden(g.clone());
        assert_eq!(improving_move(&g, &comm), None, "case {case}");
        assert!(connected(&g, &comm), "case {case}");
    }
}

#[test]
fn cohesion_of_one_node_is_zero_and_rounds() {
    assert_eq!(cohesion(0, 1), 0.0);
    assert_eq!(cohesion(5, 3), 0.833);
    assert_eq!(cohesion(12, 4), 1.0);
}

#[test]
fn isolated_nodes_and_imports_are_no_input() {
    let (mut n, e) = two_cliques();
    let lone = f("z.lone");
    let (m1, m2) = (node(Kind::Module, "a"), node(Kind::Module, "b"));
    n.extend([lone.clone(), m1.clone(), m2.clone()]);
    let base = detect(&Projection::new(n.clone(), e.clone()));
    let mut more = e.clone();
    more.push(edge(EdgeKind::Imports, &m1, &m2));
    more.push(edge(EdgeKind::Imports, &n[1], &n[5]));
    more.push(edge(EdgeKind::Usage, &n[2], &n[6]));
    more.push(calls(&lone, &m1));
    more.push(calls(&lone, &lone));
    let c = detect(&Projection::new(n, more));
    assert_eq!(c, base);
    assert!(
        c.list
            .iter()
            .all(|k| !k.members.contains(&lone.id) && !k.members.contains(&m1.id))
    );
}

#[test]
fn reads_join_a_variable() {
    let v = node(Kind::Variable, "cfg.LIMIT");
    let (a, b) = (f("cfg.a"), f("cfg.b"));
    let p = Projection::new(
        vec![v.clone(), a.clone(), b.clone()],
        vec![edge(EdgeKind::Reads, &a, &v), edge(EdgeKind::Reads, &b, &v)],
    );
    let c = detect(&p);
    assert_eq!(c.list.len(), 1);
    assert_eq!(c.list[0].members[0], v.id);
    assert_eq!(c.list[0].label, "cfg");
}

/// About 60 nodes: six modules of nine functions in a ring with chords, a
/// class family, a variable, and a few calls between modules.
fn golden_fixture() -> Projection {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mods = ["serve", "store", "graph", "query", "watch", "sync"];
    let fs: Vec<Vec<Node>> = mods
        .iter()
        .map(|m| (0..9).map(|i| f(&format!("{m}.f{i}"))).collect())
        .collect();
    for g in &fs {
        for i in 0..9 {
            edges.push(calls(&g[i], &g[(i + 1) % 9]));
            if i % 3 == 0 {
                edges.push(calls(&g[i], &g[(i + 4) % 9]));
            }
        }
        nodes.extend(g.iter().cloned());
    }
    for (a, b) in [(0, 1), (1, 2), (2, 3), (0, 3), (4, 5), (5, 0)] {
        edges.push(calls(&fs[a][a + 1], &fs[b][b + 2]));
    }
    let base = node(Kind::Class, "model.Base");
    let kids: Vec<Node> = (0..3).map(|i| node(Kind::Class, &format!("model.K{i}"))).collect();
    for k in &kids {
        edges.push(edge(EdgeKind::Inherits, k, &base));
    }
    let limit = node(Kind::Variable, "model.LIMIT");
    edges.push(edge(EdgeKind::Reads, &kids[0], &limit));
    edges.push(edge(EdgeKind::Reads, &fs[2][0], &limit));
    nodes.push(base);
    nodes.extend(kids);
    nodes.push(limit);
    nodes.push(f("lone.f"));
    Projection::new(nodes, edges)
}

fn render(p: &Projection, c: &Communities) -> String {
    let qn = |id: &NodeId| p.nodes[p.index(id).unwrap() as usize].qn.clone();
    let mut s = String::new();
    for k in &c.list {
        let m: Vec<String> = k.members.iter().map(qn).collect();
        s += &format!(
            "{} {} {} {} [{}]\n",
            qn(&k.id),
            k.label,
            k.cohesion,
            k.internal_edges.len(),
            m.join(" ")
        );
    }
    for b in &c.bridges {
        s += &format!(
            "{} {}->{} {}|{} {} {}\n",
            b.edge.kind.as_str(),
            qn(&b.edge.from),
            match &b.edge.to {
                Target::Node(t) => qn(t),
                Target::Name(n) => n.clone(),
            },
            qn(&b.from_community),
            qn(&b.to_community),
            b.pair_edges,
            b.score
        );
    }
    s
}

/// The golden test of the test plan: CI runs it on each target, so a
/// cross-target difference fails the build.
#[test]
fn golden_and_twice_equal() {
    let p = golden_fixture();
    assert!((55..=70).contains(&p.nodes.len()));
    let c = detect(&p);
    assert_eq!(detect(&p), c);
    // each community is connected by its internal edges
    for k in &c.list {
        let mut seen = BTreeSet::from([k.id]);
        while let Some(e) = k.internal_edges.iter().find(|e| {
            let Target::Node(t) = e.to else { unreachable!() };
            seen.contains(&e.from) != seen.contains(&t)
        }) {
            let Target::Node(t) = e.to else { unreachable!() };
            seen.extend([e.from, t]);
        }
        assert_eq!(seen.len(), k.members.len(), "{}", k.label);
    }
    let got = render(&p, &c);
    assert_eq!(got, GOLDEN, "\n{got}");
}

const GOLDEN: &str = "\
query.f5 query 0.167 12 [query.f0 query.f6 query.f1 query.f4 query.f3 query.f7 query.f5 query.f2 query.f8]
serve.f7 serve 0.167 12 [serve.f7 serve.f1 serve.f3 serve.f6 serve.f4 serve.f0 serve.f5 serve.f8 serve.f2]
store.f2 store 0.167 12 [store.f1 store.f3 store.f6 store.f0 store.f7 store.f4 store.f2 store.f5 store.f8]
watch.f1 watch 0.167 12 [watch.f1 watch.f4 watch.f0 watch.f6 watch.f3 watch.f7 watch.f8 watch.f2 watch.f5]
sync.f8 sync 0.167 12 [sync.f7 sync.f1 sync.f3 sync.f0 sync.f6 sync.f4 sync.f8 sync.f5 sync.f2]
graph.f7 graph 0.167 12 [graph.f7 graph.f4 graph.f1 graph.f6 graph.f3 graph.f0 graph.f5 graph.f8 graph.f2]
model.Base model 0.2 4 [model.Base model.K0 model.K2 model.K1 model.LIMIT]
CALLS store.f2->graph.f4 store.f2|graph.f7 1 81
CALLS serve.f1->query.f5 serve.f7|query.f5 1 81
CALLS serve.f1->store.f3 serve.f7|store.f2 1 81
CALLS graph.f3->query.f5 graph.f7|query.f5 1 81
CALLS watch.f5->sync.f7 watch.f1|sync.f8 1 81
CALLS sync.f6->serve.f2 sync.f8|serve.f7 1 81
READS graph.f0->model.LIMIT graph.f7|model.Base 1 45
";

/// D9 measurement, not a gate: `cargo test --release -p giraph --lib
/// d9_measure -- --ignored --nocapture`. The graph of `analysis::d8_measure`.
#[test]
#[ignore]
fn d9_measure() {
    let n = 200_000usize;
    let nodes: Vec<Node> = (0..n).map(|i| f(&format!("m{}.f{i}", i / 20))).collect();
    let mut edges = Vec::with_capacity(n * 3);
    for i in 0..n {
        for k in [1usize, 7, 1013] {
            edges.push(calls(&nodes[i], &nodes[(i * 31 + k) % n]));
        }
    }
    let p = Projection::new(nodes, edges);
    let t = std::time::Instant::now();
    let c = detect(&p);
    eprintln!(
        "detect {:?} ({} links, {} communities, {} bridges)",
        t.elapsed(),
        p.links.len(),
        c.list.len(),
        c.bridges.len()
    );
}
