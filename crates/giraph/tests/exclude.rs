//! `add-index-exclude-file`: the committed `.giraphignore` through the hook,
//! and the two D4 preconditions (b): `repo::read::changes` and
//! `Overlay::changes` list the exclude file, which no plugin indexes.
#![cfg(unix)]

mod common;

use common::{Env, write};
use giraph::graph::build::build;
use giraph::graph::cache::FoldCache;
use giraph::graph::domain::{self, EXCLUDE_FILE};
use giraph::repo::marker;
use giraph::repo::read::{changes, status_paths};
use giraph::repo::tree::GitTree;
use giraph::sync::fold_at;
use giraph::watch::overlay::Overlay;

#[test]
fn commit_of_the_exclude_file_through_the_hook() {
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        "src/app.py",
        "from tests.t import helper\ndef main():\n    helper()\n",
    );
    write(&src, "tests/__init__.py", "");
    write(&src, "tests/t.py", "def helper():\n    pass\n");
    write(&src, EXCLUDE_FILE, "# nothing yet\n");
    let base = e.commit(&src, "one");
    let graph = e.init(&src);
    write(&src, EXCLUDE_FILE, "# nothing yet\ntests/\n");
    let sha = e.commit(&src, "exclude tests");

    // D4 precondition (b): the commit diff lists the exclude file.
    let c = changes(&src, &base, &sha).unwrap();
    assert!(c.changed.contains(EXCLUDE_FILE), "{c:?}");

    let repo = marker::open(&src).unwrap().unwrap();
    let tag = e.tag(&graph, &sha).expect("hook tagged the commit");
    let folded = fold_at(&repo, &mut FoldCache::default(), &tag).unwrap().graph.clone();
    let index = build(&GitTree::open(&src, &sha).unwrap()).unwrap();
    assert_eq!(folded, index, "fold != index");
    assert!(
        !folded.nodes.values().any(|n| n.file.starts_with("tests")),
        "{:?}",
        folded.nodes
    );
    assert!(folded.nodes.values().any(|n| n.file == "src/app.py"));
}

#[test]
fn overlay_lists_a_dirty_exclude_file_and_reads_its_working_copy() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "x = 1\n");
    write(&src, "scripts/s.py", "y = 2\n");
    e.commit(&src, "one");
    write(&src, EXCLUDE_FILE, "scripts/\n");
    let dirty = status_paths(&src).unwrap();
    assert!(dirty.contains(EXCLUDE_FILE), "untracked: {dirty:?}");
    let o = Overlay::new(src.clone(), GitTree::open(&src, "HEAD").unwrap(), dirty).unwrap();
    // D4 precondition (b) for the watcher.
    assert!(o.changes().changed.contains(EXCLUDE_FILE));
    // D3: the overlay serves the working copy, so the domain drops `scripts/`.
    assert_eq!(domain::files(&o).unwrap(), ["a.py"]);
}
