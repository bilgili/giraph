//! The orientation report (add-orientation-report D1 to D6): one Markdown
//! page for one graph commit.
//!
//! [`page`] is pure and synchronous. Its inputs are the [`Head`], the
//! [`Inputs`] (the projection and the edge counts), and the [`Communities`].
//! The command ([`run`]) and the tool `graph_report` build these inputs with
//! the same [`inputs`] function, so the bytes are equal by construction. The
//! page uses `Vec` and `BTreeMap` only and fixed number formats, so the same
//! graph gives the same bytes on every backend. No rule of analysis lives
//! here: the rules are in `graph::analysis` and `graph::community`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use gg_extract::Kind;

use crate::graph::analysis::{self, Direction, HUB_DEFAULT_KINDS, Level, Projection};
use crate::graph::cache::FoldCache;
use crate::graph::community::{self, Communities};
use crate::graph::model::{EdgeKind, Node};
use crate::query::Result;
use crate::read::{Dir, GraphRead};
use crate::repo::GraphRepo;

/// The size limit of a page in bytes: 4,000 tokens by the bytes-divided-by-4
/// rule (D5).
pub const MAX_PAGE: usize = 16_000;
/// The guard cuts the page at the last line end before this byte (D5).
const CUT_AT: usize = 15_950;
/// The longest text of a cell, in bytes, before the cut mark (D5).
const CELL_MAX: usize = 80;
const HUBS: usize = 10;
const CYCLES: usize = 5;
const CYCLE_MEMBERS: usize = 8;
const COMMUNITIES: usize = 10;
const BRIDGES: usize = 5;
const LANGS: usize = 10;
const QUESTIONS: usize = 7;

/// What the head line names (D3): the source commit, the graph commit, and
/// the giraph version line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub source: String,
    pub graph: String,
    pub engine: String,
}

/// The loaded view that the page counts (D1). The projection is shared with
/// `Server::communities`, so one load serves both.
#[derive(Clone, Debug)]
pub struct Inputs {
    pub projection: Arc<Projection>,
    /// Edges per kind, over the edges that start at a node of the view.
    pub edge_counts: BTreeMap<EdgeKind, u64>,
}

/// One load, then one count of the edges of all nodes (D1).
pub async fn inputs<R: GraphRead>(r: &mut R) -> Result<Inputs> {
    let projection = crate::query::analysis::load(r).await?;
    let ids: Vec<_> = projection.nodes.iter().map(|n| n.id).collect();
    let mut edge_counts = BTreeMap::new();
    for (_, kind, n) in r.count_edges(&ids, Dir::Out, &[]).await? {
        *edge_counts.entry(kind).or_insert(0u64) += n;
    }
    Ok(Inputs {
        projection: Arc::new(projection),
        edge_counts,
    })
}

/// A table or list text (D5): a character below U+0020 becomes a space, `|`
/// becomes `\|`, a backtick becomes `'`, and the text is cut to `CELL_MAX`
/// bytes at a character boundary with `…` added. So a cell has at most 83
/// bytes, and no cell can break a table row or a code span.
fn cell(s: &str) -> String {
    let mut t = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            c if c < ' ' => t.push(' '),
            '|' => t.push_str("\\|"),
            '`' => t.push('\''),
            c => t.push(c),
        }
    }
    if t.len() > CELL_MAX {
        let mut end = CELL_MAX;
        while !t.is_char_boundary(end) {
            end -= 1;
        }
        t.truncate(end);
        t.push('…');
    }
    t
}

/// The first `n` items of `list` joined with `, `, then `and <k> more`.
fn joined<T>(list: &[T], n: usize, show: impl Fn(&T) -> String) -> String {
    let mut s = list.iter().take(n).map(show).collect::<Vec<_>>().join(", ");
    if list.len() > n {
        let _ = write!(s, " and {} more", list.len() - n);
    }
    s
}

