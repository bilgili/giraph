//! Vector key of a node (add-embedding-store D1, D2, D10). Pure.
//!
//! `emb_key = blake3(lp(kind) ‖ lp(qn) ‖ lp(sig) ‖ lp(body_hash))[0..16]`,
//! the field encoding of `NodeId::of`. The file and the span are not inputs,
//! so an edit elsewhere in the file keeps the key; a rename or a body change
//! gives a new key.

use gg_extract::Kind;

use crate::graph::model::{Hash16, Node, trunc16};

/// The kinds that get a vector. `File` and `Module` bodies are whole files;
/// `Folder` nodes have no body (D10).
pub const EMBEDDABLE: [Kind; 4] = [Kind::Class, Kind::Function, Kind::Method, Kind::Variable];

pub fn emb_key(n: &Node) -> Hash16 {
    let mut h = blake3::Hasher::new();
    for f in [
        n.kind.as_str().as_bytes(),
        n.qn.as_bytes(),
        n.sig.as_bytes(),
        &n.body_hash,
    ] {
        let len = u32::try_from(f.len()).expect("node field exceeds 4 GiB");
        h.update(&len.to_le_bytes());
        h.update(f);
    }
    trunc16(h.finalize())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io;

    use gg_extract::Kind;

    use super::{EMBEDDABLE, emb_key};
    use crate::graph::build::{Blob, TreeView, build};
    use crate::graph::model::{Graph, Node};

    struct Mem(BTreeMap<String, String>);

    impl TreeView for Mem {
        fn files(&self) -> io::Result<Vec<String>> {
            Ok(self.0.keys().cloned().collect())
        }
        fn blob(&self, path: &str) -> io::Result<Option<Blob>> {
            Ok(self.0.get(path).map(|s| Blob::Bytes(s.clone().into_bytes())))
        }
    }

    fn graph(src: &str) -> Graph {
        build(&Mem(BTreeMap::from([("a.py".to_owned(), src.to_owned())]))).unwrap()
    }

    fn node<'g>(g: &'g Graph, qn: &str) -> &'g Node {
        g.nodes
            .values()
            .find(|n| n.qn == qn)
            .unwrap_or_else(|| panic!("no node {qn}"))
    }

    const BASE: &str = "def f():\n    return 1\n\ndef g():\n    return 2\n";

    #[test]
    fn equal_nodes_give_equal_keys() {
        assert_eq!(emb_key(node(&graph(BASE), "a.f")), emb_key(node(&graph(BASE), "a.f")));
    }

    #[test]
    fn edit_of_another_function_keeps_the_key() {
        // `g` grows above `f`, so the span of `f` moves; the key stays.
        let moved = "def g():\n    x = 2\n    return x\n\ndef f():\n    return 1\n";
        let (a, b) = (graph(BASE), graph(moved));
        assert_ne!(node(&a, "a.f").span, node(&b, "a.f").span);
        assert_eq!(emb_key(node(&a, "a.f")), emb_key(node(&b, "a.f")));
        assert_ne!(emb_key(node(&a, "a.g")), emb_key(node(&b, "a.g")));
    }

    #[test]
    fn rename_changes_the_key() {
        let renamed = graph("def h():\n    return 1\n\ndef g():\n    return 2\n");
        assert_ne!(emb_key(node(&graph(BASE), "a.f")), emb_key(node(&renamed, "a.h")));
        // The qualified name alone changes the key too.
        let mut f = node(&graph(BASE), "a.f").clone();
        let k = emb_key(&f);
        f.qn = "a.h".into();
        assert_ne!(k, emb_key(&f));
    }

    #[test]
    fn body_change_changes_the_key() {
        let edited = graph("def f():\n    return 3\n\ndef g():\n    return 2\n");
        assert_ne!(emb_key(node(&graph(BASE), "a.f")), emb_key(node(&edited, "a.f")));
    }

    #[test]
    fn key_ignores_file_span_and_label_but_not_kind() {
        let f = node(&graph(BASE), "a.f").clone();
        let mut other = f.clone();
        other.file = "b.py".into();
        other.span = [9, 12];
        other.label = "x".into();
        other.exported = !f.exported;
        assert_eq!(emb_key(&f), emb_key(&other));
        other.kind = Kind::Method;
        assert_ne!(emb_key(&f), emb_key(&other));
    }

    #[test]
    fn embeddable_kinds() {
        assert!(EMBEDDABLE.contains(&Kind::Function));
        assert!(
            !EMBEDDABLE
                .iter()
                .any(|k| matches!(k, Kind::File | Kind::Folder | Kind::Module))
        );
    }
}
