//! What one commit changed, per file and by name (add-commit-changes-tool D3).
//!
//! Pure: compares the fold before a commit with the fold after it, nodes only.
//! Edges carry ids and deps are resolver probes, so neither is reported.
//! `File`, `Module`, and `Folder` nodes never enter a list; a `File` node
//! gives the file status. A node whose only difference is its span counts as
//! moved, not changed. A removed and an added node with one `(kind, file,
//! qn)`, each the only node with that key in its graph, are one changed node
//! (a signature change gives a new id); overloads stay apart.

use std::collections::{BTreeMap, BTreeSet};

use gg_extract::Kind;

use super::model::{Graph, Node};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Added,
    Removed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChanges {
    pub file: String,
    pub status: Option<Status>,
    pub added: Vec<Node>,
    pub changed: Vec<Node>,
    pub removed: Vec<Node>,
    /// Nodes that differ only in their span.
    pub moved: usize,
    /// Qualified name of the file module, after the commit if it has one.
    pub module_qn: Option<String>,
}

fn listed(k: Kind) -> bool {
    !matches!(k, Kind::File | Kind::Module | Kind::Folder)
}

/// Same id, so same kind, file, qn, and sig: everything but the span
/// equal. A field added to `Node` later counts as a change, not a move.
fn only_span_differs(a: &Node, b: &Node) -> bool {
    Node {
        span: a.span,
        ..b.clone()
    } == *a
}

fn entry<'a>(files: &'a mut BTreeMap<String, FileChanges>, file: &str) -> &'a mut FileChanges {
    files.entry(file.to_owned()).or_insert_with(|| FileChanges {
        file: file.to_owned(),
        ..FileChanges::default()
    })
}

