//! Slice 2 acceptance: `giraph index` on Python fixture repositories
//! (AC-1, AC-2, tree domain D15, key merge D2).
#![cfg(unix)]

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use giraph::graph::{build, codec};
use giraph::repo::tree::GitTree;
use giraph::repo::{git, resolve_commit};

/// Fresh empty directory under the cargo test tmpdir.
fn tmp(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("index").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(dir: &Path, args: &[&OsStr]) -> String {
    let out = git(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn sh(dir: &Path, args: &[&str]) -> String {
    let a: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run(dir, &a)
}

/// A repository holding `files`, committed with a fixed date.
fn repo(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = tmp(name);
    sh(&d, &["init", "-q", "-b", "main"]);
    for (p, body) in files {
        let f = d.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, body).unwrap();
    }
    sh(&d, &["add", "-A"]);
    commit(&d);
    d
}

fn commit(d: &Path) {
    let out = git(d)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(["commit", "-q", "-m", "c"])
        .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn index(dir: &Path) -> Vec<u8> {
    let sha = resolve_commit(dir, "HEAD").unwrap();
    let tree = GitTree::open(dir, &sha).unwrap();
    codec::encode(&build::root_delta(&tree, &sha).unwrap())
}

fn lines(bytes: &[u8]) -> Vec<serde_json::Value> {
    bytes
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).unwrap())
        .collect()
}

fn kinds(bytes: &[u8], op: &str) -> BTreeSet<String> {
    lines(bytes)
        .iter()
        .filter(|v| v["op"] == op)
        .map(|v| v["kind"].as_str().unwrap().to_owned())
        .collect()
}

/// `(edge kind, target)` pairs: the target node's qn, or `name:<to_name>`.
fn targets(bytes: &[u8]) -> BTreeSet<(String, String)> {
    let ls = lines(bytes);
    let qn: std::collections::BTreeMap<&str, &str> = ls
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| (v["id"].as_str().unwrap(), v["qn"].as_str().unwrap()))
        .collect();
    ls.iter()
        .filter(|v| v["op"] == "add_edge")
        .map(|v| {
            let to = match v["to"].as_str() {
                Some(id) => qn.get(id).copied().unwrap_or("?").to_owned(),
                None => format!("name:{}", v["to_name"].as_str().unwrap()),
            };
            (v["kind"].as_str().unwrap().to_owned(), to)
        })
        .collect()
}

fn node_files(bytes: &[u8]) -> BTreeSet<String> {
    lines(bytes)
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| v["file"].as_str().unwrap().to_owned())
        .collect()
}

const PKG: &[(&str, &str)] = &[
    ("pkg/__init__.py", ""),
    ("pkg/base.py", "class Base:\n    pass\n"),
    (
        "pkg/mod.py",
        "from pkg.base import Base\nimport os\n\nLIMIT = 3\n\nclass C(Base):\n    def m(self):\n        return helper()\n\ndef helper():\n    return unknown(os.sep)\n",
    ),
];

#[test]
fn ac1_python_kinds_and_edges() {
    let d = repo("ac1", PKG);
    let out = index(&d);
    let header = &lines(&out)[0];
    assert_eq!(header["kind"], "root");
    assert_eq!(header["source_sha"], resolve_commit(&d, "HEAD").unwrap());
    let nodes = kinds(&out, "add_node");
    for k in ["File", "Folder", "Module", "Class", "Function", "Method", "Variable"] {
        assert!(nodes.contains(k), "missing node kind {k}: {nodes:?}");
    }
    let edges = kinds(&out, "add_edge");
    for k in ["DEFINES", "CONTAINS", "IMPORTS", "INHERITS", "USAGE", "CALLS"] {
        assert!(edges.contains(k), "missing edge kind {k}: {edges:?}");
    }
    // Resolver (slice 5): proven targets are nodes, the rest keep the name.
    let t = targets(&out);
    assert!(t.contains(&("INHERITS".into(), "pkg.base.Base".into())), "{t:?}");
    assert!(t.contains(&("IMPORTS".into(), "pkg.base".into())), "{t:?}");
    assert!(t.contains(&("IMPORTS".into(), "name:os".into())), "{t:?}");
    assert!(t.contains(&("CALLS".into(), "pkg.mod.helper".into())), "{t:?}");
    assert!(t.contains(&("USAGE".into(), "name:unknown".into())), "{t:?}");
    let qns: BTreeSet<String> = lines(&out)
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| v["qn"].as_str().unwrap().to_owned())
        .collect();
    for qn in [
        "pkg",
        "pkg.mod",
        "pkg.mod.C",
        "pkg.mod.C.m",
        "pkg.mod.helper",
        "pkg.mod.LIMIT",
        "pkg.mod.py.__file__",
    ] {
        assert!(qns.contains(qn), "missing qn {qn}: {qns:?}");
    }
    // The CLI writes the same bytes to stdout and to -o.
    let exe = env!("CARGO_BIN_EXE_giraph");
    let stdout = Command::new(exe).arg("index").arg(&d).output().unwrap();
    assert!(stdout.status.success());
    assert_eq!(stdout.stdout, out);
    let f = d.join("../ac1.jsonl");
    assert!(
        Command::new(exe)
            .arg("index")
            .arg(&d)
            .arg("-o")
            .arg(&f)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(std::fs::read(f).unwrap(), out);
}

