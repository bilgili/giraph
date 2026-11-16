//! `node-key-collisions` through the engine: the `CALLS` edge of a call of a
//! TypeScript overload set (D2), the edge of a Go method call from the Method
//! node (D1), and the rename lineage of the first delta after the upgrade
//! (D4, task 3.3).

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use giraph::graph::affected::{Changes, incremental};
use giraph::graph::build::{Blob, TreeView, build, engine, fingerprint};
use giraph::graph::codec::{decode, encode};
use giraph::graph::fold::{Folded, apply, fold};
use giraph::graph::model::{Delta, DeltaKind, Edge, EdgeKind, Graph, Header, NodeId, Target};

struct Tree(BTreeMap<String, Vec<u8>>);

impl TreeView for Tree {
    fn files(&self) -> io::Result<Vec<String>> {
        Ok(self.0.keys().filter(|p| gg_extract::is_indexable(p)).cloned().collect())
    }
    fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
        Ok(self.0.get(path).cloned().map(Blob::of))
    }
}

fn tree(files: &[(&str, &str)]) -> Tree {
    Tree(
        files
            .iter()
            .map(|(p, b)| (p.to_string(), b.as_bytes().to_vec()))
            .collect(),
    )
}

/// `(kind, from file:qn, to)`: the target node's `file:qn`, or `name:<name>`.
fn edges(g: &Graph) -> BTreeSet<(EdgeKind, String, String)> {
    let qn = |id: &NodeId| {
        g.nodes
            .get(id)
            .map_or("?".to_string(), |n| format!("{}:{}", n.file, n.qn))
    };
    g.edges
        .iter()
        .map(|Edge { kind, from, to }| {
            let to = match to {
                Target::Node(id) => qn(id),
                Target::Name(n) => format!("name:{n}"),
            };
            (*kind, qn(from), to)
        })
        .collect()
}

fn has(g: &Graph, kind: EdgeKind, from: &str, to: &str) -> bool {
    edges(g).contains(&(kind, from.to_string(), to.to_string()))
}

/// `(qn, span)` of the nodes of `file` with the label `label`.
fn nodes<'g>(g: &'g Graph, file: &str, label: &str) -> Vec<(&'g str, [u32; 2])> {
    g.nodes
        .values()
        .filter(|n| n.file == file && n.label == label)
        .map(|n| (n.qn.as_str(), n.span))
        .collect()
}

const UTIL_TS: &str = "\
export function over(a: number): number;
export function over(a: string): string;
export function over(a: any): any { return a; }
export function load(p: Plan): Result;
export function load(p: string): Result;
export function load(p: any): any { return p; }
";

#[test]
fn typescript_overloaded_call_is_proven() {
    let g = build(&tree(&[
        ("util.ts", UTIL_TS),
        (
            "main.ts",
            "import { over } from \"./util\";\nexport function run() { return over(1); }\n",
        ),
        (
            "types.d.ts",
            "declare function dd(a: number): void;\ndeclare function dd(a: string): void;\n",
        ),
    ]))
    .unwrap();
    assert_eq!(
        nodes(&g, "util.ts", "Function"),
        [("util.load", [4, 6]), ("util.over", [1, 3])],
        "one node per set"
    );
    assert!(
        has(&g, EdgeKind::Calls, "main.ts:main.run", "util.ts:util.over"),
        "{:?}",
        edges(&g)
    );
    for t in ["Plan", "Result"] {
        assert!(has(&g, EdgeKind::TypeRef, "util.ts:util.load", &format!("name:{t}")));
    }
    assert_eq!(nodes(&g, "types.d.ts", "Function"), [("types.d.dd", [1, 2])]);
}

const UTIL_GO: &str = "\
package util

type Widget struct{ n int }

type Box struct{ n int }

func (w *Widget) Bump() int { w.n++; return w.n }

func (b *Box) Bump() int { b.n += 2; return b.n }

func (w *Widget) Grow() int { return w.Bump() }

func (w *Widget) Edit() int { return 1 }
";

#[test]
fn go_method_call_is_an_edge_of_the_method_node() {
    let g = build(&tree(&[("util/util.go", UTIL_GO)])).unwrap();
    let mut methods = nodes(&g, "util/util.go", "Method");
    methods.sort();
    assert_eq!(
        methods,
        [
            ("util.Box.Bump", [9, 9]),
            ("util.Widget.Bump", [7, 7]),
            ("util.Widget.Edit", [13, 13]),
            ("util.Widget.Grow", [11, 11]),
        ]
    );
    assert!(
        has(&g, EdgeKind::Usage, "util/util.go:util.Widget.Grow", "name:w.Bump"),
        "{:?}",
        edges(&g)
    );
    assert!(!has(&g, EdgeKind::Usage, "util/util.go:util", "name:w.Bump"));
}

