//! The ranked query (add-ranked-query D1–D11): a question in plain words
//! gives a small subgraph inside a byte budget. A pure function of one read
//! snapshot: no IO, no state across calls. Every score is a `u64` and every
//! sort ends with the node id, so the same question at the same view gives
//! the same bytes.
//!
//! The compact item shapes live here, not in `serve/tools.rs`, because the
//! budget fill measures their serialized bytes (design.md, "Deviations").

use std::collections::{BTreeMap, BTreeSet};

use gg_extract::Kind;
use serde_json::{Value, json};

use super::{Error, Result, data_rows};
use crate::graph::model::{EdgeKind, Node, NodeId, Target};
use crate::read::{Field, GraphRead, Match, NodeQuery};

/// The question keeps at most this many words (D2).
pub const MAX_WORDS: usize = 8;
/// One candidate read of a word keeps at most this many nodes (D4).
pub const CAND_MAX: usize = 2_000;
/// The lexical seeds (D5).
pub const SEED_MAX: usize = 5;
/// The meaning seeds on top of the lexical seeds (D5, D8).
pub const EXTRA_MAX: usize = 3;
pub const DEPTH_DEFAULT: usize = 2;
pub const DEPTH_MAX: usize = super::DEPTH_MAX;
/// One walk read keeps at most this many edges (D6).
pub const WALK_EDGES: usize = 2_000;
/// The walk reaches at most this many nodes, seeds included (D6).
pub const WALK_NODES: usize = 500;
pub const BUDGET_DEFAULT: usize = 2_000;
pub const BUDGET_MAX: usize = 8_000;

/// English function words (D3), sorted for `binary_search`. No code word.
const STOPWORDS: [&str; 48] = [
    "a", "about", "an", "and", "are", "as", "at", "be", "by", "can", "do", "does", "for", "from", "how", "i", "if",
    "in", "into", "is", "it", "its", "me", "my", "of", "on", "or", "our", "show", "that", "the", "their", "then",
    "there", "this", "to", "up", "was", "we", "what", "when", "where", "which", "who", "why", "will", "with", "you",
];

/// The kinds of a seed (D4); other kinds come in through the walk only.
const SEED_KINDS: [Kind; 4] = [Kind::Function, Kind::Method, Kind::Class, Kind::Variable];

/// The walked kinds (D6): node-targeted edges the extractor resolved.
pub const WALK_KINDS: [EdgeKind; 4] = [
    EdgeKind::Calls,
    EdgeKind::Reads,
    EdgeKind::Inherits,
    EdgeKind::Implements,
];

/// The order of the walked nodes (D9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bfs,
    Dfs,
}

/// The arguments of `query`, clamped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub question: String,
    /// Tokens; the byte budget is 4 times this (D9).
    pub budget: usize,
    pub depth: usize,
    pub mode: Mode,
}

impl Ask {
    pub fn new(question: String, budget: Option<usize>, depth: Option<usize>, mode: Mode) -> Ask {
        Ask {
            question,
            budget: budget.unwrap_or(BUDGET_DEFAULT).clamp(1, BUDGET_MAX),
            depth: depth.unwrap_or(DEPTH_DEFAULT).clamp(1, DEPTH_MAX),
            mode,
        }
    }
}

/// The result (D10): the seeds with their scores, the selected nodes in
/// candidate order, the edges between them as `(from, to, kind)` indexes
/// into `nodes`, sorted, and whether a limit or the budget cut something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranked {
    pub seeds: Vec<(Node, u64)>,
    pub nodes: Vec<Node>,
    pub edges: Vec<(usize, usize, EdgeKind)>,
    pub truncated: bool,
}

