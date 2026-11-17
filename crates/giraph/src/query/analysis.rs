//! The loader and the queries of `hubs` and `cycles`
//! (add-hub-and-cycle-analysis D1, D3, D6). The loader reads the whole view
//! through [`GraphRead`] and builds the [`Projection`]; the rules are in
//! `graph::analysis`. The community and report changes reuse [`load`].

use gg_extract::Kind;

use super::{Error, LIMIT_MAX, Page, Result};
use crate::graph::analysis::{self, Direction, LOAD_KINDS, Level, Projection};
use crate::graph::model::{Node, NodeId};
use crate::read::{Field, GraphRead, Match, NodeQuery};

/// The `find_nodes` limit that means "all": a positive `i64` after the
/// overlay adds its count of removed nodes.
const SCAN_ALL: usize = u32::MAX as usize;

/// Two reads: every node, then the `LOAD_KINDS` edges from all of them.
pub async fn load<R: GraphRead>(r: &mut R) -> Result<Projection> {
    let nodes = r
        .find_nodes(&NodeQuery {
            text: String::new(),
            field: Field::Qn,
            mode: Match::Prefix,
            kinds: Vec::new(),
            file_prefix: None,
            exclude_langs: Vec::new(),
            limit: SCAN_ALL,
        })
        .await?;
    // `>=`: `find_nodes` stops at `SCAN_ALL`, so a full result means a cut read.
    // `Error::Ref` is the generic tool-error variant here; its text is the contract.
    if nodes.len() >= u32::MAX as usize {
        return Err(Error::Ref(format!(
            "graph too large for analysis: {} nodes",
            nodes.len()
        )));
    }
    let ids: Vec<NodeId> = nodes.iter().map(|n| n.id).collect();
    let edges = r.edges_from(&ids, &LOAD_KINDS, None).await?;
    Ok(Projection::new(nodes, edges))
}

/// One ranked node of `hubs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub node: Node,
    pub score: u64,
}

pub async fn hubs<R: GraphRead>(
    r: &mut R,
    kinds: &[Kind],
    dir: Direction,
    path: Option<&str>,
    limit: usize,
) -> Result<Page<Hub>> {
    let p = load(r).await?;
    let ranked = analysis::hubs(&p, kinds, dir, path);
    let items = ranked
        .into_iter()
        .take(limit + 1)
        .map(|(i, score)| Hub {
            node: p.nodes[i as usize].clone(),
            score,
        })
        .collect();
    Ok(Page::of(items, limit))
}

/// One cycle: the full `size`, and at most `LIMIT_MAX` members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub size: usize,
    pub members: Vec<Node>,
    pub truncated: bool,
}

pub async fn cycles<R: GraphRead>(r: &mut R, level: Level, limit: usize) -> Result<Page<Cycle>> {
    let p = load(r).await?;
    let items = analysis::cycles(&p, level)
        .into_iter()
        .take(limit + 1)
        .map(|c| Cycle {
            size: c.len(),
            truncated: c.len() > LIMIT_MAX,
            members: c.iter().take(LIMIT_MAX).map(|&i| p.nodes[i as usize].clone()).collect(),
        })
        .collect();
    Ok(Page::of(items, limit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::model::{Edge, EdgeKind, Graph, Target};
    use gg_extract::NodeKey;

    #[tokio::test(flavor = "current_thread")]
    async fn cycle_members_cap_at_limit_max() {
        let n = LIMIT_MAX + 1;
        let mut g = Graph::default();
        let nodes: Vec<Node> = (0..n)
            .map(|i| {
                let qn = format!("f{i:04}");
                Node::new(
                    NodeKey::new(Kind::Function, "x.py", &qn, ""),
                    qn,
                    "python".into(),
                    [1, 2],
                    [0; 16],
                    true,
                )
            })
            .collect();
        for (i, a) in nodes.iter().enumerate() {
            g.edges.insert(Edge {
                kind: EdgeKind::Calls,
                from: a.id,
                to: Target::Node(nodes[(i + 1) % n].id),
            });
        }
        g.nodes.extend(nodes.into_iter().map(|x| (x.id, x)));
        let mut r = &g;
        let page = cycles(&mut r, Level::Symbol, 10).await.unwrap();
        assert_eq!(page.items.len(), 1);
        let c = &page.items[0];
        assert_eq!((c.size, c.members.len(), c.truncated), (n, LIMIT_MAX, true));
    }
}
