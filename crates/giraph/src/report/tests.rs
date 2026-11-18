use super::*;
use crate::graph::model::{Edge, Graph, Target};
use gg_extract::NodeKey;

fn node(kind: Kind, file: &str, qn: &str) -> Node {
    Node::new(
        NodeKey::new(kind, file, qn, ""),
        qn.rsplit('.').next().unwrap_or(qn).into(),
        "python".into(),
        [1, 2],
        [0; 16],
        true,
    )
}

fn edge(kind: EdgeKind, a: &Node, b: &Node) -> Edge {
    Edge {
        kind,
        from: a.id,
        to: Target::Node(b.id),
    }
}

fn graph(nodes: &[Node], edges: Vec<Edge>) -> Graph {
    let mut g = Graph::default();
    g.nodes.extend(nodes.iter().map(|n| (n.id, n.clone())));
    g.edges.extend(edges);
    g
}

fn head() -> Head {
    Head {
        source: "s0".into(),
        graph: "g0".into(),
        engine: "giraph test".into(),
    }
}

fn build(g: &Graph) -> String {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let mut r = g;
    let x = rt.block_on(inputs(&mut r)).unwrap();
    page(&head(), &x, &community::detect(&x.projection))
}

/// Two files that import each other, and two groups of four functions that
/// call inside their group, with one call `a.f3 -> b.g0` between them.
struct Fix {
    g: Graph,
    a: Vec<Node>,
    b: Vec<Node>,
}

fn fix() -> Fix {
    let fa = node(Kind::File, "a.py", "a.py");
    let fb = node(Kind::File, "b.py", "b.py");
    let ma = node(Kind::Module, "a.py", "a");
    let mb = node(Kind::Module, "b.py", "b");
    let group = |file: &str, m: &str, p: &str| -> Vec<Node> {
        (0..4)
            .map(|i| node(Kind::Function, file, &format!("{m}.{p}{i}")))
            .collect()
    };
    let (a, b) = (group("a.py", "a", "f"), group("b.py", "b", "g"));
    let mut nodes = vec![fa, fb, ma.clone(), mb.clone()];
    nodes.extend(a.iter().cloned());
    nodes.extend(b.iter().cloned());
    let mut edges = vec![edge(EdgeKind::Imports, &ma, &mb), edge(EdgeKind::Imports, &mb, &ma)];
    for grp in [&a, &b] {
        for i in 0..4 {
            for j in i + 1..4 {
                edges.push(edge(EdgeKind::Calls, &grp[i], &grp[j]));
            }
        }
    }
    edges.push(edge(EdgeKind::Calls, &a[3], &b[0]));
    edges.push(Edge {
        kind: EdgeKind::Usage,
        from: a[0].id,
        to: Target::Name("missing".into()),
    });
    Fix {
        g: graph(&nodes, edges),
        a,
        b,
    }
}

/// Task 2.6: the byte test over a fixture with hubs, one import cycle, two
/// communities, and one bridge. The ids are the hashes of the node keys.
#[test]
fn byte_test() {
    let f = fix();
    let page = build(&f.g);
    let want = "# giraph report

Source `s0`, graph `g0`, `giraph test`.

## Summary

- Nodes: 12 (File 2, Module 2, Function 8)
- Edges: 16 (CALLS 13, IMPORTS 2, USAGE 1)
- CALLS share: 92% of CALLS + USAGE (CALLS 13, USAGE 1)
- Languages: python 2

## Hubs

| Name | Kind | File | Score |
|---|---|---|---|
| `f3` | Function | `a.py` | 3 |
| `g3` | Function | `b.py` | 3 |
| `f2` | Function | `a.py` | 2 |
| `g2` | Function | `b.py` | 2 |
| `f1` | Function | `a.py` | 1 |
| `g1` | Function | `b.py` | 1 |
| `g0` | Function | `b.py` | 1 |

## Cycles

- 2 files: `b.py`, `a.py`

## Communities

| Label | Size | Cohesion | Id |
|---|---|---|---|
| `a` | 4 | 0.500 | `07833d1c5ea9d624910f940b8798bad8` |
| `b` | 4 | 0.500 | `6cef26427bfaab7fd15113e0d9b9b48d` |

## Bridges

- `f3` (`a.py`) calls `g0` (`b.py`): `a` to `b`

## Suggested questions

1. What calls `f3`? Run `callers` with `id` `32de3840681e806e7ad2a261fe31b574`.
2. What breaks if `f3` changes? Run `impact` with `id` `32de3840681e806e7ad2a261fe31b574`.
3. Why does `b.py` import `a.py`? Run `file_graph` with `path` `b.py` and `edge_kinds` `[\"IMPORTS\"]`.
4. What is in `a`? Run `get_community` with `id` `07833d1c5ea9d624910f940b8798bad8`.
5. Why does `f3` call `g0`? Run `file_graph` with `path` `a.py`.
6. What calls `g3`? Run `callers` with `id` `d65f2d721d66e98c596c99f5c5ef2c48`.
7. What is in `b`? Run `get_community` with `id` `6cef26427bfaab7fd15113e0d9b9b48d`.
";
    assert_eq!(page, want);
    assert_eq!(page, build(&f.g), "the same input gives the same bytes");
    let _ = (&f.a, &f.b);
}

