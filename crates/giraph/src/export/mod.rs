//! `giraph export` (add-graph-exports D1 to D7).
//!
//! One data path: resolve the accepted tag of a revision, fold it, select
//! nodes and edges ([`select`]), and write one format. Each format is a pure
//! function of the [`Export`] and the [`Meta`], so the same fold and the same
//! options give the same bytes. The module reads the graph repository through
//! `repo` and `sync` only; it takes no graph lock and opens no index store.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use gg_extract::Kind;

use crate::graph::cache::FoldCache;
use crate::graph::model::{EdgeKind, Graph, NodeId, Target, hex16};
use crate::query::Strength;
use crate::repo::GraphRepo;
use crate::sync::{accepted_tag, fold_at};

pub mod cypher;
pub mod graphml;
pub mod html;
pub mod json;
pub mod mermaid;

/// The kind text of a `Name` node (D2 rule 2).
pub const NAME_KIND: &str = "Name";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Json,
    Graphml,
    Cypher,
    Mermaid,
    Html,
}

impl Format {
    pub const ALL: [Format; 5] = [
        Format::Json,
        Format::Graphml,
        Format::Cypher,
        Format::Mermaid,
        Format::Html,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Graphml => "graphml",
            Format::Cypher => "cypher",
            Format::Mermaid => "mermaid",
            Format::Html => "html",
        }
    }

    fn parse(s: &str) -> Result<Format, String> {
        Format::ALL.into_iter().find(|f| f.name() == s).ok_or_else(|| {
            let names: Vec<&str> = Format::ALL.iter().map(|f| f.name()).collect();
            format!("usage: unknown format {s}; formats: {}", names.join(", "))
        })
    }
}

/// The parsed command line (D6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub format: Format,
    pub rev: String,
    pub out: Option<PathBuf>,
    pub path: Option<String>,
    pub kinds: Option<BTreeSet<String>>,
    pub node: Option<String>,
}

const SYNTAX: &str = "usage: giraph export <json|graphml|cypher|mermaid|html> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>] [--node <id>]";

impl Options {
    /// `args` is the command line after `export`. Every error text starts
    /// with `usage: `, so `main` gives it status 2.
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut it = args.iter();
        let format = Format::parse(it.next().ok_or(SYNTAX)?)?;
        let mut o = Options {
            format,
            rev: "HEAD".into(),
            out: None,
            path: None,
            kinds: None,
            node: None,
        };
        while let Some(a) = it.next() {
            let mut val = || it.next().cloned().ok_or(SYNTAX.to_string());
            match a.as_str() {
                "--rev" => o.rev = val()?,
                "-o" => o.out = Some(val()?.into()),
                "--path" => o.path = Some(val()?),
                "--node" => o.node = Some(val()?),
                "--kinds" => o.kinds = Some(parse_kinds(&val()?)?),
                _ => return Err(SYNTAX.into()),
            }
        }
        if o.node.is_some() && format != Format::Mermaid {
            return Err("usage: --node needs the format mermaid".into());
        }
        if format == Format::Mermaid && o.path.is_some() == o.node.is_some() {
            return Err("usage: mermaid needs exactly one of --path and --node".into());
        }
        Ok(o)
    }
}

/// The kinds that `--kinds` accepts: `Kind::ALL` and `Name` (D2).
fn kind_names() -> Vec<&'static str> {
    Kind::ALL.iter().map(|k| k.as_str()).chain([NAME_KIND]).collect()
}

fn parse_kinds(list: &str) -> Result<BTreeSet<String>, String> {
    let known = kind_names();
    list.split(',')
        .map(|k| {
            known
                .contains(&k)
                .then(|| k.to_string())
                .ok_or_else(|| format!("usage: unknown kind {k}; kinds: {}", known.join(", ")))
        })
        .collect()
}

/// What `select` keeps (D2).
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub path: Option<String>,
    pub kinds: Option<BTreeSet<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XNode {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub qn: String,
    pub file: String,
    pub span: [u32; 2],
}