fn counts_line<K: Copy>(all: &[K], counts: &BTreeMap<String, u64>, name: impl Fn(K) -> &'static str) -> String {
    let total: u64 = counts.values().sum();
    let parts: Vec<String> = all
        .iter()
        .filter_map(|&k| counts.get(name(k)).map(|n| format!("{} {n}", name(k))))
        .collect();
    match parts.is_empty() {
        true => total.to_string(),
        false => format!("{total} ({})", parts.join(", ")),
    }
}

fn summary(out: &mut String, x: &Inputs) {
    let p = &x.projection;
    let mut nodes: BTreeMap<String, u64> = BTreeMap::new();
    let mut langs: BTreeMap<&str, u64> = BTreeMap::new();
    for n in &p.nodes {
        *nodes.entry(n.kind.as_str().to_owned()).or_insert(0) += 1;
        if n.kind == Kind::File {
            *langs.entry(n.lang()).or_insert(0) += 1;
        }
    }
    let edges: BTreeMap<String, u64> = x
        .edge_counts
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(k, n)| (k.as_str().to_owned(), *n))
        .collect();
    out.push_str("## Summary\n\n");
    let _ = writeln!(out, "- Nodes: {}", counts_line(&Kind::ALL, &nodes, Kind::as_str));
    let _ = writeln!(
        out,
        "- Edges: {}",
        counts_line(&EdgeKind::ALL, &edges, EdgeKind::as_str)
    );
    let c = edges.get("CALLS").copied().unwrap_or(0);
    let u = edges.get("USAGE").copied().unwrap_or(0);
    // `USAGE` holds the unresolved calls and every plain reference, so the
    // share is no call proof rate (D3).
    match c + u {
        0 => out.push_str("- CALLS share: n/a\n"),
        t => {
            let _ = writeln!(
                out,
                "- CALLS share: {}% of CALLS + USAGE (CALLS {c}, USAGE {u})",
                c * 100 / t
            );
        }
    }
    let mut langs: Vec<(&str, u64)> = langs
        .into_iter()
        .map(|(l, n)| (if l.is_empty() { "other" } else { l }, n))
        .collect();
    // Two empty-language keys cannot exist: `lang()` of a file with no plugin
    // is the single empty name, which maps to the single name `other`.
    langs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    match langs.is_empty() {
        true => out.push_str("- Languages: none\n"),
        false => {
            let _ = writeln!(
                out,
                "- Languages: {}",
                joined(&langs, LANGS, |(l, n)| format!("{} {n}", cell(l)))
            );
        }
    }
    out.push('\n');
}

fn none(out: &mut String) {
    out.push_str("None.\n\n");
}

fn node_row(n: &Node) -> (String, String) {
    (cell(&n.name), cell(&n.file))
}

/// The verb of a bridge line (D3), and its bare form for a question (D4: "Why
/// does X call Y?").
fn verb(k: EdgeKind) -> &'static str {
    words(k).0
}

/// The (verb, bare verb) of a community edge kind. A new community kind
/// must be named here.
fn words(k: EdgeKind) -> (&'static str, &'static str) {
    match k {
        EdgeKind::Calls => ("calls", "call"),
        EdgeKind::Inherits => ("inherits from", "inherit from"),
        EdgeKind::Implements => ("implements", "implement"),
        EdgeKind::Reads => ("reads", "read"),
        other => unreachable!("{other:?} is not a community edge kind"),
    }
}