/// D2 steps 1 to 3: split on each non-alphanumeric character and at each
/// camel-case boundary, then lower-case each part. No filter.
pub fn split(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()) {
        let cs: Vec<char> = part.chars().collect();
        let mut start = 0;
        for i in 1..cs.len() {
            let (p, c) = (cs[i - 1], cs[i]);
            let run_end = p.is_uppercase() && cs.get(i + 1).is_some_and(|n| n.is_lowercase());
            if c.is_uppercase() && (p.is_lowercase() || p.is_numeric() || run_end) {
                out.push(cs[start..i].iter().collect::<String>().to_lowercase());
                start = i;
            }
        }
        out.push(cs[start..].iter().collect::<String>().to_lowercase());
    }
    out
}

/// The search words of a question (D2): [`split`], without words of one
/// character, stopwords, and repeats; the first [`MAX_WORDS`].
pub fn words(question: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in split(question) {
        if w.chars().count() < 2 || STOPWORDS.binary_search(&w.as_str()).is_ok() || out.contains(&w) {
            continue;
        }
        out.push(w);
        if out.len() == MAX_WORDS {
            break;
        }
    }
    out
}

/// D7: a `/` segment names a test directory, or the file stem has a test
/// prefix or suffix. The path only.
pub fn in_test_path(file: &str) -> bool {
    const DIRS: [&str; 7] = ["test", "tests", "testing", "testdata", "__tests__", "spec", "specs"];
    const ENDS: [&str; 6] = ["_test", ".test", "_spec", ".spec", "Test", "Tests"];
    if file.split('/').any(|s| DIRS.contains(&s)) {
        return true;
    }
    let name = file.rsplit('/').next().unwrap_or(file);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    stem.starts_with("test_") || ENDS.iter().any(|e| stem.ends_with(e))
}

/// The tier weight of `n` for the word `w` (D4), on lower-case text; 0 when
/// no tier holds.
fn tier(n: &Node, w: &str) -> u64 {
    let name = n.name.to_lowercase();
    if name == w {
        8
    } else if name.starts_with(w) {
        4
    } else if n.qn.split('.').any(|s| split(s).iter().any(|x| x == w)) {
        2
    } else if n.qn.to_lowercase().contains(w) {
        1
    } else {
        0
    }
}

/// D5: `ilog2((N + 1) / (df + 1)) + 1`, at least 1.
fn idf(nodes: u64, df: u64) -> u64 {
    u64::from(((nodes + 1) / (df + 1)).max(1).ilog2()) + 1
}

/// The candidate set of `w` (D4): one substring read per case variant, the
/// union by id, and whether a read passed [`CAND_MAX`].
async fn candidates<R: GraphRead>(r: &mut R, w: &str) -> Result<(BTreeMap<NodeId, Node>, bool)> {
    let mut cs = w.chars();
    let capital: String = cs
        .next()
        .map(|c| c.to_uppercase().chain(cs).collect())
        .unwrap_or_default();
    let mut variants: Vec<String> = Vec::new();
    for v in [w.to_owned(), capital, w.to_uppercase()] {
        if !variants.contains(&v) {
            variants.push(v);
        }
    }
    let (mut set, mut cut) = (BTreeMap::new(), false);
    for text in variants {
        let q = NodeQuery {
            text,
            field: Field::Any,
            mode: Match::Substring,
            kinds: SEED_KINDS.to_vec(),
            file_prefix: None,
            exclude_langs: data_rows(),
            limit: CAND_MAX + 1,
        };
        let mut hits = r.find_nodes(&q).await?;
        if hits.len() > CAND_MAX {
            hits.truncate(CAND_MAX);
            cut = true;
        }
        for n in hits {
            set.entry(n.id).or_insert(n);
        }
    }
    Ok((set, cut))
}

/// One walked node (D6): its score, its BFS depth, and its BFS parent.
#[derive(Debug)]
struct Walked {
    node: Node,
    score: u64,
    depth: usize,
    parent: NodeId,
}

/// D5 `test_half`: the one halving rule of D5 and D6.
#[derive(Clone, Copy)]
struct Half {
    /// A word of the question is `test` or `tests`.
    test_word: bool,
}

impl Half {
    fn of(self, n: &Node, s: u64) -> u64 {
        match !self.test_word && in_test_path(&n.file) {
            true => (s / 2).max(1),
            false => s,
        }
    }
}