/// An edge between two indexes of [`Export::nodes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XEdge {
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
    pub strength: Option<Strength>,
}

impl XEdge {
    /// The text of the strength, `None` for a kind that has none (D3).
    pub fn strength_text(&self) -> Option<&'static str> {
        self.strength.map(|s| match s {
            Strength::Proven => "proven",
            Strength::Unproven => "unproven",
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Export {
    pub nodes: Vec<XNode>,
    pub edges: Vec<XEdge>,
}

/// The header fields: all part of the fold (D4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub source: String,
    pub graph_commit: String,
    pub fingerprint: String,
}

/// The five steps of D2, in order.
pub fn select(g: &Graph, f: &Filter) -> Export {
    let keep_kind = |k: &str| f.kinds.as_ref().is_none_or(|s| s.contains(k));
    let mut x = Export::default();
    let mut index: BTreeMap<NodeId, usize> = BTreeMap::new();
    for (id, n) in &g.nodes {
        if f.path.as_ref().is_none_or(|p| n.file.starts_with(p.as_str())) && keep_kind(n.kind.as_str()) {
            index.insert(*id, x.nodes.len());
            x.nodes.push(XNode {
                id: id.to_string(),
                kind: n.kind.as_str(),
                name: n.name.clone(),
                qn: n.qn.clone(),
                file: n.file.clone(),
                span: n.span,
            });
        }
    }
    let mut names: BTreeSet<&str> = BTreeSet::new();
    if keep_kind(NAME_KIND) {
        for e in &g.edges {
            if let (true, Target::Name(t)) = (index.contains_key(&e.from), &e.to) {
                names.insert(t);
            }
        }
    }
    let mut name_index: BTreeMap<&str, usize> = BTreeMap::new();
    for t in names {
        name_index.insert(t, x.nodes.len());
        x.nodes.push(XNode {
            id: format!("name:{t}"),
            kind: NAME_KIND,
            name: t.to_string(),
            qn: t.to_string(),
            file: String::new(),
            span: [0, 0],
        });
    }
    for e in &g.edges {
        let Some(&from) = index.get(&e.from) else { continue };
        let to = match &e.to {
            Target::Node(id) => index.get(id),
            Target::Name(t) => name_index.get(t.as_str()),
        };
        if let Some(&to) = to {
            x.edges.push(XEdge {
                from,
                to,
                kind: e.kind,
                strength: Strength::of(e.kind),
            });
        }
    }
    x
}

/// The directory of a file path (`.` for the root); the page groups by it.
pub fn folder_of(n: &XNode) -> String {
    if n.kind == NAME_KIND {
        return "(names)".into();
    }
    match n.file.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => ".".into(),
    }
}

/// Fold the accepted tag of `o.rev` and select (D1 steps 1 to 3). Mermaid
/// selects without `--path`: its seeds use the prefix and the callees stay
/// outside it.
pub fn load(repo: &GraphRepo, o: &Options) -> Result<(Export, Meta), String> {
    let sha =
        crate::repo::resolve_commit(&repo.source, &o.rev).map_err(|e| format!("unknown revision {}: {e}", o.rev))?;
    let tags = repo.tags().map_err(|e| e.to_string())?;
    let commit =
        accepted_tag(repo, &tags, &sha).ok_or_else(|| format!("no graph commit for {sha}; run giraph backfill"))?;
    let mut cache = FoldCache::default();
    let folded = fold_at(repo, &mut cache, &commit).map_err(|e| e.to_string())?;
    let filter = Filter {
        path: if o.format == Format::Mermaid {
            None
        } else {
            o.path.clone()
        },
        kinds: o.kinds.clone(),
    };
    let meta = Meta {
        source: sha,
        graph_commit: commit,
        fingerprint: hex16(&folded.fingerprint),
    };
    Ok((select(&folded.graph, &filter), meta))
}

/// Write `x` in the format of `o` (D1 step 4).
pub fn write(o: &Options, x: &Export, m: &Meta, w: &mut dyn Write) -> Result<(), String> {
    let r = match o.format {
        Format::Json => json::write(x, m, w),
        Format::Graphml => graphml::write(x, m, w),
        Format::Cypher => cypher::write(x, w),
        Format::Html => html::write(x, m, w),
        Format::Mermaid => {
            let seeds = mermaid::seeds(x, o.path.as_deref(), o.node.as_deref())?;
            mermaid::write(x, &seeds, w)
        }
    };
    r.map_err(|e| e.to_string())
}

/// The whole command (D6). Reads only; `-o` goes through
/// `platform::write_atomic`, and a path inside the graph repository is refused.
pub fn run(repo: &GraphRepo, o: &Options) -> Result<(), String> {
    if let Some(f) = &o.out {
        refuse_graph_path(repo, f)?;
    }
    let (x, m) = load(repo, o)?;
    match &o.out {
        // A failed fill (a bad `--node`) removes the temporary file, so no file remains.
        Some(f) => crate::platform::write_atomic(f, |w| write(o, &x, &m, w).map_err(io::Error::other))
            .map_err(|e| format!("{}: {e}", f.display())),
        None => write(o, &x, &m, &mut io::stdout().lock()),
    }
}

/// D6: the canonical parent of `file` must be outside the graph repository
/// and outside `<graph>.worktrees/`. `platform::write_atomic` follows a link
/// at `file` (add-agent-install D6), so a link is checked at its target.
fn refuse_graph_path(repo: &GraphRepo, file: &Path) -> Result<(), String> {
    let resolved = std::fs::canonicalize(file).ok();
    let file_or_target = resolved.as_deref().unwrap_or(file);
    let parent = match file_or_target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let parent = crate::platform::canonical(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let linked = crate::repo::marker::linked_root(&repo.path);
    if parent.starts_with(&repo.path) || parent.starts_with(&linked) {
        return Err(format!("{}: inside the graph repository", file.display()));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn sample() -> (Export, Meta) {
    let n = |id: &str, kind, qn: &str, file: &str, span| XNode {
        id: id.into(),
        kind,
        name: qn.rsplit('.').next().unwrap().into(),
        qn: qn.into(),
        file: file.into(),
        span,
    };
    let x = Export {
        nodes: vec![
            n("aa", "Function", "a.parse", "src/a.py", [3, 9]),
            n("bb", "Function", "b.load", "src/b.py", [1, 4]),
            n("name:x'y", "Name", "x'y", "", [0, 0]),
        ],
        edges: vec![
            XEdge {
                from: 0,
                to: 1,
                kind: EdgeKind::Calls,
                strength: Strength::of(EdgeKind::Calls),
            },
            XEdge {
                from: 0,
                to: 2,
                kind: EdgeKind::Usage,
                strength: Strength::of(EdgeKind::Usage),
            },
            XEdge {
                from: 0,
                to: 1,
                kind: EdgeKind::Defines,
                strength: None,
            },
        ],
    };
    let m = Meta {
        source: "s0".into(),
        graph_commit: "g0".into(),
        fingerprint: "f0".into(),
    };
    (x, m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::model::{Edge, Node};
    use gg_extract::NodeKey;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn graph() -> Graph {
        let mk = |kind, file: &str, qn: &str| {
            Node::new(
                NodeKey::new(kind, file, qn, ""),
                qn.rsplit('.').next().unwrap().into(),
                String::new(),
                [1, 2],
                [0; 16],
                false,
            )
        };
        let (a, b, c) = (
            mk(Kind::Function, "src/a.py", "a.f"),
            mk(Kind::Function, "lib/b.py", "b.g"),
            mk(Kind::Class, "src/a.py", "a.C"),
        );
        let mut g = Graph::default();
        let edge = |kind, from: &Node, to| Edge {
            kind,
            from: from.id,
            to,
        };
        g.edges.insert(edge(EdgeKind::Calls, &a, Target::Node(b.id)));
        g.edges.insert(edge(EdgeKind::Usage, &a, Target::Name("q".into())));
        g.edges.insert(edge(EdgeKind::Usage, &c, Target::Name("q".into())));
        g.edges.insert(edge(EdgeKind::Usage, &b, Target::Name("z".into())));
        for n in [a, b, c] {
            g.nodes.insert(n.id, n);
        }
        g
    }

    #[test]
    fn parse_errors_are_usage() {
        for bad in [
            s(&["dot"]),
            s(&[]),
            s(&["json", "--kinds", "Nope"]),
            s(&["mermaid"]),
            s(&["mermaid", "--path", "a", "--node", "b"]),
            s(&["json", "--node", "b"]),
            s(&["json", "--wat"]),
        ] {
            assert!(Options::parse(&bad).unwrap_err().starts_with("usage: "), "{bad:?}");
        }
        assert!(
            Options::parse(&s(&["dot"]))
                .unwrap_err()
                .contains("json, graphml, cypher, mermaid, html")
        );
        assert!(
            Options::parse(&s(&["json", "--kinds", "X"]))
                .unwrap_err()
                .contains("Function")
        );
    }

    #[test]
    fn every_kind_parses_and_is_a_cypher_label() {
        let label = |s: &str| {
            let mut c = s.chars();
            c.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        for k in kind_names() {
            assert!(parse_kinds(k).is_ok() && label(k), "{k}");
        }
        for k in EdgeKind::ALL {
            assert!(label(k.as_str()), "{k:?}");
        }
    }

    #[test]
    fn select_keeps_path_kinds_and_names() {
        let g = graph();
        let all = select(&g, &Filter::default());
        // Nodes in NodeId order, then Name nodes in byte order.
        assert_eq!(
            all.nodes
                .iter()
                .filter(|n| n.kind == NAME_KIND)
                .map(|n| n.qn.as_str())
                .collect::<Vec<_>>(),
            ["q", "z"]
        );
        assert_eq!(all.edges.len(), 4);

        let src = select(
            &g,
            &Filter {
                path: Some("src/".into()),
                kinds: None,
            },
        );
        let names: Vec<_> = src.nodes.iter().map(|n| n.qn.as_str()).collect();
        assert!(names.contains(&"a.f") && names.contains(&"a.C") && !names.contains(&"b.g"));
        // `z` came only from `b.g`, which is gone; `q` stays once.
        assert_eq!(names.iter().filter(|q| **q == "q").count(), 1);
        assert!(!names.contains(&"z"));
        // The CALLS edge lost an endpoint.
        assert!(src.edges.iter().all(|e| e.kind != EdgeKind::Calls));

        let f = select(
            &g,
            &Filter {
                path: None,
                kinds: Some(["Function".to_string()].into()),
            },
        );
        assert!(f.nodes.iter().all(|n| n.kind == "Function"));
        assert_eq!(f.edges.len(), 1);
    }

    #[test]
    fn strength_of_every_edge_kind() {
        // An explicit table: a new kind fails the count until it is listed.
        let table = [
            (EdgeKind::Calls, Some(Strength::Proven)),
            (EdgeKind::Reads, Some(Strength::Proven)),
            (EdgeKind::Usage, Some(Strength::Unproven)),
        ];
        for k in EdgeKind::ALL {
            let want = table.iter().find(|(t, _)| *t == k).and_then(|(_, s)| *s);
            assert_eq!(Strength::of(k), want, "{k:?}");
        }
        assert_eq!(
            table.len(),
            EdgeKind::ALL.iter().filter(|k| Strength::of(**k).is_some()).count()
        );
    }

    #[test]
    fn folder_rule() {
        let (x, _) = sample();
        let f: Vec<_> = x.nodes.iter().map(folder_of).collect();
        assert_eq!(f, ["src", "src", "(names)"]);
    }
}
