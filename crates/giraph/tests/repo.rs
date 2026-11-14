//! Slice 7 integration tests: graph repository writes, marker, init, install.
//! Every repository lives in a temp dir. Fixture git commands and binary runs
//! get a temp `HOME` and `GIT_CONFIG_GLOBAL`, so the real user config is never
//! written. Library calls scrub `GIT_*` by design (D8); they only read config.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use giraph::graph::model::{Delta, DeltaKind, Header, Records};
use giraph::init::{graph_path, init};
use giraph::repo::lock::GraphLock;
use giraph::repo::{Error, GraphRepo, marker, seams};
use tempfile::TempDir;

struct Env {
    tmp: TempDir,
}

impl Env {
    fn new() -> Env {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("home")).unwrap();
        fs::write(tmp.path().join("home/.gitconfig"), "").unwrap();
        Env { tmp }
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().canonicalize().unwrap()
    }

    fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    fn cmd(&self, prog: impl AsRef<std::ffi::OsStr>, dir: &Path) -> Command {
        let mut c = Command::new(prog);
        for (k, _) in std::env::vars_os() {
            if k.as_encoded_bytes().starts_with(b"GIT_") {
                c.env_remove(k);
            }
        }
        c.current_dir(dir)
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.home())
            .env("GIT_CONFIG_GLOBAL", self.home().join(".gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("GIT_AUTHOR_DATE", "1700000000 +0200")
            .env("GIT_COMMITTER_DATE", "1700000000 +0200");
        c
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.cmd("git", dir).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn giraph(&self, dir: &Path, args: &[&str]) -> Output {
        self.cmd(env!("CARGO_BIN_EXE_giraph"), dir).args(args).output().unwrap()
    }

    /// Source repository `<root>/<name>` with two commits.
    fn source(&self, name: &str) -> PathBuf {
        let dir = self.root().join(name);
        fs::create_dir(&dir).unwrap();
        self.git(&dir, &["init", "-q", "-b", "main"]);
        fs::write(dir.join("a.py"), "def f():\n    pass\n").unwrap();
        self.git(&dir, &["add", "."]);
        self.git(&dir, &["commit", "-q", "-m", "one"]);
        fs::write(dir.join("b.py"), "def g():\n    pass\n").unwrap();
        self.git(&dir, &["add", "."]);
        self.git(&dir, &["commit", "-q", "-m", "two"]);
        dir
    }

    /// Marked graph repository at `graph` for `source`, with a graphRepo key.
    fn graph(&self, source: &Path, graph: &Path) -> GraphRepo {
        fs::create_dir_all(graph).unwrap();
        self.git(graph, &["init", "-q"]);
        let root = marker::first_parent_root(source, "HEAD").unwrap();
        marker::write_marker(graph, &root).unwrap();
        marker::write_graph_repo_key(source, graph).unwrap();
        marker::open(source).unwrap().unwrap()
    }
}

fn delta(sha: &str, kind: DeltaKind, parent: Option<&str>) -> Delta {
    Delta {
        header: Header {
            kind,
            source_sha: Some(sha.to_string()),
            base_source_sha: None,
            parent_graph_rev: parent.map(str::to_string),
            engine: "giraph 0.1.0".into(),
            fingerprint: [7; 16],
        },
        records: Records::default(),
    }
}

fn bytes(d: &Delta) -> Vec<u8> {
    giraph::graph::codec::encode(d)
}

#[test]
fn graph_commit_id_is_machine_independent() {
    let e = Env::new();
    let origin = e.source("origin");
    let mut ids = Vec::new();
    for (i, who) in ["alice", "bob"].iter().enumerate() {
        let clone = e.root().join(format!("clone{i}"));
        e.git(
            &e.root(),
            &[
                "clone",
                "-q",
                "--no-hardlinks",
                origin.to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        );
        let g = e.graph(&clone, &e.root().join(format!("clone{i}-graph")));
        // Machine-local config that must not leak into the graph commit.
        e.git(&g.path, &["config", "user.name", who]);
        e.git(&g.path, &["config", "user.email", &format!("{who}@x")]);
        let first = e.git(&clone, &["rev-parse", "HEAD~1"]);
        let head = e.git(&clone, &["rev-parse", "HEAD"]);
        let c1 = seams::write_commit(&g, &first, None, &bytes(&delta(&first, DeltaKind::Root, None))).unwrap();
        let c2 = seams::write_commit(
            &g,
            &head,
            Some(&c1),
            &bytes(&delta(&head, DeltaKind::Commit, Some(&c1))),
        )
        .unwrap();
        // A rerun writes the same object id (D10 crash table, row 1).
        assert_eq!(
            seams::write_commit(&g, &first, None, &bytes(&delta(&first, DeltaKind::Root, None))).unwrap(),
            c1
        );
        // Child tree is parent tree plus one file; lookup by name.
        let mut names: Vec<String> = e
            .git(&g.path, &["ls-tree", "--name-only", &format!("{c2}:deltas")])
            .lines()
            .map(String::from)
            .collect();
        names.sort();
        let mut want = vec![format!("{first}.jsonl"), format!("{head}.jsonl")];
        want.sort();
        assert_eq!(names, want);
        let blob = e.git(&g.path, &["cat-file", "blob", &format!("{c2}:deltas/{head}.jsonl")]);
        assert_eq!(
            format!("{blob}\n").as_bytes(),
            bytes(&delta(&head, DeltaKind::Commit, Some(&c1)))
        );
        let raw = e.git(&g.path, &["cat-file", "commit", &c2]);
        assert!(raw.contains("author giraph <giraph@invalid> 1700000000 +0200"), "{raw}");
        assert!(raw.ends_with(&format!("src {head}")), "{raw}");
        ids.push((c1, c2));
    }
    assert_eq!(ids[0], ids[1]);
}

#[test]
fn tag_is_create_only() {
    let e = Env::new();
    let src = e.source("src");
    let g = e.graph(&src, &e.root().join("src-graph"));
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let first = e.git(&src, &["rev-parse", "HEAD~1"]);
    let a = seams::write_commit(&g, &head, None, &bytes(&delta(&head, DeltaKind::Root, None))).unwrap();
    let b = seams::write_commit(&g, &first, None, &bytes(&delta(&first, DeltaKind::Root, None))).unwrap();
    assert_eq!(g.tag_target(&head).unwrap(), None);
    seams::create_tag(&g, &head, &a).unwrap();
    seams::create_tag(&g, &head, &a).unwrap(); // same target: no-op
    match seams::create_tag(&g, &head, &b) {
        Err(Error::TagExists { existing, .. }) => assert_eq!(existing, a),
        other => panic!("expected TagExists, got {other:?}"),
    }
    assert_eq!(g.tag_target(&head).unwrap().as_deref(), Some(a.as_str()));
    // Path injection guard (D8).
    assert!(matches!(
        seams::create_tag(&g, "../../HEAD", &a),
        Err(Error::Refused(_))
    ));
}

#[test]
fn note_is_exactly_two_lines_and_skips_when_equal() {
    let e = Env::new();
    let src = e.source("src");
    let g = e.graph(&src, &e.root().join("src-graph"));
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let c = seams::write_commit(&g, &head, None, &bytes(&delta(&head, DeltaKind::Root, None))).unwrap();
    assert!(seams::write_note(&g, &head, &c).unwrap());
    let blob = e.git(&src, &["notes", "--ref", "codegraph", "list", &head]);
    let out = e.cmd("git", &src).args(["cat-file", "blob", &blob]).output().unwrap();
    assert_eq!(out.stdout, format!("{c}\nsource {head}\n").as_bytes());
    let notes_tip = e.git(&src, &["rev-parse", "refs/notes/codegraph"]);
    assert!(!seams::write_note(&g, &head, &c).unwrap(), "equal bytes must skip");
    assert_eq!(e.git(&src, &["rev-parse", "refs/notes/codegraph"]), notes_tip);
    // A stale note (another graph commit) is rewritten.
    let first = e.git(&src, &["rev-parse", "HEAD~1"]);
    let other = seams::write_commit(&g, &first, None, &bytes(&delta(&first, DeltaKind::Root, None))).unwrap();
    assert!(seams::write_note(&g, &head, &other).unwrap());
    assert_eq!(
        g.note(&head).unwrap().unwrap(),
        format!("{other}\nsource {head}\n").as_bytes()
    );
}

#[test]
fn move_head_checks_out_detached_and_keeps_working_file() {
    let e = Env::new();
    let src = e.source("src");
    let g = e.graph(&src, &e.root().join("src-graph"));
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let c = seams::write_commit(&g, &head, None, &bytes(&delta(&head, DeltaKind::Root, None))).unwrap();
    // A graph-repo hook must not run on checkout.
    let hooks = g.path.join(".git/hooks");
    fs::write(hooks.join("post-checkout"), "#!/bin/sh\ntouch \"$PWD/HOOK_RAN\"\n").unwrap();
    fs::set_permissions(hooks.join("post-checkout"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(g.path.join("deltas")).unwrap();
    fs::write(g.path.join("deltas/WORKING.jsonl"), "x\n").unwrap();
    assert!(seams::move_head(&g, &c).unwrap());
    assert_eq!(e.git(&g.path, &["rev-parse", "HEAD"]), c);
    assert!(g.path.join(format!("deltas/{head}.jsonl")).is_file());
    assert!(g.path.join("deltas/WORKING.jsonl").is_file());
    assert!(!g.path.join("HOOK_RAN").exists());
    assert!(!seams::move_head(&g, &c).unwrap(), "same commit must skip");
}

#[test]
fn marker_refusals() {
    let e = Env::new();
    let src = e.source("src");
    assert!(marker::open(&src).unwrap().is_none(), "no key: no graph");

    // No marker.
    let plain = e.root().join("plain");
    fs::create_dir(&plain).unwrap();
    e.git(&plain, &["init", "-q"]);
    marker::write_graph_repo_key(&src, &plain).unwrap();
    assert!(matches!(marker::open(&src), Err(Error::Refused(m)) if m.contains("marker")));

    // Not a repository at all (a parent repository must not count).
    let sub = plain.join("sub");
    fs::create_dir(&sub).unwrap();
    assert!(matches!(marker::check(&src, &sub), Err(Error::Refused(_))));

    // Inside the source worktree, even with a marker.
    let inside = src.join("graph");
    fs::create_dir(&inside).unwrap();
    e.git(&inside, &["init", "-q"]);
    let root = marker::first_parent_root(&src, "HEAD").unwrap();
    marker::write_marker(&inside, &root).unwrap();
    assert!(matches!(marker::check(&src, &inside), Err(Error::Refused(m)) if m.contains("inside")));
    assert!(matches!(marker::check(&src, &src.join(".git/x")), Err(Error::Refused(m)) if m.contains("inside")));

    // sourceRoot that is not a source commit.
    let foreign = e.root().join("foreign");
    fs::create_dir(&foreign).unwrap();
    e.git(&foreign, &["init", "-q"]);
    marker::write_marker(&foreign, &"a".repeat(40)).unwrap();
    assert!(matches!(marker::check(&src, &foreign), Err(Error::Refused(m)) if m.contains("sourceRoot")));

    // A good one opens.
    let g = e.root().join("good");
    e.graph(&src, &g);
    assert_eq!(marker::open(&src).unwrap().unwrap().path, g);
}

fn fake_root(_: &Path, sha: &str) -> Result<Delta, String> {
    Ok(delta(sha, DeltaKind::Root, None))
}

#[test]
fn init_creates_marked_sibling_graph_repo_and_installs() {
    let e = Env::new();
    let src = e.source("proj");
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let bin = Path::new("/opt/gg/bin/giraph");
    let r = init(&src, None, bin, &fake_root).unwrap();
    let graph = e.root().join("proj-graph");
    assert_eq!(r.graph, graph);
    assert_eq!(e.git(&graph, &["config", "giraph.role"]), "graph");
    assert_eq!(
        e.git(&graph, &["config", "giraph.sourceRoot"]),
        e.git(&src, &["rev-parse", "HEAD~1"])
    );
    let hooks_path = e.git(&graph, &["config", "core.hooksPath"]);
    assert!(
        fs::read_dir(&hooks_path).unwrap().next().is_none(),
        "hooksPath must be an empty dir"
    );
    assert_eq!(e.git(&src, &["config", "giraph.graphRepo"]), graph.to_str().unwrap());
    assert_eq!(
        e.git(&graph, &["rev-parse", &format!("refs/tags/src/{head}")]),
        r.graph_commit
    );
    assert_eq!(e.git(&graph, &["rev-parse", "HEAD"]), r.graph_commit);
    assert_eq!(
        e.git(&src, &["notes", "--ref", "codegraph", "show", &head]),
        format!("{}\nsource {head}", r.graph_commit)
    );
    // Runtime state lives in the git dir (D16), so init writes no exclude line.
    assert!(
        !fs::read_to_string(src.join(".git/info/exclude"))
            .unwrap_or_default()
            .contains(".giraph")
    );
    let hook = fs::read_to_string(src.join(".git/hooks/post-commit")).unwrap();
    assert!(
        hook.starts_with("#!/bin/sh\nGG='/opt/gg/bin/giraph';") && hook.contains("|| true"),
        "{hook}"
    );
    // Rerun is idempotent: same commit, no duplicate hook line.
    let again = init(&src, None, bin, &fake_root).unwrap();
    assert_eq!(again.graph_commit, r.graph_commit);
    assert_eq!(fs::read_to_string(src.join(".git/hooks/post-commit")).unwrap(), hook);
}

#[test]
fn init_uses_giraph_toml_and_refuses_paths_inside_source() {
    let e = Env::new();
    let src = e.source("proj");
    fs::write(src.join(".giraph.toml"), "graph_repo = \"../elsewhere/g\"\n").unwrap();
    assert_eq!(graph_path(&src).unwrap(), (src.join("../elsewhere/g"), ".giraph.toml"));
    let r = init(&src, None, Path::new("/x/giraph"), &fake_root).unwrap();
    assert_eq!((r.graph, r.graph_from), (e.root().join("elsewhere/g"), ".giraph.toml"));

    let src2 = e.source("proj2");
    fs::write(src2.join(".giraph.toml"), "graph_repo = \"sub/graph\"\n").unwrap();
    assert!(
        matches!(init(&src2, None, Path::new("/x/giraph"), &fake_root), Err(Error::Refused(m)) if m.contains("inside"))
    );
    assert!(!src2.join("sub").exists());

    // An existing non-giraph directory is never adopted.
    let src3 = e.source("proj3");
    fs::create_dir(e.root().join("proj3-graph")).unwrap();
    fs::write(e.root().join("proj3-graph/keep.txt"), "x").unwrap();
    assert!(matches!(
        init(&src3, None, Path::new("/x/giraph"), &fake_root),
        Err(Error::Refused(_))
    ));
}

#[test]
fn lock_timeout_returns_cleanly() {
    let e = Env::new();
    let src = e.source("src");
    let g = e.graph(&src, &e.root().join("src-graph"));
    let held = GraphLock::acquire(&g.path, Duration::from_secs(1)).unwrap();
    let t = Instant::now();
    assert!(matches!(
        GraphLock::acquire(&g.path, Duration::from_millis(200)),
        Err(Error::LockTimeout)
    ));
    assert!(t.elapsed() < Duration::from_secs(2));
    // init under a held lock times out after the 5 s budget and writes no tag.
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    assert!(matches!(
        init(&src, None, Path::new("/x/giraph"), &fake_root),
        Err(Error::LockTimeout)
    ));
    assert_eq!(g.tag_target(&head).unwrap(), None);
    drop(held);
    GraphLock::acquire(&g.path, Duration::from_millis(200)).unwrap();
}

#[test]
fn install_refuses_python_hook() {
    let e = Env::new();
    let src = e.source("src");
    let py = src.join(".git/hooks/post-merge");
    fs::write(&py, "#!/usr/bin/env python3\nprint('hi')\n").unwrap();
    let out = e.giraph(&src, &["install"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("post-merge"));
    assert_eq!(
        fs::read_to_string(&py).unwrap(),
        "#!/usr/bin/env python3\nprint('hi')\n"
    );
    assert!(
        !src.join(".git/hooks/post-commit").exists(),
        "refusal must write no hook"
    );
}

#[test]
fn install_refuses_global_hooks_path_without_force() {
    let e = Env::new();
    let src = e.source("src");
    let global = e.root().join("global-hooks");
    e.git(
        &src,
        &["config", "--global", "core.hooksPath", global.to_str().unwrap()],
    );
    let out = e.giraph(&src, &["install"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("global"));
    assert!(!global.exists());
    let out = e.giraph(&src, &["install", "--force"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(global.join("post-checkout").is_file());
    // A local core.hooksPath (husky style) is accepted without --force.
    let src2 = e.source("src2");
    e.git(&src2, &["config", "core.hooksPath", ".husky"]);
    assert!(e.giraph(&src2, &["install"]).status.success());
    assert!(src2.join(".husky/post-rewrite").is_file());
}

#[test]
fn install_appends_to_sh_hook_once() {
    let e = Env::new();
    let src = e.source("src");
    let hook = src.join(".git/hooks/post-commit");
    fs::write(&hook, "#!/usr/bin/env bash\necho hi").unwrap();
    let out = e.giraph(&src, &["install"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bin = Path::new(env!("CARGO_BIN_EXE_giraph")).canonicalize().unwrap();
    let text = fs::read_to_string(&hook).unwrap();
    let line = giraph::install::hook_line(&bin, "post-commit");
    assert_eq!(text, format!("#!/usr/bin/env bash\necho hi\n{line}\n"));
    assert!(line.starts_with(&format!("GG='{}';", bin.display())) && line.ends_with("|| true"));
    assert!(e.giraph(&src, &["install"]).status.success());
    assert_eq!(
        fs::read_to_string(&hook).unwrap(),
        text,
        "second install must not append again"
    );
    // Installed hooks run and exit 0 (hook is a no-op without a graph repo).
    fs::write(src.join("c.py"), "x = 1\n").unwrap();
    e.git(&src, &["add", "."]);
    e.git(&src, &["commit", "-q", "-m", "three"]);
    assert!(e.giraph(&src, &["hook", "post-commit"]).status.success());
}

#[test]
fn shebang_rule() {
    use giraph::install::is_shell_shebang;
    for ok in [
        "#!/bin/sh",
        "#!/bin/bash -e",
        "#!/usr/bin/env zsh",
        "#!/usr/bin/env -S dash",
        "#! /bin/sh",
    ] {
        assert!(is_shell_shebang(ok), "{ok}");
    }
    for no in [
        "#!/usr/bin/env python3",
        "#!/usr/bin/node",
        "echo hi",
        "",
        "#!/bin/shell",
    ] {
        assert!(!is_shell_shebang(no), "{no}");
    }
}

#[test]
fn init_refuses_untrusted_giraph_toml_without_graph_repo_flag() {
    let e = Env::new();
    let bin = Path::new("/x/giraph");
    let outside = e.root().join("outside/g");
    for (name, value) in [
        ("abs", outside.to_str().unwrap().to_owned()),
        ("up", "../../outside/g".to_owned()),
    ] {
        let src = e.source(name);
        fs::write(src.join(".giraph.toml"), format!("graph_repo = \"{value}\"\n")).unwrap();
        let err = init(&src, None, bin, &fake_root).unwrap_err();
        assert!(
            matches!(&err, Error::Refused(m) if m.contains("--graph-repo")),
            "{name}: {err}"
        );
        assert!(!outside.exists(), "{name}: graph created");
        // An explicit flag is the user's choice, so it wins.
        let g = e.root().join(format!("{name}-chosen"));
        let r = init(&src, Some(&g), bin, &fake_root).unwrap();
        assert_eq!((r.graph, r.graph_from), (g, "--graph-repo"));
    }
}
