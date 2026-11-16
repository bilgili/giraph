//! `proven-variable-reads` through the engine: one `READS` edge for each pair
//! of a reader and a variable (design D1), the edge next to the `USAGE` of a
//! call argument (D3), the class body (D4), the dependency rows of a read,
//! and the fold of a commit that removes the assignment (read set).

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

fn reads(g: &Graph) -> BTreeSet<(String, String)> {
    edges(g)
        .into_iter()
        .filter(|e| e.0 == EdgeKind::Reads)
        .map(|(_, f, t)| (f, t))
        .collect()
}

fn pair(from: &str, to: &str) -> (String, String) {
    (from.to_owned(), to.to_owned())
}

#[test]
fn two_reads_in_one_function_give_one_edge() {
    let g = build(&tree(&[(
        "r.py",
        "LIMIT = 2\ndef f(n):\n    if n < LIMIT:\n        return n % LIMIT\n    return LIMIT\n",
    )]))
    .unwrap();
    assert_eq!(reads(&g), BTreeSet::from([pair("r.py:r.f", "r.py:r.LIMIT")]));
    let n = g.edges.iter().filter(|e| e.kind == EdgeKind::Reads).count();
    assert_eq!(n, 1);
}

#[test]
fn a_call_argument_gives_usage_and_reads() {
    let g = build(&tree(&[("r.py", "LIMIT = 2\ndef c():\n    return make(LIMIT)\n")])).unwrap();
    let e = edges(&g);
    assert!(
        e.contains(&(EdgeKind::Reads, "r.py:r.c".into(), "r.py:r.LIMIT".into())),
        "{e:?}"
    );
    assert!(
        e.contains(&(EdgeKind::Usage, "r.py:r.c".into(), "name:LIMIT".into())),
        "{e:?}"
    );
}

#[test]
fn a_read_through_an_import_reaches_the_other_file() {
    let g = build(&tree(&[
        ("c.py", "LIMIT = 2\n"),
        ("d.py", "from c import LIMIT\ndef f():\n    return LIMIT\n"),
    ]))
    .unwrap();
    assert_eq!(reads(&g), BTreeSet::from([pair("d.py:d.f", "c.py:c.LIMIT")]));
}

#[test]
fn class_body_reads_and_class_attributes() {
    let g = build(&tree(&[(
        "r.py",
        "LIMIT = 2\nclass K:\n    x = LIMIT\nclass J:\n    LIMIT = 5\n    y = LIMIT\n    def m(self):\n        return LIMIT\n",
    )]))
    .unwrap();
    assert_eq!(
        reads(&g),
        BTreeSet::from([pair("r.py:r.K", "r.py:r.LIMIT"), pair("r.py:r.J.m", "r.py:r.LIMIT")])
    );
}

#[test]
fn a_read_adds_no_dependency_row() {
    let g = build(&tree(&[(
        "a.py",
        "import numpy as np\ndef run(n):\n    return n * np.pi\n",
    )]))
    .unwrap();
    let deps: BTreeSet<String> = g
        .deps
        .iter()
        .filter(|d| d.file == "a.py")
        .map(|d| d.path.clone())
        .collect();
    let want: BTreeSet<String> = ["numpy.py", "numpy/__init__.py", "pyproject.toml"]
        .map(String::from)
        .into();
    assert_eq!(deps, want);
}

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

/// The read set: a commit removes the module-level assignment of `c.py`;
/// the reader in `d.py` loses its edge, and the fold equals a full index.
#[test]
fn removing_the_assignment_folds_to_the_full_index() {
    let reader = "from c import LIMIT\ndef f():\n    return LIMIT\n";
    let old = tree(&[("c.py", "LIMIT = 2\ndef g():\n    pass\n"), ("d.py", reader)]);
    let new = tree(&[("c.py", "def g():\n    pass\n"), ("d.py", reader)]);
    let root = root_delta(&old, &sha(0)).unwrap();
    let mut f = fold([&decode(&encode(&root)).unwrap()]).unwrap();
    assert_eq!(reads(&f.graph), BTreeSet::from([pair("d.py:d.f", "c.py:c.LIMIT")]));

    let changes = Changes {
        changed: BTreeSet::from(["c.py".to_string()]),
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
    assert!(reads(&f.graph).is_empty(), "{:?}", edges(&f.graph));
    assert_eq!(f.graph, build(&new).unwrap(), "fold != index");
}

/// Review W6: a property getter and setter share one QN; the edge comes from
/// the node of the definition that holds the read.
#[test]
fn a_setter_read_comes_from_the_setter_node() {
    let g = build(&tree(&[(
        "p.py",
        "OTHER = 3\nclass P:\n    @property\n    def v(self):\n        return 1\n    @v.setter\n    def v(self, val):\n        self._v = OTHER\n",
    )]))
    .unwrap();
    let getter = g.nodes.values().find(|n| n.qn == "p.P.v" && n.span[1] == 5).unwrap();
    let setter = g.nodes.values().find(|n| n.qn == "p.P.v" && n.span[1] == 8).unwrap();
    assert_ne!(getter.id, setter.id);
    let froms: Vec<_> = g
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Reads)
        .map(|e| e.from)
        .collect();
    assert_eq!(froms, [setter.id], "getter {getter:?}, setter {setter:?}");
}
