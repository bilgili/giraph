//! Slice 13: `giraph push` and `giraph fetch` (AC-20, design D17).
//! Two clones of one bare source remote, each with its own graph repository
//! and one shared bare graph remote. All in a temp dir; no network.
#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::{Env, write};
use giraph::graph::build::engine;
use giraph::graph::cache::FoldCache;
use giraph::graph::codec::encode;
use giraph::graph::diff::diff;
use giraph::graph::model::{Delta, DeltaKind, Graph, Header};
use giraph::repo::marker;
use giraph::repo::write::note_body;
use giraph::sync::fold_at;

/// Canonical bytes of the fold of `refs/tags/src/<sha>` in the clone at
/// `dir`: sorted nodes, edges, and deps under a fixed header (AC-20).
fn fold_bytes(dir: &Path, sha: &str) -> Vec<u8> {
    let repo = marker::open(dir).unwrap().unwrap();
    let tag = repo.tag_target(sha).unwrap().unwrap();
    let f = fold_at(&repo, &mut FoldCache::default(), &tag).unwrap().clone();
    let header = Header {
        kind: DeltaKind::Root,
        source_sha: Some(sha.to_owned()),
        base_source_sha: None,
        parent_graph_rev: None,
        engine: engine(),
        fingerprint: [0; 16],
    };
    encode(&Delta {
        header,
        records: diff(&Graph::default(), &f.graph),
    })
}

struct World {
    e: Env,
    src_remote: PathBuf,
    graph_remote: PathBuf,
}

impl World {
    /// Bare source and graph remotes; `seed` commits `files` one per commit
    /// and pushes them. Returns the shas.
    fn new(files: &[&str]) -> (World, Vec<String>) {
        let e = Env::new();
        let (src_remote, graph_remote) = (e.root().join("S.git"), e.root().join("G.git"));
        e.git(
            &e.root(),
            &["init", "-q", "--bare", "-b", "main", src_remote.to_str().unwrap()],
        );
        e.git(&e.root(), &["init", "-q", "--bare", graph_remote.to_str().unwrap()]);
        let seed = e.root().join("seed");
        e.git(&e.root(), &["init", "-q", "-b", "main", seed.to_str().unwrap()]);
        let shas = files
            .iter()
            .map(|f| {
                write(&seed, f, &format!("def {}():\n    pass\n", f.trim_end_matches(".py")));
                e.commit(&seed, f)
            })
            .collect();
        e.git(&seed, &["push", "-q", src_remote.to_str().unwrap(), "main"]);
        (
            World {
                e,
                src_remote,
                graph_remote,
            },
            shas,
        )
    }

    /// Clone `name` of the source remote. `init_at` checks out that commit
    /// before `giraph init`, then returns to `main`.
    fn clone(&self, name: &str, init_at: Option<&str>) -> (PathBuf, PathBuf) {
        let e = &self.e;
        let dir = e.root().join(name);
        e.git(
            &e.root(),
            &["clone", "-q", self.src_remote.to_str().unwrap(), dir.to_str().unwrap()],
        );
        if let Some(c) = init_at {
            e.git(&dir, &["checkout", "-q", "--detach", c]);
        }
        let out = e.giraph(&dir, &["init"], &[]);
        assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
        if init_at.is_some() {
            e.git(&dir, &["checkout", "-q", "main"]);
        }
        let graph = e.root().join(format!("{name}-graph"));
        e.git(
            &graph,
            &["remote", "add", "origin", self.graph_remote.to_str().unwrap()],
        );
        (dir, graph)
    }

