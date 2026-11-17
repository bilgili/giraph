//! Deterministic communities (add-community-detection D2 to D5, D10): the
//! input graph, a Leiden run with integer gains and no random choice, the
//! label rule, the cohesion score, and the bridge rule.
//!
//! Pure and synchronous: no IO, no store. The input is the [`Projection`] of
//! `query::analysis::load`. This module uses `Vec`, `BTreeMap`, and
//! `BTreeSet` only, and every loop runs in node id order, so the same input
//! gives the same bytes on every target.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::analysis::{Link, Projection, SYMBOL_KINDS};
use super::model::{Edge, EdgeKind, NodeId, Target};

/// The edge kinds of the input graph (D2). `IMPORTS` joins two `Module`
/// nodes only, so it cannot join two members.
pub const COMMUNITY_KINDS: [EdgeKind; 4] = [
    EdgeKind::Calls,
    EdgeKind::Implements,
    EdgeKind::Inherits,
    EdgeKind::Reads,
];

/// A pass stops after this many levels (D3).
const LEVELS_MAX: usize = 32;

/// The run stops after this many passes (D3).
const PASSES_MAX: u64 = 16;

/// The pass budget in input links times passes (D3, D9): one pass costs
/// about one second per 600,000 links in a release build.
const PASS_WORK_MAX: u64 = 1_200_000;

