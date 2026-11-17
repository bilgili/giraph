//! The offline HTML page (D5). Rust owns the data and the size rule; the
//! template `assets/export.html` owns the layout and the script.

use std::collections::BTreeMap;
use std::io::{self, Write};

use serde_json::{Value, json};

use super::{Export, Meta, folder_of};
use crate::graph::model::EdgeKind;
use crate::query::Strength;

const TEMPLATE: &str = include_str!("../../assets/export.html");
const PLACEHOLDER: &str = "__GIRAPH_DATA__";

/// More nodes than this: the first view shows one node per folder.
pub const FOLDER_VIEW_ABOVE: usize = 5_000;
/// The most nodes that an open folder draws. Same number, one owner.
pub const FOLDER_CAP: usize = FOLDER_VIEW_ABOVE;

/// The one place that maps a strength to a slot: proven 0, unproven 1, none 2.
/// No `_` arm: a new `Strength` must choose a slot here.
fn slot(s: Option<Strength>) -> usize {
    match s {
        Some(Strength::Proven) => 0,
        Some(Strength::Unproven) => 1,
        None => 2,
    }
}

/// The page code of an edge by slot: proven 1, unproven 0, none 2.
const EDGE_CODE: [u8; 3] = [1, 0, 2];

fn kinds_of(x: &Export) -> Vec<&'static str> {
    let mut k: Vec<&'static str> = x.nodes.iter().map(|n| n.kind).collect();
    k.sort_unstable();
    k.dedup();
    k
}

/// The data object of D5.
pub fn data(x: &Export, m: &Meta) -> Value {
    let kinds = kinds_of(x);
    let edge_kinds: Vec<&str> = EdgeKind::ALL.iter().map(|k| k.as_str()).collect();
    let folder_names: Vec<String> = {
        let mut f: Vec<String> = x.nodes.iter().map(folder_of).collect();
        f.sort();
        f.dedup();
        f
    };
    let fi: BTreeMap<&str, usize> = folder_names.iter().enumerate().map(|(i, f)| (f.as_str(), i)).collect();
    let node_folder: Vec<usize> = x.nodes.iter().map(|n| fi[folder_of(n).as_str()]).collect();
    let mut count = vec![0usize; folder_names.len()];
    for &f in &node_folder {
        count[f] += 1;
    }
    let nodes: Vec<Value> = x
        .nodes
        .iter()
        .zip(&node_folder)
        .map(|(n, f)| {
            let k = kinds.iter().position(|k| *k == n.kind).expect("kind listed");
            json!([n.id, k, n.name, n.qn, n.file, n.span[0], n.span[1], f])
        })
        .collect();
    let edges: Vec<Value> = x
        .edges
        .iter()
        .map(|e| {
            let k = EdgeKind::ALL
                .iter()
                .position(|k| *k == e.kind)
                .expect("edge kind listed");
            json!([e.from, e.to, k, EDGE_CODE[slot(e.strength)]])
        })
        .collect();
    // [from, to, proven, unproven, other] per folder pair.
    let mut pairs: BTreeMap<(usize, usize), [u32; 3]> = BTreeMap::new();
    for e in &x.edges {
        pairs.entry((node_folder[e.from], node_folder[e.to])).or_default()[slot(e.strength)] += 1;
    }
    json!({
        "source": m.source,
        "view": if x.nodes.len() > FOLDER_VIEW_ABOVE { "folders" } else { "symbols" },
        "kinds": kinds,
        "edge_kinds": edge_kinds,
        "nodes": nodes,
        "edges": edges,
        "folder_cap": FOLDER_CAP,
        "folders": folder_names.iter().zip(&count).map(|(f, c)| json!([f, c])).collect::<Vec<_>>(),
        "folder_edges": pairs.iter().map(|((a, b), c)| json!([a, b, c[0], c[1], c[2]])).collect::<Vec<_>>(),
    })
}

/// JSON text that is safe inside a `<script>` element: `<`, `>`, and `&`
/// occur only inside JSON strings, so the escape keeps the value.
fn script_safe(v: &Value) -> String {
    v.to_string()
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
}

pub fn write(x: &Export, m: &Meta, w: &mut dyn Write) -> io::Result<()> {
    let (head, tail) = TEMPLATE
        .split_once(PLACEHOLDER)
        .expect("template has the data placeholder");
    let mut w = io::BufWriter::new(w);
    w.write_all(head.as_bytes())?;
    w.write_all(script_safe(&data(x, m)).as_bytes())?;
    w.write_all(tail.as_bytes())?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::XNode;

    fn big(n: usize) -> Export {
        Export {
            nodes: (0..n)
                .map(|i| XNode {
                    id: format!("{i:032x}"),
                    kind: "Function",
                    name: format!("f{i}"),
                    qn: format!("m{}.f{i}", i % 3),
                    file: format!("d{}/m.py", i % 3),
                    span: [1, 2],
                })
                .collect(),
            edges: Vec::new(),
        }
    }

    fn view(n: usize) -> Value {
        let (_, m) = crate::export::sample();
        data(&big(n), &m)
    }

    #[test]
    fn size_rule() {
        let v = view(5_001);
        assert_eq!(
            (v["view"].as_str(), v["folder_cap"].as_u64()),
            (Some("folders"), Some(5_000))
        );
        assert_eq!(view(5_000)["view"], "symbols");
        let f = &v["folders"];
        assert_eq!(f[0], json!(["d0", 1667]));
        assert_eq!(f.as_array().unwrap().len(), 3);
    }

    #[test]
    fn template_is_offline() {
        assert!(TEMPLATE.contains("Content-Security-Policy"));
        assert!(TEMPLATE.contains("default-src 'none'"));
        assert!(!TEMPLATE.contains("http:") && !TEMPLATE.contains("https:"));
        assert!(!TEMPLATE.contains("innerHTML"));
        assert_eq!(TEMPLATE.matches(PLACEHOLDER).count(), 1);
    }

    #[test]
    fn script_text_is_escaped_and_deterministic() {
        let (mut x, m) = crate::export::sample();
        x.nodes[0].name = "</script><b>&".into();
        let run = || {
            let mut b = Vec::new();
            write(&x, &m, &mut b).unwrap();
            String::from_utf8(b).unwrap()
        };
        let t = run();
        assert_eq!(t, run());
        assert!(t.contains("\\u003c/script\\u003e\\u003cb\\u003e\\u0026"));
        assert_eq!(t.matches("</script>").count(), TEMPLATE.matches("</script>").count());
    }

    #[test]
    fn folder_edges_count_strengths() {
        let (x, m) = crate::export::sample();
        let v = data(&x, &m);
        // Folders in byte order: (names) = 0, src = 1. src -> (names): one unproven;
        // src -> src: one proven, one other.
        assert_eq!(v["folder_edges"], json!([[1, 0, 0, 1, 0], [1, 1, 1, 0, 1]]));
    }
}
