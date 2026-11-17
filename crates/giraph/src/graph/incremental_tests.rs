//! Slice 8 engine tests: incremental delta vs full build over an in-memory
//! tree (AC-5 property), the fingerprint rule, and lineage on a rename.
//! Slice 5 resolver tests (AC-15, dep rule with absent probes, tsconfig).

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use proptest::prelude::*;

use super::affected::{Changes, incremental};
use super::build::{Blob, TreeView, build, fingerprint, root_delta};
use super::codec::{decode, encode};
use super::fold::{Folded, apply, fold};
use super::model::{Delta, DeltaKind, Dep, Edge, EdgeKind, Graph, Header, NodeId, Target};

struct MemTree(BTreeMap<String, Vec<u8>>);

impl TreeView for MemTree {
    fn files(&self) -> io::Result<Vec<String>> {
        Ok(self.0.keys().filter(|p| gg_extract::is_indexable(p)).cloned().collect())
    }
    fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
        Ok(self.0.get(path).cloned().map(Blob::of))
    }
}

const PATHS: &[&str] = &[
    "a.py",
    "b.py",
    "pkg/c.py",
    "pkg/sub/d.py",
    "x/y/z.py",
    "README.md",
    "pkg/e.ts",
];
const BODIES: &[&str] = &[
    "from b import f\nfrom pkg.c import C\nclass D(C):\n    pass\ndef k():\n    f()\n",
    "from .c import *\n__all__ = ['C']\n",
    "def f():\n    return 1\n",
    "def f():\n    return 2\n\ndef g(x):\n    f()\n",
    "import os\nclass C(Base):\n    def m(self):\n        g(1)\n",
    "from pkg import c\n\nx = 1\ndef h():\n    c.run()\n",
    "",
    "def broken(:\n",
];

#[derive(Clone, Debug)]
enum Op {
    Write(usize, usize),
    Delete(usize),
    Rename(usize, usize),
    /// Writes `.giraphignore` from `IGNORES`.
    Ignore(usize),
}

/// `.giraphignore` bodies that move `PATHS` in and out of the domain.
const IGNORES: &[&str] = &["", "pkg/", "pkg/*\n!pkg/c.py", "x/", "*.ts"];

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => op_in(PATHS.len(), BODIES.len()),
        1 => (0..IGNORES.len()).prop_map(Op::Ignore),
    ]
}

/// An operation over `paths` paths and `bodies` bodies.
fn op_in(paths: usize, bodies: usize) -> impl Strategy<Value = Op> {
    prop_oneof![
        (0..paths, 0..bodies).prop_map(|(p, b)| Op::Write(p, b)),
        (0..paths).prop_map(Op::Delete),
        (0..paths, 0..paths).prop_map(|(a, b)| Op::Rename(a, b)),
    ]
}

/// Applies `ops`; returns the renames that survive (old absent, new present).
fn step(tree: &mut BTreeMap<String, Vec<u8>>, ops: &[Op]) -> BTreeMap<String, String> {
    step_in(tree, ops, PATHS, BODIES)
}

/// `step` over another set of paths and bodies.
fn step_in(
    tree: &mut BTreeMap<String, Vec<u8>>,
    ops: &[Op],
    paths: &[&str],
    bodies: &[&str],
) -> BTreeMap<String, String> {
    let before = tree.clone();
    let mut renames = BTreeMap::new();
    for o in ops {
        match *o {
            Op::Write(p, b) => {
                tree.insert(paths[p].into(), bodies[b].into());
            }
            Op::Delete(p) => {
                tree.remove(paths[p]);
            }
            Op::Rename(a, b) if a != b => {
                if let Some(v) = tree.remove(paths[a]) {
                    tree.insert(paths[b].into(), v);
                    renames.insert(paths[a].to_string(), paths[b].to_string());
                }
            }
            Op::Rename(..) => {}
            Op::Ignore(i) => {
                tree.insert(super::domain::EXCLUDE_FILE.into(), IGNORES[i].into());
            }
        }
    }
    renames.retain(|o, n| {
        before.contains_key(o) && !before.contains_key(n) && !tree.contains_key(o) && tree.contains_key(n)
    });
    renames
}

