//! The link rule from a concept to code nodes (add-document-ingest D8).
//! Every link is unproven, and links come from the fold at query time, so
//! a code change never makes a stored link stale. Code nodes come only
//! through [`GraphRead`], so the rule works on the overlay of the view.

use std::collections::BTreeMap;

use gg_extract::Kind;

use super::entry::Concept;
use crate::graph::model::{Node, NodeId};
use crate::query::name_matches;
use crate::read::{self, Field, GraphRead, Match, NodeQuery};

/// The kinds that a mention can link to. `Package` stays out: package
/// names are often common words.
pub const LINK_KINDS: [Kind; 7] = [
    Kind::Class,
    Kind::Function,
    Kind::Method,
    Kind::Variable,
    Kind::Module,
    Kind::Table,
    Kind::View,
];

pub fn is_target(kind: Kind) -> bool {
    LINK_KINDS.contains(&kind)
}

/// Each `::` to `.`, and one trailing `()` removed.
pub fn normalize(mention: &str) -> String {
    let m = mention.replace("::", ".");
    m.strip_suffix("()").map_or(m.clone(), str::to_owned)
}

/// `m` and each suffix of `m` after a `.`: `a.b.c`, `b.c`, `c`.
pub fn candidates(m: &str) -> Vec<&str> {
    let mut v = vec![m];
    v.extend(m.match_indices('.').map(|(i, _)| &m[i + 1..]).filter(|s| !s.is_empty()));
    v
}

/// The nodes of the mention `mention`, in node id order, at most `limit`,
/// and whether more match.
pub async fn nodes_of<R: GraphRead>(r: &mut R, mention: &str, limit: usize) -> read::Result<(Vec<Node>, bool)> {
    let m = normalize(mention);
    let mut found: BTreeMap<NodeId, Node> = BTreeMap::new();
    for c in candidates(&m) {
        let q = NodeQuery {
            text: c.to_owned(),
            field: Field::Name,
            mode: Match::Exact,
            kinds: LINK_KINDS.to_vec(),
            file_prefix: None,
            exclude_langs: Vec::new(),
            limit: limit + 1,
        };
        for n in r.find_nodes(&q).await? {
            found.insert(n.id, n);
        }
    }
    let truncated = found.len() > limit;
    Ok((found.into_values().take(limit).collect(), truncated))
}

/// Whether one normalized mention of `c` gives the node name `name` by the
/// name rule of `callers`.
pub fn mentions(c: &Concept, name: &str) -> bool {
    c.mentions.iter().any(|m| name_matches(&normalize(m), name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_and_candidates() {
        assert_eq!(normalize("cache::FoldCache()"), "cache.FoldCache");
        assert_eq!(normalize("f()()"), "f()");
        assert_eq!(normalize("graph.fold"), "graph.fold");
        assert_eq!(candidates("a.b.c"), ["a.b.c", "b.c", "c"]);
        assert_eq!(candidates("x"), ["x"]);
        assert_eq!(candidates("x."), ["x."]);
    }

    #[test]
    fn the_node_direction_uses_the_callers_rule() {
        let c = Concept {
            name: "n".into(),
            summary: String::new(),
            span: [1, 1],
            mentions: vec!["cache::FoldCache()".into(), "run".into()],
        };
        assert!(mentions(&c, "FoldCache"));
        assert!(mentions(&c, "run"));
        assert!(!mentions(&c, "Cache"));
        assert!(!mentions(&c, "cache"));
        assert!(is_target(Kind::Table) && is_target(Kind::Module));
        assert!(!is_target(Kind::File) && !is_target(Kind::Folder) && !is_target(Kind::Package));
    }

    #[test]
    fn nodes_of_cuts_at_the_limit_and_sets_truncated() {
        use crate::graph::model::Graph;
        use gg_extract::NodeKey;
        let mut g = Graph::default();
        for f in ["a.py", "b.py", "c.py"] {
            let n = Node::new(
                NodeKey::new(Kind::Class, f, "FoldCache", ""),
                "FoldCache".into(),
                "x".into(),
                [1, 2],
                [0; 16],
                true,
            );
            g.nodes.insert(n.id, n);
        }
        let run = |limit| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(nodes_of(&mut &g, "cache::FoldCache()", limit))
                .unwrap()
        };
        let (nodes, truncated) = run(2);
        assert_eq!((nodes.len(), truncated), (2, true));
        assert!(nodes[0].id < nodes[1].id, "node id order");
        let (nodes, truncated) = run(3);
        assert_eq!((nodes.len(), truncated), (3, false));
    }
}
