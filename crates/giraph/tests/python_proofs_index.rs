//! `python-proof-coverage` through the engine: the dependency rows of a call
//! chain on an external module (design D5), the `IMPORTS` edge of a scoped
//! import (D4), and the fold of a re-export target change (D5 read set).

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use giraph::graph::affected::{Changes, incremental};
use giraph::graph::build::{Blob, TreeView, build, engine, fingerprint, root_delta};
use giraph::graph::codec::{decode, encode};
use giraph::graph::fold::{apply, fold};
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

fn deps(g: &Graph, file: &str) -> BTreeSet<String> {
    g.deps
        .iter()
        .filter(|d| d.file == file)
        .map(|d| d.path.clone())
        .collect()
}

#[test]
fn call_chain_on_an_external_module_pins_the_rows() {
    let g = build(&tree(&[(
        "a.py",
        "import numpy as np\ndef run(n):\n    return np.array(n, dtype=np.float32).copy()\n",
    )]))
    .unwrap();
    let want: BTreeSet<String> = ["numpy.py", "numpy/__init__.py", "pyproject.toml"]
        .map(String::from)
        .into();
    assert_eq!(deps(&g, "a.py"), want);
}

#[test]
fn import_inside_a_function_is_an_imports_edge() {
    let g = build(&tree(&[
        (
            "a.py",
            "def run():\n    from b import f\n    f()\ndef again():\n    import b\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ]))
    .unwrap();
    assert!(has(&g, EdgeKind::Imports, "a.py:a", "b.py:b"), "{:?}", edges(&g));
    assert!(has(&g, EdgeKind::Calls, "a.py:a.run", "b.py:b.f"));
    // Two imports of one module give one edge.
    let imports = edges(&g).into_iter().filter(|e| e.0 == EdgeKind::Imports).count();
    assert_eq!(imports, 1);
}

/// S1: the imports that the `TYPE_CHECKING` rule drops from `imports` (a
/// rebound name, the alternatives) still give an `IMPORTS` edge.
#[test]
fn type_checking_imports_are_imports_edges() {
    let g = build(&tree(&[
        (
            "a.py",
            "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    from x import A\n    from w import A\nelse:\n    from y import A\n",
        ),
        ("x.py", "class A:\n    pass\n"),
        ("w.py", "class A:\n    pass\n"),
        ("y.py", "class A:\n    pass\n"),
    ]))
    .unwrap();
    for m in ["x.py:x", "w.py:w", "y.py:y"] {
        assert!(has(&g, EdgeKind::Imports, "a.py:a", m), "{m}: {:?}", edges(&g));
    }
}

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

#[test]
fn reexport_target_change_folds_to_the_full_index() {
    let old = tree(&[
        ("a.py", "from b import f\ndef run():\n    f()\n"),
        ("b.py", "from impl import f\n"),
        ("impl.py", "def f():\n    pass\n"),
    ]);
    let new = tree(&[
        ("a.py", "from b import f\ndef run():\n    f()\n"),
        ("b.py", "from impl import f\n"),
    ]);
    let root = root_delta(&old, &sha(0)).unwrap();
    let mut f = fold([&decode(&encode(&root)).unwrap()]).unwrap();
    assert!(has(&f.graph, EdgeKind::Calls, "a.py:a.run", "impl.py:impl.f"));
    assert!(deps(&f.graph, "a.py").contains("impl.py"));

    let changes = Changes {
        changed: BTreeSet::from(["impl.py".to_string()]),
        added_deleted: BTreeSet::from(["impl.py".to_string()]),
        ..Changes::default()
    };
    let records = incremental(&f, fingerprint(), &changes, &new).unwrap();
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
    apply(&mut f, &decode(&encode(&delta)).unwrap()).unwrap();
    // The delta replaced the partition of a.py: the call is a USAGE now.
    assert!(
        has(&f.graph, EdgeKind::Usage, "a.py:a.run", "name:f"),
        "{:?}",
        edges(&f.graph)
    );
    assert_eq!(f.graph, build(&new).unwrap(), "fold != index");
}