#[test]
fn edit_of_an_overload_signature_is_a_change() {
    // Spec scenario "Edit of an overload signature": only the second
    // signature of `over` changes; `commit_changes` compares the two folds
    // with `history::diff` and lists `over` in `changed`.
    let fold_of = |src: &str| Folded {
        graph: build(&tree(&[("util.ts", src)])).unwrap(),
        ..Folded::default()
    };
    let edited = UTIL_TS.replace("over(a: string): string;", "over(a: string, b: Extra): string;");
    let (pre, post) = (fold_of(UTIL_TS), fold_of(&edited));
    let (files, _) = giraph::history::diff(Some(&pre), &post, None);
    let util = files.iter().find(|f| f.file == "util.ts").expect("util.ts changed");
    let changed: Vec<&str> = util.changed.iter().map(|n| n.qn.as_str()).collect();
    assert_eq!(changed, ["util.over"], "{util:?}");
    assert!(util.added.iter().chain(&util.removed).all(|n| n.name != "over"));
}

#[test]
fn go_parenthesised_receiver_is_defined_by_its_type() {
    let g = build(&tree(&[(
        "util/util.go",
        "package util\n\ntype Widget struct{}\n\ntype Box struct{}\n\n\
func (w (*Widget)) Same() {}\n\nfunc (b (*Box)) Same() {}\n\nfunc (b (Box)) ParenV() {}\n",
    )]))
    .unwrap();
    let mut methods = nodes(&g, "util/util.go", "Method");
    methods.sort();
    assert_eq!(
        methods,
        [
            ("util.Box.ParenV", [11, 11]),
            ("util.Box.Same", [9, 9]),
            ("util.Widget.Same", [7, 7]),
        ]
    );
    for (t, m) in [("Box", "ParenV"), ("Box", "Same"), ("Widget", "Same")] {
        assert!(
            has(
                &g,
                EdgeKind::Defines,
                &format!("util/util.go:util.{t}"),
                &format!("util/util.go:util.{t}.{m}")
            ),
            "{t}.{m}: {:?}",
            edges(&g)
        );
    }
}

// ---- D4: the rename lineage of the first delta after the upgrade ----

const SAME_A: &str = "package a\n\ntype T struct{}\n\nfunc (t T) Same() int { return 1 }\n";
const SAME_B: &str = "package b\n\ntype T struct{}\n\nfunc (t T) Same() int { return 1 }\n";

/// The root delta of `util/util.go` = `UTIL_GO`, `a/a.go` = `SAME_A`, and
/// `b/b.go` = `SAME_B`, written by the engine before this change (giraph
/// 1.0.1 at 2c7ceab, `go` row version 2). The current engine cannot write it
/// again; `old_base` pins what it holds.
///
/// To regenerate it: build giraph at commit `2c7ceab`, commit the three
/// files above (and nothing else) in a scratch git repository, run
/// `giraph index <repo> -o node_keys_old_base.delta`, and set the header
/// `source_sha` to forty zeros (`sha(0)`). The file is delta format v1
/// (JSONL); it stays valid while the codec decodes format v1.
const OLD_BASE: &[u8] = include_bytes!("fixtures/node_keys_old_base.delta");

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

/// The fold of `OLD_BASE`: the flat Go method QNs, and `Widget.Bump` and
/// `Box.Bump` merged into one node that spans both (key uniqueness).
fn old_base() -> Folded {
    let f = fold([&decode(OLD_BASE).unwrap()]).unwrap();
    assert_ne!(f.fingerprint, fingerprint(), "an older engine");
    let mut methods = nodes(&f.graph, "util/util.go", "Method");
    methods.sort();
    assert_eq!(
        methods,
        [("util.Bump", [7, 9]), ("util.Edit", [13, 13]), ("util.Grow", [11, 11])]
    );
    assert_eq!(nodes(&f.graph, "a/a.go", "Method"), [("a.Same", [5, 5])]);
    assert_eq!(nodes(&f.graph, "b/b.go", "Method"), [("b.Same", [5, 5])]);
    f
}