/// Spec scenario "Empty graph": all six sections, `None.` in four.
#[test]
fn empty_graph_has_six_sections() {
    let g = graph(&[node(Kind::File, "a.py", "a.py")], vec![]);
    let page = build(&g);
    for s in [
        "Summary",
        "Hubs",
        "Cycles",
        "Communities",
        "Bridges",
        "Suggested questions",
    ] {
        assert!(page.contains(&format!("## {s}\n")), "{s}: {page}");
    }
    assert_eq!(page.matches("None.\n").count(), 5, "{page}");
    assert!(
        page.contains("- CALLS share: n/a\n") && page.contains("- Edges: 0\n"),
        "{page}"
    );
    let none = |s: &str| page.contains(&format!("## {s}\n\nNone.\n"));
    assert!(
        ["Hubs", "Cycles", "Communities", "Bridges"].into_iter().all(none),
        "{page}"
    );
    // A graph with no node at all also gives a page.
    assert!(build(&Graph::default()).contains("- Languages: none\n"));
}

/// The cell rule: a control character, `|`, and a backtick cannot break a
/// row, and a long text is cut at a character boundary.
#[test]
fn cell_rule() {
    assert_eq!(cell("a\nb\r\tc"), "a b  c");
    assert_eq!(cell("a|b`c"), "a\\|b'c");
    let long = "é".repeat(100);
    let c = cell(&long);
    assert!(c.ends_with('…') && c.len() <= CELL_MAX + 3, "{c}");
    assert!(std::str::from_utf8(c.as_bytes()).is_ok());
    // A file name with a newline gives one table row.
    let file = node(Kind::File, "x\ny.py", "x\ny.py");
    let (f, h) = (
        node(Kind::Function, "x\ny.py", "x.f"),
        node(Kind::Function, "x\ny.py", "x.g"),
    );
    let g = graph(&[file, f.clone(), h.clone()], vec![edge(EdgeKind::Calls, &h, &f)]);
    let page = build(&g);
    assert!(page.contains("| `f` | Function | `x y.py` | 1 |\n"), "{page}");
}

/// Task 2.6: a graph of 200,000 nodes with long names, 20 import cycles, and
/// many communities. The page stays under `MAX_PAGE`, and the guard stays
/// unused. Most nodes are isolated, so the debug build stays fast.
#[test]
fn size_bound_at_200k_nodes() {
    let long = "n".repeat(200);
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    // 20 import cycles of 12 files each; each file has a long path.
    for c in 0..20 {
        let ms: Vec<Node> = (0..12)
            .map(|i| {
                let file = format!("{long}/c{c}/f{i}.py");
                nodes.push(node(Kind::File, &file, &file));
                node(Kind::Module, &file, &format!("m{c}_{i}"))
            })
            .collect();
        for i in 0..12 {
            edges.push(edge(EdgeKind::Imports, &ms[i], &ms[(i + 1) % 12]));
        }
        nodes.extend(ms);
    }
    // 40 cliques of 4 functions with long names, chained by one call each.
    let mut prev: Option<Node> = None;
    for k in 0..40 {
        let fs: Vec<Node> = (0..4)
            .map(|i| {
                node(
                    Kind::Function,
                    &format!("{long}/k{k}.py"),
                    &format!("{long}.k{k}.{long}{i}"),
                )
            })
            .collect();
        for i in 0..4 {
            for j in i + 1..4 {
                edges.push(edge(EdgeKind::Calls, &fs[i], &fs[j]));
            }
        }
        if let Some(p) = &prev {
            edges.push(edge(EdgeKind::Calls, p, &fs[0]));
        }
        prev = Some(fs[3].clone());
        nodes.extend(fs);
    }
    let have = nodes.len();
    for i in 0..(200_000 - have) {
        nodes.push(node(Kind::Function, "iso.py", &format!("iso.i{i}")));
    }
    let g = graph(&nodes, edges);
    assert_eq!(g.nodes.len(), 200_000);
    let page = build(&g);
    assert!(page.len() <= MAX_PAGE, "{}", page.len());
    assert!(!page.contains("The page was cut"), "the guard ran: {}", page.len());
}

