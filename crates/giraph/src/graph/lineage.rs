//! Rename lineage (design D9, AC-10).
//!
//! Pure. Pairs a removed node with an added node of one delta and emits one
//! `RENAMED_FROM` edge (new → old) per pair:
//!
//! - Case 1: git reported a rename `old → new` of their files, and the nodes
//!   have equal (qn suffix after the module qn, kind, sig). File and Module
//!   nodes have the empty suffix, so each file contributes one File and one
//!   Module triple.
//! - Case 2 (on nodes case 1 left): equal `(kind, body_hash)` for definitions
//!   (not File, Module, or Folder).
//!
//! A key with more than one candidate on either side is skipped. Every walk is
//! over `BTreeMap`s (D2 order rule). A "removed" node is a `remove_node` with
//! no `add_node` of the same id (a same-id pair is a replace, D3).

use std::collections::{BTreeMap, BTreeSet};

use gg_extract::Kind;

use super::model::{Edge, EdgeKind, Graph, Node, NodeId, Records, Target};

/// `RENAMED_FROM` records for the delta `r` made against `base`.
pub fn pair(base: &Graph, r: &Records, renames: &BTreeMap<String, String>) -> BTreeSet<Edge> {
    let removed: Vec<&Node> = r
        .remove_nodes
        .iter()
        .filter(|id| !r.add_nodes.contains_key(id))
        .filter_map(|id| base.nodes.get(id))
        .collect();
    let added: Vec<&Node> = r
        .add_nodes
        .values()
        .filter(|n| !r.remove_nodes.contains(&n.id))
        .collect();
    let module_qn = |nodes: &[&Node]| -> BTreeMap<String, String> {
        nodes
            .iter()
            .filter(|n| n.is_file_module())
            .map(|n| (n.file.clone(), n.qn.clone()))
            .collect()
    };
    let (old_mod, new_mod) = (module_qn(&removed), module_qn(&added));
    let suffix = |n: &Node, mods: &BTreeMap<String, String>| -> String {
        match n.kind {
            Kind::File => String::new(),
            Kind::Module if n.is_file_module() => String::new(),
            _ => n.short_qn(mods.get(&n.file).map(String::as_str)).to_owned(),
        }
    };

    let mut out = BTreeSet::new();
    let mut used: BTreeSet<NodeId> = BTreeSet::new();
    // Case 1: renamed files.
    for (old, new) in renames {
        let side = |nodes: &[&Node], file: &str, mods| {
            let mut m: BTreeMap<(String, Kind, String), Vec<NodeId>> = BTreeMap::new();
            for n in nodes.iter().filter(|n| n.file == file && n.kind != Kind::Folder) {
                m.entry((suffix(n, mods), n.kind, n.sig.clone()))
                    .or_default()
                    .push(n.id);
            }
            m
        };
        let (from_old, to_new) = (side(&removed, old, &old_mod), side(&added, new, &new_mod));
        for (key, olds) in &from_old {
            if let (Some(news), [o]) = (to_new.get(key), olds.as_slice())
                && let [n] = news.as_slice()
            {
                out.insert(renamed(*n, *o));
                used.extend([*n, *o]);
            }
        }
    }
    // Case 2: unique body hashes among the remaining definitions.
    let by_body = |nodes: &[&Node]| {
        let mut m: BTreeMap<(Kind, [u8; 16]), Vec<NodeId>> = BTreeMap::new();
        for n in nodes {
            if !matches!(n.kind, Kind::File | Kind::Module | Kind::Folder) && !used.contains(&n.id) {
                m.entry((n.kind, n.body_hash)).or_default().push(n.id);
            }
        }
        m
    };
    let (olds, news) = (by_body(&removed), by_body(&added));
    for (key, o) in &olds {
        if let ([o], Some([n])) = (o.as_slice(), news.get(key).map(Vec::as_slice)) {
            out.insert(renamed(*n, *o));
        }
    }
    out
}

