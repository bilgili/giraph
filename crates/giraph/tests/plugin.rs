//! Slice 4 acceptance: a plugin in its own crate appears in the graph with no
//! engine change (AC-3), and a plugin `version()` change changes the engine
//! fingerprint (design D3).

use std::io;

use gg_toy_plugin::Toy;
use giraph::graph::build::{self, TreeView};
use giraph::graph::model::Graph;

/// A tree held in memory, in path order.
struct Mem(Vec<(&'static str, &'static [u8])>);

impl TreeView for Mem {
    fn files(&self) -> io::Result<Vec<String>> {
        Ok(self
            .0
            .iter()
            .filter(|(p, _)| gg_extract::is_indexable(p))
            .map(|(p, _)| (*p).to_owned())
            .collect())
    }

    fn blob(&self, path: &str) -> io::Result<Option<build::Blob>> {
        Ok(self
            .0
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, b)| build::Blob::of(b.to_vec())))
    }
}

/// Sorted QNs of one kind (node order is id order, a hash order).
fn qns(g: &Graph, kind: gg_extract::Kind) -> Vec<String> {
    let mut v: Vec<String> = g
        .nodes
        .values()
        .filter(|n| n.kind == kind)
        .map(|n| n.qn.clone())
        .collect();
    v.sort();
    v
}

#[test]
fn ac3_toy_plugin_appears_in_the_graph() {
    gg_extract::check_registry().unwrap();
    let names: Vec<&str> = gg_extract::registry().plugins().iter().map(|p| p.name()).collect();
    // The linked languages of gg-extract (US-006) plus the toy plugin.
    let mut want: Vec<&str> = gg_extract::linked_rows().iter().map(|r| r.name).collect();
    want.push("toy");
    want.sort_unstable();
    assert_eq!(names, want);
    let tree = Mem(vec![
        ("pkg/a.toy", b"fn hello\nnot a def\nfn world\n"),
        ("pkg/b.py", b"def f():\n    pass\n"),
        ("pkg/c.unknown", b"fn nope\n"),
    ]);
    let g = build::build(&tree).unwrap();
    assert_eq!(
        qns(&g, gg_extract::Kind::Function),
        ["pkg.a.hello", "pkg.a.world", "pkg.b.f"]
    );
    let mut files: Vec<&str> = g
        .nodes
        .values()
        .filter(|n| n.kind == gg_extract::Kind::File)
        .map(|n| n.file.as_str())
        .collect();
    files.sort_unstable();
    assert_eq!(files, ["pkg/a.toy", "pkg/b.py"]);
    // The same bytes give the same graph (AC-2 for a plugin).
    assert_eq!(g, build::build(&tree).unwrap());
}

#[test]
fn plugin_set_and_version_change_the_fingerprint() {
    static V1: Toy = Toy { version: 1 };
    static V2: Toy = Toy { version: 2 };
    let fp = |p: &[&dyn gg_extract::LanguagePlugin]| build::fingerprint_of(&gg_extract::fingerprint_inputs_of(p));
    assert_ne!(fp(&[&V1]), fp(&[&V2]), "a version bump must change the fingerprint");
    assert_eq!(fp(&[&V1]), fp(&[&V1]));

    // The toy plugin is part of the linked fingerprint.
    let builtin: Vec<&dyn gg_extract::LanguagePlugin> = gg_extract::registry()
        .plugins()
        .iter()
        .copied()
        .filter(|p| p.name() != "toy")
        .collect();
    assert_ne!(build::fingerprint(), fp(&builtin));
    let inputs = gg_extract::fingerprint_inputs();
    assert!(
        inputs.iter().any(|l| l == "plugin toy [toy] v1 resolver  v0"),
        "{inputs:?}"
    );
}