/// The guard keeps the limit when the bound has an error.
#[test]
fn guard_cuts_at_a_line_end() {
    let line = format!("{}\n", "x".repeat(99));
    let long = line.repeat(200);
    let g = guard(long);
    assert!(
        g.len() <= MAX_PAGE && g.ends_with("The page was cut at 16,000 bytes.\n"),
        "{}",
        g.len()
    );
    let short = "ok\n".to_owned();
    assert_eq!(guard(short.clone()), short);
}

/// The text of the section `## <name>`, up to the next section.
fn section<'a>(page: &'a str, name: &str) -> &'a str {
    let at = page.find(&format!("## {name}\n")).unwrap();
    let rest = &page[at + 3..];
    rest.find("\n## ").map_or(rest, |e| &rest[..e])
}

/// The caps of D3: 10 hubs, 5 cycles, 8 members, 10 communities, 5 bridges,
/// and 10 languages, each followed by `and <k> more` where the list has one.
#[test]
fn caps_hold() {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    // 12 hubs: each has a caller, so each has a score of 1.
    for i in 0..12 {
        let (a, b) = (
            node(Kind::Function, "h.py", &format!("h.a{i}")),
            node(Kind::Function, "h.py", &format!("h.b{i}")),
        );
        edges.push(edge(EdgeKind::Calls, &a, &b));
        nodes.extend([a, b]);
    }
    // 6 two-file cycles and one cycle of 10 files.
    let ring = |tag: &str, n: usize, nodes: &mut Vec<Node>, edges: &mut Vec<Edge>| {
        let ms: Vec<Node> = (0..n)
            .map(|i| {
                let f = format!("{tag}{i}.py");
                nodes.push(node(Kind::File, &f, &f));
                node(Kind::Module, &f, &format!("{tag}{i}"))
            })
            .collect();
        for i in 0..n {
            edges.push(edge(EdgeKind::Imports, &ms[i], &ms[(i + 1) % n]));
        }
        nodes.extend(ms);
    };
    for c in 0..6 {
        ring(&format!("c{c}_"), 2, &mut nodes, &mut edges);
    }
    ring("big_", 10, &mut nodes, &mut edges);
    // 12 cliques of 4, chained by one call: 12 communities, 11 bridges.
    let mut prev: Option<Node> = None;
    for k in 0..12 {
        let fs: Vec<Node> = (0..4)
            .map(|i| node(Kind::Function, &format!("k{k}.py"), &format!("k{k}.f{i}")))
            .collect();
        for i in 0..4 {
            for j in i + 1..4 {
                edges.push(edge(EdgeKind::Calls, &fs[i], &fs[j]));
            }
        }
        if let Some(p) = &prev {
            edges.push(edge(EdgeKind::Calls, p, &fs[0]));
        }
        prev = Some(fs[3].clone());
        nodes.extend(fs);
    }
    // 12 file extensions, and one file with no language.
    for ext in [
        "py", "rs", "js", "ts", "go", "java", "c", "cpp", "rb", "cs", "php", "swift", "kt", "scala", "lua",
    ] {
        let f = format!("lang.{ext}");
        nodes.push(node(Kind::File, &f, &f));
    }
    nodes.push(node(Kind::File, "x.zzzunknown", "x.zzzunknown"));
    let page = build(&graph(&nodes, edges));
    let rows = |s: &str| s.lines().filter(|l| l.starts_with("| `")).count();
    let lines = |s: &str, p: &str| s.lines().filter(|l| l.starts_with(p)).count();
    assert_eq!(rows(section(&page, "Hubs")), 10, "{page}");
    assert_eq!(rows(section(&page, "Communities")), 10, "{page}");
    assert_eq!(lines(section(&page, "Cycles"), "- "), 5, "{page}");
    assert_eq!(lines(section(&page, "Bridges"), "- "), 5, "{page}");
    assert!(section(&page, "Cycles").contains("and 2 more"), "{page}");
    assert!(page.contains("other 1"), "{page}");
    let langs = page.lines().find(|l| l.starts_with("- Languages:")).unwrap();
    assert!(langs.contains(" more"), "{langs}");
}