/// The compact node item of `nodes` (D10).
pub fn node_item(n: &Node) -> Value {
    json!({"id": n.id.to_string(), "name": n.name, "kind": n.kind.as_str(), "file": n.file, "span": n.span})
}

/// The edge item of `edges` (D10): `[from index, to index, kind]`.
pub fn edge_item(e: &(usize, usize, EdgeKind)) -> Value {
    json!([e.0, e.1, e.2.as_str()])
}

fn size(v: &Value) -> usize {
    serde_json::to_vec(v).map_or(0, |b| b.len())
}

/// The ranked query (D1): seeds by score, a walk over proven edges, and the
/// fill of the budget. `extra`: the meaning seeds (D8), in rank order.
pub async fn run<R: GraphRead>(r: &mut R, ask: &Ask, extra: &[NodeId]) -> Result<Ranked> {
    let words = words(&ask.question);
    if words.is_empty() {
        return Err(Error::Arg("question has no search words".into()));
    }
    let half = Half {
        test_word: words.iter().any(|w| w == "test" || w == "tests"),
    };
    let mut truncated = false;
    let seeds = seeds(r, &words, half, extra, &mut truncated).await?;
    if seeds.is_empty() {
        return Ok(Ranked::default());
    }
    let walked = walk(r, &seeds, ask.depth, half, &mut truncated).await?;
    let order = order(&seeds, walked, ask.mode);
    let (nodes, edges) = fill(r, order, 4 * ask.budget, &mut truncated).await?;
    Ok(Ranked {
        seeds,
        nodes,
        edges,
        truncated,
    })
}

/// D4, D5: the lexical seeds by score, then node id, then the `extra` ids
/// that are no seed yet, with the lowest lexical score (1 with none).
async fn seeds<R: GraphRead>(
    r: &mut R,
    words: &[String],
    half: Half,
    extra: &[NodeId],
    truncated: &mut bool,
) -> Result<Vec<(Node, u64)>> {
    let total = r.counts().await?.nodes;
    let mut found: BTreeMap<NodeId, Node> = BTreeMap::new();
    let mut raw: BTreeMap<NodeId, u64> = BTreeMap::new();
    for w in words {
        let (cand, cut) = candidates(r, w).await?;
        *truncated |= cut;
        let weight = if cut { 1 } else { idf(total, cand.len() as u64) };
        for (id, n) in cand {
            let t = tier(&n, w);
            if t > 0 {
                *raw.entry(id).or_default() += t * weight;
                found.entry(id).or_insert(n);
            }
        }
    }
    let mut ranked: Vec<(u64, NodeId)> = raw.iter().map(|(id, s)| (half.of(&found[id], *s), *id)).collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    ranked.truncate(SEED_MAX);
    let mut seeds: Vec<(Node, u64)> = ranked
        .into_iter()
        .filter_map(|(s, id)| found.remove(&id).map(|n| (n, s)))
        .collect();
    let floor = seeds.last().map_or(1, |(_, s)| *s);
    let mut have: BTreeSet<NodeId> = seeds.iter().map(|(n, _)| n.id).collect();
    let want: Vec<NodeId> = extra.iter().copied().filter(|id| !have.contains(id)).collect();
    if !want.is_empty() {
        let mut nodes: BTreeMap<NodeId, Node> = r.nodes(&want).await?.into_iter().map(|n| (n.id, n)).collect();
        let mut added = 0;
        for id in want {
            if added == EXTRA_MAX {
                break;
            }
            if let Some(n) = nodes.remove(&id).filter(|_| have.insert(id)) {
                seeds.push((n, floor));
                added += 1;
            }
        }
    }
    seeds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.id.cmp(&b.0.id)));
    Ok(seeds)
}