/// Changed paths by comparing two trees (what `git diff` reports).
fn changes(
    old: &BTreeMap<String, Vec<u8>>,
    new: &BTreeMap<String, Vec<u8>>,
    renames: BTreeMap<String, String>,
) -> Changes {
    let mut c = Changes {
        renames,
        ..Changes::default()
    };
    let all: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for p in all {
        match (old.get(p), new.get(p)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(_), Some(_)) => {
                c.changed.insert(p.clone());
            }
            _ => {
                c.changed.insert(p.clone());
                c.added_deleted.insert(p.clone());
            }
        }
    }
    c
}

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

fn commit_delta(i: usize, records: super::model::Records) -> Delta {
    let d = Delta {
        header: Header {
            kind: DeltaKind::Commit,
            source_sha: Some(sha(i)),
            base_source_sha: Some(sha(i - 1)),
            parent_graph_rev: Some(sha(i + 1000)),
            engine: super::build::engine(),
            fingerprint: fingerprint(),
        },
        records,
    };
    decode(&encode(&d)).expect("canonical")
}

fn advance(
    f: &mut Folded,
    i: usize,
    old: &BTreeMap<String, Vec<u8>>,
    new: &BTreeMap<String, Vec<u8>>,
    renames: BTreeMap<String, String>,
) {
    let tree = MemTree(new.clone());
    let r = incremental(f, fingerprint(), &changes(old, new, renames), &tree).unwrap();
    if !r.is_empty() {
        apply(f, &commit_delta(i, r)).unwrap();
    }
    assert_eq!(f.graph, build(&tree).unwrap(), "fold != index after commit {i}");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// AC-5 as a property: over random commit sequences the fold of the
    /// incremental deltas equals the full index (lineage excluded, G1).
    #[test]
    fn fold_equals_index(init in prop::collection::vec(op(), 0..6), commits in prop::collection::vec(prop::collection::vec(op(), 1..4), 1..8)) {
        let mut tree = BTreeMap::new();
        step(&mut tree, &init);
        let root = root_delta(&MemTree(tree.clone()), &sha(0)).unwrap();
        let mut f = fold([&decode(&encode(&root)).unwrap()]).unwrap();
        for (i, ops) in commits.iter().enumerate() {
            let old = tree.clone();
            let renames = step(&mut tree, ops);
            advance(&mut f, i + 1, &old, &tree, renames);
        }
    }
}

#[test]
fn fingerprint_change_rebuilds_all_with_empty_records() {
    let tree: BTreeMap<String, Vec<u8>> = [("a.py".to_string(), BODIES[1].as_bytes().to_vec())].into();
    let mut f = fold([&root_delta(&MemTree(tree.clone()), &sha(0)).unwrap()]).unwrap();
    f.fingerprint = [0xee; 16];
    // Nothing changed, but the base engine differs: all partitions rebuild,
    // and an equal tree gives no records (the header-only delta, G15).
    let r = incremental(&f, fingerprint(), &Changes::default(), &MemTree(tree)).unwrap();
    assert!(r.is_empty());
}

#[test]
fn rename_gives_one_triple_per_node() {
    let old: BTreeMap<String, Vec<u8>> = [("a.py".to_string(), BODIES[1].as_bytes().to_vec())].into();
    let new: BTreeMap<String, Vec<u8>> = [("b.py".to_string(), BODIES[1].as_bytes().to_vec())].into();
    let f = fold([&root_delta(&MemTree(old.clone()), &sha(0)).unwrap()]).unwrap();
    let renames = BTreeMap::from([("a.py".to_string(), "b.py".to_string())]);
    let r = incremental(&f, fingerprint(), &changes(&old, &new, renames), &MemTree(new)).unwrap();
    let moved = f.graph.nodes.len();
    assert_eq!(r.remove_nodes.len(), moved);
    assert_eq!(r.add_nodes.len(), moved);
    assert_eq!(r.lineage.len(), moved);
    for e in &r.lineage {
        assert_eq!(e.kind, EdgeKind::RenamedFrom);
        assert!(r.add_nodes.contains_key(&e.from));
    }
}

// ---- slice 5: resolution ----

fn tree(files: &[(&str, &str)]) -> BTreeMap<String, Vec<u8>> {
    files
        .iter()
        .map(|(p, b)| (p.to_string(), b.as_bytes().to_vec()))
        .collect()
}

