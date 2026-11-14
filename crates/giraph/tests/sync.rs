//! Slices 8–9 integration tests: incremental deltas and the hook handler.
//! Every repository lives in a temp dir. Git and the giraph binary run with
//! a temp `HOME`, `GIT_CONFIG_GLOBAL`, and `GIT_CONFIG_NOSYSTEM`, so real
//! repositories and the real user config are never touched. Hooks are
//! installed by `giraph init` with the built binary path.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use giraph::graph::build::build;
use giraph::graph::cache::FoldCache;
use giraph::graph::codec;
use giraph::graph::model::{DeltaKind, EdgeKind};
use giraph::repo::tree::GitTree;
use giraph::repo::write::note_body;
use giraph::repo::{marker, seams};
use giraph::sync::fold_at;
use tempfile::TempDir;

struct Env {
    tmp: TempDir,
}

impl Env {
    fn new() -> Env {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("home")).unwrap();
        fs::write(tmp.path().join("home/.gitconfig"), "").unwrap();
        fs::create_dir(tmp.path().join("nohooks")).unwrap();
        Env { tmp }
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().canonicalize().unwrap()
    }

    fn cmd(&self, prog: impl AsRef<std::ffi::OsStr>, dir: &Path) -> Command {
        let home = self.root().join("home");
        let mut c = Command::new(prog);
        for (k, _) in std::env::vars_os() {
            if k.as_encoded_bytes().starts_with(b"GIT_") || k == "GIRAPH_CRASH_AT" {
                c.env_remove(k);
            }
        }
        c.current_dir(dir)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("GIT_AUTHOR_DATE", "1700000000 +0200")
            .env("GIT_COMMITTER_DATE", "1700000000 +0200")
            .stdin(Stdio::null());
        c
    }

    fn try_git(&self, dir: &Path, args: &[&str]) -> Output {
        self.cmd("git", dir).args(args).output().unwrap()
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.try_git(dir, args);
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// git with hooks disabled: a commit that no hook sees.
    fn git_nohook(&self, dir: &Path, args: &[&str]) -> String {
        let hooks = format!("core.hooksPath={}", self.root().join("nohooks").display());
        let mut a = vec!["-c", hooks.as_str()];
        a.extend_from_slice(args);
        self.git(dir, &a)
    }

    fn giraph(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut c = self.cmd(env!("CARGO_BIN_EXE_giraph"), dir);
        c.args(args).envs(env.iter().copied());
        c.output().unwrap()
    }

    /// Source repository with one commit, initialised (root delta, hooks).
    fn source(&self) -> (PathBuf, PathBuf) {
        let dir = self.root().join("src");
        fs::create_dir(&dir).unwrap();
        self.git(&dir, &["init", "-q", "-b", "main"]);
        write(
            &dir,
            "a.py",
            "def f():\n    return 1\n\nclass C:\n    def m(self):\n        f()\n",
        );
        self.commit(&dir, "one");
        let out = self.giraph(&dir, &["init"], &[]);
        assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
        (dir, self.root().join("src-graph"))
    }

    fn commit(&self, dir: &Path, msg: &str) -> String {
        self.git(dir, &["add", "-A"]);
        self.git(dir, &["commit", "-q", "-m", msg]);
        self.git(dir, &["rev-parse", "HEAD"])
    }

    fn commit_nohook(&self, dir: &Path, msg: &str) -> String {
        self.git(dir, &["add", "-A"]);
        self.git_nohook(dir, &["commit", "-q", "-m", msg]);
        self.git(dir, &["rev-parse", "HEAD"])
    }

    fn tag(&self, graph: &Path, sha: &str) -> Option<String> {
        let out = self.try_git(graph, &["rev-parse", "-q", "--verify", &format!("refs/tags/src/{sha}")]);
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn note(&self, src: &Path, sha: &str) -> String {
        let out = self.try_git(src, &["notes", "--ref", "codegraph", "show", sha]);
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn delta(&self, graph: &Path, commit: &str, sha: &str) -> giraph::graph::model::Delta {
        let out = self.try_git(graph, &["cat-file", "blob", &format!("{commit}:deltas/{sha}.jsonl")]);
        assert!(out.status.success(), "no delta for {sha} in {commit}");
        codec::decode(&out.stdout).unwrap()
    }

    fn has_delta(&self, graph: &Path, commit: &str, sha: &str) -> bool {
        self.try_git(graph, &["cat-file", "-e", &format!("{commit}:deltas/{sha}.jsonl")])
            .status
            .success()
    }

    /// Asserts tag, note, and graph HEAD for source `HEAD` (AC-4, AC-8).
    fn assert_synced(&self, src: &Path, graph: &Path) -> String {
        let head = self.git(src, &["rev-parse", "HEAD"]);
        let c = self.tag(graph, &head).expect("HEAD tagged");
        assert_eq!(self.note(src, &head), note_body(&c, &head));
        assert_eq!(self.git(graph, &["rev-parse", "HEAD"]), c);
        c
    }

    fn snapshot(&self, graph: &Path) -> (String, String) {
        (
            self.git(graph, &["for-each-ref"]),
            self.git(graph, &["count-objects", "-v"]),
        )
    }
}

fn write(dir: &Path, path: &str, text: &str) {
    let p = dir.join(path);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn ac4_commit_tags_notes_and_moves_head_and_rerun_is_noop() {
    let e = Env::new();
    let (src, graph) = e.source();
    let before = e.git(&graph, &["rev-list", "--all", "--count"]);
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit(&src, "two");
    let c = e.assert_synced(&src, &graph);
    assert_eq!(
        e.git(&graph, &["rev-list", "--all", "--count"]).parse::<u32>().unwrap(),
        before.parse::<u32>().unwrap() + 1
    );
    assert_eq!(e.git(&graph, &["log", "-1", "--format=%s", &c]), format!("src {sha}"));
    // Rerun: same refs and objects.
    let snap = e.snapshot(&graph);
    let out = e.giraph(&src, &["hook", "post-commit"], &[]);
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(e.snapshot(&graph), snap);
}

#[test]
fn ac5_fold_equals_index_along_history() {
    let e = Env::new();
    let (src, graph) = e.source();
    let mut shas = vec![e.git(&src, &["rev-parse", "HEAD"])];
    write(
        &src,
        "pkg/c.py",
        "import os\nclass K(Base):\n    def run(self):\n        os.path()\n",
    );
    shas.push(e.commit(&src, "add pkg"));
    write(&src, "a.py", "def f():\n    return 2\n");
    write(&src, "pkg/sub/d.py", "x = 1\n");
    shas.push(e.commit(&src, "modify and nest"));
    e.git(&src, &["mv", "pkg/c.py", "lib.py"]);
    shas.push(e.commit(&src, "move"));
    fs::remove_dir_all(src.join("pkg")).unwrap();
    shas.push(e.commit(&src, "delete pkg"));
    let repo = marker::open(&src).unwrap().unwrap();
    for sha in &shas {
        let c = e.tag(&graph, sha).expect("tagged");
        let mut cache = FoldCache::default();
        let folded = fold_at(&repo, &mut cache, &c).unwrap().graph.clone();
        let index = build(&GitTree::open(&src, sha).unwrap()).unwrap();
        assert_eq!(folded, index, "fold != index at {sha}");
    }
}

/// AC-16: a commit that renames `b.f` to `b.g` and touches only `b.py`
/// replaces `a.py`'s CALLS edge with USAGE (dep rule), and the fold at that
/// commit equals a full index.
#[test]
fn ac16_dependency_rename_replaces_calls_with_usage() {
    let e = Env::new();
    let (src, graph) = e.source();
    write(&src, "a.py", "from b import f\n\ndef main():\n    f()\n");
    write(&src, "b.py", "def f():\n    pass\n");
    e.commit(&src, "import");
    write(&src, "b.py", "def g():\n    pass\n");
    let sha = e.commit(&src, "rename f to g");
    assert_eq!(e.git(&src, &["diff", "--name-only", "HEAD~1", "HEAD"]), "b.py");
    let c = e.tag(&graph, &sha).expect("tagged");
    let r = e.delta(&graph, &c, &sha).records;
    let main = giraph::graph::model::NodeId::of(&gg_extract::NodeKey::new(
        gg_extract::Kind::Function,
        "a.py",
        "a.main",
        "()",
    ));
    let f = giraph::graph::model::NodeId::of(&gg_extract::NodeKey::new(
        gg_extract::Kind::Function,
        "b.py",
        "b.f",
        "()",
    ));
    use giraph::graph::model::{Edge, Target};
    assert!(
        r.remove_edges.contains(&Edge {
            kind: EdgeKind::Calls,
            from: main,
            to: Target::Node(f)
        }),
        "{r:?}"
    );
    assert!(
        r.add_edges.contains(&Edge {
            kind: EdgeKind::Usage,
            from: main,
            to: Target::Name("f".into())
        }),
        "{r:?}"
    );
    let repo = marker::open(&src).unwrap().unwrap();
    let folded = fold_at(&repo, &mut FoldCache::default(), &c).unwrap().graph.clone();
    assert_eq!(folded, build(&GitTree::open(&src, &sha).unwrap()).unwrap());
}

#[test]
fn ac10_rename_gives_one_triple_per_moved_node() {
    let e = Env::new();
    let (src, graph) = e.source();
    let parent = e.git(&src, &["rev-parse", "HEAD"]);
    let old_nodes = build(&GitTree::open(&src, &parent).unwrap()).unwrap().nodes;
    e.git(&src, &["mv", "a.py", "b.py"]);
    let sha = e.commit(&src, "rename");
    let c = e.tag(&graph, &sha).unwrap();
    let r = e.delta(&graph, &c, &sha).records;
    let moved: BTreeSet<_> = old_nodes.values().filter(|n| n.file == "a.py").map(|n| n.id).collect();
    assert!(moved.len() >= 4, "File, Module, f, C, m");
    assert_eq!(r.remove_nodes, moved);
    assert_eq!(r.add_nodes.len(), moved.len());
    assert_eq!(r.lineage.len(), moved.len());
    for l in &r.lineage {
        assert_eq!(l.kind, EdgeKind::RenamedFrom);
        assert!(r.add_nodes.contains_key(&l.from));
        let giraph::graph::model::Target::Node(old) = &l.to else {
            panic!("lineage to a name")
        };
        let (o, n) = (&old_nodes[old], &r.add_nodes[&l.from]);
        assert_eq!(
            (o.kind, &o.sig, o.file.as_str(), n.file.as_str()),
            (n.kind, &n.sig, "a.py", "b.py")
        );
    }
}

#[test]
fn ac11_readme_only_aliases_parent_graph_commit() {
    let e = Env::new();
    let (src, graph) = e.source();
    let parent = e.git(&src, &["rev-parse", "HEAD"]);
    let objects = e.git(&graph, &["rev-list", "--all", "--count"]);
    // A docs file that no linked language claims (US-006 links markdown).
    write(&src, "NOTES", "hello\n");
    let sha = e.commit(&src, "docs");
    let c = e.tag(&graph, &sha).unwrap();
    assert_eq!(Some(c.clone()), e.tag(&graph, &parent));
    assert!(!e.has_delta(&graph, &c, &sha));
    assert_eq!(e.git(&graph, &["rev-list", "--all", "--count"]), objects);
    e.assert_synced(&src, &graph);
}

#[test]
fn engine_fingerprint_change_writes_header_only_delta() {
    let e = Env::new();
    let (src, graph) = e.source();
    // A parent tagged with a delta from another engine (same records).
    write(&src, "x.py", "y = 1\n");
    let parent = e.commit_nohook(&src, "old engine");
    let repo = marker::open(&src).unwrap().unwrap();
    let mut root = giraph::graph::build::root_delta(&GitTree::open(&src, &parent).unwrap(), &parent).unwrap();
    root.header.fingerprint = [0xab; 16];
    let old = seams::write_commit(&repo, &parent, None, &codec::encode(&root)).unwrap();
    seams::create_tag(&repo, &parent, &old).unwrap();
    write(&src, "NOTES", "docs only\n");
    let sha = e.commit(&src, "docs");
    let c = e.tag(&graph, &sha).unwrap();
    assert_ne!(c, old, "no alias across an engine change");
    let d = e.delta(&graph, &c, &sha);
    assert!(d.records.is_empty());
    assert_eq!(d.header.fingerprint, giraph::graph::build::fingerprint());
    assert_eq!(d.header.parent_graph_rev.as_deref(), Some(old.as_str()));
    // The next docs commit aliases: the base now has the current engine.
    write(&src, "NOTES", "more docs\n");
    let next = e.commit(&src, "docs 2");
    assert_eq!(e.tag(&graph, &next), Some(c));
}

#[test]
fn ac6_amend_and_rebase_tag_each_new_commit() {
    let e = Env::new();
    let (src, graph) = e.source();
    write(&src, "b.py", "def g():\n    pass\n");
    let old = e.commit(&src, "two");
    write(&src, "b.py", "def g():\n    return 3\n");
    e.git(&src, &["add", "-A"]);
    e.git(&src, &["commit", "-q", "--amend", "-m", "two amended"]);
    let new = e.git(&src, &["rev-parse", "HEAD"]);
    assert_ne!(old, new);
    assert!(e.tag(&graph, &old).is_some(), "old tag stays");
    e.assert_synced(&src, &graph);

    // Three commits on topic, rebased onto a new main commit.
    e.git(&src, &["checkout", "-q", "-b", "topic"]);
    let mut olds = Vec::new();
    for i in 0..3 {
        write(&src, &format!("t{i}.py"), &format!("def t{i}():\n    pass\n"));
        olds.push(e.commit(&src, &format!("topic {i}")));
    }
    e.git(&src, &["checkout", "-q", "main"]);
    write(&src, "m.py", "def main():\n    pass\n");
    e.commit(&src, "main moves");
    e.git(&src, &["checkout", "-q", "topic"]);
    e.git(&src, &["rebase", "-q", "main"]);
    let news: Vec<String> = e
        .git(&src, &["rev-list", "--reverse", "main..topic"])
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(news.len(), 3);
    for (o, n) in olds.iter().zip(&news) {
        assert_ne!(o, n);
        assert!(e.tag(&graph, o).is_some(), "old tag {o} stays");
        let c = e.tag(&graph, n).expect("new commit tagged");
        let parent = e.git(&src, &["rev-parse", &format!("{n}^")]);
        let d = e.delta(&graph, &c, n);
        assert_eq!(
            d.header.parent_graph_rev,
            e.tag(&graph, &parent),
            "delta against new parent"
        );
        assert_eq!(e.note(&src, n), note_body(&c, n));
    }
    e.assert_synced(&src, &graph);
}

#[test]
fn ac7_merge_deltas_against_first_parent() {
    let e = Env::new();
    let (src, graph) = e.source();
    e.git(&src, &["checkout", "-q", "-b", "topic"]);
    write(&src, "t.py", "def t():\n    pass\n");
    e.commit(&src, "topic");
    e.git(&src, &["checkout", "-q", "main"]);
    write(&src, "m.py", "def m():\n    pass\n");
    let first = e.commit(&src, "main");
    e.git(&src, &["merge", "-q", "--no-ff", "-m", "merge", "topic"]);
    let sha = e.git(&src, &["rev-parse", "HEAD"]);
    let c = e.tag(&graph, &sha).expect("merge tagged");
    let d = e.delta(&graph, &c, &sha);
    assert_eq!(d.header.kind, DeltaKind::Commit);
    assert_eq!(d.header.parent_graph_rev, e.tag(&graph, &first));
    assert_eq!(d.header.base_source_sha.as_deref(), Some(first.as_str()));
    e.assert_synced(&src, &graph);
}

#[test]
fn ac8_checkout_tagged_missing_tag_and_no_tagged_ancestor() {
    let e = Env::new();
    let (src, graph) = e.source();
    let first = e.git(&src, &["rev-parse", "HEAD"]);
    // Tagged checkout.
    write(&src, "b.py", "def g():\n    pass\n");
    e.commit(&src, "two");
    e.git(&src, &["checkout", "-q", "--detach", &first]);
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), e.tag(&graph, &first).unwrap());
    // Missing tag: two commits that no hook saw; the grandparent is tagged.
    e.git(&src, &["checkout", "-q", "main"]);
    let grand = e.git(&src, &["rev-parse", "HEAD"]);
    write(&src, "c.py", "x = 1\n");
    e.commit_nohook(&src, "three");
    write(&src, "c.py", "x = 2\n");
    let sha = e.commit_nohook(&src, "four");
    e.git_nohook(&src, &["checkout", "-q", "--detach", &first]);
    e.git(&src, &["checkout", "-q", "--detach", &sha]);
    let c = e.assert_synced(&src, &graph);
    let d = e.delta(&graph, &c, &sha);
    assert_eq!(d.header.parent_graph_rev, e.tag(&graph, &grand));
    // No tagged ancestor: an orphan branch gets a root delta (G11).
    e.git_nohook(&src, &["checkout", "-q", "--orphan", "lone"]);
    write(&src, "z.py", "z = 0\n");
    let lone = e.commit_nohook(&src, "lone");
    e.git_nohook(&src, &["checkout", "-q", "main"]);
    e.git(&src, &["checkout", "-q", "lone"]);
    let c = e.assert_synced(&src, &graph);
    let d = e.delta(&graph, &c, &lone);
    assert_eq!((d.header.kind, d.header.parent_graph_rev), (DeltaKind::Root, None));
}

#[test]
fn ac8_bisect_step_without_tag_computes_nothing() {
    let e = Env::new();
    let (src, graph) = e.source();
    let good = e.git(&src, &["rev-parse", "HEAD"]);
    for i in 0..4 {
        write(&src, "c.py", &format!("x = {i}\n"));
        e.commit_nohook(&src, &format!("c{i}"));
    }
    let bad = e.git(&src, &["rev-parse", "HEAD"]);
    let head_before = e.git(&graph, &["rev-parse", "HEAD"]);
    let refs = e.git(&graph, &["for-each-ref"]);
    let out = e.try_git(&src, &["bisect", "start", &bad, &good]);
    assert!(out.status.success(), "bisect: {}", String::from_utf8_lossy(&out.stderr));
    let step = e.git(&src, &["rev-parse", "HEAD"]);
    assert!(step != bad && step != good);
    assert_eq!(e.tag(&graph, &step), None, "no tag during bisect");
    assert_eq!(e.git(&graph, &["for-each-ref"]), refs);
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), head_before);
    // A tagged commit during bisect: graph HEAD moves, nothing computed.
    e.git(&src, &["checkout", "-q", "--detach", &good]);
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), e.tag(&graph, &good).unwrap());
    assert_eq!(e.git(&graph, &["for-each-ref"]), refs);
    // After the bisect ends, the next invocation repairs (D10 E3).
    e.git(&src, &["bisect", "reset"]);
    let out = e.giraph(&src, &["hook", "post-merge", "1"], &[]);
    assert!(out.status.success() && out.stderr.is_empty());
    e.assert_synced(&src, &graph);
}

