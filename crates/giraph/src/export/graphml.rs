//! GraphML (D4). Edges carry no `id` attribute; an edge with no strength has
//! no `strength` data element.

use std::io::{self, Write};

use super::{Export, Meta};

/// XML 1.0 escape: the five entities, and U+FFFD for a forbidden control char.
pub(crate) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => o.push('\u{FFFD}'),
            c => o.push(c),
        }
    }
    o
}

pub fn write(x: &Export, m: &Meta, w: &mut dyn Write) -> io::Result<()> {
    let mut w = io::BufWriter::new(w);
    writeln!(w, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
    writeln!(w, "<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">")?;
    for (id, target, name, ty) in [
        ("fingerprint", "graph", "fingerprint", "string"),
        ("graph_commit", "graph", "graph_commit", "string"),
        ("source", "graph", "source", "string"),
        ("kind", "node", "kind", "string"),
        ("name", "node", "name", "string"),
        ("qn", "node", "qn", "string"),
        ("file", "node", "file", "string"),
        ("span_start", "node", "span_start", "int"),
        ("span_end", "node", "span_end", "int"),
        ("ekind", "edge", "kind", "string"),
        ("strength", "edge", "strength", "string"),
    ] {
        writeln!(
            w,
            "  <key id=\"{id}\" for=\"{target}\" attr.name=\"{name}\" attr.type=\"{ty}\"/>"
        )?;
    }
    writeln!(w, "  <graph id=\"G\" edgedefault=\"directed\">")?;
    for (k, v) in [
        ("fingerprint", &m.fingerprint),
        ("graph_commit", &m.graph_commit),
        ("source", &m.source),
    ] {
        writeln!(w, "    <data key=\"{k}\">{}</data>", esc(v))?;
    }
    for n in &x.nodes {
        writeln!(w, "    <node id=\"{}\">", esc(&n.id))?;
        for (k, v) in [("kind", n.kind), ("name", &n.name), ("qn", &n.qn), ("file", &n.file)] {
            writeln!(w, "      <data key=\"{k}\">{}</data>", esc(v))?;
        }
        writeln!(w, "      <data key=\"span_start\">{}</data>", n.span[0])?;
        writeln!(w, "      <data key=\"span_end\">{}</data>", n.span[1])?;
        writeln!(w, "    </node>")?;
    }
    for e in &x.edges {
        writeln!(
            w,
            "    <edge source=\"{}\" target=\"{}\">",
            esc(&x.nodes[e.from].id),
            esc(&x.nodes[e.to].id)
        )?;
        writeln!(w, "      <data key=\"ekind\">{}</data>", e.kind.as_str())?;
        if let Some(s) = e.strength_text() {
            writeln!(w, "      <data key=\"strength\">{s}</data>")?;
        }
        writeln!(w, "    </edge>")?;
    }
    writeln!(w, "  </graph>")?;
    writeln!(w, "</graphml>")?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_rule() {
        assert_eq!(esc("a<b>&\"'\u{1}\tz"), "a&lt;b&gt;&amp;&quot;&apos;\u{FFFD}\tz");
    }

    #[test]
    fn deterministic_and_strength_only_when_present() {
        let (x, m) = crate::export::sample();
        let run = || {
            let mut b = Vec::new();
            write(&x, &m, &mut b).unwrap();
            String::from_utf8(b).unwrap()
        };
        let t = run();
        assert_eq!(t, run());
        assert!(t.contains("<data key=\"strength\">proven</data>"));
        assert!(t.contains("<data key=\"strength\">unproven</data>"));
        assert_eq!(t.matches("key=\"strength\"").count(), 2);
        assert!(t.contains("<node id=\"name:x&apos;y\">"));
        assert!(t.ends_with("</graphml>\n"));
    }
}