#[test]
fn ac2_two_runs_and_two_clones_equal_bytes() {
    let d = repo("ac2", PKG);
    let a = index(&d);
    assert_eq!(a, index(&d));
    let clone = tmp("ac2-other-name");
    let out = git(&clone)
        .args(["clone", "-q"])
        .arg(&d)
        .arg(clone.join("elsewhere"))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(a, index(&clone.join("elsewhere")));
}

#[test]
fn conditional_redefinition_is_one_node() {
    let src = "import sys\nif sys.argv:\n    def f():\n        return 1\nelse:\n    def f():\n        return 2\n";
    let d = repo("redef", &[("a.py", src)]);
    let out = index(&d);
    let fs: Vec<serde_json::Value> = lines(&out)
        .into_iter()
        .filter(|v| v["op"] == "add_node" && v["qn"] == "a.f")
        .collect();
    assert_eq!(fs.len(), 1, "{fs:?}");
    assert_eq!(fs[0]["span"], serde_json::json!([3, 7]));
    assert_eq!(out, index(&d));
}

#[test]
fn symlink_is_skipped() {
    let d = repo("symlink", &[("a.py", "def f():\n    pass\n")]);
    std::os::unix::fs::symlink("a.py", d.join("l.py")).unwrap();
    sh(&d, &["add", "l.py"]);
    commit(&d);
    let files = node_files(&index(&d));
    assert!(files.contains("a.py"));
    assert!(!files.contains("l.py"), "{files:?}");
}

#[test]
fn gitlink_is_skipped() {
    let d = repo("gitlink", &[("a.py", "X = 1\n")]);
    let head = resolve_commit(&d, "HEAD").unwrap();
    sh(
        &d,
        &["update-index", "--add", "--cacheinfo", &format!("160000,{head},sub.py")],
    );
    commit(&d);
    let files = node_files(&index(&d));
    assert!(files.contains("a.py"));
    assert!(!files.contains("sub.py"), "{files:?}");
}

#[test]
fn non_utf8_path_is_skipped() {
    let d = repo("nonutf8", &[("a.py", "X = 1\n")]);
    let blob = sh(&d, &["hash-object", "-w", "a.py"]);
    let path = b"bad\xff.py".to_vec();
    let info = [b"100644,".as_slice(), blob.as_bytes(), b",", &path].concat();
    run(
        &d,
        &[
            OsStr::new("update-index"),
            OsStr::new("--add"),
            OsStr::new("--cacheinfo"),
            OsStr::from_bytes(&info),
        ],
    );
    commit(&d);
    let listed = git(&d)
        .args(["ls-tree", "-r", "--name-only", "-z", "HEAD"])
        .output()
        .unwrap();
    assert!(
        listed.stdout.windows(path.len()).any(|w| w == path),
        "fixture lacks the non-UTF-8 path"
    );
    let files = node_files(&index(&d));
    assert_eq!(files, BTreeSet::from(["a.py".to_owned()]));
}