/// The file entries that turn `pre` into `post`, sorted by path. `path`
/// keeps only the files whose path starts with it.
pub fn between(pre: &Graph, post: &Graph, path: Option<&str>) -> Vec<FileChanges> {
    let keep = |n: &Node| path.is_none_or(|p| n.file.starts_with(p));
    let mut files: BTreeMap<String, FileChanges> = BTreeMap::new();
    // Candidates for the `(kind, file, qn)` pairing, by key.
    type Key<'g> = (Kind, &'g str, &'g str);
    let mut gone: BTreeMap<Key, Vec<&Node>> = BTreeMap::new();
    let mut new: BTreeMap<Key, Vec<&Node>> = BTreeMap::new();
    for (id, a) in pre.nodes.iter().filter(|(_, n)| keep(n)) {
        match (post.nodes.get(id), a.kind) {
            (None, Kind::File) => entry(&mut files, &a.file).status = Some(Status::Removed),
            (None, k) if listed(k) => gone.entry((k, &a.file, &a.qn)).or_default().push(a),
            (Some(b), Kind::File) if a != b => {
                entry(&mut files, &a.file);
            }
            (Some(b), k) if listed(k) && a != b => {
                let e = entry(&mut files, &a.file);
                if only_span_differs(a, b) {
                    e.moved += 1;
                } else {
                    e.changed.push(b.clone());
                }
            }
            _ => {}
        }
    }
    for (id, b) in post.nodes.iter().filter(|(_, n)| keep(n)) {
        if pre.nodes.contains_key(id) {
            continue;
        }
        match b.kind {
            Kind::File => entry(&mut files, &b.file).status = Some(Status::Added),
            k if listed(k) => new.entry((k, &b.file, &b.qn)).or_default().push(b),
            _ => {}
        }
    }
    // A key pairs only when it names one node in each whole graph, so an
    // overload that stays does not turn a removal into a change.
    // One pass per graph over the candidate keys only.
    let mut counts: BTreeMap<Key, [usize; 2]> = gone
        .keys()
        .filter(|k| new.contains_key(*k))
        .map(|k| (*k, [0, 0]))
        .collect();
    for (side, g) in [pre, post].into_iter().enumerate() {
        for n in g.nodes.values() {
            if let Some(c) = counts.get_mut(&(n.kind, n.file.as_str(), n.qn.as_str())) {
                c[side] += 1;
            }
        }
    }
    let paired: BTreeSet<Key> = counts
        .into_iter()
        .filter(|(_, c)| *c == [1, 1])
        .map(|(k, _)| k)
        .collect();
    for (key, olds) in &gone {
        match new.get(key) {
            Some(news) if paired.contains(key) => entry(&mut files, key.1).changed.push(news[0].clone()),
            _ => entry(&mut files, key.1)
                .removed
                .extend(olds.iter().map(|n| (*n).clone())),
        }
    }
    for (key, news) in &new {
        if !paired.contains(key) {
            entry(&mut files, key.1).added.extend(news.iter().map(|n| (*n).clone()));
        }
    }
    // Module qn of each entry: one pass over the Module nodes, `post` first.
    for g in [post, pre] {
        for n in g.nodes.values().filter(|n| n.is_file_module()) {
            if let Some(e) = files.get_mut(&n.file) {
                e.module_qn.get_or_insert_with(|| n.qn.clone());
            }
        }
    }
    let mut out: Vec<FileChanges> = files.into_values().collect();
    for e in &mut out {
        for list in [&mut e.added, &mut e.changed, &mut e.removed] {
            list.sort_by(|a, b| (&a.qn, &a.sig, a.kind).cmp(&(&b.qn, &b.sig, b.kind)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use gg_extract::NodeKey;

    use super::*;

    fn node(kind: Kind, file: &str, qn: &str, sig: &str, span: u32, body: u8) -> Node {
        // The extractor names a file module by its path.
        let name = match kind {
            Kind::Module => file.to_owned(),
            _ => qn.rsplit('.').next().unwrap().to_owned(),
        };
        Node::new(
            NodeKey::new(kind, file, qn, sig),
            name,
            kind.as_str().into(),
            [span, span + 2],
            [body; 16],
            true,
        )
    }

    fn graph(nodes: impl IntoIterator<Item = Node>) -> Graph {
        let mut g = Graph::default();
        for n in nodes {
            g.nodes.insert(n.id, n);
        }
        g
    }

    /// `a.py` with its File and Module nodes and the given defs.
    fn file(defs: Vec<Node>, file_body: u8) -> Vec<Node> {
        let mut v = vec![
            node(Kind::File, "a.py", "a.py", "", 1, file_body),
            node(Kind::Module, "a.py", "a", "", 1, file_body),
        ];
        v.extend(defs);
        v
    }

    fn names(v: &[Node]) -> Vec<&str> {
        v.iter().map(|n| n.name.as_str()).collect()
    }

    #[test]
    fn a_namespace_is_not_the_file_module() {
        let module = node(Kind::Module, "a.py", "a", "", 1, 1);
        // A namespace that sorts before the file module, so the first Module
        // node by id is the namespace.
        let ns = (0..)
            .map(|i| {
                let qn = format!("a.N{i}");
                Node::new(
                    NodeKey::new(Kind::Module, "a.py", &qn, ""),
                    format!("N{i}"),
                    "Module".into(),
                    [2, 3],
                    [1; 16],
                    true,
                )
            })
            .find(|n| n.id < module.id)
            .unwrap();
        let f = |body| node(Kind::Function, "a.py", "a.f", "()", 5, body);
        let pre = graph([module.clone(), ns.clone(), f(1)]);
        let post = graph([module, ns, f(2)]);
        let out = between(&pre, &post, None);
        assert_eq!(out[0].module_qn.as_deref(), Some("a"));
    }

    #[test]
    fn span_move_body_change_removal_addition() {
        let f = |body| node(Kind::Function, "a.py", "a.f", "()", 1, body);
        let g = |span| node(Kind::Function, "a.py", "a.g", "()", span, 7);
        let h = node(Kind::Function, "a.py", "a.h", "()", 20, 8);
        let k = node(Kind::Function, "a.py", "a.k", "()", 30, 9);
        let pre = graph(file(vec![f(1), g(5), h.clone()], 1));
        let post = graph(file(vec![f(2), g(7), k.clone()], 2));
        let out = between(&pre, &post, None);
        assert_eq!(out.len(), 1);
        let e = &out[0];
        assert_eq!((e.file.as_str(), e.status), ("a.py", None));
        assert_eq!(names(&e.changed), ["f"]);
        assert_eq!(names(&e.removed), ["h"]);
        assert_eq!(names(&e.added), ["k"]);
        assert_eq!(e.moved, 1, "g only moved");
        assert_eq!(e.module_qn.as_deref(), Some("a"));
    }

    #[test]
    fn exported_flip_is_a_change() {
        let a = node(Kind::Function, "a.py", "a.f", "()", 1, 1);
        let mut b = a.clone();
        b.exported = false;
        b.span = [4, 6];
        let out = between(&graph(file(vec![a], 1)), &graph(file(vec![b], 2)), None);
        assert_eq!(names(&out[0].changed), ["f"]);
        assert_eq!(out[0].moved, 0);
    }

    #[test]
    fn signature_change_pairs_overloads_do_not() {
        let pre = graph(file(
            vec![
                node(Kind::Function, "a.py", "a.f", "(x)", 1, 1),
                node(Kind::Method, "a.py", "a.C.m", "(a)", 5, 2),
                node(Kind::Method, "a.py", "a.C.m", "(b)", 9, 3),
            ],
            1,
        ));
        let post = graph(file(
            vec![
                node(Kind::Function, "a.py", "a.f", "(x, y)", 1, 4),
                node(Kind::Method, "a.py", "a.C.m", "(c)", 5, 5),
            ],
            2,
        ));
        let e = &between(&pre, &post, None)[0];
        assert_eq!(names(&e.changed), ["f"]);
        assert_eq!(e.changed[0].sig, "(x, y)");
        // Two `C.m` removed, one added: no pair.
        assert_eq!(names(&e.removed), ["m", "m"]);
        assert_eq!(e.removed[0].sig, "(a)");
        assert_eq!(names(&e.added), ["m"]);
        assert_eq!(e.added[0].sig, "(c)");
    }

    #[test]
    fn file_status_file_only_change_and_deps() {
        use crate::graph::model::Dep;
        let f = node(Kind::Function, "a.py", "a.f", "()", 1, 1);
        let b = vec![
            node(Kind::File, "b.py", "b.py", "", 1, 1),
            node(Kind::Module, "b.py", "b", "", 1, 1),
            node(Kind::Function, "b.py", "b.g", "()", 1, 1),
        ];
        let c = vec![
            node(Kind::File, "c.py", "c.py", "", 1, 1),
            node(Kind::Module, "c.py", "c", "", 1, 1),
        ];
        let mut pre = graph(file(vec![f.clone()], 1).into_iter().chain(b));
        let mut post = graph(file(vec![f], 2).into_iter().chain(c));
        pre.deps.insert(Dep {
            file: "d.py".into(),
            path: "x.py".into(),
        });
        post.deps.insert(Dep {
            file: "d.py".into(),
            path: "y.py".into(),
        });
        let out = between(&pre, &post, None);
        let files: Vec<_> = out.iter().map(|e| (e.file.as_str(), e.status)).collect();
        assert_eq!(
            files,
            [
                ("a.py", None),
                ("b.py", Some(Status::Removed)),
                ("c.py", Some(Status::Added))
            ],
            "a dep change alone makes no entry"
        );
        assert!(out[0].added.is_empty() && out[0].changed.is_empty() && out[0].removed.is_empty());
        assert_eq!(names(&out[1].removed), ["g"]);
        assert_eq!(out[1].module_qn.as_deref(), Some("b"), "module qn from pre");
        assert!(out[2].added.is_empty(), "File and Module nodes are not listed");

        let only_b = between(&pre, &post, Some("b"));
        assert_eq!(only_b.len(), 1);
        assert_eq!(only_b[0].file, "b.py");
    }

    /// Pre-merge review finding 2: an overload that stays keeps a removal a
    /// removal, also when one node is removed and one added for the key.
    #[test]
    fn overload_that_stays_blocks_the_pairing() {
        let m = |sig, body| node(Kind::Method, "a.py", "a.C.m", sig, 5, body);
        let pre = graph(file(vec![m("(a)", 1), m("(b)", 2)], 1));
        let post = graph(file(vec![m("(a)", 3), m("(c)", 4)], 2));
        let e = &between(&pre, &post, None)[0];
        let sigs = |v: &[Node]| v.iter().map(|n| n.sig.clone()).collect::<Vec<_>>();
        assert_eq!(sigs(&e.changed), ["(a)"]);
        assert_eq!(sigs(&e.removed), ["(b)"]);
        assert_eq!(sigs(&e.added), ["(c)"]);
    }

    #[test]
    fn same_graph_is_empty() {
        let g = graph(file(vec![node(Kind::Function, "a.py", "a.f", "()", 1, 1)], 1));
        assert!(between(&g, &g, None).is_empty());
    }
}