fn renamed(new: NodeId, old: NodeId) -> Edge {
    Edge {
        kind: EdgeKind::RenamedFrom,
        from: new,
        to: Target::Node(old),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::diff::diff;
    use gg_extract::NodeKey;

    fn node(kind: Kind, file: &str, qn: &str, body: u8) -> Node {
        // The extractor names a file module by its path.
        let name = if kind == Kind::Module { file } else { qn };
        Node::new(
            NodeKey::new(kind, file, qn, ""),
            name.into(),
            kind.as_str().into(),
            [1, 2],
            [body; 16],
            true,
        )
    }

    fn g(nodes: &[Node]) -> Graph {
        Graph {
            nodes: nodes.iter().map(|n| (n.id, n.clone())).collect(),
            ..Graph::default()
        }
    }

    #[test]
    fn renamed_package_pairs_by_short_name() {
        // `pkg/__init__.py` to `pkg2/__init__.py` with a body change of `f`:
        // `f` pairs by its name inside the file, not by its body.
        let old = g(&[
            node(Kind::File, "pkg/__init__.py", "pkg/__init__.py.__file__", 1),
            node(Kind::Module, "pkg/__init__.py", "pkg.__init__", 2),
            node(Kind::Function, "pkg/__init__.py", "pkg.f", 3),
        ]);
        let new = g(&[
            node(Kind::File, "pkg2/__init__.py", "pkg2/__init__.py.__file__", 1),
            node(Kind::Module, "pkg2/__init__.py", "pkg2.__init__", 2),
            node(Kind::Function, "pkg2/__init__.py", "pkg2.f", 4),
        ]);
        let r = diff(&old, &new);
        let renames = BTreeMap::from([("pkg/__init__.py".to_string(), "pkg2/__init__.py".to_string())]);
        let l = pair(&old, &r, &renames);
        let id = |g: &Graph, qn: &str| g.nodes.values().find(|n| n.qn == qn).unwrap().id;
        assert!(
            l.iter()
                .any(|e| e.from == id(&new, "pkg2.f") && e.to == Target::Node(id(&old, "pkg.f"))),
            "{l:?}"
        );
    }

    #[test]
    fn renamed_barrel_pairs_member_of_type_named_index() {
        // `src/index.ts` to `src/app.ts` with the class `index` and a body
        // change of its method `m`: both sides name `m` as `index.m`
        // (def-scope-one-owner D6).
        let old = g(&[
            node(Kind::File, "src/index.ts", "src/index.ts.__file__", 1),
            node(Kind::Module, "src/index.ts", "src.index", 2),
            node(Kind::Class, "src/index.ts", "src.index", 3),
            node(Kind::Method, "src/index.ts", "src.index.m", 4),
        ]);
        let new = g(&[
            node(Kind::File, "src/app.ts", "src/app.ts.__file__", 1),
            node(Kind::Module, "src/app.ts", "src.app", 2),
            node(Kind::Class, "src/app.ts", "src.app.index", 3),
            node(Kind::Method, "src/app.ts", "src.app.index.m", 5),
        ]);
        let r = diff(&old, &new);
        let renames = BTreeMap::from([("src/index.ts".to_string(), "src/app.ts".to_string())]);
        let l = pair(&old, &r, &renames);
        let id = |g: &Graph, k: Kind, qn: &str| g.nodes.values().find(|n| n.kind == k && n.qn == qn).unwrap().id;
        assert!(
            l.iter().any(|e| e.from == id(&new, Kind::Method, "src.app.index.m")
                && e.to == Target::Node(id(&old, Kind::Method, "src.index.m"))),
            "{l:?}"
        );
    }

    #[test]
    fn renamed_file_pairs_each_node() {
        let old = g(&[
            node(Kind::File, "a.py", "a.py.__file__", 1),
            node(Kind::Module, "a.py", "a", 2),
            node(Kind::Function, "a.py", "a.f", 3),
        ]);
        let new = g(&[
            node(Kind::File, "b.py", "b.py.__file__", 1),
            node(Kind::Module, "b.py", "b", 2),
            node(Kind::Function, "b.py", "b.f", 3),
        ]);
        let r = diff(&old, &new);
        let renames = BTreeMap::from([("a.py".to_string(), "b.py".to_string())]);
        let l = pair(&old, &r, &renames);
        assert_eq!(l.len(), 3);
        for n in new.nodes.values() {
            assert_eq!(l.iter().filter(|e| e.from == n.id).count(), 1);
        }
    }

    #[test]
    fn body_hash_pairs_only_unique() {
        let old = g(&[
            node(Kind::Function, "a.py", "a.f", 7),
            node(Kind::Function, "a.py", "a.x", 8),
            node(Kind::Function, "a.py", "a.y", 8),
        ]);
        let new = g(&[
            node(Kind::Function, "a.py", "a.g", 7),
            node(Kind::Function, "a.py", "a.z", 8),
        ]);
        let l = pair(&old, &diff(&old, &new), &BTreeMap::new());
        let f = NodeId::of(&NodeKey::new(Kind::Function, "a.py", "a.f", ""));
        let gid = NodeId::of(&NodeKey::new(Kind::Function, "a.py", "a.g", ""));
        assert_eq!(l, BTreeSet::from([renamed(gid, f)]));
    }
}
