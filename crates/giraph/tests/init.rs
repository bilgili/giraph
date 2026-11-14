//! AC-12 (amended in prd.json): `giraph init` on a repository with 100 commits writes exactly
//! one root delta, creates only the `src/<HEAD>` tag, and installs the four hooks.
#![cfg(unix)]

mod common;

use common::{Env, write};
use giraph::graph::codec;
use giraph::graph::model::DeltaKind;

#[test]
fn ac12_init_on_100_commit_history_writes_one_root_delta_and_installs_hooks() {
    let e = Env::new();
    let src = e.bare_source();
    let mut head = String::new();
    for i in 0..100 {
        write(
            &src,
            &format!("m{}.py", i % 7),
            &format!("def f{i}():\n    return {i}\n"),
        );
        head = e.commit(&src, &format!("c{i}"));
    }
    assert_eq!(e.git(&src, &["rev-list", "--count", "HEAD"]), "100");

    let graph = e.init(&src);

    let tags = e.git(&graph, &["for-each-ref", "--format=%(refname)", "refs/tags/"]);
    assert_eq!(tags, format!("refs/tags/src/{head}"), "only the HEAD tag exists");

    let files = e.git(
        &graph,
        &["ls-tree", "-r", "--name-only", &format!("refs/tags/src/{head}")],
    );
    assert_eq!(files, format!("deltas/{head}.jsonl"), "exactly one delta file");
    assert_eq!(
        e.git(&graph, &["rev-list", "--count", &format!("refs/tags/src/{head}")]),
        "1"
    );

    let bytes = e.git(
        &graph,
        &["cat-file", "blob", &format!("refs/tags/src/{head}:deltas/{head}.jsonl")],
    );
    let delta = codec::decode(format!("{bytes}\n").as_bytes()).expect("canonical delta");
    assert_eq!(delta.header.kind, DeltaKind::Root);
    assert_eq!(delta.header.parent_graph_rev, None);
    assert_eq!(delta.header.source_sha.as_deref(), Some(head.as_str()));

    let hooks = src.join(".git/hooks");
    for name in ["post-commit", "post-rewrite", "post-merge", "post-checkout"] {
        let body = std::fs::read_to_string(hooks.join(name)).unwrap_or_else(|_| panic!("{name} missing"));
        assert!(
            body.contains(&format!("hook {name}")) && body.contains("|| true"),
            "{name}: {body}"
        );
    }
}
