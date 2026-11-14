//! Slice 10: `giraph backfill` (AC-13, amended in prd.json).
#![cfg(unix)]

mod common;

use common::{Env, write};
use giraph::graph::affected::incremental;
use giraph::graph::build::{build, engine, fingerprint};
use giraph::graph::cache::FoldCache;
use giraph::graph::codec;
use giraph::graph::fold::apply;
use giraph::graph::model::{Delta, DeltaKind, Header};
use giraph::repo::marker;
use giraph::repo::read::changes;
use giraph::repo::tree::GitTree;
use giraph::sync::fold_at;

#[test]
fn ac13_backfill_one_delta_per_commit_and_fold_plus_diff_equals_init_index() {
    let e = Env::new();
    let src = e.bare_source();
    let steps: [(&str, &str); 6] = [
        ("a.py", "def f():\n    return 1\n"),
        ("pkg/b.py", "from a import f\nclass B:\n    def m(self):\n        f()\n"),
        ("a.py", "def f():\n    return 2\n\ndef g():\n    pass\n"),
        ("pkg/sub/c.py", "import os\nx = os.path\n"),
        ("pkg/b.py", "class B:\n    pass\n"),
        ("d.py", "def h():\n    return 3\n"),
    ];
    let shas: Vec<String> = steps
        .iter()
        .enumerate()
        .map(|(i, (p, t))| {
            write(&src, p, t);
            e.commit(&src, &format!("c{i}"))
        })
        .collect();
    let graph = e.init(&src);
    let head = &shas[5];
    let all_tags = || e.git(&graph, &["for-each-ref", "--format=%(refname)", "refs/tags/src/"]);
    assert_eq!(
        all_tags(),
        format!("refs/tags/src/{head}"),
        "AC-12: init tags only HEAD"
    );
    let init_commit = e.tag(&graph, head).unwrap();

    // --since c1 (HEAD~4): one delta per commit c1..c4 (= HEAD~1), each tagged.
    let out = e.giraph(&src, &["backfill", "--since", "HEAD~4"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "backfilled 4 commits");
    assert_eq!(e.tag(&graph, &shas[0]), None);
    assert_eq!(e.tag(&graph, head).unwrap(), init_commit, "HEAD tag is immutable");
    let commits: Vec<String> = shas[1..5].iter().map(|s| e.tag(&graph, s).expect("tagged")).collect();
    let tip = &commits[3];
    assert_eq!(
        e.git(&graph, &["ls-tree", "--name-only", &format!("{tip}:deltas")])
            .lines()
            .count(),
        4
    );
    for (i, c) in commits.iter().enumerate() {
        let sha = &shas[i + 1];
        let bytes = e.git(&graph, &["cat-file", "blob", &format!("{c}:deltas/{sha}.jsonl")]);
        let d = codec::decode(format!("{bytes}\n").as_bytes()).unwrap();
        assert_eq!(d.header.source_sha.as_deref(), Some(sha.as_str()));
        if i == 0 {
            assert_eq!((d.header.kind, d.header.parent_graph_rev), (DeltaKind::Root, None));
        } else {
            assert_eq!(d.header.kind, DeltaKind::Commit);
            assert_eq!(d.header.base_source_sha.as_deref(), Some(shas[i].as_str()));
            assert_eq!(d.header.parent_graph_rev.as_deref(), Some(commits[i - 1].as_str()));
        }
        // Each tag also has its note (sync note repair per target).
        let note = e.git(&src, &["notes", "--ref", "codegraph", "show", sha]);
        assert_eq!(note, format!("{c}\nsource {sha}"));
    }

    // Amended AC-13: in-memory fold(HEAD~1 chain) + diff to the HEAD tree
    // equals the init root index as sorted node and edge sets.
    let repo = marker::open(&src).unwrap().unwrap();
    let mut cache = FoldCache::default();
    let mut f = fold_at(&repo, &mut cache, tip).unwrap().clone();
    let tree = GitTree::open(&src, head).unwrap();
    let records = incremental(&f, fingerprint(), &changes(&src, &shas[4], head).unwrap(), &tree).unwrap();
    let header = Header {
        kind: DeltaKind::Commit,
        source_sha: Some(head.clone()),
        base_source_sha: Some(shas[4].clone()),
        parent_graph_rev: Some(tip.clone()),
        engine: engine(),
        fingerprint: fingerprint(),
    };
    apply(&mut f, &Delta { header, records }).unwrap();
    let init = fold_at(&repo, &mut cache, &init_commit).unwrap().graph.clone();
    assert_eq!(f.graph.nodes, init.nodes);
    assert_eq!(f.graph.edges, init.edges);
    assert_eq!(f.graph, build(&tree).unwrap());

    // Rerun is a no-op; the default range starts at the root and stops at the
    // first tagged commit.
    let out = e.giraph(&src, &["backfill", "--since", "HEAD~4"], &[]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "backfilled 0 commits");
    let out = e.giraph(&src, &["backfill"], &[]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "backfilled 1 commits");
    assert!(e.tag(&graph, &shas[0]).is_some());
    assert_eq!(all_tags().lines().count(), 6);
}

#[test]
fn backfill_refuses_rev_off_the_first_parent_chain() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "x = 1\n");
    e.commit(&src, "one");
    e.git(&src, &["checkout", "-q", "-b", "side"]);
    write(&src, "b.py", "y = 1\n");
    let side = e.commit(&src, "side");
    e.git(&src, &["checkout", "-q", "main"]);
    e.init(&src);
    let out = e.giraph(&src, &["backfill", "--since", &side], &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not on the first-parent chain"));
}