/// `(kind, from qn, to)`: the target node's `file:qn`, or `name:<name>`.
fn edges(g: &Graph) -> BTreeSet<(EdgeKind, String, String)> {
    let qn = |id: &NodeId| {
        g.nodes
            .get(id)
            .map_or("?".to_string(), |n| format!("{}:{}", n.file, n.qn))
    };
    g.edges
        .iter()
        .map(|Edge { kind, from, to }| {
            let to = match to {
                Target::Node(id) => qn(id),
                Target::Name(n) => format!("name:{n}"),
            };
            (*kind, qn(from), to)
        })
        .collect()
}

fn has(g: &Graph, kind: EdgeKind, from: &str, to: &str) -> bool {
    edges(g).contains(&(kind, from.to_string(), to.to_string()))
}

fn dep(g: &Graph, file: &str, path: &str) -> bool {
    g.deps.contains(&Dep {
        file: file.into(),
        path: path.into(),
    })
}

/// Fold after a root delta of `old` and one incremental step to `new`.
fn fold_step(old: &BTreeMap<String, Vec<u8>>, new: &BTreeMap<String, Vec<u8>>) -> Folded {
    let mut f = fold([&decode(&encode(&root_delta(&MemTree(old.clone()), &sha(0)).unwrap())).unwrap()]).unwrap();
    advance(&mut f, 1, old, new, BTreeMap::new());
    f
}

#[test]
fn ac15_python_call_through_import_is_calls() {
    let t = tree(&[
        (
            "a.py",
            "from b import f\ndef main():\n    f()\n    g()\n    local()\ndef local():\n    pass\n",
        ),
        ("b.py", "def f():\n    pass\n"),
    ]);
    let g = build(&MemTree(t)).unwrap();
    assert!(has(&g, EdgeKind::Calls, "a.py:a.main", "b.py:b.f"), "{:?}", edges(&g));
    assert!(has(&g, EdgeKind::Calls, "a.py:a.main", "a.py:a.local"));
    assert!(has(&g, EdgeKind::Usage, "a.py:a.main", "name:g"));
    assert!(has(&g, EdgeKind::Imports, "a.py:a", "b.py:b"));
    assert!(dep(&g, "a.py", "b.py"));
}

#[test]
fn python_reexports_all_and_package_order() {
    let t = tree(&[
        (
            "pkg/__init__.py",
            "from .impl import *\nfrom .other import h as alias\n",
        ),
        (
            "pkg/impl.py",
            "__all__ = ['f']\ndef f():\n    pass\ndef hidden():\n    pass\n",
        ),
        ("pkg/other.py", "def h():\n    pass\n"),
        ("m/__init__.py", "def f():\n    pass\n"),
        ("m.py", "def f():\n    pass\n"),
        (
            "a.py",
            "from pkg import f, hidden, alias\nimport pkg.impl as z\nimport pkg.other\nfrom m import f as mf\ndef main():\n    f()\n    hidden()\n    alias()\n    z.f()\n    pkg.other.h()\n    mf()\n",
        ),
    ]);
    let g = build(&MemTree(t)).unwrap();
    let main = "a.py:a.main";
    assert!(
        has(&g, EdgeKind::Calls, main, "pkg/impl.py:pkg.impl.f"),
        "{:?}",
        edges(&g)
    );
    assert!(
        has(&g, EdgeKind::Usage, main, "name:hidden"),
        "__all__ limits the star import"
    );
    assert!(has(&g, EdgeKind::Calls, main, "pkg/other.py:pkg.other.h"));
    assert!(
        has(&g, EdgeKind::Calls, main, "m/__init__.py:m.f"),
        "package before module: {:?}",
        edges(&g)
    );
    assert!(!has(&g, EdgeKind::Calls, main, "m.py:m.f"));
    for d in ["pkg/__init__.py", "pkg/impl.py", "pkg/other.py", "m/__init__.py"] {
        assert!(dep(&g, "a.py", d), "{d}: {:?}", g.deps);
    }
}

#[test]
fn python_pyproject_src_root() {
    let t = tree(&[
        ("pyproject.toml", "[tool.setuptools.packages.find]\nwhere = [\"src\"]\n"),
        ("src/lib.py", "class Base:\n    pass\n"),
        ("a.py", "from lib import Base\nclass K(Base):\n    pass\n"),
    ]);
    let g = build(&MemTree(t)).unwrap();
    assert!(
        has(&g, EdgeKind::Inherits, "a.py:a.K", "src/lib.py:src.lib.Base"),
        "{:?}",
        edges(&g)
    );
    assert!(dep(&g, "a.py", "pyproject.toml"));
}