    fn gg(&self, dir: &Path, args: &[&str]) -> String {
        let out: Output = self.e.giraph(dir, args, &[]);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// (source sha, note body) of every note in the source remote.
    fn remote_notes(&self) -> Vec<(String, String)> {
        let e = &self.e;
        let r = &self.src_remote;
        if e.try_git(r, &["rev-parse", "-q", "--verify", "refs/notes/codegraph"])
            .stdout
            .is_empty()
        {
            return Vec::new();
        }
        let list = e.git(r, &["notes", "--ref", "codegraph", "list"]);
        list.lines()
            .map(|l| {
                let (blob, sha) = l.split_once(' ').unwrap();
                (sha.to_owned(), e.git(r, &["cat-file", "blob", blob]) + "\n")
            })
            .collect()
    }

    fn remote_tag(&self, sha: &str) -> Option<String> {
        self.e.tag(&self.graph_remote, sha)
    }

    /// Every note in `dir` is the D8 body of its local tag.
    fn assert_notes_mirror_tags(&self, dir: &Path, graph: &Path) {
        let list = self.e.git(dir, &["notes", "--ref", "codegraph", "list"]);
        for line in list.lines() {
            let (blob, sha) = line.split_once(' ').unwrap();
            let tag = self
                .e
                .tag(graph, sha)
                .unwrap_or_else(|| panic!("note for {sha} has no local tag"));
            assert_eq!(
                self.e.git(dir, &["cat-file", "blob", blob]) + "\n",
                note_body(&tag, sha),
                "note of {sha}"
            );
        }
    }
}

#[test]
fn ac20_equal_ids_across_clones_and_push_fetch_round_trip() {
    let (w, shas) = World::new(&["a.py", "b.py"]);
    let e = &w.e;
    let (a, ga) = w.clone("A", None);
    let (b, gb) = w.clone("B", None);
    let c2 = &shas[1];
    assert_eq!(
        e.tag(&ga, c2),
        e.tag(&gb, c2),
        "root graph commits differ across clones"
    );

    // Same source commit reaches B through a pull: B computes it itself.
    write(&a, "c.py", "def c():\n    a()\n");
    let c3 = e.commit(&a, "c3");
    e.git(&a, &["push", "-q", "origin", "main"]);
    e.git(&b, &["pull", "-q", "--ff-only"]);
    let ta3 = e.tag(&ga, &c3).unwrap();
    assert_eq!(
        e.tag(&gb, &c3).as_deref(),
        Some(ta3.as_str()),
        "incremental graph commits differ across clones"
    );
    assert_eq!(
        e.git(&ga, &["cat-file", "commit", &ta3]),
        e.git(&gb, &["cat-file", "commit", &ta3])
    );

    // A commit B never computes arrives by push and fetch.
    write(&a, "d.py", "def d():\n    pass\n");
    let c4 = e.commit(&a, "c4");
    e.git(&a, &["push", "-q", "origin", "main"]);
    w.gg(&a, &["push"]);
    let ta4 = e.tag(&ga, &c4).unwrap();
    assert_eq!(w.remote_tag(&c4).as_deref(), Some(ta4.as_str()));
    assert!(
        w.remote_notes().contains(&(c4.clone(), note_body(&ta4, &c4))),
        "push did not send notes"
    );
    e.git(&b, &["fetch", "-q", "origin"]);
    assert!(e.tag(&gb, &c4).is_none());
    let out = w.gg(&b, &["fetch"]);
    assert!(out.contains("1 adopted, 0 conflicts"), "{out}");
    assert_eq!(e.tag(&gb, &c4).as_deref(), Some(ta4.as_str()));
    assert_eq!(
        e.git(&b, &["notes", "--ref", "codegraph", "show", &c4]) + "\n",
        note_body(&ta4, &c4)
    );
    w.assert_notes_mirror_tags(&b, &gb);
    // B's graph HEAD is untouched by adoption: it follows B's source HEAD.
    assert_eq!(e.git(&gb, &["rev-parse", "HEAD"]), ta3);
}

/// M1: a crash right after an adoption batch leaves tags without notes; the
/// next fetch reconciles over the union of tags and notes and writes them.
/// A note lost for any other reason is restored the same way.
#[test]
fn fetch_reconciles_notes_of_adopted_tags_after_a_crash() {
    let (w, _shas) = World::new(&["a.py", "b.py"]);
    let e = &w.e;
    let (a, ga) = w.clone("A", None);
    let (b, gb) = w.clone("B", None);
    write(&a, "d.py", "def d():\n    pass\n");
    let c3 = e.commit(&a, "c3");
    e.git(&a, &["push", "-q", "origin", "main"]);
    w.gg(&a, &["push"]);
    let ta3 = e.tag(&ga, &c3).unwrap();
    e.git(&b, &["fetch", "-q", "origin"]);
    let out = e.giraph(&b, &["fetch"], &[("GIRAPH_CRASH_AT", "adopt")]);
    assert_eq!(out.status.code(), Some(86), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        e.tag(&gb, &c3).as_deref(),
        Some(ta3.as_str()),
        "batch not adopted before the crash"
    );
    assert!(
        e.try_git(&b, &["notes", "--ref", "codegraph", "show", &c3])
            .stdout
            .is_empty(),
        "note before reconcile"
    );
    w.gg(&b, &["fetch"]);
    assert_eq!(
        e.git(&b, &["notes", "--ref", "codegraph", "show", &c3]) + "\n",
        note_body(&ta3, &c3)
    );
    w.assert_notes_mirror_tags(&b, &gb);
    // A tag whose note is gone gets it back.
    e.git(&b, &["notes", "--ref", "codegraph", "remove", &c3]);
    let out = w.gg(&b, &["fetch"]);
    assert!(out.contains("notes: 1 written"), "{out}");
    assert_eq!(
        e.git(&b, &["notes", "--ref", "codegraph", "show", &c3]) + "\n",
        note_body(&ta3, &c3)
    );
}

#[test]
fn fetch_conflict_keeps_local_tag_and_reports() {
    let (w, shas) = World::new(&["a.py", "b.py"]);
    let e = &w.e;
    let (c1, c2) = (&shas[0], &shas[1]);
    let (a, ga) = w.clone("A", None); // root delta at c2
    let (b, gb) = w.clone("B", Some(c1)); // root at c1, then c2 incremental
    let (ta2, tb2) = (e.tag(&ga, c2).unwrap(), e.tag(&gb, c2).unwrap());
    assert_ne!(ta2, tb2, "setup: two tag histories give two graph commits");

    w.gg(&a, &["push"]);
    let out = w.gg(&b, &["fetch"]);
    assert!(
        out.contains(&format!("conflict src/{c2}: local {tb2} kept, remote {ta2}")),
        "{out}"
    );
    assert_eq!(e.tag(&gb, c2).as_deref(), Some(tb2.as_str()), "local tag moved");
    assert_eq!(
        e.git(&gb, &["rev-parse", &format!("refs/giraph/remotes/origin/src/{c2}")]),
        ta2
    );
    w.assert_notes_mirror_tags(&b, &gb);
    // AC-20: the graph commits differ, the folded graph does not.
    assert_eq!(
        fold_bytes(&a, c2),
        fold_bytes(&b, c2),
        "folds of c2 differ across clones"
    );

    // B's push skips the conflicting tag and still succeeds.
    w.gg(&b, &["push"]);
    assert_eq!(w.remote_tag(c2).as_deref(), Some(ta2.as_str()), "remote tag moved");
    assert_eq!(w.remote_tag(c1), e.tag(&gb, c1));
    w.gg(&a, &["fetch"]);
    w.assert_notes_mirror_tags(&a, &ga);
}

#[test]
fn push_sends_only_notes_of_graph_commits_the_remote_holds() {
    let (w, shas) = World::new(&["a.py", "b.py"]);
    let e = &w.e;
    let (c1, c2) = (&shas[0], &shas[1]);
    let (a, ga) = w.clone("A", None);
    let (b, gb) = w.clone("B", Some(c1));
    w.gg(&a, &["push"]);
    let ta2 = e.tag(&ga, c2).unwrap();
    assert_eq!(
        w.remote_notes(),
        vec![(c2.clone(), note_body(&ta2, c2))],
        "A's push sent its note"
    );
    let out = w.gg(&b, &["push"]);
    assert!(out.contains(&format!("conflict src/{c2}")), "{out}");
    let tb2 = e.tag(&gb, c2).unwrap();
    assert_ne!(
        w.remote_tag(c2).as_deref(),
        Some(tb2.as_str()),
        "setup: remote lacks B's graph commit"
    );
    // Every remote note names the remote tag of its sha: B's conflict note
    // for c2 stays home, and A's note for c2 survives B's push.
    let notes = w.remote_notes();
    assert_eq!(notes.len(), 2, "{notes:?}");
    for (sha, body) in &notes {
        let tag = w
            .remote_tag(sha)
            .unwrap_or_else(|| panic!("remote note for {sha} without a remote tag"));
        assert_eq!(*body, note_body(&tag, sha));
    }
    // B still has its own note for c2, written from its local tag.
    assert_eq!(
        e.git(&b, &["notes", "--ref", "codegraph", "show", c2]) + "\n",
        note_body(&tb2, c2)
    );
    w.assert_notes_mirror_tags(&b, &gb);
}

#[test]
fn fetch_rejects_tampered_chain() {
    let (w, shas) = World::new(&["a.py"]);
    let e = &w.e;
    let c1 = &shas[0];
    let (a, ga) = w.clone("A", None);
    let (b, gb) = w.clone("B", None);
    write(&a, "b.py", "def b():\n    pass\n");
    let c2 = e.commit(&a, "c2");
    write(&a, "c.py", "def c():\n    b()\n");
    let c3 = e.commit(&a, "c3");
    e.git(&a, &["push", "-q", "origin", "main"]);
    w.gg(&a, &["push"]);

    // Remote tag for c3 whose git parent skips c2: the delta header still
    // names tag(c2) as parent_graph_rev.
    let (t1, t3) = (e.tag(&ga, c1).unwrap(), e.tag(&ga, &c3).unwrap());
    let real = e.git(&ga, &["cat-file", "blob", &format!("{t3}:deltas/{c3}.jsonl")]) + "\n";
    let tree = tree_with_delta(e, &ga, &t1, &c3, &real);
    let forged = e.git(&ga, &["commit-tree", &tree, "-p", &t1, "-m", &format!("src {c3}")]);
    let forged_tag = format!("refs/tags/src/{c3}");
    e.git(
        &ga,
        &[
            "push",
            "-q",
            "-f",
            w.graph_remote.to_str().unwrap(),
            &format!("{forged}:{forged_tag}"),
        ],
    );

    e.git(&b, &["fetch", "-q", "origin"]);
    let out = w.gg(&b, &["fetch"]);
    assert!(out.contains(&format!("rejected src/{c3} -> {forged}")), "{out}");
    assert!(out.contains("parent_graph_rev"), "{out}");
    assert!(e.tag(&gb, &c3).is_none(), "tampered chain adopted");
    assert!(e.tag(&gb, &c2).is_some(), "valid chain not adopted");
    w.assert_notes_mirror_tags(&b, &gb);
}

#[test]
fn replace_refs_do_not_change_graph_commits_across_clones() {
    let (w, shas) = World::new(&["a.py", "b.py"]);
    let e = &w.e;
    let (c1, c2) = (&shas[0], &shas[1]);
    let (_a, ga) = w.clone("A", None);
    // Clone B replaces c2 by a commit with c1's tree before `init`.
    let b = e.root().join("B");
    e.git(
        &e.root(),
        &["clone", "-q", w.src_remote.to_str().unwrap(), b.to_str().unwrap()],
    );
    let fake = e.git(
        &b,
        &["commit-tree", &format!("{c1}^{{tree}}"), "-p", c1, "-m", "replacement"],
    );
    e.git(&b, &["replace", c2, &fake]);
    let out = e.giraph(&b, &["init"], &[]);
    assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
    let gb = e.root().join("B-graph");
    assert_eq!(
        e.tag(&gb, c2),
        e.tag(&ga, c2),
        "a replace ref changed the graph commit of c2"
    );
}

/// Tree of `base` with `deltas/<sha>.jsonl` set to `bytes`, through a scratch index.
fn tree_with_delta(e: &Env, graph: &Path, base: &str, sha: &str, bytes: &str) -> String {
    let (idx, file) = (e.root().join("forge-index"), e.root().join("forge-blob"));
    let _ = std::fs::remove_file(&idx);
    std::fs::write(&file, bytes).unwrap();
    let blob = e.git(graph, &["hash-object", "-w", file.to_str().unwrap()]);
    let git = |args: &[&str]| {
        let out = e
            .cmd("git", graph)
            .env("GIT_INDEX_FILE", &idx)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["read-tree", base]);
    git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("100644,{blob},deltas/{sha}.jsonl"),
    ]);
    git(&["write-tree"])
}