#[test]
fn oversized_file_is_file_node_only() {
    let big = format!("X = 1\n{}", "#\n".repeat(build::MAX_FILE_BYTES));
    let d = repo("big", &[("big.py", &big)]);
    let out = index(&d);
    let nodes: Vec<serde_json::Value> = lines(&out).into_iter().filter(|v| v["op"] == "add_node").collect();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0]["label"], "skipped:size");
}

const TS: &[(&str, &str)] = &[
    ("src/shape.ts", "export class Base {}\n"),
    (
        "src/circle.ts",
        "import { Base } from './shape';\n\nexport const PI = 3;\n\ninterface Shape {\n  area(): number;\n}\n\nexport class Circle extends Base implements Shape {\n  area(): number {\n    return helper(PI);\n  }\n}\n\nexport function helper(x: number): number {\n  return unknown(x);\n}\n",
    ),
];

#[test]
fn ac1_typescript_kinds_and_edges() {
    let d = repo("ac1-ts", TS);
    let out = index(&d);
    let nodes = kinds(&out, "add_node");
    for k in ["File", "Folder", "Module", "Class", "Function", "Method", "Variable"] {
        assert!(nodes.contains(k), "missing node kind {k}: {nodes:?}");
    }
    let edges = kinds(&out, "add_edge");
    for k in [
        "DEFINES",
        "CONTAINS",
        "IMPORTS",
        "INHERITS",
        "IMPLEMENTS",
        "USAGE",
        "CALLS",
    ] {
        assert!(edges.contains(k), "missing edge kind {k}: {edges:?}");
    }
    // Base typing by the resolved label (slice 5): Interface → IMPLEMENTS.
    let t = targets(&out);
    for want in [
        ("INHERITS", "src.shape.Base"),
        ("IMPLEMENTS", "src.circle.Shape"),
        ("IMPORTS", "src.shape"),
        ("CALLS", "src.circle.helper"),
        ("USAGE", "name:unknown"),
    ] {
        assert!(t.contains(&(want.0.into(), want.1.into())), "{want:?} not in {t:?}");
    }
    let qns: BTreeSet<String> = lines(&out)
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| v["qn"].as_str().unwrap().to_owned())
        .collect();
    for qn in [
        "src",
        "src.circle",
        "src.circle.Shape",
        "src.circle.Circle",
        "src.circle.Circle.area",
        "src.circle.helper",
        "src.circle.PI",
        "src.circle.ts.__file__",
    ] {
        assert!(qns.contains(qn), "missing qn {qn}: {qns:?}");
    }
}

#[test]
fn ac2_typescript_two_runs_and_two_clones_equal_bytes() {
    let d = repo("ac2-ts", TS);
    let a = index(&d);
    assert_eq!(a, index(&d));
    let clone = tmp("ac2-ts-other-name");
    let out = git(&clone)
        .args(["clone", "-q"])
        .arg(&d)
        .arg(clone.join("elsewhere"))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(a, index(&clone.join("elsewhere")));
}

#[test]
fn tsx_file_is_indexed_with_component_usage() {
    let src = "import { Button } from './b';\n\nexport function App() {\n  return <div><Button label=\"a & b\" /></div>;\n}\n";
    let d = repo("tsx", &[("src/App.tsx", src)]);
    let out = index(&d);
    let qns: BTreeSet<String> = lines(&out)
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| v["qn"].as_str().unwrap().to_owned())
        .collect();
    assert!(qns.contains("src.App.App"), "{qns:?}");
    let app = lines(&out)
        .into_iter()
        .find(|v| v["op"] == "add_node" && v["qn"] == "src.App.App")
        .unwrap();
    assert!(
        lines(&out).iter().any(|v| v["op"] == "add_edge"
            && v["kind"] == "USAGE"
            && v["from"] == app["id"]
            && v["to_name"] == "Button")
    );
    assert_eq!(out, index(&d));
}

#[test]
fn interface_and_class_merge_is_one_node() {
    let src = "interface Foo {\n  a: number;\n}\n\nclass Foo {\n  b = 1;\n}\n";
    let d = repo("merge-ts", &[("a.ts", src)]);
    let out = index(&d);
    let foos: Vec<serde_json::Value> = lines(&out)
        .into_iter()
        .filter(|v| v["op"] == "add_node" && v["qn"] == "a.Foo")
        .collect();
    assert_eq!(foos.len(), 1, "{foos:?}");
    assert_eq!(foos[0]["kind"], "Class");
    assert_eq!(foos[0]["span"], serde_json::json!([1, 7]));
    assert_eq!(out, index(&d));
}