#[test]
fn ac15_typescript_named_default_namespace_and_reexports() {
    let t = tree(&[
        (
            "src/b.ts",
            "export function f() {}\nexport default function d() {}\nexport interface I {}\n",
        ),
        ("src/c.ts", "export function h() {}\n"),
        ("src/index.ts", "export * from './b';\nexport { h as k } from './c';\n"),
        (
            "src/a.ts",
            "import { f } from './b';\nimport d from './b';\nimport * as ns from './c';\nimport { k, I } from './index';\nexport class A implements I {}\nexport function main() { f(); d(); ns.h(); k(); g(); }\n",
        ),
    ]);
    let g = build(&MemTree(t)).unwrap();
    let main = "src/a.ts:src.a.main";
    for to in ["src/b.ts:src.b.f", "src/b.ts:src.b.d", "src/c.ts:src.c.h"] {
        assert!(has(&g, EdgeKind::Calls, main, to), "{to}: {:?}", edges(&g));
    }
    assert!(has(&g, EdgeKind::Usage, main, "name:g"));
    assert!(
        has(&g, EdgeKind::Implements, "src/a.ts:src.a.A", "src/b.ts:src.b.I"),
        "label from the resolved target"
    );
    assert!(dep(&g, "src/a.ts", "src/index.ts") && dep(&g, "src/a.ts", "src/c.ts"));
}

#[test]
fn tsx_component_tag_calls_only_when_resolved() {
    let t = tree(&[
        ("ui/button.tsx", "export function Button() { return null; }\n"),
        (
            "ui/app.tsx",
            "import { Button } from './button';\nexport function App() { return <div><Button /><Missing /></div>; }\n",
        ),
    ]);
    let g = build(&MemTree(t)).unwrap();
    assert!(
        has(
            &g,
            EdgeKind::Calls,
            "ui/app.tsx:ui.app.App",
            "ui/button.tsx:ui.button.Button"
        ),
        "{:?} {:?}",
        edges(&g),
        g.deps
    );
    assert!(has(&g, EdgeKind::Usage, "ui/app.tsx:ui.app.App", "name:Missing"));
}

#[test]
fn tsconfig_jsonc_extends_and_paths() {
    let t = tree(&[
        (
            "tsconfig.json",
            "{\n  // project config\n  \"extends\": \"./cfg/base\", /* trailing comma next */\n}\n",
        ),
        (
            "cfg/base.json",
            "{ \"compilerOptions\": { \"baseUrl\": \"..\", \"paths\": { \"@/*\": [\"src/*\"], }, }, }",
        ),
        ("src/b.ts", "export function f() {}\n"),
        ("lib/u.ts", "export function u() {}\n"),
        (
            "app/a.ts",
            "import { f } from '@/b';\nimport { u } from 'lib/u';\nexport function main() { f(); u(); }\n",
        ),
    ]);
    let g = build(&MemTree(t)).unwrap();
    assert!(
        has(&g, EdgeKind::Calls, "app/a.ts:app.a.main", "src/b.ts:src.b.f"),
        "{:?}",
        edges(&g)
    );
    assert!(
        has(&g, EdgeKind::Calls, "app/a.ts:app.a.main", "lib/u.ts:lib.u.u"),
        "baseUrl"
    );
    for d in ["app/tsconfig.json", "tsconfig.json", "cfg/base.json"] {
        assert!(dep(&g, "app/a.ts", d), "{d}: {:?}", g.deps);
    }
}

#[test]
fn invalid_tsconfig_is_empty_and_its_fix_reresolves() {
    let bad = tree(&[
        ("tsconfig.json", "{ \"compilerOptions\": { nope"),
        ("src/b.ts", "export function f() {}\n"),
        ("src/a.ts", "import { f } from 'b';\nexport function main() { f(); }\n"),
    ]);
    let g = build(&MemTree(bad.clone())).unwrap();
    assert_eq!(g, build(&MemTree(bad.clone())).unwrap(), "deterministic");
    assert!(has(&g, EdgeKind::Usage, "src/a.ts:src.a.main", "name:f"));
    assert!(dep(&g, "src/a.ts", "tsconfig.json"));
    let mut good = bad.clone();
    good.insert(
        "tsconfig.json".into(),
        b"{ \"compilerOptions\": { \"baseUrl\": \"src\" } }".to_vec(),
    );
    let f = fold_step(&bad, &good);
    assert!(has(
        &f.graph,
        EdgeKind::Calls,
        "src/a.ts:src.a.main",
        "src/b.ts:src.b.f"
    ));
}