/// The page (D3, D4, D5). The same arguments give the same bytes.
pub fn page(head: &Head, x: &Inputs, c: &Communities) -> String {
    let p = &*x.projection;
    let mut out = String::new();
    let _ = write!(
        out,
        "# giraph report\n\nSource `{}`, graph `{}`, `{}`.\n\n",
        head.source, head.graph, head.engine
    );
    summary(&mut out, x);

    let hubs = analysis::hubs(p, &HUB_DEFAULT_KINDS, Direction::In, None);
    out.push_str("## Hubs\n\n");
    if hubs.is_empty() {
        none(&mut out);
    } else {
        out.push_str("| Name | Kind | File | Score |\n|---|---|---|---|\n");
        for &(i, score) in hubs.iter().take(HUBS) {
            let n = &p.nodes[i as usize];
            let (name, file) = node_row(n);
            let _ = writeln!(out, "| `{name}` | {} | `{file}` | {score} |", n.kind.as_str());
        }
        out.push('\n');
    }

    let cycles = analysis::cycles(p, Level::File);
    out.push_str("## Cycles\n\n");
    if cycles.is_empty() {
        none(&mut out);
    } else {
        for cyc in cycles.iter().take(CYCLES) {
            let files = joined(cyc, CYCLE_MEMBERS, |&i| {
                format!("`{}`", cell(&p.nodes[i as usize].file))
            });
            let _ = writeln!(out, "- {} files: {files}", cyc.len());
        }
        out.push('\n');
    }

    out.push_str("## Communities\n\n");
    if c.list.is_empty() {
        none(&mut out);
    } else {
        out.push_str("| Label | Size | Cohesion | Id |\n|---|---|---|---|\n");
        for k in c.list.iter().take(COMMUNITIES) {
            let _ = writeln!(
                out,
                "| `{}` | {} | {:.3} | `{}` |",
                cell(&k.label),
                k.members.len(),
                k.cohesion,
                k.id
            );
        }
        out.push('\n');
    }

    out.push_str("## Bridges\n\n");
    // A bridge joins two nodes of the projection (D2 of the community change).
    let end = |id: &crate::graph::model::NodeId| p.index(id).map(|i| &p.nodes[i as usize]);
    let label = |id: &crate::graph::model::NodeId| c.get(id).map_or_else(String::new, |k| cell(&k.label));
    let bridges: Vec<_> = c
        .bridges
        .iter()
        .filter_map(|b| Some((b, end(&b.edge.from)?, end(&b.to())?)))
        .collect();
    if bridges.is_empty() {
        none(&mut out);
    } else {
        for (b, from, to) in bridges.iter().take(BRIDGES) {
            let ((fname, ffile), (tname, tfile)) = (node_row(from), node_row(to));
            let _ = writeln!(
                out,
                "- `{fname}` (`{ffile}`) {} `{tname}` (`{tfile}`): `{}` to `{}`",
                verb(b.edge.kind),
                label(&b.from_community),
                label(&b.to_community)
            );
        }
        out.push('\n');
    }

    out.push_str("## Suggested questions\n\n");
    let qs = questions(p, &hubs, &cycles, c, &bridges);
    if qs.is_empty() {
        none(&mut out);
    } else {
        for (i, q) in qs.iter().enumerate() {
            let _ = writeln!(out, "{}. {q}", i + 1);
        }
    }
    // The section ends with one blank line; the page ends with one `\n`.
    while out.ends_with("\n\n") {
        out.pop();
    }
    guard(out)
}

fn bare(k: EdgeKind) -> &'static str {
    words(k).1
}

