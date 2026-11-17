//! A Mermaid flowchart of the callees of the seeds, depth 1 (D4). A proven
//! edge is a solid arrow, an unproven edge a dotted arrow.

use std::collections::BTreeSet;
use std::io::{self, Write};

use crate::graph::model::EdgeKind;
use crate::query::Strength;

use super::{Export, NAME_KIND};

/// The default `maxEdges` of Mermaid.
pub const MAX_EDGES: usize = 500;

/// The escape rule of D4. `#` goes first, so later entities stay whole.
pub(crate) fn esc(s: &str) -> String {
    s.replace('#', "#35;")
        .replace('"', "#quot;")
        .replace('<', "#lt;")
        .replace('>', "#gt;")
        .replace(['\n', '\r'], " ")
}

/// The seed indexes: the nodes of one file prefix, or one node id.
pub fn seeds(x: &Export, path: Option<&str>, node: Option<&str>) -> Result<Vec<usize>, String> {
    match (path, node) {
        (Some(p), None) => Ok((0..x.nodes.len())
            .filter(|&i| x.nodes[i].kind != NAME_KIND && x.nodes[i].file.starts_with(p))
            .collect()),
        (None, Some(id)) => x
            .nodes
            .iter()
            .position(|n| n.id == id && n.kind != NAME_KIND)
            .map(|i| vec![i])
            .ok_or_else(|| format!("unknown node {id}")),
        _ => Err("usage: mermaid needs exactly one of --path and --node".into()),
    }
}

pub fn write(x: &Export, seeds: &[usize], w: &mut dyn Write) -> io::Result<()> {
    let mut w = io::BufWriter::new(w);
    let seed: BTreeSet<usize> = seeds.iter().copied().collect();
    let edges: Vec<_> = x
        .edges
        .iter()
        .filter(|e| seed.contains(&e.from) && matches!(e.kind, EdgeKind::Calls | EdgeKind::Usage))
        .collect();
    let (shown, more) = edges.split_at(edges.len().min(MAX_EDGES));
    let mut show: BTreeSet<usize> = seed.clone();
    show.extend(shown.iter().map(|e| e.to));
    let files: BTreeSet<&str> = seed
        .iter()
        .map(|&i| x.nodes[i].file.as_str())
        .filter(|f| !f.is_empty())
        .collect();
    writeln!(w, "flowchart LR")?;
    for (fi, f) in files.iter().enumerate() {
        writeln!(w, "  subgraph f{fi}[\"{}\"]", esc(f))?;
        for &i in seed.iter().filter(|&&i| x.nodes[i].file == *f) {
            writeln!(w, "    n{i}[\"{}\"]", esc(&x.nodes[i].qn))?;
        }
        writeln!(w, "  end")?;
    }
    for &i in show
        .iter()
        .filter(|i| !seed.contains(i) || x.nodes[**i].file.is_empty())
    {
        writeln!(w, "  n{i}[\"{}\"]", esc(&x.nodes[i].qn))?;
    }
    for e in shown {
        let arrow = if e.strength == Some(Strength::Unproven) {
            "-.->"
        } else {
            "-->"
        };
        writeln!(w, "  n{} {arrow}|{}| n{}", e.from, e.kind.as_str(), e.to)?;
    }
    if !more.is_empty() {
        writeln!(w, "%% truncated: {} more edges", more.len())?;
    }
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_golden() {
        assert_eq!(esc("a#b;c<d>"), "a#35;b;c#lt;d#gt;");
        assert_eq!(esc("q\"\nz"), "q#quot; z");
    }

    #[test]
    fn flowchart_golden_and_seeds() {
        let (x, _) = crate::export::sample();
        let s = seeds(&x, Some("src/a"), None).unwrap();
        assert_eq!(s, [0]);
        let mut b = Vec::new();
        write(&x, &s, &mut b).unwrap();
        let t = String::from_utf8(b).unwrap();
        assert_eq!(
            t,
            "flowchart LR\n  subgraph f0[\"src/a.py\"]\n    n0[\"a.parse\"]\n  end\n  n1[\"b.load\"]\n  n2[\"x'y\"]\n  n0 -->|CALLS| n1\n  n0 -.->|USAGE| n2\n"
        );
        assert_eq!(seeds(&x, None, Some("bb")).unwrap(), [1]);
        assert!(seeds(&x, None, Some("zz")).is_err());
        assert!(seeds(&x, None, Some("name:x'y")).is_err());
    }

    #[test]
    fn truncates_at_the_cap() {
        let (mut x, _) = crate::export::sample();
        let e = x.edges[0].clone();
        x.edges = vec![e; MAX_EDGES + 3];
        let mut b = Vec::new();
        write(&x, &[0], &mut b).unwrap();
        let t = String::from_utf8(b).unwrap();
        assert_eq!(t.matches("-->|CALLS|").count(), MAX_EDGES);
        assert!(t.ends_with("%% truncated: 3 more edges\n"));
    }
}