#[test]
fn adding_a_file_at_an_absent_probe_reresolves_the_importer() {
    let old = tree(&[("a.py", "from c import f\ndef main():\n    f()\n")]);
    let g = build(&MemTree(old.clone())).unwrap();
    assert!(has(&g, EdgeKind::Usage, "a.py:a.main", "name:f"));
    assert!(
        dep(&g, "a.py", "c.py") && dep(&g, "a.py", "c/__init__.py"),
        "absent probes are deps: {:?}",
        g.deps
    );
    let mut new = old.clone();
    new.insert("c.py".into(), b"def f():\n    pass\n".to_vec());
    let f = fold_step(&old, &new);
    assert!(has(&f.graph, EdgeKind::Calls, "a.py:a.main", "c.py:c.f"));
}

/// `slang-first-class` scenario "Slang nearer module wins": the nearer module
/// wins, and a delete of it (or an add, the reverse step) re-resolves the
/// importer; `fold_step` checks fold = full index at each commit.
#[test]
fn slang_nearer_module_wins_and_its_delete_reresolves_the_importer() {
    let near = tree(&[
        ("s/cam/p.slang", "import common;\nfloat main() { return f(); }\n"),
        ("s/cam/common.slang", "float f() { return 1.0; }\n"),
        ("s/common.slang", "float f() { return 2.0; }\n"),
    ]);
    let main = "s/cam/p.slang:s.cam.p.main";
    let g = build(&MemTree(near.clone())).unwrap();
    assert!(
        has(
            &g,
            EdgeKind::Imports,
            "s/cam/p.slang:s.cam.p",
            "s/cam/common.slang:s.cam.common"
        ),
        "{:?}",
        edges(&g)
    );
    assert!(has(&g, EdgeKind::Calls, main, "s/cam/common.slang:s.cam.common.f"));
    let mut far = near.clone();
    far.remove("s/cam/common.slang");
    let f = fold_step(&near, &far);
    assert!(has(
        &f.graph,
        EdgeKind::Imports,
        "s/cam/p.slang:s.cam.p",
        "s/common.slang:s.common"
    ));
    assert!(has(&f.graph, EdgeKind::Calls, main, "s/common.slang:s.common.f"));
    let f = fold_step(&far, &near);
    assert!(has(
        &f.graph,
        EdgeKind::Calls,
        main,
        "s/cam/common.slang:s.cam.common.f"
    ));
}

/// `slang-member-lookup` task 3.3 (design D7): a call in a method proves an
/// imported free function; a new nearer module for an import of the file of
/// a base adds a base member of the same name, so the call gives USAGE. The
/// base file `s/b.slang` is in another directory than the caller (task 5.7),
/// so the new path `s/c.slang` is a probe of the base file's directory only;
/// the importer is re-resolved through it. `fold_step` checks fold = full
/// index at each commit.
#[test]
fn slang_nearer_module_of_a_base_file_reresolves_the_method_call() {
    let old = tree(&[
        (
            "s/cam/p.slang",
            "import b;\nimport h;\nstruct S : B { float eval() { return helper(); } };\n",
        ),
        ("s/b.slang", "import c;\nstruct B : C {};\n"),
        ("c.slang", "struct C {};\n"),
        ("s/cam/h.slang", "float helper() { return 1.0; }\n"),
    ]);
    let eval = "s/cam/p.slang:s.cam.p.S.eval";
    let helper = "s/cam/h.slang:s.cam.h.helper";
    let g = build(&MemTree(old.clone())).unwrap();
    assert!(has(&g, EdgeKind::Calls, eval, helper), "{:?}", edges(&g));
    assert!(dep(&g, "s/cam/p.slang", "s/c.slang"), "the absent nearer probe of b");
    assert!(!dep(&g, "s/cam/p.slang", "s/cam/c.slang"), "p itself does not import c");
    let mut new = old.clone();
    new.insert(
        "s/c.slang".into(),
        b"struct C { float helper() { return 2.0; } };\n".to_vec(),
    );
    let f = fold_step(&old, &new);
    assert!(has(&f.graph, EdgeKind::Usage, eval, "name:helper"));
    assert!(!has(&f.graph, EdgeKind::Calls, eval, helper));
    let f = fold_step(&new, &old);
    assert!(has(&f.graph, EdgeKind::Calls, eval, helper));
}