#[test]
fn fetch_rejects_chain_that_rewrites_an_ancestor_delta() {
    let (w, shas) = World::new(&["a.py"]);
    let e = &w.e;
    let (a, ga) = w.clone("A", None);
    let (b, gb) = w.clone("B", None);
    write(&a, "b.py", "def b():\n    pass\n");
    let c2 = e.commit(&a, "c2");
    write(&a, "c.py", "def c():\n    pass\n");
    let c3 = e.commit(&a, "c3");
    e.git(&a, &["push", "-q", "origin", "main"]);
    w.gg(&a, &["push"]);
    let _ = &shas;

    // A descendant of tag(c2) rewrites deltas/<c2>.jsonl to a header-only
    // delta, so the tip tree lies about the delta that tag(c2) committed.
    let (t2, t3) = (e.tag(&ga, &c2).unwrap(), e.tag(&ga, &c3).unwrap());
    let real = e.git(&ga, &["cat-file", "blob", &format!("{t2}:deltas/{c2}.jsonl")]);
    let header_only = format!("{}\n", real.lines().next().unwrap());
    let tree = tree_with_delta(e, &ga, &t3, &c2, &header_only);
    let msg = e.root().join("forge-msg");
    std::fs::write(&msg, format!("src {c3}\n")).unwrap();
    let forged = e.git(&ga, &["commit-tree", &tree, "-p", &t2, "-F", msg.to_str().unwrap()]);
    e.git(
        &ga,
        &[
            "push",
            "-q",
            "-f",
            w.graph_remote.to_str().unwrap(),
            &format!("{forged}:refs/tags/src/{c3}"),
        ],
    );

    e.git(&b, &["fetch", "-q", "origin"]);
    let out = w.gg(&b, &["fetch"]);
    assert!(out.contains(&format!("rejected src/{c3} -> {forged}")), "{out}");
    assert!(out.contains("not its parent tree plus"), "{out}");
    assert!(
        e.tag(&gb, &c3).is_none(),
        "chain with a rewritten ancestor delta adopted"
    );
    assert_eq!(e.tag(&gb, &c2).as_deref(), Some(t2.as_str()), "valid chain not adopted");
}

