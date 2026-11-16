//! `proven-variable-reads` design D5: `READS` in `impact` and `file_graph`, on
//! the plain graph and on the `memory` and `sqlite` backends.

mod graphs;

use std::collections::BTreeMap;
use std::io;

use giraph::graph::build::{Blob, TreeView, build};
use giraph::graph::model::{EdgeKind, Graph};
use giraph::read::GraphRead;
use giraph::serve::tools;
use giraph::store::conformance::{folded, slot};
use giraph::store::memory::MemStore;
use giraph::store::sqlite::SqliteStore;
use giraph::store::url::ConnectOptions;
use giraph::store::{IndexStore, reset};
use graphs::block_on;
use serde_json::{Value, json};

struct Tree(BTreeMap<String, Vec<u8>>);

impl TreeView for Tree {
    fn files(&self) -> io::Result<Vec<String>> {
        Ok(self.0.keys().filter(|p| gg_extract::is_indexable(p)).cloned().collect())
    }
    fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
        Ok(self.0.get(path).cloned().map(Blob::of))
    }
}

fn graph() -> Graph {
    let src = "LIMIT = 2\ndef a(n):\n    return n < LIMIT + 1\ndef b(f):\n    return (f + 1) % LIMIT\n";
    build(&Tree(BTreeMap::from([("r.py".to_string(), src.as_bytes().to_vec())]))).unwrap()
}

fn limit_id(g: &Graph) -> String {
    g.nodes.values().find(|n| n.qn == "r.LIMIT").unwrap().id.to_string()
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

/// The answers on the plain graph; the `memory` and `sqlite` backends must
/// give the same bytes.
fn on_all(g: &Graph, calls: &[(&str, Value)]) -> Vec<Value> {
    let tmp = tempfile::tempdir().unwrap();
    let mem = MemStore::default();
    let sql = SqliteStore::open(&tmp.path().join("index"), &ConnectOptions::default()).unwrap();
    let want = block_on(async {
        let mut plain = g;
        let want = run(&mut plain, calls).await;
        reset(&mem, &slot("u"), "g1", &folded(g, 1)).await.unwrap();
        let mut r = mem.read(&slot("u")).await.unwrap();
        assert_eq!(run(&mut r, calls).await, want, "memory");
        reset(&sql, &slot("u"), "g1", &folded(g, 1)).await.unwrap();
        let mut r = sql.read(&slot("u")).await.unwrap();
        assert_eq!(run(&mut r, calls).await, want, "sqlite");
        drop(r);
        sql.close().await;
        want
    });
    want.iter().map(|s| serde_json::from_str(s).unwrap()).collect()
}

fn names(v: &Value) -> Vec<(String, u64)> {
    let mut n: Vec<(String, u64)> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| (h["name"].as_str().unwrap().to_owned(), h["depth"].as_u64().unwrap()))
        .collect();
    n.sort();
    n
}

#[test]
fn readers_of_a_constant_and_the_default_kinds() {
    let g = graph();
    let id = limit_id(&g);
    let v = on_all(
        &g,
        &[
            (
                "impact",
                json!({"id": id, "kinds": ["READS"], "depth": 1, "shape": "names"}),
            ),
            ("impact", json!({"id": id, "shape": "names"})),
            ("impact", json!({"id": id, "kinds": [], "depth": 1, "shape": "names"})),
            ("file_graph", json!({"path": "r.py", "edge_kinds": ["READS"]})),
        ],
    );
    let ab = vec![("a".to_string(), 1), ("b".to_string(), 1)];
    assert_eq!(names(&v[0]), ab, "{}", v[0]);
    // Spec scenario "Default kinds": an absent `kinds` holds no READS.
    assert!(names(&v[1]).is_empty(), "{}", v[1]);
    // An empty `kinds` is every kind (also DEFINES from the Module).
    let all = names(&v[2]);
    assert!(ab.iter().all(|x| all.contains(x)), "{}", v[2]);
    // A READS edge item of the full shape is proven.
    let out = v[3]["out_edges"]["items"].as_array().unwrap();
    assert_eq!(out.len(), 2, "{}", v[3]);
    for e in out {
        assert_eq!(e["kind"], json!("READS"), "{e}");
        assert_eq!(e["strength"], json!("proven"), "{e}");
    }
    assert!(EdgeKind::ALL.contains(&EdgeKind::Reads));
}