#[test]
fn crash_at_each_write_point_is_repaired_by_next_invocation() {
    for point in ["object", "tag", "note"] {
        let e = Env::new();
        let (src, graph) = e.source();
        let head0 = e.git(&graph, &["rev-parse", "HEAD"]);
        write(&src, "b.py", "def g():\n    pass\n");
        e.git(&src, &["add", "-A"]);
        e.git_nohook(&src, &["commit", "-q", "-m", "two"]);
        let sha = e.git(&src, &["rev-parse", "HEAD"]);
        let out = e.giraph(&src, &["hook", "post-commit"], &[("GIRAPH_CRASH_AT", point)]);
        // The supervisor reports the dead worker and still exits 0 (D10).
        assert!(out.status.success(), "{point}: hook exit status");
        let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap();
        assert!(
            log.contains("worker ended") && log.contains("86"),
            "{point}: crashed: {log}"
        );
        let tagged = e.tag(&graph, &sha);
        assert_eq!(tagged.is_some(), point != "object", "{point}: tag state");
        assert_eq!(
            e.git(&graph, &["rev-parse", "HEAD"]),
            head0,
            "{point}: graph HEAD stale"
        );
        if point == "tag" {
            assert_eq!(e.note(&src, &sha), "", "tag without note");
        }
        // Any next invocation repairs the source HEAD (F1, F4).
        let out = e.giraph(&src, &["hook", "post-checkout", &sha, &sha, "0"], &[]);
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let c = e.assert_synced(&src, &graph);
        if let Some(t) = tagged {
            assert_eq!(t, c, "{point}: tag immutable");
        }
    }
}