/// D3: the pass cap for `links` input links, from 1 to `PASSES_MAX`.
// ponytail: a graph above PASS_WORK_MAX / 2 links gets one or two passes and
// can keep an improving move; a cheaper later pass (only the communities
// that changed) lifts the ceiling if large repositories need it.
fn passes_max(links: u64) -> u64 {
    (PASS_WORK_MAX / links.max(1)).clamp(1, PASSES_MAX)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Communities {
    /// Sorted by size, largest first, then by id.
    pub list: Vec<Community>,
    /// Sorted by the bridge rule of D5.
    pub bridges: Vec<Bridge>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Community {
    /// The lowest node id of the members.
    pub id: NodeId,
    pub label: String,
    /// By internal degree, highest first, then by id.
    pub members: Vec<NodeId>,
    /// The input links inside the community, in canonical edge order.
    pub internal_edges: Vec<Edge>,
    /// Rounded to 3 decimals.
    pub cohesion: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bridge {
    pub edge: Edge,
    pub from_community: NodeId,
    pub to_community: NodeId,
    /// Input links between the two communities, in either direction.
    pub pair_edges: u64,
    /// size(from_community) * size(to_community).
    pub score: u64,
}

impl Bridge {
    /// The `to` node of `edge`: an input link joins two nodes (D2), so
    /// `finish` builds every bridge edge with `Target::Node`.
    pub fn to(&self) -> NodeId {
        match self.edge.to {
            Target::Node(t) => t,
            Target::Name(_) => unreachable!("a bridge joins two nodes"),
        }
    }
}

impl Communities {
    /// The community with id `id`.
    pub fn get(&self, id: &NodeId) -> Option<&Community> {
        self.list.iter().find(|c| c.id == *id)
    }
}

/// One level of the run: an undirected weighted graph without self-loops.
/// The self-loop weight of an aggregate counts in `deg` only (D3).
#[derive(Clone)]
struct Level {
    /// Sorted by neighbour, no duplicate, no self-loop.
    adj: Vec<Vec<(u32, u64)>>,
    deg: Vec<u64>,
}

/// The communities of `p` (D2 to D5).
pub fn detect(p: &Projection) -> Communities {
    // D2: the input links, and the vertices in index (node id) order.
    let sym = |i: u32| SYMBOL_KINDS.contains(&p.nodes[i as usize].kind);
    let input: Vec<Link> = p
        .links
        .iter()
        .filter(|l| COMMUNITY_KINDS.contains(&l.kind) && l.from != l.to && sym(l.from) && sym(l.to))
        .copied()
        .collect();
    let verts: Vec<u32> = input
        .iter()
        .flat_map(|l| [l.from, l.to])
        .collect::<BTreeSet<u32>>()
        .into_iter()
        .collect();
    let local = |i: u32| verts.binary_search(&i).unwrap_or_else(|_| unreachable!()) as u32;
    let mut pairs: Vec<(u32, u32)> = input
        .iter()
        .flat_map(|l| {
            let (a, b) = (local(l.from), local(l.to));
            [(a, b), (b, a)]
        })
        .collect();
    pairs.sort_unstable();
    let mut g = Level {
        adj: vec![Vec::new(); verts.len()],
        deg: vec![0; verts.len()],
    };
    for (a, b) in pairs {
        let row = &mut g.adj[a as usize];
        match row.last_mut() {
            Some((n, w)) if *n == b => *w += 1,
            _ => row.push((b, 1)),
        }
        g.deg[a as usize] += 1;
    }
    let comm = leiden(g);
    finish(p, &input, &verts, &comm)
}

/// D3: the passes of the run. Each pass starts at level 0 from the
/// partition of the last pass, relabelled in vertex order, until the
/// partition stops changing. Returns the community label of each vertex.
fn leiden(g: Level) -> Vec<u32> {
    let mut part: Vec<u32> = (0..g.adj.len() as u32).collect();
    let links = g.deg.iter().sum::<u64>() / 2;
    for _ in 0..passes_max(links) {
        let next = relabel(&pass(g.clone(), part.clone()));
        if next == part {
            break;
        }
        part = next;
    }
    part
}

/// Labels `0..k` in the order of the lowest vertex of each community.
fn relabel(comm: &[u32]) -> Vec<u32> {
    let mut to: BTreeMap<u32, u32> = BTreeMap::new();
    comm.iter()
        .map(|&c| {
            let next = to.len() as u32;
            *to.entry(c).or_insert(next)
        })
        .collect()
}

/// D3: one pass, the levels from the start partition `comm` of level 0.
fn pass(mut g: Level, mut comm: Vec<u32>) -> Vec<u32> {
    let m2: i128 = g.deg.iter().map(|&d| d as i128).sum();
    // The vertex of the current level of each vertex of level 0.
    let mut of: Vec<u32> = (0..g.adj.len() as u32).collect();
    for level in 0..LEVELS_MAX {
        local_moving(&g, &mut comm, m2);
        if comm.iter().collect::<BTreeSet<_>>().len() == g.adj.len() {
            break;
        }
        let refined = refine(&g, &comm, m2);
        let (next, map, start) = aggregate(&g, &refined, &comm);
        for o in &mut of {
            *o = map[*o as usize];
        }
        g = next;
        // At the cap, each refined (so connected) aggregate is a community.
        comm = if level + 1 == LEVELS_MAX {
            (0..g.adj.len() as u32).collect()
        } else {
            start
        };
    }
    of.iter().map(|&v| comm[v as usize]).collect()
}

/// D3 step 1. `comm` holds labels below the vertex count.
fn local_moving(g: &Level, comm: &mut [u32], m2: i128) {
    let n = g.adj.len();
    let mut tot = vec![0i128; n];
    let mut size = vec![0u32; n];
    for v in 0..n {
        tot[comm[v] as usize] += g.deg[v] as i128;
        size[comm[v] as usize] += 1;
    }
    let mut free: BTreeSet<u32> = (0..n as u32).filter(|&c| size[c as usize] == 0).collect();
    let mut queue: VecDeque<u32> = (0..n as u32).collect();
    let mut queued = vec![true; n];
    while let Some(v) = queue.pop_front() {
        let v = v as usize;
        queued[v] = false;
        let (cur, kv) = (comm[v], g.deg[v] as i128);
        let mut w: BTreeMap<u32, i128> = BTreeMap::new();
        for &(u, x) in &g.adj[v] {
            *w.entry(comm[u as usize]).or_default() += x as i128;
        }
        tot[cur as usize] -= kv;
        size[cur as usize] -= 1;
        let gain = |c: u32, wc: i128| m2 * wc - kv * tot[c as usize];
        let stay = gain(cur, w.get(&cur).copied().unwrap_or(0));
        // The highest gain, then the lowest label. An empty community is a
        // candidate only when `v` does not leave one behind.
        let mut best: Option<(i128, u32)> = None;
        let mut consider = |c: u32, g: i128| {
            if best.is_none_or(|(bg, bc)| g > bg || (g == bg && c < bc)) {
                best = Some((g, c));
            }
        };
        for (&c, &wc) in w.iter().filter(|(c, _)| **c != cur) {
            consider(c, gain(c, wc));
        }
        if size[cur as usize] > 0
            && let Some(&e) = free.first()
        {
            consider(e, 0);
        }
        let to = match best {
            Some((bg, c)) if bg > stay => c,
            _ => cur,
        };
        tot[to as usize] += kv;
        size[to as usize] += 1;
        if to == cur {
            continue;
        }
        comm[v] = to;
        free.remove(&to);
        if size[cur as usize] == 0 {
            free.insert(cur);
        }
        for &(u, _) in &g.adj[v] {
            if !queued[u as usize] && comm[u as usize] != to {
                queued[u as usize] = true;
                queue.push_back(u);
            }
        }
    }
}

/// D3 step 2: the refined partition inside each community of `comm`. A
/// refined label is the vertex that its community started from.
fn refine(g: &Level, comm: &[u32], m2: i128) -> Vec<u32> {
    let n = g.adj.len();
    let mut tot_s = vec![0i128; n];
    let mut groups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for v in 0..n {
        tot_s[comm[v] as usize] += g.deg[v] as i128;
        groups.entry(comm[v]).or_default().push(v as u32);
    }
    // The order of the lowest vertex of each community.
    let mut order: Vec<&Vec<u32>> = groups.values().collect();
    order.sort_by_key(|s| s[0]);
    let mut r: Vec<u32> = (0..n as u32).collect();
    let mut sigma: Vec<i128> = g.deg.iter().map(|&d| d as i128).collect();
    let mut size = vec![1u32; n];
    // w(T, S - T) of each refined community T.
    let mut ext: Vec<i128> = (0..n)
        .map(|v| {
            g.adj[v]
                .iter()
                .filter(|(u, _)| comm[*u as usize] == comm[v])
                .map(|&(_, x)| x as i128)
                .sum()
        })
        .collect();
    for s in order {
        let ss = tot_s[comm[s[0] as usize] as usize];
        for &v in s {
            let v = v as usize;
            let kv = g.deg[v] as i128;
            if r[v] != v as u32 || size[v] != 1 || m2 * ext[v] < kv * (ss - kv) {
                continue;
            }
            let mut w: BTreeMap<u32, i128> = BTreeMap::new();
            for &(u, x) in &g.adj[v] {
                if comm[u as usize] == comm[v] {
                    *w.entry(r[u as usize]).or_default() += x as i128;
                }
            }
            let mut best: Option<(i128, u32, i128)> = None;
            for (&t, &wt) in &w {
                let st = sigma[t as usize];
                if m2 * ext[t as usize] < st * (ss - st) {
                    continue;
                }
                let gain = m2 * wt - kv * st;
                if gain >= 0 && best.is_none_or(|(bg, _, _)| gain > bg) {
                    best = Some((gain, t, wt));
                }
            }
            if let Some((_, t, wt)) = best {
                let t = t as usize;
                r[v] = t as u32;
                ext[t] += ext[v] - 2 * wt;
                sigma[t] += kv;
                size[t] += 1;
                size[v] = 0;
            }
        }
    }
    r
}

/// D3 step 3: one vertex per refined community, in the order of its lowest
/// member. Returns the new level, the new vertex of each old vertex, and the
/// start partition (the communities of step 1), relabelled from 0.
fn aggregate(g: &Level, refined: &[u32], comm: &[u32]) -> (Level, Vec<u32>, Vec<u32>) {
    let n = g.adj.len();
    let mut id_of = vec![u32::MAX; n];
    let mut map = vec![0u32; n];
    let mut start = Vec::new();
    let mut label = BTreeMap::new();
    for v in 0..n {
        let r = refined[v] as usize;
        if id_of[r] == u32::MAX {
            id_of[r] = start.len() as u32;
            let next = label.len() as u32;
            start.push(*label.entry(comm[v]).or_insert(next));
        }
        map[v] = id_of[r];
    }
    let k = start.len();
    let mut rows: Vec<BTreeMap<u32, u64>> = vec![BTreeMap::new(); k];
    let mut deg = vec![0u64; k];
    for v in 0..n {
        let a = map[v];
        deg[a as usize] += g.deg[v];
        for &(u, x) in &g.adj[v] {
            let b = map[u as usize];
            if a != b {
                *rows[a as usize].entry(b).or_default() += x;
            }
        }
    }
    let adj = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    (Level { adj, deg }, map, start)
}

/// The longest common prefix of whole `.` segments (D4), or "".
fn common_prefix(qns: &[&str]) -> String {
    let mut it = qns.iter();
    let Some(first) = it.next() else { return String::new() };
    let mut pre: Vec<&str> = first.split('.').collect();
    for q in it {
        let n = pre.iter().zip(q.split('.')).take_while(|(a, b)| *a == b).count();
        pre.truncate(n);
    }
    pre.join(".")
}

/// D4: `internal_pairs / (n * (n - 1))`, rounded to 3 decimals; 0 for one
/// node.
fn cohesion(internal_pairs: u64, n: u64) -> f64 {
    if n < 2 {
        return 0.0;
    }
    let x = internal_pairs as f64 / (n * (n - 1)) as f64;
    (x * 1000.0).round() / 1000.0
}

/// D4, D5: the result model from the label of each vertex.
fn finish(p: &Projection, input: &[Link], verts: &[u32], comm: &[u32]) -> Communities {
    let node = |v: u32| &p.nodes[verts[v as usize] as usize];
    let local = |i: u32| verts.binary_search(&i).unwrap_or_else(|_| unreachable!()) as u32;
    let edge = |l: &Link| Edge {
        kind: l.kind,
        from: p.nodes[l.from as usize].id,
        to: Target::Node(p.nodes[l.to as usize].id),
    };
    // Groups by label; vertices ascend, so `m[0]` is the lowest id.
    let mut by: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (v, &c) in comm.iter().enumerate() {
        by.entry(c).or_default().push(v as u32);
    }
    let groups: Vec<Vec<u32>> = by.into_values().collect();
    let mut group_of = vec![0usize; verts.len()];
    for (gi, m) in groups.iter().enumerate() {
        for &v in m {
            group_of[v as usize] = gi;
        }
    }
    let mut deg = vec![0u64; verts.len()];
    let mut inner = vec![0u64; verts.len()];
    let mut internal: Vec<Vec<Edge>> = vec![Vec::new(); groups.len()];
    let mut pairs: Vec<BTreeSet<(u32, u32)>> = vec![BTreeSet::new(); groups.len()];
    let mut between: BTreeMap<(usize, usize), u64> = BTreeMap::new();
    for l in input {
        let (a, b) = (local(l.from), local(l.to));
        deg[a as usize] += 1;
        deg[b as usize] += 1;
        let (ga, gb) = (group_of[a as usize], group_of[b as usize]);
        if ga == gb {
            inner[a as usize] += 1;
            inner[b as usize] += 1;
            internal[ga].push(edge(l));
            pairs[ga].insert((a, b));
        } else {
            *between.entry((ga.min(gb), ga.max(gb))).or_default() += 1;
        }
    }
    // The member with the highest degree, then the lowest id.
    let top = |m: &[u32]| {
        *m.iter()
            .max_by_key(|&&v| (deg[v as usize], std::cmp::Reverse(v)))
            .unwrap_or(&m[0])
    };
    let mut labels: Vec<String> = groups
        .iter()
        .map(|m| {
            let qns: Vec<&str> = m.iter().map(|&v| node(v).qn.as_str()).collect();
            let pre = common_prefix(&qns);
            if pre.is_empty() { node(top(m)).name.clone() } else { pre }
        })
        .collect();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for l in &labels {
        *count.entry(l.clone()).or_default() += 1;
    }
    for (l, m) in labels.iter_mut().zip(&groups) {
        if count[l.as_str()] > 1 {
            *l = format!("{l} ({})", node(top(m)).name);
        }
    }
    let mut list: Vec<Community> = groups
        .iter()
        .zip(labels)
        .zip(internal)
        .zip(&pairs)
        .map(|(((m, label), mut internal_edges), pairs)| {
            internal_edges.sort();
            let mut members = m.clone();
            members.sort_by_key(|&v| (std::cmp::Reverse(inner[v as usize]), v));
            Community {
                id: node(m[0]).id,
                label,
                members: members.iter().map(|&v| node(v).id).collect(),
                internal_edges,
                cohesion: cohesion(pairs.len() as u64, m.len() as u64),
            }
        })
        .collect();
    let mut bridges: Vec<Bridge> = input
        .iter()
        .filter_map(|l| {
            let (ga, gb) = (group_of[local(l.from) as usize], group_of[local(l.to) as usize]);
            (ga != gb).then(|| Bridge {
                edge: edge(l),
                from_community: list[ga].id,
                to_community: list[gb].id,
                pair_edges: between[&(ga.min(gb), ga.max(gb))],
                score: (groups[ga].len() * groups[gb].len()) as u64,
            })
        })
        .collect();
    bridges.sort_by(|a, b| {
        (a.pair_edges, std::cmp::Reverse(a.score), &a.edge).cmp(&(b.pair_edges, std::cmp::Reverse(b.score), &b.edge))
    });
    list.sort_by_key(|c| (std::cmp::Reverse(c.members.len()), c.id));
    Communities { list, bridges }
}

#[cfg(test)]
mod tests;