/// `(kind, from qn, to)` of every `add_edge`; `to` as in [`targets`].
fn edges_from_qn(bytes: &[u8]) -> BTreeSet<(String, String, String)> {
    let ls = lines(bytes);
    let qn: std::collections::BTreeMap<&str, &str> = ls
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| (v["id"].as_str().unwrap(), v["qn"].as_str().unwrap()))
        .collect();
    ls.iter()
        .filter(|v| v["op"] == "add_edge")
        .map(|v| {
            let from = qn.get(v["from"].as_str().unwrap()).copied().unwrap_or("?").to_owned();
            let to = match v["to"].as_str() {
                Some(id) => qn.get(id).copied().unwrap_or("?").to_owned(),
                None => format!("name:{}", v["to_name"].as_str().unwrap()),
            };
            (v["kind"].as_str().unwrap().to_owned(), from, to)
        })
        .collect()
}

/// Rust path calls and trait impls (`rust-qualified-calls-and-impls`).
const RS: &[(&str, &str)] = &[
    (
        "src/store.rs",
        "pub trait Store {\n    fn get(&self) -> u8;\n}\n\npub struct MemStore;\n\nimpl MemStore {\n    pub fn new() -> MemStore { MemStore }\n}\n\nimpl Store for MemStore {\n    fn get(&self) -> u8 { 1 }\n}\n\npub fn open() -> MemStore { MemStore::new() }\n",
    ),
    (
        "src/sqlite.rs",
        "use crate::store::Store;\n\npub struct SqliteStore;\n\nimpl Store for SqliteStore {\n    fn get(&self) -> u8 { 2 }\n}\n\npub struct Buffer<T>(Vec<T>);\n\nimpl<T> From<Vec<T>> for Buffer<T> {\n    fn from(v: Vec<T>) -> Buffer<T> { Buffer(v) }\n}\n\nimpl Store for crate::other::Foreign {\n    fn get(&self) -> u8 { 3 }\n}\n",
    ),
    (
        "src/hook.rs",
        "use crate::store;\n\npub fn run() -> usize {\n    let s = store::open();\n    let mut v = Vec::<u8>::new();\n    v.push(s.get());\n    let m = core::cmp::max::<usize>(v.len(), 1);\n    let r = usize::from_str_radix(\"1\", 10);\n    m + r.unwrap_or(0) + crate::sqlite::SqliteStore::get(&crate::sqlite::SqliteStore) as usize\n}\n",
    ),
];

#[test]
fn rust_path_calls_and_trait_impls() {
    let d = repo("rust-impls", RS);
    let out = index(&d);
    let e = edges_from_qn(&out);
    for want in [
        ("IMPLEMENTS", "src.store.MemStore", "name:Store"),
        ("IMPLEMENTS", "src.sqlite.SqliteStore", "name:Store"),
        ("IMPLEMENTS", "src.sqlite.Buffer", "name:From"),
        ("USAGE", "src.hook.run", "name:open"),
        ("USAGE", "src.hook.run", "name:new"),
        ("USAGE", "src.hook.run", "name:max"),
        ("USAGE", "src.hook.run", "name:from_str_radix"),
        ("USAGE", "src.hook.run", "name:get"),
        ("USAGE", "src.store.open", "name:new"),
        ("DEFINES", "src.store.MemStore", "src.store.MemStore.new"),
    ] {
        let w = (want.0.to_owned(), want.1.to_owned(), want.2.to_owned());
        assert!(e.contains(&w), "{want:?} not in {e:?}");
    }
    // The inherent impl and the impl for a type of another file add nothing.
    let implements: Vec<_> = e.iter().filter(|(k, _, _)| k == "IMPLEMENTS").collect();
    assert_eq!(implements.len(), 3, "{implements:?}");
    // No USAGE edge of `run` keeps the path text.
    assert!(
        !e.iter()
            .any(|(k, from, to)| k == "USAGE" && from == "src.hook.run" && to.contains("::")),
        "{e:?}"
    );
}