#[test]
fn reset_hard_without_hook_is_repaired() {
    let e = Env::new();
    let (src, graph) = e.source();
    write(&src, "b.py", "y = 1\n");
    let mid = e.commit_nohook(&src, "two");
    write(&src, "b.py", "y = 2\n");
    e.commit(&src, "three");
    e.git(&src, &["reset", "-q", "--hard", &mid]); // runs no hook (F5)
    assert_eq!(e.tag(&graph, &mid), None);
    let out = e.giraph(&src, &["hook", "post-merge", "1"], &[]);
    assert!(out.status.success() && out.stderr.is_empty());
    e.assert_synced(&src, &graph);
}

#[test]
fn stale_working_is_deleted() {
    let e = Env::new();
    let (src, graph) = e.source();
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let working = graph.join("deltas/WORKING.jsonl");
    fs::write(
        &working,
        format!("{{\"t\":\"header\",\"base_source_sha\":\"{head}\"}}\n"),
    )
    .unwrap();
    let out = e.giraph(&src, &["hook", "post-checkout", &head, &head, "0"], &[]);
    assert!(out.status.success());
    assert!(working.exists(), "current WORKING kept");
    write(&src, "b.py", "y = 1\n");
    e.commit(&src, "two");
    assert!(!working.exists(), "stale WORKING deleted");
}