/// add-backfill-all: `--all` tags every commit `HEAD` reaches, parents before
/// children, each delta against its first parent; an alias commit on the
/// branch is a valid base; the side branch has older committer dates than
/// its fork point, so the default `rev-list` order would reach it first.
#[test]
fn backfill_all_tags_merged_branches_against_their_first_parent() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    let c0 = e.commit(&src, "c0");
    write(&src, "b.py", "def g():\n    return 2\n");
    let c1 = e.commit(&src, "c1");
    e.git(&src, &["checkout", "-q", "-b", "side"]);
    let old_commit = |msg: &str| {
        e.git(&src, &["add", "-A"]);
        let out = e
            .cmd("git", &src)
            .env("GIT_COMMITTER_DATE", "1600000000 +0200")
            .args(["commit", "-q", "-m", msg])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        e.git(&src, &["rev-parse", "HEAD"])
    };
    write(&src, "c.py", "def h():\n    return 3\n");
    let s1 = old_commit("s1");
    // A text file has no grammar, so s2 changes no partition: alias tag.
    write(&src, "notes.txt", "no code\n");
    let s2 = old_commit("s2");
    e.git(&src, &["checkout", "-q", "main"]);
    e.git(&src, &["merge", "-q", "--no-ff", "-m", "merge", "side"]);
    let m = e.git(&src, &["rev-parse", "HEAD"]);
    write(&src, "d.py", "def k():\n    return 4\n");
    let c3 = e.commit(&src, "c3");
    assert_eq!(e.git(&src, &["rev-list", "--count", "HEAD"]), "6");
    let graph = e.init(&src);
    let head_tag = e.tag(&graph, &c3).unwrap();

    let out = e.giraph(&src, &["backfill", "--all"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "backfilled 5 commits");
    let tags = e.git(&graph, &["for-each-ref", "--format=%(refname)", "refs/tags/src/"]);
    assert_eq!(tags.lines().count(), 6);
    assert_eq!(e.tag(&graph, &c3).unwrap(), head_tag, "the init tag is immutable");
    let delta = |sha: &str| {
        let c = e.tag(&graph, sha).expect("tagged");
        let bytes = e.git(&graph, &["cat-file", "blob", &format!("{c}:deltas/{sha}.jsonl")]);
        codec::decode(format!("{bytes}\n").as_bytes()).unwrap().header
    };
    // c0 is the root; s1 forks from c1; s2 changes no
    // parsed file, so it is an alias of s1; the merge is based on its first
    // parent c1, not on s2.
    assert_eq!(delta(&c0).kind, DeltaKind::Root);
    assert_eq!(delta(&c1).base_source_sha.as_deref(), Some(c0.as_str()));
    let s1_delta = delta(&s1);
    assert_eq!(s1_delta.base_source_sha.as_deref(), Some(c1.as_str()));
    assert_eq!(s1_delta.parent_graph_rev, e.tag(&graph, &c1));
    assert_eq!(e.tag(&graph, &s2), e.tag(&graph, &s1), "empty delta: alias tag");
    let m_delta = delta(&m);
    assert_eq!(m_delta.base_source_sha.as_deref(), Some(c1.as_str()));
    assert_eq!(m_delta.parent_graph_rev, e.tag(&graph, &c1));
    // Every note mirrors its tag.
    for sha in [&c0, &c1, &s1, &s2, &m] {
        let note = e.git(&src, &["notes", "--ref", "codegraph", "show", sha]);
        assert_eq!(note, format!("{}\nsource {sha}", e.tag(&graph, sha).unwrap()));
    }
    // A rerun tags nothing; `--all` with `--since` is a usage error.
    let out = e.giraph(&src, &["backfill", "--all"], &[]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "backfilled 0 commits");
    let out = e.giraph(&src, &["backfill", "--all", "--since", &c1], &[]);
    assert_eq!(out.status.code(), Some(2));
}