/// D6: the walk from the seeds over [`WALK_KINDS`] in both directions, one
/// pair of capped reads per level. A level keeps its nodes by score, then
/// id, up to [`WALK_NODES`] in all.
async fn walk<R: GraphRead>(
    r: &mut R,
    seeds: &[(Node, u64)],
    depth: usize,
    half: Half,
    truncated: &mut bool,
) -> Result<Vec<Walked>> {
    let mut score: BTreeMap<NodeId, u64> = seeds.iter().map(|(n, s)| (n.id, *s)).collect();
    let mut walked: Vec<Walked> = Vec::new();
    let mut frontier: Vec<NodeId> = seeds.iter().map(|(n, _)| n.id).collect();
    for depth in 1..=depth {
        if frontier.is_empty() {
            break;
        }
        let targets: Vec<Target> = frontier.iter().map(|id| Target::Node(*id)).collect();
        let mut out = r.edges_from(&frontier, &WALK_KINDS, Some(WALK_EDGES + 1)).await?;
        let mut inn = r.edges_to(&targets, &WALK_KINDS, Some(WALK_EDGES + 1)).await?;
        for v in [&mut out, &mut inn] {
            if v.len() > WALK_EDGES {
                v.truncate(WALK_EDGES);
                *truncated = true;
            }
        }
        // (parent, child): the parent is a frontier node.
        let pairs = out
            .iter()
            .filter_map(|e| match e.to {
                Target::Node(t) => Some((e.from, t)),
                Target::Name(_) => None,
            })
            .chain(inn.iter().filter_map(|e| match e.to {
                Target::Node(t) => Some((t, e.from)),
                Target::Name(_) => None,
            }));
        // child -> (parent score, parent): the highest score, then the lowest id.
        let mut best: BTreeMap<NodeId, (u64, NodeId)> = BTreeMap::new();
        for (p, c) in pairs {
            if score.contains_key(&c) {
                continue;
            }
            let Some(&ps) = score.get(&p) else { continue };
            let b = best.entry(c).or_insert((ps, p));
            if ps > b.0 || (ps == b.0 && p < b.1) {
                *b = (ps, p);
            }
        }
        let ids: Vec<NodeId> = best.keys().copied().collect();
        let mut level: Vec<Walked> = r
            .nodes(&ids)
            .await?
            .into_iter()
            .map(|n| {
                let (ps, parent) = best[&n.id];
                Walked {
                    score: half.of(&n, (ps / 2).max(1)),
                    depth,
                    parent,
                    node: n,
                }
            })
            .collect();
        level.sort_by(|a, b| b.score.cmp(&a.score).then(a.node.id.cmp(&b.node.id)));
        let room = WALK_NODES.saturating_sub(score.len());
        if level.len() > room {
            level.truncate(room);
            *truncated = true;
        }
        frontier = level.iter().map(|w| w.node.id).collect();
        score.extend(level.iter().map(|w| (w.node.id, w.score)));
        walked.extend(level);
    }
    Ok(walked)
}

/// D9: the seeds, then the walked nodes by depth, score, and id (`bfs`), or
/// in the pre-order of the BFS parent forest from each seed (`dfs`).
fn order(seeds: &[(Node, u64)], mut walked: Vec<Walked>, mode: Mode) -> Vec<Node> {
    let mut order: Vec<Node> = seeds.iter().map(|(n, _)| n.clone()).collect();
    let key = |w: &Walked| (std::cmp::Reverse(w.score), w.node.id);
    match mode {
        Mode::Bfs => {
            walked.sort_by_key(|w| (w.depth, key(w)));
            order.extend(walked.into_iter().map(|w| w.node));
        }
        Mode::Dfs => {
            let mut children: BTreeMap<NodeId, Vec<Walked>> = BTreeMap::new();
            for w in walked {
                children.entry(w.parent).or_default().push(w);
            }
            // Each list in reverse order, so `pop` gives the first child.
            for v in children.values_mut() {
                v.sort_by_key(|w| std::cmp::Reverse(key(w)));
            }
            let mut stack: Vec<Walked> = Vec::new();
            for (n, _) in seeds {
                stack.extend(children.remove(&n.id).unwrap_or_default());
                while let Some(w) = stack.pop() {
                    stack.extend(children.remove(&w.node.id).unwrap_or_default());
                    order.push(w.node);
                }
            }
        }
    }
    order
}

