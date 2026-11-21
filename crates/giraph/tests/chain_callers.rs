//! `callee-name-chains` task 3.3: a C++ call through a pointer (`p->bump()`,
//! `this->bump()`) records `p.bump` and `this.bump`, so `callers` of the
//! method `bump` with `include_unproven` finds both calls by name (design D3).

use std::collections::BTreeMap;
use std::io;

use giraph::graph::build::{Blob, TreeView, build};
use giraph::graph::model::{Edge, EdgeKind, Target};
use giraph::query;

struct Tree(BTreeMap<String, Vec<u8>>);

impl TreeView for Tree {
    fn files(&self) -> io::Result<Vec<String>> {
        Ok(self.0.keys().filter(|p| gg_extract::is_indexable(p)).cloned().collect())
    }
    fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
        Ok(self.0.get(path).cloned().map(Blob::of))
    }
}

const SRC: &str = "\
struct W { void bump() {} void run(); };
void W::run() { this->bump(); }
void drive(W *p) { p->bump(); }
";

#[test]
fn callers_find_a_call_through_a_pointer() {
    let g = build(&Tree(BTreeMap::from([("w.cpp".to_owned(), SRC.as_bytes().to_vec())]))).unwrap();
    let names: Vec<&str> = g
        .edges
        .iter()
        .filter_map(|Edge { kind, to, .. }| match (kind, to) {
            (EdgeKind::Usage, Target::Name(n)) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    assert!(names.contains(&"p.bump") && names.contains(&"this.bump"), "{names:?}");
    let bump = g.nodes.values().find(|n| n.name == "bump").expect("the method bump").id;
    let page = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let mut r = &g;
            query::callers(&mut r, &bump, true, false, None).await.unwrap()
        });
    let mut callers: Vec<String> = page
        .items
        .iter()
        .filter_map(|h| h.node.as_ref().map(|n| n.qn.clone()))
        .collect();
    callers.sort();
    assert_eq!(callers, ["w.W.run", "w.drive"]);
}
