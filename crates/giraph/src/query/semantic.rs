//! `semantic_search` (add-embedding-store D11): one function for the command
//! `giraph search` and the MCP tool. The join of vector keys with the live
//! nodes of the view, the widening, and the order run here, not in a
//! database, so they do not depend on the backend. The distances and the
//! candidate set do (finding E10).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::embed::key::{EMBEDDABLE, emb_key};
use crate::graph::model::{Node, Records};
use crate::read::{self, Field, GraphRead, Match, NodeQuery};
use crate::store::vector::{self, EmbKey, VectorStore};

/// Candidates per result, and the widening factor and count (D11 step 2).
const OVERSAMPLE: usize = 8;
const WIDEN: usize = 4;
const WIDENINGS: usize = 2;

#[derive(Debug)]
pub enum Error {
    Read(read::Error),
    Vector(vector::Error),
    /// The view changed during the key scan (finding E15).
    IndexChanged,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => e.fmt(f),
            Error::Vector(e) => e.fmt(f),
            Error::IndexChanged => f.write_str("index changed; retry"),
        }
    }
}

impl std::error::Error for Error {}

impl From<read::Error> for Error {
    fn from(e: read::Error) -> Error {
        Error::Read(e)
    }
}

impl From<vector::Error> for Error {
    fn from(e: vector::Error) -> Error {
        Error::Vector(e)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub node: Node,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// The coverage row of the graph commit exists (D5).
    Covered,
    Gap,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Semantic {
    pub hits: Vec<Hit>,
    /// Fewer than `k` hits after the last widening.
    pub exhausted: bool,
    pub coverage: Coverage,
    /// With a working delta: its embeddable added nodes that have no vector.
    pub unembedded_working_nodes: Option<usize>,
}

/// The fingerprint and the coverage key of a search.
pub struct Space<'a> {
    pub model_fp: &'a str,
    pub graph_root: &'a str,
    pub graph_rev: &'a str,
}

/// Up to `k` live nodes of `read` nearest to `query`, by distance, then node
/// id. `working` is the working delta when `read` applies it.
pub async fn semantic_search<R: GraphRead, V: VectorStore>(
    read: &mut R,
    vectors: &V,
    query: &[f32],
    k: usize,
    space: &Space<'_>,
    working: Option<&Records>,
) -> Result<Semantic, Error> {
    // Step 1: the key map of the embeddable live nodes.
    let total = usize::try_from(read.counts().await?.nodes).unwrap_or(usize::MAX);
    let nodes = read
        .find_nodes(&NodeQuery {
            text: String::new(),
            field: Field::Qn,
            mode: Match::Prefix,
            kinds: EMBEDDABLE.to_vec(),
            file_prefix: None,
            exclude_langs: vec![],
            limit: total.saturating_add(1),
        })
        .await?;
    if nodes.len() > total {
        return Err(Error::IndexChanged);
    }
    let mut live: BTreeMap<EmbKey, Vec<Node>> = BTreeMap::new();
    for n in nodes {
        live.entry(emb_key(&n)).or_default().push(n);
    }
    // Step 2: oversample, then widen.
    let mut hits = Vec::new();
    let mut limit = k.saturating_mul(OVERSAMPLE);
    for round in 0..=WIDENINGS {
        if k == 0 || live.is_empty() {
            break;
        }
        let cand = vectors.nearest(space.model_fp, query, limit).await?;
        hits = cand
            .iter()
            .flat_map(|(key, d)| {
                live.get(key).into_iter().flatten().map(|n| Hit {
                    node: n.clone(),
                    distance: *d,
                })
            })
            .collect();
        // The store has no more rows, or enough hits.
        if hits.len() >= k || cand.len() < limit || round == WIDENINGS {
            break;
        }
        limit = limit.saturating_mul(WIDEN);
    }
    // Step 3.
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.node.id.cmp(&b.node.id)));
    hits.truncate(k);
    let exhausted = hits.len() < k;
    // Step 4.
    let coverage = if vectors
        .rev_done(space.graph_root, space.graph_rev, space.model_fp)
        .await?
    {
        Coverage::Covered
    } else {
        Coverage::Gap
    };
    // Step 5.
    let unembedded_working_nodes = match working {
        None => None,
        Some(w) => {
            let added: Vec<EmbKey> = w
                .add_nodes
                .values()
                .filter(|n| EMBEDDABLE.contains(&n.kind))
                .map(emb_key)
                .collect();
            let absent: BTreeSet<EmbKey> = vectors.absent_keys(space.model_fp, &added).await?.into_iter().collect();
            Some(added.iter().filter(|k| absent.contains(*k)).count())
        }
    };
    Ok(Semantic {
        hits,
        exhausted,
        coverage,
        unembedded_working_nodes,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use gg_extract::{Kind, NodeKey};

    use super::*;
    use crate::graph::diff::diff;
    use crate::graph::model::Graph;
    use crate::store::memory::MemStore;
    use crate::store::{IndexStore, SlotKey, WriteTxn};

    /// Returns `rows` in order; records each `nearest` limit.
    struct Fake {
        rows: Vec<(EmbKey, f32)>,
        limits: Mutex<Vec<usize>>,
    }

    impl VectorStore for Fake {
        async fn ensure_schema(&self, _: u32, _: &str) -> vector::Result<()> {
            Ok(())
        }
        async fn absent_keys(&self, _: &str, keys: &[EmbKey]) -> vector::Result<Vec<EmbKey>> {
            Ok(keys
                .iter()
                .filter(|k| !self.rows.iter().any(|(r, _)| r == *k))
                .copied()
                .collect())
        }
        async fn insert(&self, _: &str, _: &[(EmbKey, Vec<f32>)]) -> vector::Result<()> {
            Ok(())
        }
        async fn mark_rev(&self, _: &str, _: &str, _: &str) -> vector::Result<()> {
            Ok(())
        }
        async fn rev_done(&self, _: &str, rev: &str, _: &str) -> vector::Result<bool> {
            Ok(rev == "covered")
        }
        async fn nearest(&self, _: &str, _: &[f32], limit: usize) -> vector::Result<Vec<(EmbKey, f32)>> {
            self.limits.lock().unwrap().push(limit);
            Ok(self.rows.iter().take(limit).copied().collect())
        }
    }

    fn func(qn: &str, body: u8) -> Node {
        Node::new(
            NodeKey::new(Kind::Function, "a.py", qn, ""),
            qn.into(),
            "Function".into(),
            [1, 2],
            [body; 16],
            true,
        )
    }

    async fn store(nodes: &[Node]) -> (MemStore, SlotKey) {
        let mut g = Graph::default();
        for n in nodes {
            g.nodes.insert(n.id, n.clone());
        }
        let (s, slot) = (
            MemStore::default(),
            SlotKey {
                ns: "t".into(),
                worktree: "main".into(),
            },
        );
        let mut w = s.write(&slot).await.unwrap();
        w.put(&diff(&Graph::default(), &g)).await.unwrap();
        w.commit().await.unwrap();
        (s, slot)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn order_widening_and_exhausted() {
        let (f, g, h) = (func("a.f", 1), func("a.g", 2), func("a.h", 3));
        // Two nodes with one key: both are returned.
        let mut h2 = func("a.h", 3);
        h2.file = "b.py".into();
        h2.id = crate::graph::model::NodeId::of(&h2.key());
        let (s, slot) = store(&[f.clone(), g.clone(), h.clone(), h2.clone()]).await;
        // 20 dead keys first, so the first ask (k × 8 = 16) finds nothing.
        let mut rows: Vec<(EmbKey, f32)> = (0..20u8).map(|i| ([100 + i; 16], 0.01 * f32::from(i))).collect();
        rows.push((emb_key(&g), 0.5));
        rows.push((emb_key(&h), 0.3));
        rows.push((emb_key(&f), 0.5));
        let v = Fake {
            rows,
            limits: Mutex::default(),
        };
        let space = Space {
            model_fp: "fp",
            graph_root: "r",
            graph_rev: "covered",
        };
        let mut r = s.read(&slot).await.unwrap();
        let res = semantic_search(&mut r, &v, &[0.0], 2, &space, None).await.unwrap();
        assert_eq!(*v.limits.lock().unwrap(), [16, 64]);
        let ids: Vec<_> = res.hits.iter().map(|h| h.node.id).collect();
        let mut want = [h.id, h2.id];
        want.sort();
        assert_eq!(ids, want);
        assert!(!res.exhausted);
        assert_eq!(res.coverage, Coverage::Covered);
        // k larger than the live set: exhausted, ties by node id.
        let res = semantic_search(
            &mut r,
            &v,
            &[0.0],
            10,
            &Space {
                graph_rev: "x",
                ..space
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(res.hits.len(), 4);
        assert!(res.exhausted);
        assert_eq!(res.coverage, Coverage::Gap);
        let (a, b) = (&res.hits[2].node, &res.hits[3].node);
        assert!(a.id < b.id && [f.id, g.id].contains(&a.id));
        // A working delta: one added function without a vector.
        let mut w = Records::default();
        let new = func("a.k", 9);
        w.add_nodes.insert(new.id, new);
        w.add_nodes.insert(f.id, f.clone());
        let res = semantic_search(
            &mut r,
            &v,
            &[0.0],
            1,
            &Space {
                graph_rev: "x",
                ..space
            },
            Some(&w),
        )
        .await
        .unwrap();
        assert_eq!(res.unembedded_working_nodes, Some(1));
    }
}