#[test]
fn fetch_rejects_structurally_valid_chain_whose_fold_is_not_the_index() {
    let (w, shas) = World::new(&["a.py"]);
    let e = &w.e;
    let c1 = &shas[0];
    let (a, ga) = w.clone("A", None);
    let (b, gb) = w.clone("B", None);
    write(&a, "b.py", "def b():\n    pass\n");
    let c2 = e.commit(&a, "c2");
    e.git(&a, &["push", "-q", "origin", "main"]);

    // A well-formed link for c2 whose delta drops every record: the tree,
    // the subject, the header, and the codec all pass; only the index differs.
    let (t1, t2) = (e.tag(&ga, c1).unwrap(), e.tag(&ga, &c2).unwrap());
    let real = e.git(&ga, &["cat-file", "blob", &format!("{t2}:deltas/{c2}.jsonl")]);
    let header_only = format!("{}\n", real.lines().next().unwrap());
    let tree = tree_with_delta(e, &ga, &t1, &c2, &header_only);
    let msg = e.root().join("forge-msg");
    std::fs::write(&msg, format!("src {c2}\n")).unwrap();
    let forged = e.git(&ga, &["commit-tree", &tree, "-p", &t1, "-F", msg.to_str().unwrap()]);
    e.git(
        &ga,
        &[
            "push",
            "-q",
            w.graph_remote.to_str().unwrap(),
            &format!("{t1}:refs/tags/src/{c1}"),
        ],
    );
    e.git(
        &ga,
        &[
            "push",
            "-q",
            w.graph_remote.to_str().unwrap(),
            &format!("{forged}:refs/tags/src/{c2}"),
        ],
    );

    e.git(&b, &["fetch", "-q", "origin"]);
    let out = w.gg(&b, &["fetch"]);
    assert!(out.contains(&format!("rejected src/{c2} -> {forged}")), "{out}");
    assert!(out.contains("full index"), "{out}");
    assert!(e.tag(&gb, &c2).is_none(), "forged chain adopted");
    w.assert_notes_mirror_tags(&b, &gb);
}