#[test]
fn ac16_rename_in_dependency_replaces_calls_with_usage() {
    let old = tree(&[
        ("a.py", "from b import f\ndef main():\n    f()\n"),
        ("b.py", "def f():\n    pass\n"),
    ]);
    let new = tree(&[
        ("a.py", "from b import f\ndef main():\n    f()\n"),
        ("b.py", "def g():\n    pass\n"),
    ]);
    let base = fold([&root_delta(&MemTree(old.clone()), &sha(0)).unwrap()]).unwrap();
    let r = incremental(
        &base,
        fingerprint(),
        &changes(&old, &new, BTreeMap::new()),
        &MemTree(new.clone()),
    )
    .unwrap();
    assert!(r.remove_edges.iter().any(|e| e.kind == EdgeKind::Calls));
    assert!(
        r.add_edges
            .iter()
            .any(|e| e.kind == EdgeKind::Usage && e.to == Target::Name("f".into()))
    );
    let f = fold_step(&old, &new);
    assert!(has(&f.graph, EdgeKind::Usage, "a.py:a.main", "name:f"));
}

/// The JS-family proof rules (`javascript-resolver` D8, D9 and the re-review)
/// keep "fold equals full index".
#[path = "incremental_js_tests.rs"]
mod js;

// ---- `add-schema-and-package-nodes` D5: the package rule ----

const APP: &str = "[package]\nname = \"app\"\n[dependencies]\ncore = { path = \"../core\" }\nserde = \"1\"\n";
const CORE: &str = "[package]\nname = \"core\"\n";

#[test]
fn fold_after_a_new_dependency() {
    let old = tree(&[
        (
            "app/Cargo.toml",
            "[package]\nname = \"app\"\n[dependencies]\nserde = \"1\"\n",
        ),
        ("core/Cargo.toml", CORE),
    ]);
    let new = tree(&[("app/Cargo.toml", APP), ("core/Cargo.toml", CORE)]);
    let f = fold_step(&old, &new);
    assert!(has(
        &f.graph,
        EdgeKind::DependsOn,
        "app/Cargo.toml:app",
        "core/Cargo.toml:core"
    ));
    assert!(has(&f.graph, EdgeKind::DependsOn, "app/Cargo.toml:app", "name:serde"));
}

#[test]
fn fold_after_a_new_workspace_package() {
    let old = tree(&[("app/Cargo.toml", APP)]);
    let new = tree(&[("app/Cargo.toml", APP), ("core/Cargo.toml", CORE)]);
    let mut f = fold([&decode(&encode(&root_delta(&MemTree(old.clone()), &sha(0)).unwrap())).unwrap()]).unwrap();
    assert!(has(&f.graph, EdgeKind::DependsOn, "app/Cargo.toml:app", "name:core"));
    advance(&mut f, 1, &old, &new, BTreeMap::new());
    assert!(has(
        &f.graph,
        EdgeKind::DependsOn,
        "app/Cargo.toml:app",
        "core/Cargo.toml:core"
    ));
    assert!(!has(&f.graph, EdgeKind::DependsOn, "app/Cargo.toml:app", "name:core"));
    // The delete turns the edge back into a name target.
    advance(&mut f, 2, &new, &old, BTreeMap::new());
    assert!(has(&f.graph, EdgeKind::DependsOn, "app/Cargo.toml:app", "name:core"));
}

const MANIFEST_PATHS: &[&str] = &[
    "Cargo.toml",
    "a/Cargo.toml",
    "b/Cargo.toml",
    "c/package.json",
    "d/package.json",
    "a/x.py",
    "p/pyproject.toml",
    "q/pyproject.toml",
    "m/pom.xml",
    "n/pom.xml",
];
const MANIFEST_BODIES: &[&str] = &[
    "[package]\nname = \"core\"\n",
    "[package]\nname = \"app\"\n[dependencies]\ncore = \"1\"\napp = \"1\"\n",
    "[workspace]\nmembers = [\"a\"]\n",
    "{\"name\": \"core\", \"dependencies\": {\"core\": \"1\", \"web\": \"1\"}}",
    "{\"name\": \"web\", \"devDependencies\": {\"core\": \"1\"}}",
    "def f():\n    pass\n",
    // Two spellings of one PEP 503 key, across files.
    "[project]\nname = \"Foo_Bar\"\ndependencies = [\"foo.bar\", \"svc\"]\n",
    "[project]\nname = \"svc\"\ndependencies = [\"foo-bar>=1\"]\n",
    // Maven siblings: `g:app` depends on `g:core`.
    "<project><groupId>g</groupId><artifactId>core</artifactId></project>",
    "<project><groupId>g</groupId><artifactId>app</artifactId><dependencies><dependency><groupId>${project.groupId}</groupId><artifactId>core</artifactId></dependency></dependencies></project>",
];