/// `declared-implements-edges`: a Java, a C#, and a TypeScript class with a
/// superclass and declared implementations.
const DECLARED: &[(&str, &str)] = &[
    ("src/Mem.java", "class Mem extends Base implements Store, Runnable {}\n"),
    ("src/Pt.cs", "class Mem : Base, IStore {}\nstruct Pt : IStore {}\n"),
    (
        "src/mem.ts",
        "import { Remote } from 'remote';\n\
         class Base {}\n\
         interface Store {}\n\
         type Shape = { x: number };\n\
         class Mem extends Base implements Store, Shape, Remote, Iterable<number> {}\n",
    ),
    (
        "src/rmem.rb",
        "class Mem < ActiveRecord::Base\n  include ActiveSupport::Concern\n  extend Util\nend\n",
    ),
    (
        "src/smem.scala",
        "trait T extends Base with Store\nclass Mem extends Base with Store\n",
    ),
];

#[test]
fn declared_implementations_are_implements_edges() {
    let d = repo("declared-impls", DECLARED);
    let out = index(&d);
    let e = edges_from_qn(&out);
    let base_edges = |from: &str| -> Vec<(String, String)> {
        e.iter()
            .filter(|(k, f, _)| f == from && (k == "INHERITS" || k == "IMPLEMENTS"))
            .map(|(k, _, t)| (k.clone(), t.clone()))
            .collect()
    };
    let pairs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
        let mut v: Vec<_> = v.iter().map(|(k, t)| (k.to_string(), t.to_string())).collect();
        v.sort();
        v
    };
    // Java: the superclass is INHERITS by name, each interface IMPLEMENTS by name.
    assert_eq!(
        base_edges("src.Mem"),
        pairs(&[
            ("IMPLEMENTS", "name:Runnable"),
            ("IMPLEMENTS", "name:Store"),
            ("INHERITS", "name:Base")
        ])
    );
    // C#: a class's first base is INHERITS; a struct's bases are IMPLEMENTS.
    assert_eq!(
        base_edges("src.Pt.Mem"),
        pairs(&[("IMPLEMENTS", "name:IStore"), ("INHERITS", "name:Base")])
    );
    assert_eq!(base_edges("src.Pt.Pt"), pairs(&[("IMPLEMENTS", "name:IStore")]));
    // TypeScript: one edge per base. A proven interface and a proven type
    // alias are IMPLEMENTS to the node; an import of no project file and a
    // global are IMPLEMENTS by name; the proven superclass stays INHERITS.
    assert_eq!(
        base_edges("src.mem.Mem"),
        pairs(&[
            ("IMPLEMENTS", "name:Iterable"),
            ("IMPLEMENTS", "name:Remote"),
            ("IMPLEMENTS", "src.mem.Shape"),
            ("IMPLEMENTS", "src.mem.Store"),
            ("INHERITS", "src.mem.Base"),
        ])
    );
    // Ruby: the superclass is cut to its last segment; an `include` is
    // IMPLEMENTS by name through the `Impl` loop; an `extend` gives nothing.
    // Scala: the trait keeps INHERITS for every parent; the class mixes in.
    assert_eq!(
        base_edges("src.rmem.Mem"),
        pairs(&[("IMPLEMENTS", "name:Concern"), ("INHERITS", "name:Base")])
    );
    assert!(
        !e.iter().any(|(_, f, t)| f == "src.rmem.Mem" && t == "name:Util"),
        "{e:?}"
    );
    assert_eq!(
        base_edges("src.smem.T"),
        pairs(&[("INHERITS", "name:Base"), ("INHERITS", "name:Store")])
    );
    assert_eq!(
        base_edges("src.smem.Mem"),
        pairs(&[("IMPLEMENTS", "name:Store"), ("INHERITS", "name:Base")])
    );
}

/// `signature-type-edges` D5: a Rust method returning `Result<Self>`, a free
/// function with a path parameter, and a field give `TYPE_REF` by name.
const TYPES: &[(&str, &str)] = &[
    (
        "src/repo.rs",
        "use std::path::Path;\n\npub struct GraphRepo { root: Path }\n\nimpl GraphRepo {\n    pub fn open(p: &Path) -> Result<Self, Error> { todo!() }\n}\n",
    ),
    (
        "src/run.rs",
        "pub fn run(r: &crate::repo::GraphRepo, n: u32) -> Option<Vec<Out>> { todo!() }\n\npub struct Holder { repo: GraphRepo }\n",
    ),
    ("src/a.js", "function f(a) { return a; }\n"),
];