/// The templates of D4, in order. A template whose data does not exist is
/// skipped. Each question names the tool and its arguments.
fn questions(
    p: &Projection,
    hubs: &[(u32, u64)],
    cycles: &[Vec<u32>],
    c: &Communities,
    bridges: &[(&community::Bridge, &Node, &Node)],
) -> Vec<String> {
    let hub = |n: usize| {
        hubs.get(n).map(|&(i, _)| {
            let n = &p.nodes[i as usize];
            format!("What calls `{}`? Run `callers` with `id` `{}`.", cell(&n.name), n.id)
        })
    };
    let community = |n: usize| {
        c.list.get(n).map(|k| {
            format!(
                "What is in `{}`? Run `get_community` with `id` `{}`.",
                cell(&k.label),
                k.id
            )
        })
    };
    let impact = hubs.first().map(|&(i, _)| {
        let n = &p.nodes[i as usize];
        format!(
            "What breaks if `{}` changes? Run `impact` with `id` `{}`.",
            cell(&n.name),
            n.id
        )
    });
    // The lowest edge of the file graph with both ends in cycle 1.
    let cycle = cycles.first().and_then(|cyc| {
        let inside: BTreeSet<u32> = cyc.iter().copied().collect();
        analysis::file_edges(p)
            .into_iter()
            .find(|(a, b)| inside.contains(a) && inside.contains(b))
            .map(|(a, b)| {
                let (fa, fb) = (&p.nodes[a as usize].file, &p.nodes[b as usize].file);
                format!(
                    "Why does `{}` import `{}`? Run `file_graph` with `path` `{}` and `edge_kinds` `[\"IMPORTS\"]`.",
                    cell(fa),
                    cell(fb),
                    cell(fa)
                )
            })
    });
    let bridge = bridges.first().map(|(b, from, to)| {
        format!(
            "Why does `{}` {} `{}`? Run `file_graph` with `path` `{}`.",
            cell(&from.name),
            bare(b.edge.kind),
            cell(&to.name),
            cell(&from.file)
        )
    });
    [hub(0), impact, cycle, community(0), bridge, hub(1), community(1)]
        .into_iter()
        .flatten()
        .take(QUESTIONS)
        .collect()
}

/// The size guard (D5). The bound of the section rules keeps a page far below
/// `MAX_PAGE`, so the guard is a safety net that the size test keeps unused.
fn guard(mut out: String) -> String {
    if out.len() <= MAX_PAGE {
        return out;
    }
    let mut end = CUT_AT;
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    let keep = out[..end].rfind('\n').map_or(0, |i| i + 1);
    out.truncate(keep);
    out.push_str("The page was cut at 16,000 bytes.\n");
    out
}

/// The command flow (D6): resolve the rev, fold the accepted tag, then build
/// the page. It reads the graph repository only.
pub fn run(repo: &GraphRepo, rev: &str) -> std::result::Result<String, String> {
    let (sha, commit) = crate::sync::graph_of_rev(repo, rev)?;
    let mut cache = FoldCache::default();
    let folded = crate::sync::fold_at(repo, &mut cache, &commit).map_err(|e| e.to_string())?;
    let source = repo
        .graph_commit_source(&commit)
        .map_err(|e| e.to_string())?
        .unwrap_or(sha);
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|e| e.to_string())?;
    let mut r = &folded.graph;
    let x = rt.block_on(inputs(&mut r)).map_err(|e| e.to_string())?;
    let c = community::detect(&x.projection);
    let head = Head {
        source,
        graph: commit,
        engine: crate::graph::build::engine(),
    };
    Ok(page(&head, &x, &c))
}

/// `giraph report [--rev <rev>] [-o <file>]` after `report` (D6). Every usage
/// error text starts with `usage: `.
pub fn main(
    repo_of: impl FnOnce() -> std::result::Result<GraphRepo, String>,
    args: &[String],
) -> std::result::Result<(), String> {
    const SYNTAX: &str = "usage: giraph report [--rev <rev>] [-o <file>]";
    let (mut rev, mut out) = ("HEAD".to_owned(), None::<std::path::PathBuf>);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or(SYNTAX.to_string());
        match a.as_str() {
            "--rev" => rev = val()?,
            "-o" => out = Some(val()?.into()),
            _ => return Err(SYNTAX.into()),
        }
    }
    let repo = repo_of()?;
    if let Some(f) = &out {
        crate::export::refuse_graph_path(&repo, f)?;
    }
    let text = run(&repo, &rev)?;
    match out {
        Some(f) => crate::platform::write_atomic(&f, |w| std::io::Write::write_all(w, text.as_bytes()))
            .map_err(|e| format!("{}: {e}", f.display())),
        None => std::io::Write::write_all(&mut std::io::stdout().lock(), text.as_bytes()).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests;