#[test]
fn amend_with_notes_rewrite_ref_repairs_copied_note() {
    let e = Env::new();
    let (src, graph) = e.source();
    e.git(&src, &["config", "notes.rewriteRef", "refs/notes/codegraph"]);
    write(&src, "b.py", "def g():\n    pass\n");
    let old = e.commit(&src, "two");
    write(&src, "b.py", "def g():\n    return 1\n");
    e.git(&src, &["add", "-A"]);
    e.git(&src, &["commit", "-q", "--amend", "-m", "two amended"]);
    let new = e.git(&src, &["rev-parse", "HEAD"]);
    assert_ne!(old, new);
    let c = e.assert_synced(&src, &graph);
    assert_eq!(e.note(&src, &new), note_body(&c, &new));
}

#[test]
fn post_checkout_exits_zero_on_engine_error_and_panic() {
    let e = Env::new();
    let (src, graph) = e.source();
    // q is tagged to a graph commit with a malformed delta; r is its child.
    write(&src, "q.py", "q = 1\n");
    let q = e.commit_nohook(&src, "q");
    write(&src, "q.py", "q = 2\n");
    let r = e.commit_nohook(&src, "r");
    let repo = marker::open(&src).unwrap().unwrap();
    let junk = seams::write_commit(&repo, &q, None, b"not a delta\n").unwrap();
    seams::create_tag(&repo, &q, &junk).unwrap();
    e.git(&src, &["checkout", "-q", "--detach", &q]);
    let out = e.try_git(&src, &["checkout", "-q", "--detach", &r]);
    assert!(out.status.success(), "git checkout must succeed");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.contains("giraph: post-checkout failed, see ") && stderr.trim_end().ends_with(".git/giraph/hook.log"),
        "{stderr}"
    );
    let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap();
    assert!(log.contains("post-checkout:"), "{log}");
    assert_eq!(e.tag(&graph, &r), None);
    // An injected panic is caught the same way.
    let out = e.giraph(
        &src,
        &["hook", "post-checkout", &r, &r, "1"],
        &[("GIRAPH_CRASH_AT", "panic")],
    );
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stderr).lines().count(), 1);
    assert!(
        fs::read_to_string(src.join(".git/giraph/hook.log"))
            .unwrap()
            .contains("panic: ")
    );
}

