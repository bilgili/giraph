//! `javascript-resolver` through the engine: the `CALLS` and `IMPORTS`
//! edges of a JavaScript `require` and the absent `Variable` nodes (D7), and
//! the read set of the new candidates (D6): a later `util.ts` beside
//! `util.js` re-resolves the importer.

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

const UTIL_JS: &str = "function helper(x) { return x; }\nclass Widget {}\nconst LIMIT = 3;\nmodule.exports = { helper, Widget, LIMIT };\n";

#[test]
fn javascript_require_is_proven() {
    let g = build(&tree(&[
        (
            "js/main.js",
            "const { Widget, helper, LIMIT } = require(\"./util\");\nfunction run() { return helper(2); }\n",
        ),
        ("js/util.js", UTIL_JS),
        ("js/w.js", "class W {\n  grow() { this.bump(); }\n  bump() {}\n}\n"),
    ]))
    .unwrap();
    assert!(
        has(
            &g,
            EdgeKind::Calls,
            "js/main.js:js.main.run",
            "js/util.js:js.util.helper"
        ),
        "{:?}",
        edges(&g)
    );
    assert!(has(&g, EdgeKind::Imports, "js/main.js:js.main", "js/util.js:js.util"));
    assert!(has(&g, EdgeKind::Calls, "js/w.js:js.w.W.grow", "js/w.js:js.w.W.bump"));
    let main_vars: Vec<&str> = g
        .nodes
        .values()
        .filter(|n| n.file == "js/main.js" && n.label == "Variable")
        .map(|n| n.qn.as_str())
        .collect();
    assert!(main_vars.is_empty(), "D3: {main_vars:?}");
}

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

#[test]
fn added_typescript_candidate_folds_to_the_full_index() {
    let a = "import { helper } from './util';\nfunction run() { helper(1); }\n";
    let old = tree(&[("a.ts", a), ("util.js", UTIL_JS)]);
    let new = tree(&[
        ("a.ts", a),
        ("util.js", UTIL_JS),
        ("util.ts", "export function helper() {}\n"),
    ]);
    let root = root_delta(&old, &sha(0)).unwrap();
    let mut f = fold([&decode(&encode(&root)).unwrap()]).unwrap();
    assert!(has(&f.graph, EdgeKind::Calls, "a.ts:a.run", "util.js:util.helper"));
    assert!(has(&f.graph, EdgeKind::Imports, "a.ts:a", "util.js:util"));

    let changes = Changes {
        changed: BTreeSet::from(["util.ts".to_string()]),
        added_deleted: BTreeSet::from(["util.ts".to_string()]),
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
    assert!(
        has(&f.graph, EdgeKind::Calls, "a.ts:a.run", "util.ts:util.helper"),
        "{:?}",
        edges(&f.graph)
    );
    assert!(has(&f.graph, EdgeKind::Imports, "a.ts:a", "util.ts:util"));
    assert_eq!(f.graph, build(&new).unwrap(), "fold != index");
}