/// add-backfill-all D2: with `HEAD` and its first parent untagged (hooks
/// missed), `--all` gives `HEAD` a delta against its first parent, because
/// the `HEAD` repair of the sync step runs after the loop.
#[test]
fn backfill_all_gives_an_untagged_head_its_first_parent_delta() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "c0");
    write(&src, "b.py", "def g():\n    return 2\n");
    let c1 = e.commit(&src, "c1");
    let graph = e.init(&src);
    let hooks = format!("core.hooksPath={}", e.root().join("nohooks").display());
    e.git(&src, &["-c", &hooks, "checkout", "-q", "-b", "side"]);
    write(&src, "c.py", "def h():\n    return 3\n");
    let s1 = e.commit_nohook(&src, "s1");
    e.git(&src, &["-c", &hooks, "checkout", "-q", "main"]);
    e.git(&src, &["-c", &hooks, "merge", "-q", "--no-ff", "-m", "merge", "side"]);
    let m = e.git(&src, &["rev-parse", "HEAD"]);
    write(&src, "d.py", "def k():\n    return 4\n");
    let c3 = e.commit_nohook(&src, "c3");
    assert_eq!(e.tag(&graph, &c3), None, "no hook ran");

    let out = e.giraph(&src, &["backfill", "--all"], &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "backfilled 4 commits");
    let header = |sha: &str| {
        let c = e.tag(&graph, sha).expect("tagged");
        let bytes = e.git(&graph, &["cat-file", "blob", &format!("{c}:deltas/{sha}.jsonl")]);
        codec::decode(format!("{bytes}\n").as_bytes()).unwrap().header
    };
    assert_eq!(header(&s1).base_source_sha.as_deref(), Some(c1.as_str()));
    assert_eq!(header(&m).base_source_sha.as_deref(), Some(c1.as_str()));
    let head = header(&c3);
    assert_eq!(head.base_source_sha.as_deref(), Some(m.as_str()));
    assert_eq!(head.parent_graph_rev, e.tag(&graph, &m));
    // The HEAD repair ran last: the graph HEAD names the tag of c3.
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), e.tag(&graph, &c3).unwrap());
}

/// add-backfill-all D1, F7: a first parent whose tag fails the D8 rule is no
/// base; its child gets the nearest accepted base, and the run says so once.
#[test]
fn backfill_all_reports_a_rejected_first_parent_tag_once() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "c0");
    write(&src, "b.py", "def g():\n    return 2\n");
    let c1 = e.commit(&src, "c1");
    let graph = e.init(&src);
    write(&src, "c.py", "def h():\n    return 3\n");
    let c2 = e.commit_nohook(&src, "c2");
    write(&src, "d.py", "def k():\n    return 4\n");
    let c3 = e.commit_nohook(&src, "c3");
    // src/<c2> points at a commit that is no graph commit: D8 rejects it.
    let t = e.tag(&graph, &c1).unwrap();
    let bad = e.git(
        &graph,
        &["commit-tree", "-m", "not a graph commit", &format!("{t}^{{tree}}")],
    );
    e.git(&graph, &["update-ref", &format!("refs/tags/src/{c2}"), &bad]);

    let out = e.giraph(&src, &["backfill", "--all"], &[]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    let lines: Vec<&str> = err.lines().filter(|l| l.contains("tag rejected")).collect();
    assert_eq!(lines.len(), 1, "{err}");
    assert!(lines[0].contains(&format!("src/{c2}")), "{err}");
    let c = e.tag(&graph, &c3).expect("tagged");
    let bytes = e.git(&graph, &["cat-file", "blob", &format!("{c}:deltas/{c3}.jsonl")]);
    let head = codec::decode(format!("{bytes}\n").as_bytes()).unwrap().header;
    assert_eq!(head.base_source_sha.as_deref(), Some(c1.as_str()));
}

/// Review F6: a target whose tag cannot be written fails the run, but the
/// `HEAD` repair still runs after the loop, so the graph `HEAD` moves and a
/// rerun is not stuck before it. The run reports the loop error.
#[test]
fn backfill_all_repairs_head_after_a_failed_target() {
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit(&src, "c0");
    write(&src, "b.py", "def g():\n    return 2\n");
    let c1 = e.commit(&src, "c1");
    let graph = e.init(&src);
    write(&src, "c.py", "def h():\n    return 3\n");
    let c2 = e.commit_nohook(&src, "c2");
    write(&src, "d.py", "def k():\n    return 4\n");
    let c3 = e.commit_nohook(&src, "c3");
    // A ref below `refs/tags/src/<c2>` blocks that tag ref: every write fails.
    let any = e.tag(&graph, &c1).unwrap();
    e.git(&graph, &["update-ref", &format!("refs/tags/src/{c2}/block"), &any]);

    let out = e.giraph(&src, &["backfill", "--all"], &[]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "the failed target fails the run");
    assert!(err.contains(&c2), "{err}");
    assert_eq!(e.tag(&graph, &c2), None);
    // The repair tagged HEAD against the nearest accepted tag and moved the
    // graph HEAD.
    let c = e.tag(&graph, &c3).expect("HEAD tagged");
    let bytes = e.git(&graph, &["cat-file", "blob", &format!("{c}:deltas/{c3}.jsonl")]);
    let head = codec::decode(format!("{bytes}\n").as_bytes()).unwrap().header;
    assert_eq!(head.base_source_sha.as_deref(), Some(c1.as_str()));
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), c);
}