#[test]
fn hook_without_graph_repo_key_is_silent_noop() {
    let e = Env::new();
    let dir = e.root().join("plain");
    fs::create_dir(&dir).unwrap();
    e.git(&dir, &["init", "-q"]);
    let out = e.giraph(&dir, &["hook", "post-commit"], &[]);
    assert!(out.status.success() && out.stderr.is_empty() && out.stdout.is_empty());
    assert!(!dir.join(".git/giraph").exists());
}

#[test]
fn e3_rebase_stopped_by_conflict_checkout_to_untagged_computes_nothing() {
    let e = Env::new();
    let (src, graph) = e.source();
    e.git(&src, &["branch", "topic"]);
    write(&src, "a.py", "def f():\n    return 2\n");
    e.commit(&src, "main two");
    e.git_nohook(&src, &["checkout", "-q", "topic"]);
    write(&src, "t.py", "def t():\n    pass\n");
    e.commit_nohook(&src, "topic one");
    write(&src, "a.py", "def f():\n    return 3\n");
    e.commit_nohook(&src, "topic two");
    let hooks = format!("core.hooksPath={}", e.root().join("nohooks").display());
    // First pick applies, second conflicts: the rebase stops on an untagged HEAD.
    let out = e.try_git(&src, &["-c", &hooks, "rebase", "-q", "main"]);
    assert!(!out.status.success(), "rebase must stop on the conflict");
    let picked = e.git(&src, &["rev-parse", "HEAD"]);
    assert_eq!(e.tag(&graph, &picked), None);
    let (head_before, snap) = (e.git(&graph, &["rev-parse", "HEAD"]), e.snapshot(&graph));
    let main = e.git(&src, &["rev-parse", "main"]);
    let out = e.giraph(&src, &["hook", "post-checkout", &main, &picked, "1"], &[]);
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(e.snapshot(&graph), snap, "refs or objects changed under the E3 gate");
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), head_before, "graph HEAD moved");
    assert_eq!(e.tag(&graph, &picked), None, "computed during a rebase");
}