/// A manifest that grows past the size cap (`skipped:size`) leaves the
/// package lookup: its dependents turn into name targets, in the fold and in
/// the full index alike, and back when it shrinks.
#[test]
fn fold_after_a_manifest_crosses_the_size_cap() {
    let big = format!("{CORE}#{}\n", "x".repeat(super::build::MAX_FILE_BYTES));
    let small = tree(&[("app/Cargo.toml", APP), ("core/Cargo.toml", CORE)]);
    let large = tree(&[("app/Cargo.toml", APP), ("core/Cargo.toml", big.as_str())]);
    let mut f = fold([&decode(&encode(&root_delta(&MemTree(small.clone()), &sha(0)).unwrap())).unwrap()]).unwrap();
    assert!(has(
        &f.graph,
        EdgeKind::DependsOn,
        "app/Cargo.toml:app",
        "core/Cargo.toml:core"
    ));
    advance(&mut f, 1, &small, &large, BTreeMap::new());
    assert!(has(&f.graph, EdgeKind::DependsOn, "app/Cargo.toml:app", "name:core"));
    advance(&mut f, 2, &large, &small, BTreeMap::new());
    assert!(has(
        &f.graph,
        EdgeKind::DependsOn,
        "app/Cargo.toml:app",
        "core/Cargo.toml:core"
    ));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// The package rule as a property: manifests that appear, change their
    /// name, and disappear keep the fold equal to the full index.
    #[test]
    fn manifest_fold_equals_index(
        init in prop::collection::vec(op_in(MANIFEST_PATHS.len(), MANIFEST_BODIES.len()), 0..6),
        commits in prop::collection::vec(prop::collection::vec(op_in(MANIFEST_PATHS.len(), MANIFEST_BODIES.len()), 1..3), 1..6),
    ) {
        let mut tree = BTreeMap::new();
        step_in(&mut tree, &init, MANIFEST_PATHS, MANIFEST_BODIES);
        let root = root_delta(&MemTree(tree.clone()), &sha(0)).unwrap();
        let mut f = fold([&decode(&encode(&root)).unwrap()]).unwrap();
        for (i, ops) in commits.iter().enumerate() {
            let old = tree.clone();
            let renames = step_in(&mut tree, ops, MANIFEST_PATHS, MANIFEST_BODIES);
            advance(&mut f, i + 1, &old, &tree, renames);
        }
    }
}

// ---- add-index-exclude-file: the exclude file and the domain diff ----

/// Files under `dir` with a node in `g`.
fn under(g: &Graph, dir: &str) -> usize {
    g.nodes.values().filter(|n| n.file.starts_with(dir)).count()
}

#[test]
fn commit_that_only_edits_the_exclude_file() {
    let base = tree(&[
        (".giraphignore", "# none\n"),
        ("src/app.py", "def main():\n    pass\n"),
        ("tests/t.py", "def test():\n    pass\n"),
        ("tests/sub/u.py", "x = 1\n"),
    ]);
    let mut excl = base.clone();
    excl.insert(".giraphignore".into(), b"# none\ntests/\n".to_vec());
    // `advance` asserts fold == full index after the step.
    let mut f = fold_step(&base, &excl);
    assert_eq!(under(&f.graph, "tests/"), 0, "{:?}", f.graph.nodes);
    assert!(
        !f.graph
            .nodes
            .values()
            .any(|n| n.kind == gg_extract::Kind::Folder && n.file.starts_with("tests"))
    );
    assert!(under(&f.graph, "src/") > 0);
    // Removing the line again adds the nodes back.
    advance(&mut f, 2, &excl, &base, BTreeMap::new());
    assert!(under(&f.graph, "tests/sub/") > 0);
    assert_eq!(f.graph, build(&MemTree(base)).unwrap());
}