/// One def with a typed signature and a method chain in its body.
const CHAIN: &[(&str, &str)] = &[(
    "src/mix.rs",
    "pub fn first(p: &Path) -> Option<Name> { Path::new(p).parent().unwrap().to_owned() }\n",
)];

/// `signature-type-edges` with `rust-method-chain-callees`: the signature gives TYPE_REF by type name,
/// and the chained body gives USAGE by method name, with no source text in any edge name.
#[test]
fn signature_types_and_method_chains_give_separate_edges() {
    let d = repo("type-refs-chain", CHAIN);
    let out = index(&d);
    let e = edges_from_qn(&out);
    let from_first: BTreeSet<(String, String)> = e
        .iter()
        .filter(|(_, f, _)| f == "src.mix.first")
        .map(|(k, _, t)| (k.clone(), t.clone()))
        .collect();
    let of_kind = |k: &str| -> BTreeSet<String> {
        from_first
            .iter()
            .filter(|(kk, _)| kk == k)
            .map(|(_, t)| t.clone())
            .collect()
    };
    let names = |v: &[&str]| -> BTreeSet<String> { v.iter().map(|s| s.to_string()).collect() };
    assert_eq!(
        of_kind("TYPE_REF"),
        names(&["name:Path", "name:Name"]),
        "{from_first:?}"
    );
    for method in ["name:parent", "name:unwrap", "name:to_owned"] {
        assert!(
            from_first.iter().any(|(k, t)| k != "TYPE_REF" && t == method),
            "no edge to {method}: {from_first:?}"
        );
    }
    assert!(
        from_first.iter().all(|(_, t)| !t.contains(['(', ')', '.'])),
        "source text in an edge name: {from_first:?}"
    );
    assert_eq!(out, index(&d));
}

#[test]
fn signature_types_are_type_ref_edges() {
    let d = repo("type-refs", TYPES);
    let out = index(&d);
    let e = edges_from_qn(&out);
    let type_refs: BTreeSet<(String, String)> = e
        .iter()
        .filter(|(k, _, _)| k == "TYPE_REF")
        .map(|(_, f, t)| (f.clone(), t.clone()))
        .collect();
    let want: BTreeSet<(String, String)> = [
        ("src.repo.GraphRepo.open", "name:Path"),
        ("src.repo.GraphRepo.open", "name:Error"),
        ("src.repo.GraphRepo.open", "name:GraphRepo"),
        ("src.repo.GraphRepo.root", "name:Path"),
        ("src.run.run", "name:GraphRepo"),
        ("src.run.run", "name:Out"),
        ("src.run.Holder.repo", "name:GraphRepo"),
    ]
    .iter()
    .map(|(f, t)| (f.to_string(), t.to_string()))
    .collect();
    assert_eq!(type_refs, want);
    // Determinism: a second run gives the same bytes.
    assert_eq!(out, index(&d));
}