#[test]
fn ac20_clones_with_different_init_points_converge_after_fetch() {
    let (w, shas) = World::new(&["a.py", "b.py"]);
    let e = &w.e;
    let (c1, c2) = (&shas[0], &shas[1]);
    let (a, ga) = w.clone("A", None); // root delta at c2
    // B initialises at c1 and stays there, so it holds no tag for c2 yet.
    let b = e.root().join("B");
    e.git(
        &e.root(),
        &["clone", "-q", w.src_remote.to_str().unwrap(), b.to_str().unwrap()],
    );
    e.git(&b, &["checkout", "-q", "--detach", c1]);
    let out = e.giraph(&b, &["init"], &[]);
    assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
    let gb = e.root().join("B-graph");
    e.git(&gb, &["remote", "add", "origin", w.graph_remote.to_str().unwrap()]);
    assert!(e.tag(&gb, c2).is_none());

    write(&a, "c.py", "from a import a\n\ndef c():\n    a()\n");
    let c3 = e.commit(&a, "c3");
    e.git(&a, &["push", "-q", "origin", "main"]);
    w.gg(&a, &["push"]);

    // B adopts A's history for c2 and c3, each checked against a full index.
    e.git(&b, &["fetch", "-q", "origin"]);
    let out = w.gg(&b, &["fetch"]);
    assert!(out.contains("2 adopted, 0 conflicts"), "{out}");
    e.git(&b, &["checkout", "-q", "-B", "main", "origin/main"]);

    // A commit both clones compute on their own now gets one graph commit id.
    write(&a, "d.py", "def d():\n    pass\n");
    let c4 = e.commit(&a, "c4");
    e.git(&a, &["push", "-q", "origin", "main"]);
    e.git(&b, &["pull", "-q", "--ff-only", "origin", "main"]);
    assert_eq!(
        e.tag(&gb, &c4),
        e.tag(&ga, &c4),
        "clones did not converge onto one tag history"
    );

    // B shares its root at c1; after A fetches, both hold one tag history.
    w.gg(&b, &["push"]);
    w.gg(&a, &["fetch"]);
    let tags = |g: &Path| {
        e.git(
            g,
            &["for-each-ref", "--format=%(refname) %(objectname)", "refs/tags/src/"],
        )
    };
    assert_eq!(tags(&ga), tags(&gb));
    for sha in [c1, c2, &c3, &c4] {
        assert_eq!(fold_bytes(&a, sha), fold_bytes(&b, sha), "folds of {sha} differ");
    }
    w.assert_notes_mirror_tags(&a, &ga);
    w.assert_notes_mirror_tags(&b, &gb);
}

