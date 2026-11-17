//! Cypher for an empty Neo4j or FalkorDB database (D4). Labels and relation
//! types come only from the fixed kind names; user text goes only inside
//! single-quoted strings.

use std::fmt::Write as _;
use std::io::{self, Write};

use super::Export;

pub(crate) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('\'');
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\'' => o.push_str("\\'"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(o, "\\u{:04X}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('\'');
    o
}

pub fn write(x: &Export, w: &mut dyn Write) -> io::Result<()> {
    let mut w = io::BufWriter::new(w);
    writeln!(w, "CREATE INDEX FOR (n:GiraphNode) ON (n.id);")?;
    for n in &x.nodes {
        writeln!(
            w,
            "CREATE (:GiraphNode:{} {{id: {}, kind: {}, name: {}, qn: {}, file: {}, span_start: {}, span_end: {}}});",
            n.kind,
            esc(&n.id),
            esc(n.kind),
            esc(&n.name),
            esc(&n.qn),
            esc(&n.file),
            n.span[0],
            n.span[1]
        )?;
    }
    for e in &x.edges {
        let props = e
            .strength_text()
            .map(|s| format!(" {{strength: '{s}'}}"))
            .unwrap_or_default();
        writeln!(
            w,
            "MATCH (a:GiraphNode {{id: {}}}), (b:GiraphNode {{id: {}}}) CREATE (a)-[:{}{props}]->(b);",
            esc(&x.nodes[e.from].id),
            esc(&x.nodes[e.to].id),
            e.kind.as_str()
        )?;
    }
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_rule() {
        assert_eq!(esc("a'b\\c\nd\u{1}"), "'a\\'b\\\\c\\nd\\u0001'");
    }

    #[test]
    fn strength_property() {
        let (x, _) = crate::export::sample();
        let mut b = Vec::new();
        write(&x, &mut b).unwrap();
        let t = String::from_utf8(b).unwrap();
        assert!(t.contains("[:CALLS {strength: 'proven'}]"));
        assert!(t.contains("[:USAGE {strength: 'unproven'}]"));
        assert!(t.contains("(a)-[:DEFINES]->(b);"));
        assert!(t.contains("{id: 'name:x\\'y', kind: 'Name'"));
        assert!(t.starts_with("CREATE INDEX FOR (n:GiraphNode) ON (n.id);\n"));
    }
}