/// The delta of the new engine from `base` to `files`: the records, and the
/// fold after it.
fn upgrade(base: &Folded, files: &[(&str, &str)], renames: &[(&str, &str)]) -> (Vec<Edge>, Folded) {
    let new = tree(files);
    let changes = Changes {
        changed: files.iter().map(|(p, _)| p.to_string()).collect(),
        renames: renames.iter().map(|(o, n)| (o.to_string(), n.to_string())).collect(),
        ..Changes::default()
    };
    let records = incremental(base, fingerprint(), &changes, &new).unwrap();
    let lineage: Vec<Edge> = records.lineage.iter().cloned().collect();
    let delta = Delta {
        header: Header {
            kind: DeltaKind::Commit,
            source_sha: Some(sha(1)),
            base_source_sha: Some(sha(0)),
            parent_graph_rev: Some(sha(1000)),
            engine: engine(),
            fingerprint: fingerprint(),
        },
        records,
    };
    let mut f = base.clone();
    apply(&mut f, &decode(&encode(&delta)).unwrap()).unwrap();
    assert_eq!(f.graph, build(&new).unwrap(), "fold != index");
    (lineage, f)
}

/// The `RENAMED_FROM` edges whose new node is a Method: `(new qn, old qn)`.
fn method_lineage(lineage: &[Edge], base: &Folded, after: &Folded) -> BTreeSet<(String, String)> {
    lineage
        .iter()
        .filter_map(|e| {
            let (EdgeKind::RenamedFrom, Target::Node(old)) = (e.kind, &e.to) else {
                return None;
            };
            let new = after.graph.nodes.get(&e.from).filter(|n| n.label == "Method")?;
            Some((new.qn.clone(), base.graph.nodes[old].qn.clone()))
        })
        .collect()
}

/// The commit edits `Edit` and nothing else of the three files.
const UTIL_GO_EDITED: &str = "\
package util

type Widget struct{ n int }

type Box struct{ n int }

func (w *Widget) Bump() int { w.n++; return w.n }

func (b *Box) Bump() int { b.n += 2; return b.n }

func (w *Widget) Grow() int { return w.Bump() }

func (w *Widget) Edit() int { return 2 }
";

/// D4: an unedited method keeps a lineage edge exactly when it is the payload
/// of its old node and its text is unique among the removed and among the
/// added nodes. `Box.Bump` (not the payload), `Edit` (edited), and the two
/// byte-identical `Same` methods get none.
fn expected() -> BTreeSet<(String, String)> {
    [("util.Widget.Bump", "util.Bump"), ("util.Widget.Grow", "util.Grow")]
        .into_iter()
        .map(|(n, o)| (n.to_string(), o.to_string()))
        .collect()
}

#[test]
fn upgrade_delta_lineage_of_go_methods() {
    let base = old_base();
    let (lineage, after) = upgrade(
        &base,
        &[("util/util.go", UTIL_GO_EDITED), ("a/a.go", SAME_A), ("b/b.go", SAME_B)],
        &[],
    );
    assert_eq!(method_lineage(&lineage, &base, &after), expected(), "{lineage:?}");

    // `history` by name: the upgrade commit shows a removal and an addition,
    // and the two folds come from different engines.
    let (files, engine_changed) = giraph::history::diff(Some(&base), &after, None);
    assert!(engine_changed);
    let util = files.iter().find(|f| f.file == "util/util.go").unwrap();
    let named = |list: &[giraph::graph::model::Node]| -> Vec<String> {
        let mut v: Vec<String> = list.iter().filter(|n| n.name == "Bump").map(|n| n.qn.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(named(&util.removed), ["util.Bump"]);
    assert_eq!(named(&util.added), ["util.Box.Bump", "util.Widget.Bump"]);
    assert!(named(&util.changed).is_empty());
}

#[test]
fn upgrade_delta_with_a_git_rename_pairs_no_method_by_name() {
    let base = old_base();
    let (lineage, after) = upgrade(
        &base,
        &[("util/core.go", UTIL_GO_EDITED), ("a/a.go", SAME_A), ("b/b.go", SAME_B)],
        &[("util/util.go", "util/core.go")],
    );
    // The first case (same suffix) pairs the File, the Module, the types, and
    // the fields; a method suffix changes from `Bump` to `Widget.Bump`, so the
    // methods get the edges of the second case only.
    assert_eq!(method_lineage(&lineage, &base, &after), expected(), "{lineage:?}");
    let file = |g: &Graph, path: &str| {
        g.nodes
            .values()
            .find(|n| n.file == path && n.label == "File")
            .unwrap()
            .id
    };
    assert!(lineage.iter().any(
        |e| e.from == file(&after.graph, "util/core.go") && e.to == Target::Node(file(&base.graph, "util/util.go"))
    ));
    for t in ["util.Widget", "util.Box"] {
        assert!(
            lineage.iter().any(|e| after.graph.nodes[&e.from].qn == t),
            "{t}: {lineage:?}"
        );
    }
}