/// `(edge kind, from file:qn, to file:qn | name:<to_name>)` of the edges of
/// `kind`.
fn edges_of(bytes: &[u8], kind: &str) -> BTreeSet<(String, String)> {
    let ls = lines(bytes);
    let at: std::collections::BTreeMap<&str, String> = ls
        .iter()
        .filter(|v| v["op"] == "add_node")
        .map(|v| {
            let (f, q) = (v["file"].as_str().unwrap(), v["qn"].as_str().unwrap());
            (v["id"].as_str().unwrap(), format!("{f}:{q}"))
        })
        .collect();
    ls.iter()
        .filter(|v| v["op"] == "add_edge" && v["kind"] == kind)
        .map(|v| {
            let from = at.get(v["from"].as_str().unwrap()).cloned().unwrap_or_default();
            let to = match v["to"].as_str() {
                Some(id) => at.get(id).cloned().unwrap_or_default(),
                None => format!("name:{}", v["to_name"].as_str().unwrap()),
            };
            (from, to)
        })
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> BTreeSet<(String, String)> {
    v.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

/// `add-schema-and-package-nodes`: the workspace scenario, the workspace
/// root, and the Package node fields.
#[test]
fn cargo_workspace_packages() {
    let d = repo(
        "cargo-workspace",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"app\", \"core\", \"cli\"]\n"),
            (
                "app/Cargo.toml",
                "[package]\nname = \"app\"\n\n[dependencies]\ncore = { path = \"../core\" }\nserde = \"1\"\n",
            ),
            ("core/Cargo.toml", "[package]\nname = \"core\"\n"),
            (
                "cli/Cargo.toml",
                "[package]\nname = \"cli\"\n[dependencies]\ncore = { path = \"../core\" }\n",
            ),
        ],
    );
    let bytes = index(&d);
    assert_eq!(
        edges_of(&bytes, "DEPENDS_ON"),
        pairs(&[
            ("app/Cargo.toml:app", "core/Cargo.toml:core"),
            ("app/Cargo.toml:app", "name:serde"),
            ("cli/Cargo.toml:cli", "core/Cargo.toml:core"),
        ])
    );
    let ls = lines(&bytes);
    let pkgs: Vec<&serde_json::Value> = ls.iter().filter(|v| v["kind"] == "Package").collect();
    assert_eq!(pkgs.len(), 3, "no Package node for the workspace root");
    let core = pkgs.iter().find(|v| v["qn"] == "core").unwrap();
    assert_eq!(
        (core["name"].as_str(), core["label"].as_str()),
        (Some("core"), Some("cargo"))
    );
    // The span of the Package node is the module span of its file.
    let module = ls
        .iter()
        .find(|v| v["kind"] == "Module" && v["file"] == "core/Cargo.toml")
        .unwrap();
    assert_eq!(core["span"], module["span"]);
    // The Module node of the manifest DEFINES the Package node.
    let defines = edges_of(&bytes, "DEFINES");
    assert!(
        defines
            .iter()
            .any(|(f, t)| f.starts_with("core/Cargo.toml:") && t == "core/Cargo.toml:core"),
        "{defines:?}"
    );
    assert_eq!(bytes, index(&d), "byte-deterministic");
}