#[test]
fn forged_tag_is_a_conflict_not_accepted() {
    let e = Env::new();
    let (src, graph) = e.source();
    e.git(&src, &["branch", "side"]);
    write(&src, "b.py", "def g():\n    pass\n");
    let c2 = e.commit(&src, "main two");
    let t2 = e.tag(&graph, &c2).unwrap();
    e.git_nohook(&src, &["checkout", "-q", "side"]);
    write(&src, "s.py", "def s():\n    pass\n");
    let c3 = e.commit_nohook(&src, "side two");
    // refs/tags/src/<c3> names the graph commit of c2, which is not an ancestor of c3.
    e.git(&graph, &["update-ref", &format!("refs/tags/src/{c3}"), &t2, ""]);
    let out = e.giraph(&src, &["hook", "post-commit"], &[]);
    assert!(out.status.success(), "hook must exit 0");
    let log = fs::read_to_string(src.join(".git/giraph/hook.log")).unwrap_or_default();
    assert!(log.contains(&format!("conflict src/{c3} -> {t2}")), "{log}");
    assert_eq!(e.tag(&graph, &c3).as_deref(), Some(t2.as_str()), "tag is create-only");
    assert_eq!(e.note(&src, &c3), "", "forged tag mirrored into a note");
}

/// F7 setup: `c1` (init) ← `c3` on `side` (no hook, adds `s.py`), and `c2`
/// on `main` (adds `b.py`). The foreign local tag `src/<c3>` names the graph
/// commit of `c2`, which is not an ancestor of `c3`. Returns (src, graph,
/// c1, c3, t2).
fn foreign_tag_on_parent(e: &Env) -> (PathBuf, PathBuf, String, String, String) {
    let (src, graph) = e.source();
    let c1 = e.git(&src, &["rev-parse", "HEAD"]);
    e.git(&src, &["branch", "side"]);
    write(&src, "b.py", "def g():\n    pass\n");
    let c2 = e.commit(&src, "main two");
    let t2 = e.tag(&graph, &c2).unwrap();
    e.git_nohook(&src, &["checkout", "-q", "side"]);
    write(&src, "s.py", "def s():\n    pass\n");
    let c3 = e.commit_nohook(&src, "side two");
    e.git(&graph, &["update-ref", &format!("refs/tags/src/{c3}"), &t2, ""]);
    (src, graph, c1, c3, t2)
}