#[test]
fn excluded_import_target_becomes_a_name_edge() {
    let base = tree(&[
        ("app.py", "import lib.util\n"),
        ("lib/__init__.py", ""),
        ("lib/util.py", "def f():\n    pass\n"),
    ]);
    let g = build(&MemTree(base.clone())).unwrap();
    assert!(
        has(&g, EdgeKind::Imports, "app.py:app", "lib/util.py:lib.util"),
        "{:?}",
        edges(&g)
    );
    let mut excl = base.clone();
    excl.insert(".giraphignore".into(), b"lib/\n".to_vec());
    let f = fold_step(&base, &excl);
    assert!(
        has(&f.graph, EdgeKind::Imports, "app.py:app", "name:lib.util"),
        "{:?}",
        edges(&f.graph)
    );
    // D4 precondition (a): a probe of a path outside the domain is a dep,
    // so re-including `lib/` re-resolves `app.py`.
    assert!(dep(&f.graph, "app.py", "lib/util.py"), "{:?}", f.graph.deps);
    let mut f = f;
    advance(&mut f, 2, &excl, &base, BTreeMap::new());
    assert!(has(&f.graph, EdgeKind::Imports, "app.py:app", "lib/util.py:lib.util"));
}

#[test]
fn excluded_manifest_turns_depends_on_into_a_name() {
    let base = tree(&[
        (
            "app/Cargo.toml",
            "[package]\nname = \"app\"\n[dependencies]\ncore = \"1\"\n",
        ),
        ("core/Cargo.toml", "[package]\nname = \"core\"\n"),
    ]);
    let depends = |g: &Graph| {
        edges(g)
            .into_iter()
            .filter(|e| e.0 == EdgeKind::DependsOn)
            .map(|e| e.2)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        depends(&build(&MemTree(base.clone())).unwrap()),
        ["core/Cargo.toml:core"]
    );
    let mut excl = base.clone();
    excl.insert(".giraphignore".into(), b"core/\n".to_vec());
    let f = fold_step(&base, &excl);
    assert_eq!(depends(&f.graph), ["name:core"]);
}

#[test]
fn invalid_line_logs_once_per_incremental_call() {
    let t = tree(&[(".giraphignore", "q\\\n"), ("a.py", "x = 1\n")]);
    let mut f = fold([&root_delta(&MemTree(t.clone()), &sha(0)).unwrap()]).unwrap();
    f.fingerprint = [0xee; 16];
    let before = super::domain::logged();
    // The fingerprint rule builds everything: still one read of the file.
    incremental(&f, fingerprint(), &Changes::default(), &MemTree(t)).unwrap();
    assert_eq!(super::domain::logged() - before, 1);
}

/// `add-rationale-and-section-nodes` spec "Fold after an edit of a comment":
/// a commit adds a `NOTE:` comment to a function.
#[test]
fn fold_after_a_new_note_comment() {
    let old = tree(&[("a.rs", "fn f() {\n    g();\n}\n")]);
    let new = tree(&[("a.rs", "fn f() {\n    // NOTE: g is idempotent\n    g();\n}\n")]);
    let f = fold_step(&old, &new);
    assert!(has(&f.graph, EdgeKind::Annotates, "a.rs:a.f.NOTE", "a.rs:a.f"));
}

/// A line inserted above two `SAFETY` notes of one function shifts their
/// spans and keeps their ordinals; the fold equals the full index.
#[test]
fn fold_after_a_line_above_two_notes() {
    let body = "fn f() {\n    // SAFETY: a\n    g();\n    // SAFETY: b\n    h();\n}\n";
    let old = tree(&[("a.rs", body)]);
    let new = tree(&[("a.rs", &format!("use std::io;\n{body}"))]);
    let f = fold_step(&old, &new);
    let spans: BTreeSet<(String, [u32; 2])> = f
        .graph
        .nodes
        .values()
        .filter(|n| n.kind == gg_extract::Kind::Note)
        .map(|n| (n.sig.clone(), n.span))
        .collect();
    assert_eq!(
        spans,
        BTreeSet::from([(String::new(), [3, 3]), ("#2".to_owned(), [5, 5])])
    );
}

/// A section edit and a new sub-heading; the fold equals the full index.
#[test]
fn fold_after_a_new_sub_heading() {
    let old = tree(&[("README.md", "# A\n\ntext\n")]);
    let new = tree(&[("README.md", "# A\n\ntext\n\n## B\n\nmore\n")]);
    let f = fold_step(&old, &new);
    assert!(has(
        &f.graph,
        EdgeKind::Contains,
        "README.md:README.A",
        "README.md:README.A.B"
    ));
}