/// m1: a remote tag that is deleted after an earlier fetch left it in the
/// tracking namespace is not adopted by a later fetch.
#[test]
fn fetch_prunes_tracking_refs_of_deleted_remote_tags() {
    let (w, shas) = World::new(&["a.py", "b.py"]);
    let (a, _ga) = w.clone("a", None);
    w.gg(&a, &["push"]);
    let (b, gb) = w.clone("b", Some(&shas[0]));
    // `b` sits at shas[0] with no tag for shas[1], so only adoption could
    // give it one.
    let nohooks = format!("core.hooksPath={}", w.e.root().join("nohooks").display());
    w.e.git(&b, &["-c", &nohooks, "checkout", "-q", "--detach", &shas[0]]);
    w.e.git(&gb, &["update-ref", "-d", &format!("refs/tags/src/{}", shas[1])]);
    let _ = w.e.try_git(&b, &["notes", "--ref", "codegraph", "remove", &shas[1]]);
    let t1 = w.remote_tag(&shas[1]).expect("remote tag");
    // An earlier fetch that stopped before adoption: the tracking ref exists.
    w.e.git(
        &gb,
        &[
            "fetch",
            "-q",
            "--no-tags",
            "origin",
            "+refs/tags/src/*:refs/giraph/remotes/origin/src/*",
        ],
    );
    let tracking = format!("refs/giraph/remotes/origin/src/{}", shas[1]);
    assert_eq!(w.e.git(&gb, &["rev-parse", &tracking]), t1);
    w.e.git(
        &w.graph_remote,
        &["update-ref", "-d", &format!("refs/tags/src/{}", shas[1])],
    );
    let out = w.gg(&b, &["fetch"]);
    assert!(w.e.tag(&gb, &shas[1]).is_none(), "deleted remote tag adopted:\n{out}");
    assert!(
        w.e.try_git(&gb, &["rev-parse", "-q", "--verify", &tracking])
            .stdout
            .is_empty(),
        "stale tracking ref kept"
    );
}