/// D9: one unlimited read of the walk-kind edges of the candidates, then
/// the candidates in order until the next one does not fit `max` bytes. A
/// candidate costs its node item and each new edge item to a node already
/// added (itself too), each plus 1 for the comma.
async fn fill<R: GraphRead>(
    r: &mut R,
    order: Vec<Node>,
    max: usize,
    truncated: &mut bool,
) -> Result<(Vec<Node>, Vec<(usize, usize, EdgeKind)>)> {
    let ids: Vec<NodeId> = order.iter().map(|n| n.id).collect();
    let cands: BTreeSet<NodeId> = ids.iter().copied().collect();
    let mut by_node: BTreeMap<NodeId, Vec<(NodeId, NodeId, EdgeKind)>> = BTreeMap::new();
    for e in r.edges_from(&ids, &WALK_KINDS, None).await? {
        let Target::Node(t) = e.to else { continue };
        if !cands.contains(&t) {
            continue;
        }
        by_node.entry(e.from).or_default().push((e.from, t, e.kind));
        if t != e.from {
            by_node.entry(t).or_default().push((e.from, t, e.kind));
        }
    }
    let (mut used, mut index) = (0, BTreeMap::<NodeId, usize>::new());
    let (mut nodes, mut edges) = (Vec::new(), Vec::new());
    for n in order {
        let i = nodes.len();
        let at = |id: NodeId| if id == n.id { Some(i) } else { index.get(&id).copied() };
        let new: Vec<(usize, usize, EdgeKind)> = by_node
            .get(&n.id)
            .into_iter()
            .flatten()
            .filter_map(|(f, t, k)| Some((at(*f)?, at(*t)?, *k)))
            .collect();
        let cost = size(&node_item(&n)) + 1 + new.iter().map(|e| size(&edge_item(e)) + 1).sum::<usize>();
        if used + cost > max {
            *truncated = true;
            break;
        }
        used += cost;
        index.insert(n.id, i);
        nodes.push(n);
        edges.extend(new);
    }
    edges.sort();
    Ok((nodes, edges))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::model::{Edge, Graph};
    use gg_extract::NodeKey;

    fn node(kind: Kind, file: &str, qn: &str) -> Node {
        let name = qn.rsplit('.').next().unwrap();
        Node::new(
            NodeKey::new(kind, file, qn, ""),
            name.into(),
            "x".into(),
            [1, 2],
            [0; 16],
            true,
        )
    }

    fn f(file: &str, qn: &str) -> Node {
        node(Kind::Function, file, qn)
    }

    fn graph(nodes: &[Node], edges: &[(&Node, &Node)]) -> Graph {
        let mut g = Graph::default();
        for n in nodes {
            g.nodes.insert(n.id, n.clone());
        }
        for (a, b) in edges {
            g.edges.insert(Edge {
                kind: EdgeKind::Calls,
                from: a.id,
                to: Target::Node(b.id),
            });
        }
        g
    }

    fn ask(q: &str, depth: usize, mode: Mode) -> Ask {
        Ask::new(q.into(), None, Some(depth), mode)
    }

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    fn run_on(g: &Graph, a: &Ask) -> Result<Ranked> {
        block(run(&mut &*g, a, &[]))
    }

    fn qns(v: &[Node]) -> Vec<&str> {
        v.iter().map(|n| n.qn.as_str()).collect()
    }

    fn score_of(r: &Ranked, qn: &str) -> u64 {
        r.seeds.iter().find(|(n, _)| n.qn == qn).map(|(_, s)| *s).unwrap()
    }

    #[test]
    fn stopwords_are_sorted() {
        assert!(STOPWORDS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn word_split() {
        assert_eq!(words("how does the Watcher stop"), ["watcher", "stop"]);
        assert_eq!(split("HTTPServer"), ["http", "server"]);
        assert_eq!(split("write_delta"), ["write", "delta"]);
        assert_eq!(split("utf8Decode"), ["utf8", "decode"]);
        assert_eq!(split("stopNow"), ["stop", "now"]);
        assert!(words("how is it a").is_empty());
        assert_eq!(words("stop STOP stop x"), ["stop"]);
        assert_eq!(words("a1 b2 c3 d4 e5 f6 g7 h8 i9 j0").len(), MAX_WORDS);
    }

    #[test]
    fn tiers_best_wins() {
        let exact = f("a.rs", "m.stop");
        let prefix = f("a.rs", "m.stopping");
        let segment = f("a.rs", "m.stop_now.go");
        let sub = f("a.rs", "m.nonstop");
        assert_eq!(tier(&exact, "stop"), 8);
        assert_eq!(tier(&prefix, "stop"), 4);
        assert_eq!(tier(&segment, "stop"), 2);
        assert_eq!(tier(&sub, "stop"), 1);
        assert_eq!(tier(&node(Kind::Method, "a.rs", "m.Watcher.stop"), "watcher"), 2);
        let g = graph(&[exact, prefix, segment, sub], &[]);
        let r = run_on(&g, &ask("stop", 1, Mode::Bfs)).unwrap();
        assert_eq!(qns(&r.nodes), ["m.stop", "m.stopping", "m.stop_now.go", "m.nonstop"]);
    }

    #[test]
    fn idf_rare_word_outweighs_common_word() {
        assert_eq!(idf(1_000, 0), 10);
        assert_eq!(idf(1_000, 1_000), 1);
        assert_eq!(idf(0, 5), 1, "no ilog2 of 0");
        // `get` is in 40 names, `quux` in one: the `quux` node wins.
        let mut nodes: Vec<Node> = (0..40).map(|i| f("a.rs", &format!("m.get{i:02}"))).collect();
        nodes.push(f("a.rs", "m.quuxy"));
        let r = run_on(&graph(&nodes, &[]), &ask("get quux", 1, Mode::Bfs)).unwrap();
        assert_eq!(r.seeds[0].0.qn, "m.quuxy");
    }

    #[test]
    fn ties_by_node_id() {
        let (a, b) = (f("a.rs", "a.stop"), f("b.rs", "b.stop"));
        let r = run_on(&graph(&[a.clone(), b.clone()], &[]), &ask("stop", 1, Mode::Bfs)).unwrap();
        let mut want = [a.id, b.id];
        want.sort();
        assert_eq!(r.seeds.iter().map(|(n, _)| n.id).collect::<Vec<_>>(), want);
        assert_eq!(r.seeds[0].1, r.seeds[1].1);
    }

    #[test]
    fn test_paths_halve() {
        assert!(in_test_path("tests/watch.rs"));
        assert!(in_test_path("src/a/__tests__/x.ts"));
        assert!(in_test_path("pkg/watch_test.go"));
        assert!(in_test_path("test_watch.py"));
        assert!(in_test_path("src/a.spec.ts"));
        assert!(in_test_path("src/WatchTest.java"));
        assert!(!in_test_path("src/watch.rs"));
        assert!(!in_test_path("src/contest.rs"));
        assert!(!in_test_path("src/latest.rs"));
        let g = graph(
            &[f("src/watch.rs", "watch.stop"), f("tests/watch.rs", "watch_t.stop")],
            &[],
        );
        let r = run_on(&g, &ask("stop", 1, Mode::Bfs)).unwrap();
        assert!(score_of(&r, "watch.stop") > score_of(&r, "watch_t.stop"));
        let r = run_on(&g, &ask("stop test", 1, Mode::Bfs)).unwrap();
        assert_eq!(score_of(&r, "watch.stop"), score_of(&r, "watch_t.stop"));
    }

    /// D15: a seed with score 40 has a `src` child with score 20 and a
    /// `tests` child with score 10; a score of 1 stays 1.
    #[test]
    fn walked_score_halves() {
        let seed = f("src/a.rs", "a.zap");
        let (src, tst) = (f("src/b.rs", "b.one"), f("tests/c.rs", "c.two"));
        let g = graph(
            &[seed.clone(), src.clone(), tst.clone()],
            &[(&seed, &src), (&tst, &seed)],
        );
        let half = Half { test_word: false };
        let mut t = false;
        let w = block(walk(&mut &g, &[(seed.clone(), 40)], 1, half, &mut t)).unwrap();
        let got: BTreeMap<&str, (u64, usize, NodeId)> = w
            .iter()
            .map(|w| (w.node.qn.as_str(), (w.score, w.depth, w.parent)))
            .collect();
        assert_eq!(got["b.one"], (20, 1, seed.id));
        assert_eq!(got["c.two"], (10, 1, seed.id));
        let w = block(walk(&mut &g, &[(seed.clone(), 1)], 1, half, &mut t)).unwrap();
        assert!(w.iter().all(|w| w.score == 1), "{w:?}");
        assert!(!t);
    }

    #[test]
    fn cut_word_gets_idf_one() {
        let mut all: Vec<Node> = (0..CAND_MAX + 5).map(|i| f("a.rs", &format!("m.common{i}"))).collect();
        all.push(f("a.rs", "m.zz_rare"));
        let g = graph(&all, &[]);
        let r = run_on(&g, &ask("common", 1, Mode::Bfs)).unwrap();
        assert!(r.truncated);
        assert_eq!(r.seeds[0].1, 4, "prefix tier 4 times idf 1");
        // The rare word outranks the cut word.
        let r = run_on(&g, &ask("common rare", 1, Mode::Bfs)).unwrap();
        assert_eq!(r.seeds[0].0.qn, "m.zz_rare");
    }

    /// Two chains from one seed, `s -> a1 -> a2` and `s -> b1 -> b2`, and
    /// `x`, which `b1` reaches at depth 2 and `a2` at depth 3.
    fn chains() -> (Graph, Vec<Node>) {
        let s = f("a.rs", "m.seedy");
        let n = |q: &str| f("a.rs", &format!("m.{q}"));
        let (a1, a2, b1, b2, x) = (n("a1"), n("a2"), n("b1"), n("b2"), n("x"));
        let g = graph(
            &[s.clone(), a1.clone(), a2.clone(), b1.clone(), b2.clone(), x.clone()],
            &[(&s, &a1), (&a1, &a2), (&s, &b1), (&b1, &b2), (&a2, &x), (&b1, &x)],
        );
        (g, vec![s, a1, a2, b1, b2, x])
    }

    #[test]
    fn bfs_and_dfs_orders() {
        let (g, v) = chains();
        let [s, a1, a2, b1, b2, x] = &v[..] else { unreachable!() };
        let bfs = run_on(&g, &ask("seedy", 3, Mode::Bfs)).unwrap();
        let dfs = run_on(&g, &ask("seedy", 3, Mode::Dfs)).unwrap();
        fn by_id(mut v: Vec<&Node>) -> Vec<&Node> {
            v.sort_by_key(|n| n.id);
            v
        }
        let mut want_bfs = vec![s];
        want_bfs.extend(by_id(vec![a1, b1]));
        want_bfs.extend(by_id(vec![a2, b2, x]));
        assert_eq!(bfs.nodes.iter().collect::<Vec<_>>(), want_bfs);
        // DFS: `x` comes under its BFS parent `b1`, at depth 2.
        let kids = |p: &Node| if p.id == a1.id { vec![a2] } else { by_id(vec![b2, x]) };
        let mut want_dfs = vec![s];
        for p in by_id(vec![a1, b1]) {
            want_dfs.push(p);
            want_dfs.extend(kids(p));
        }
        assert_eq!(dfs.nodes.iter().collect::<Vec<_>>(), want_dfs);
        assert_ne!(want_bfs, want_dfs);
    }

    #[test]
    fn depth_and_walk_limit() {
        let (g, _) = chains();
        assert_eq!(run_on(&g, &ask("seedy", 1, Mode::Bfs)).unwrap().nodes.len(), 3);
        assert_eq!(run_on(&g, &ask("seedy", 2, Mode::Bfs)).unwrap().nodes.len(), 6);
        let s = f("a.rs", "m.hub");
        let kids: Vec<Node> = (0..WALK_NODES + 10).map(|i| f("b.rs", &format!("k.k{i}"))).collect();
        let mut all = vec![s.clone()];
        all.extend(kids.iter().cloned());
        let edges: Vec<(&Node, &Node)> = kids.iter().map(|k| (&s, k)).collect();
        let g = graph(&all, &edges);
        let mut t = false;
        let w = block(walk(&mut &g, &[(s, 8)], 1, Half { test_word: false }, &mut t)).unwrap();
        assert_eq!(w.len(), WALK_NODES - 1, "the seed counts");
        assert!(t);
    }

    #[test]
    fn self_edge_is_kept() {
        let s = f("a.rs", "m.recur");
        let r = run_on(
            &graph(std::slice::from_ref(&s), &[(&s, &s)]),
            &ask("recur", 1, Mode::Bfs),
        )
        .unwrap();
        assert_eq!(r.edges, vec![(0, 0, EdgeKind::Calls)]);
    }

    #[test]
    fn budget_bounds_the_bytes_and_runs_are_deterministic() {
        let s = f("a.rs", "m.stop");
        let kids: Vec<Node> = (0..300)
            .map(|i| f("src/b.rs", &format!("k.child_number_{i}")))
            .collect();
        let mut all = vec![s.clone()];
        all.extend(kids.iter().cloned());
        let mut edges: Vec<(&Node, &Node)> = kids.iter().map(|k| (&s, k)).collect();
        edges.extend(kids.windows(2).map(|w| (&w[0], &w[1])));
        let g = graph(&all, &edges);
        let a = Ask::new("stop".into(), Some(500), None, Mode::Bfs);
        let r = run_on(&g, &a).unwrap();
        let len = |v: Vec<Value>| serde_json::to_vec(&v).unwrap().len();
        let bytes = len(r.nodes.iter().map(node_item).collect()) + len(r.edges.iter().map(edge_item).collect());
        assert!(bytes <= 2_004, "{bytes}");
        assert!(bytes > 1_500, "the fill uses the budget: {bytes}");
        assert!(r.truncated);
        assert!(!r.edges.is_empty());
        assert_eq!(r, run_on(&g, &a).unwrap());
    }

    #[test]
    fn errors_and_empty() {
        let g = graph(&[f("a.rs", "m.stop")], &[]);
        let e = run_on(&g, &ask("how is it", 1, Mode::Bfs)).unwrap_err();
        assert_eq!(e.to_string(), "question has no search words");
        assert_eq!(run_on(&g, &ask("zebra", 1, Mode::Bfs)).unwrap(), Ranked::default());
    }

    #[test]
    fn extra_seeds() {
        let (a, b, c) = (f("a.rs", "m.stop"), f("b.rs", "m.other"), f("c.rs", "m.third"));
        let g = graph(&[a.clone(), b.clone(), c.clone()], &[]);
        let missing = NodeId([0xee; 16]);
        let r = block(run(&mut &g, &ask("stop", 1, Mode::Bfs), &[a.id, missing, b.id, b.id])).unwrap();
        assert_eq!(r.seeds.len(), 2, "b once, the missing id dropped: {:?}", r.seeds);
        assert_eq!(
            r.seeds[0].1, r.seeds[1].1,
            "an extra seed gets the lowest lexical score"
        );
        let r = block(run(&mut &g, &ask("zebra", 1, Mode::Bfs), &[c.id])).unwrap();
        assert_eq!(r.seeds, vec![(c, 1)]);
    }
}
