//! Diff of graphs and of partitions into delta records (design D2, D3, D7).
//!
//! Pure set difference over sorted maps, so the result is independent of
//! insertion order. A node whose payload changed under the same id gives a
//! `remove_node` and an `add_node` (a replace, D3). Lineage (D9) is a later
//! slice; `diff` never emits it.

use std::collections::BTreeMap;

use super::model::{Graph, Records};

/// Records that turn `old` into `new`.
pub fn diff(old: &Graph, new: &Graph) -> Records {
    let mut r = Records::default();
    diff_into(old, new, &mut r);
    r
}

/// Replace whole partitions of `base` (D7 step 7). `new` maps a partition key
/// (D2 partition rule) to its rebuilt partition; an empty `Graph` deletes it.
/// Partitions are disjoint, so the per-partition records never collide.
pub fn diff_partitions(base: &Graph, new: &BTreeMap<String, Graph>) -> Records {
    let old = base.partitions();
    let empty = Graph::default();
    let mut r = Records::default();
    for (key, part) in new {
        diff_into(old.get(key).unwrap_or(&empty), part, &mut r);
    }
    r
}

fn diff_into(old: &Graph, new: &Graph, r: &mut Records) {
    for (id, n) in &old.nodes {
        if new.nodes.get(id) != Some(n) {
            r.remove_nodes.insert(*id);
        }
    }
    for (id, n) in &new.nodes {
        if old.nodes.get(id) != Some(n) {
            r.add_nodes.insert(*id, n.clone());
        }
    }
    r.remove_edges.extend(old.edges.difference(&new.edges).cloned());
    r.add_edges.extend(new.edges.difference(&old.edges).cloned());
    r.remove_deps.extend(old.deps.difference(&new.deps).cloned());
    r.add_deps.extend(new.deps.difference(&old.deps).cloned());
}