/// Two packages with one name, a self-named dependency beside a second
/// package of that name, a Maven sibling module, and two Python spellings.
#[test]
fn package_targets_need_one_candidate() {
    let d = repo(
        "package-targets",
        &[
            ("f1/package.json", r#"{"name": "fixture"}"#),
            ("f2/package.json", r#"{"name": "fixture"}"#),
            (
                "use/package.json",
                r#"{"name": "user", "dependencies": {"fixture": "1"}}"#,
            ),
            ("a/package.json", r#"{"name": "core", "dependencies": {"core": "1"}}"#),
            ("b/package.json", r#"{"name": "core"}"#),
            (
                "solo/package.json",
                r#"{"name": "solo", "dependencies": {"solo": "1"}}"#,
            ),
            (
                "m/app/pom.xml",
                "<project><parent><groupId>com.acme</groupId></parent><artifactId>app</artifactId><dependencies><dependency><groupId>${project.groupId}</groupId><artifactId>core</artifactId></dependency></dependencies></project>\n",
            ),
            (
                "m/core/pom.xml",
                "<project><groupId>com.acme</groupId><artifactId>core</artifactId></project>\n",
            ),
            (
                "py/pyproject.toml",
                "[project]\nname = \"svc\"\ndependencies = [\"Foo_Bar\", \"foo-bar\", \"core\"]\n",
            ),
        ],
    );
    let e = edges_of(&index(&d), "DEPENDS_ON");
    assert_eq!(
        e,
        pairs(&[
            ("use/package.json:user", "name:fixture"),
            ("a/package.json:core", "name:core"),
            ("solo/package.json:solo", "name:solo"),
            ("m/app/pom.xml:com.acme:app", "m/core/pom.xml:com.acme:core"),
            // Another ecosystem: the Python `core` is no npm `core`.
            ("py/pyproject.toml:svc", "name:Foo_Bar"),
            ("py/pyproject.toml:svc", "name:core"),
        ])
    );
}

/// `add-schema-and-package-nodes` D3: Table and View nodes, foreign keys, and
/// the usage of a view (SQL is opt-in: `all-languages`).
#[test]
fn sql_schema_nodes() {
    if !gg_extract::is_indexable("a.sql") {
        return;
    }
    let d = repo(
        "sql-schema",
        &[
            (
                "schema.sql",
                "CREATE TABLE customers (id int);\nCREATE TABLE orders (id int, customer_id int REFERENCES customers(id), FOREIGN KEY (id) REFERENCES app.audit(id));\nCREATE VIEW open_orders AS SELECT * FROM orders;\n",
            ),
            (
                "two.sql",
                "CREATE TABLE app.customers (id int);\nCREATE TABLE billing.customers (id int);\nCREATE TABLE orders (c int REFERENCES app.customers(id));\n",
            ),
        ],
    );
    let bytes = index(&d);
    assert_eq!(
        edges_of(&bytes, "REFERENCES"),
        pairs(&[
            ("schema.sql:schema.orders", "schema.sql:schema.customers"),
            ("schema.sql:schema.orders", "name:audit"),
            ("two.sql:two.orders", "name:customers"),
        ])
    );
    assert!(
        edges_of(&bytes, "USAGE").contains(&("schema.sql:schema.open_orders".to_owned(), "name:orders".to_owned()))
    );
    let k = kinds(&bytes, "add_node");
    assert!(k.contains("Table") && k.contains("View"), "{k:?}");
}

/// `add-rationale-and-section-nodes` spec "Nested headings" and "Repeated
/// heading": Section nodes with the heading path, CONTAINS to a
/// sub-section, DEFINES from the Module to a top-level section.
#[test]
fn rationale_nested_headings() {
    let d = repo(
        "md-sections",
        &[(
            "README.md",
            "## Install\n\n### With uv\n\nrun\n\n# Tool\n\n## Usage\n\na\n\n## Usage\n\nb\n",
        )],
    );
    let bytes = index(&d);
    assert!(kinds(&bytes, "add_node").contains("Section"));
    assert_eq!(
        edges_of(&bytes, "CONTAINS")
            .into_iter()
            .filter(|(f, _)| !f.ends_with("__file__"))
            .collect::<BTreeSet<_>>(),
        pairs(&[
            ("README.md:README.Install", "README.md:README.Install.With-uv"),
            ("README.md:README.Tool", "README.md:README.Tool.Usage"),
        ])
    );
    let usages = lines(&bytes)
        .iter()
        .filter(|v| v["op"] == "add_node" && v["kind"] == "Section" && v["name"] == "Usage")
        .count();
    assert_eq!(usages, 2);
    let contains = lines(&bytes)
        .iter()
        .filter(|v| v["op"] == "add_edge" && v["kind"] == "CONTAINS")
        .count();
    // File→Module, Install→With uv, Tool→Usage twice.
    assert_eq!(contains, 4);
    let defines = edges_of(&bytes, "DEFINES");
    assert!(defines.contains(&("README.md:README".into(), "README.md:README.Install".into())));
    assert!(defines.contains(&("README.md:README".into(), "README.md:README.Tool".into())));
}

/// `add-rationale-and-section-nodes` spec "Safety comment" and "Comment
/// above a function": Note nodes, DEFINES from the Module, ANNOTATES to the
/// target def; no comment text in the delta.
#[test]
fn rationale_notes_annotate_definitions() {
    let d = repo(
        "notes",
        &[
            (
                "a.rs",
                "fn read_raw(p: *const u8) -> u8 {\n    // SAFETY: the buffer outlives the call\n    unsafe { *p }\n}\n",
            ),
            ("b.py", "# WHY: retries hide flaky disks\ndef fetch():\n    pass\n"),
        ],
    );
    let bytes = index(&d);
    assert_eq!(
        edges_of(&bytes, "ANNOTATES"),
        pairs(&[
            ("a.rs:a.read_raw.SAFETY", "a.rs:a.read_raw"),
            ("b.py:b.fetch.WHY", "b.py:b.fetch"),
        ])
    );
    let defines = edges_of(&bytes, "DEFINES");
    assert!(defines.contains(&("a.rs:a".into(), "a.rs:a.read_raw.SAFETY".into())));
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("outlives") && !text.contains("flaky"));
}