fn assert_fold_is_index(e: &Env, src: &Path, graph: &Path, sha: &str) {
    let repo = marker::open(src).unwrap().unwrap();
    let c = e.tag(graph, sha).expect("tagged");
    let mut cache = FoldCache::default();
    let folded = fold_at(&repo, &mut cache, &c).unwrap().graph.clone();
    assert_eq!(
        folded,
        build(&GitTree::open(src, sha).unwrap()).unwrap(),
        "fold != index at {sha}"
    );
}

/// F7, non-empty delta: the base walk skips the failing tag of the parent and
/// folds against the next tagged ancestor.
#[test]
fn f7_foreign_tag_on_ancestor_is_not_a_base() {
    let e = Env::new();
    let (src, graph, c1, _c3, t2) = foreign_tag_on_parent(&e);
    write(&src, "t.py", "def t():\n    pass\n");
    let c4 = e.commit(&src, "side three");
    let c = e.assert_synced(&src, &graph);
    assert_ne!(c, t2);
    assert_eq!(e.git(&graph, &["log", "-1", "--format=%s", &c]), format!("src {c4}"));
    assert_eq!(e.delta(&graph, &c, &c4).header.parent_graph_rev, e.tag(&graph, &c1));
    assert_fold_is_index(&e, &src, &graph, &c4);
}