/// M3: a large fetch adopts in short locked batches, so a commit hook in
/// another worktree gets the graph lock within its timeout and tags its commit.
#[test]
fn large_fetch_does_not_starve_a_commit_hook() {
    const N: usize = 300;
    let files: Vec<String> = (0..N).map(|i| format!("f{i}.py")).collect();
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let (w, _shas) = World::new(&names);
    let (a, _ga) = w.clone("a", None);
    w.gg(&a, &["backfill"]);
    w.gg(&a, &["push"]);
    let (b, gb) = w.clone("b", None);
    let wt = w.e.root().join("b-wt");
    w.e.git(&b, &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()]);
    let count = || w.e.git(&gb, &["for-each-ref", "refs/tags/src/"]).lines().count();
    let before = count();
    let mut fetch = common::KillOnDrop(w.e.cmd(env!("CARGO_BIN_EXE_giraph"), &b).arg("fetch").spawn().unwrap());
    assert!(
        common::wait_until(std::time::Duration::from_secs(600), || count() > before + 1),
        "adoption never started"
    );
    write(&wt, "late.py", "def late():\n    pass\n");
    let late = w.e.commit(&wt, "late");
    let log = std::fs::read_to_string(b.join(".git/worktrees/b-wt/giraph/hook.log")).unwrap_or_default();
    assert!(w.e.tag(&gb, &late).is_some(), "hook starved by fetch: {log}");
    assert!(fetch.0.wait().unwrap().success());
    assert!(count() >= N);
}
