//! Task 8.6 measurements. Ignored by default; run with
//! `cargo test --release --test measure -- --ignored --nocapture`.
//! Temp repositories only; git runs with a temp `HOME` and global config.
#![cfg(unix)]

use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead, BufReader, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use gg_extract::{Kind, NodeKey};
use giraph::graph::cache::FoldCache;
use giraph::graph::codec::encode;
use giraph::graph::model::{Delta, DeltaKind, Header, Node, Records};
use giraph::repo::GraphRepo;
use giraph::sync::fold_at;
use tempfile::TempDir;

fn cmd(prog: impl AsRef<std::ffi::OsStr>, dir: &Path, home: &Path) -> Command {
    let mut c = Command::new(prog);
    for (k, _) in std::env::vars_os() {
        if k.as_encoded_bytes().starts_with(b"GIT_") {
            c.env_remove(k);
        }
    }
    c.current_dir(dir)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t");
    c
}

fn git(dir: &Path, home: &Path, args: &[&str]) -> String {
    let out = cmd("git", dir, home).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn home() -> TempDir {
    let t = TempDir::new().unwrap();
    fs::write(t.path().join(".gitconfig"), "").unwrap();
    t
}

fn node(file: usize, f: usize, line: u32) -> Node {
    let path = format!("m{file}.py");
    let qn = format!("m{file}.f{f}");
    Node::new(
        NodeKey::new(Kind::Function, &path, &qn, "()"),
        format!("f{f}"),
        "Function".into(),
        [line, line + 3],
        [f as u8; 16],
        true,
    )
}

fn header(kind: DeltaKind, i: usize, parent: Option<String>) -> Header {
    Header {
        kind,
        source_sha: Some(format!("{i:040x}")),
        base_source_sha: (i > 0).then(|| format!("{:040x}", i - 1)),
        parent_graph_rev: parent,
        engine: "giraph 0.1.0".into(),
        fingerprint: [7; 16],
    }
}

/// Graph chain of `n` commits via `git fast-import`: a root with 2,000
/// nodes in 200 files, then 5 replaced nodes per commit. `get-mark` returns
/// each commit id, so the next header names its real parent (`chain()` checks it).
fn chain(dir: &Path, home: &Path, n: usize) -> String {
    git(dir, home, &["init", "-q"]);
    let mut child = cmd("git", dir, home)
        .args(["fast-import", "--quiet", "--cat-blob-fd=1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut parent: Option<String> = None;
    for i in 0..n {
        let mut r = Records::default();
        if i == 0 {
            for file in 0..200 {
                for f in 0..10 {
                    let x = node(file, f, 1);
                    r.add_nodes.insert(x.id, x);
                }
            }
        } else {
            for k in 0..5 {
                let (file, f) = ((i * 7 + k) % 200, k);
                let x = node(file, f, (i % 50 + 2) as u32);
                r.remove_nodes.insert(x.id);
                r.add_nodes.insert(x.id, x);
            }
        }
        let kind = if i == 0 { DeltaKind::Root } else { DeltaKind::Commit };
        let bytes = encode(&Delta {
            header: header(kind, i, parent.clone()),
            records: r,
        });
        let sha = format!("{i:040x}");
        let msg = format!("src {sha}\n");
        let mut stream = Vec::new();
        write!(
            stream,
            "commit refs/heads/main\nmark :{}\ncommitter giraph <giraph@invalid> 1700000000 +0000\ndata {}\n{msg}",
            i + 1,
            msg.len()
        )
        .unwrap();
        if i > 0 {
            writeln!(stream, "from :{i}").unwrap();
        }
        write!(stream, "M 100644 inline deltas/{sha}.jsonl\ndata {}\n", bytes.len()).unwrap();
        stream.extend_from_slice(&bytes);
        write!(stream, "\nget-mark :{}\n", i + 1).unwrap();
        stdin.write_all(&stream).unwrap();
        stdin.flush().unwrap();
        let mut id = String::new();
        stdout.read_line(&mut id).unwrap();
        parent = Some(id.trim().to_owned());
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    git(dir, home, &["rev-parse", "main"])
}

#[test]
#[ignore]
fn measure_fold_chain() {
    let h = home();
    let mut table = String::new();
    for n in [100, 1_000, 10_000] {
        let t = TempDir::new().unwrap();
        let tip = chain(t.path(), h.path(), n);
        // Each run starts with a cold cache, as a hook process does.
        let repo = GraphRepo {
            path: t.path().to_path_buf(),
            source: t.path().to_path_buf(),
            worktree: t.path().to_path_buf(),
        };
        // Untagged tip: every link is untrusted and gets its tree checked (fetch).
        // Tagged tip: a local tag reaches every link (hook).
        for trust in ["untrusted", "tagged"] {
            if trust == "tagged" {
                git(
                    t.path(),
                    h.path(),
                    &["update-ref", &format!("refs/tags/src/{:040x}", n - 1), &tip],
                );
            }
            let start = Instant::now();
            let mut cache = FoldCache::default();
            let f = fold_at(&repo, &mut cache, &tip).unwrap();
            let ms = start.elapsed().as_secs_f64() * 1e3;
            assert_eq!(f.graph.nodes.len(), 2000);
            writeln!(table, "fold chain {n:>6} commits, {trust:>9}: {ms:>9.1} ms").unwrap();
        }
    }
    println!("{table}");
}

#[test]
#[ignore]
fn measure_post_commit_50_files() {
    let h = home();
    let t = TempDir::new().unwrap();
    let src = t.path().join("src");
    fs::create_dir(&src).unwrap();
    git(&src, h.path(), &["init", "-q", "-b", "main"]);
    let body = |file: usize, v: usize| {
        let mut s = format!("import os\nfrom pkg import m{}\n\n", (file + 1) % 500);
        for f in 0..10 {
            write!(
                s,
                "def f{f}(a, b):\n    x = a + b + {v}\n    os.path.join(a)\n    return f{}(x, b)\n\n",
                (f + 1) % 10
            )
            .unwrap();
        }
        s.push_str("class K:\n    def m(self):\n        return f0(1, 2)\n");
        s
    };
    for file in 0..500 {
        let p = src.join(format!("pkg/d{}/m{file}.py", file % 20));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body(file, 0)).unwrap();
    }
    git(&src, h.path(), &["add", "-A"]);
    git(&src, h.path(), &["commit", "-q", "-m", "base"]);
    let bin = env!("CARGO_BIN_EXE_giraph");
    let start = Instant::now();
    assert!(cmd(bin, &src, h.path()).arg("init").output().unwrap().status.success());
    let init_ms = start.elapsed().as_secs_f64() * 1e3;
    for file in 0..50 {
        fs::write(src.join(format!("pkg/d{}/m{file}.py", file % 20)), body(file, 1)).unwrap();
    }
    git(&src, h.path(), &["add", "-A"]);
    let nohooks = t.path().join("nohooks");
    fs::create_dir(&nohooks).unwrap();
    git(
        &src,
        h.path(),
        &[
            "-c",
            &format!("core.hooksPath={}", nohooks.display()),
            "commit",
            "-q",
            "-m",
            "fifty",
        ],
    );
    let start = Instant::now();
    let out = cmd(bin, &src, h.path()).args(["hook", "post-commit"]).output().unwrap();
    let ms = start.elapsed().as_secs_f64() * 1e3;
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let head = git(&src, h.path(), &["rev-parse", "HEAD"]);
    git(
        &t.path().join("src-graph"),
        h.path(),
        &["rev-parse", "--verify", &format!("refs/tags/src/{head}")],
    );
    println!("init (root delta, 500 files): {init_ms:.1} ms\npost-commit, 50 of 500 files changed: {ms:.1} ms");
}