/// F7, empty delta: the child has the tree of the foreign tag's source, so the
/// old walk aliased it to that foreign graph commit (permanent conflict).
#[test]
fn f7_empty_delta_does_not_alias_foreign_tag() {
    let e = Env::new();
    let (src, graph, c1, _c3, t2) = foreign_tag_on_parent(&e);
    fs::remove_file(src.join("s.py")).unwrap();
    write(&src, "b.py", "def g():\n    pass\n");
    let c4 = e.commit(&src, "tree of main two");
    let c = e.assert_synced(&src, &graph);
    assert_ne!(c, t2, "aliased to the foreign graph commit");
    assert_eq!(e.git(&graph, &["log", "-1", "--format=%s", &c]), format!("src {c4}"));
    assert_eq!(e.delta(&graph, &c, &c4).header.parent_graph_rev, e.tag(&graph, &c1));
    assert_fold_is_index(&e, &src, &graph, &c4);
}

/// F7, E3 gate: a bisect step whose tag fails the D8 rule does not move the
/// graph `HEAD`.
#[test]
fn f7_bisect_step_with_failing_tag_does_not_move_head() {
    let e = Env::new();
    let (src, graph) = e.source();
    let good = e.git(&src, &["rev-parse", "HEAD"]);
    e.git(&src, &["checkout", "-q", "-b", "side"]);
    write(&src, "s.py", "def s():\n    pass\n");
    let side = e.commit(&src, "side");
    let t_side = e.tag(&graph, &side).unwrap();
    e.git(&src, &["checkout", "-q", "main"]);
    for i in 0..4 {
        write(&src, "c.py", &format!("x = {i}\n"));
        e.commit_nohook(&src, &format!("c{i}"));
    }
    let bad = e.git(&src, &["rev-parse", "HEAD"]);
    let out = e.try_git(&src, &["bisect", "start", &bad, &good]);
    assert!(out.status.success(), "bisect: {}", String::from_utf8_lossy(&out.stderr));
    let step = e.git(&src, &["rev-parse", "HEAD"]);
    let head_before = e.git(&graph, &["rev-parse", "HEAD"]);
    assert_ne!(head_before, t_side);
    e.git(&graph, &["update-ref", &format!("refs/tags/src/{step}"), &t_side, ""]);
    let out = e.giraph(&src, &["hook", "post-checkout", &step, &step, "1"], &[]);
    assert!(out.status.success(), "hook must exit 0");
    assert_eq!(
        e.git(&graph, &["rev-parse", "HEAD"]),
        head_before,
        "graph HEAD moved to a failing tag"
    );
    e.git(&src, &["bisect", "reset"]);
}
