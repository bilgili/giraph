//! Node-link JSON (D4). The writer fixes the key order by hand, so the output
//! does not depend on a `serde_json` feature flag.

use std::io::{self, Write};

use super::{Export, Meta};

pub(crate) fn q(s: &str) -> String {
    serde_json::to_string(s).expect("a string serializes")
}

pub fn write(x: &Export, m: &Meta, w: &mut dyn Write) -> io::Result<()> {
    let mut w = io::BufWriter::new(w);
    write!(
        w,
        "{{\"directed\":true,\"multigraph\":true,\"graph\":{{\"fingerprint\":{},\"graph_commit\":{},\"source\":{}}},\"nodes\":[",
        q(&m.fingerprint),
        q(&m.graph_commit),
        q(&m.source)
    )?;
    for (i, n) in x.nodes.iter().enumerate() {
        let sep = if i == 0 { "" } else { "," };
        write!(
            w,
            "{sep}\n{{\"file\":{},\"id\":{},\"kind\":{},\"name\":{},\"qn\":{},\"span\":[{},{}]}}",
            q(&n.file),
            q(&n.id),
            q(n.kind),
            q(&n.name),
            q(&n.qn),
            n.span[0],
            n.span[1]
        )?;
    }
    write!(w, "\n],\"edges\":[")?;
    for (i, e) in x.edges.iter().enumerate() {
        let sep = if i == 0 { "" } else { "," };
        let k = q(e.kind.as_str());
        let strength = e
            .strength_text()
            .map(|s| format!("\"strength\":{},", q(s)))
            .unwrap_or_default();
        write!(
            w,
            "{sep}\n{{\"key\":{k},\"kind\":{k},\"source\":{},{strength}\"target\":{}}}",
            q(&x.nodes[e.from].id),
            q(&x.nodes[e.to].id)
        )?;
    }
    writeln!(w, "\n]}}")?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_and_key_order() {
        let (x, m) = crate::export::sample();
        let mut a = Vec::new();
        write(&x, &m, &mut a).unwrap();
        let mut b = Vec::new();
        write(&x, &m, &mut b).unwrap();
        assert_eq!(a, b);
        let t = String::from_utf8(a).unwrap();
        let want = "{\"directed\":true,\"multigraph\":true,\"graph\":{\"fingerprint\":\"f0\",\"graph_commit\":\"g0\",\"source\":\"s0\"},\"nodes\":[\n\
{\"file\":\"src/a.py\",\"id\":\"aa\",\"kind\":\"Function\",\"name\":\"parse\",\"qn\":\"a.parse\",\"span\":[3,9]},\n\
{\"file\":\"src/b.py\",\"id\":\"bb\",\"kind\":\"Function\",\"name\":\"load\",\"qn\":\"b.load\",\"span\":[1,4]},\n\
{\"file\":\"\",\"id\":\"name:x'y\",\"kind\":\"Name\",\"name\":\"x'y\",\"qn\":\"x'y\",\"span\":[0,0]}\n\
],\"edges\":[\n\
{\"key\":\"CALLS\",\"kind\":\"CALLS\",\"source\":\"aa\",\"strength\":\"proven\",\"target\":\"bb\"},\n\
{\"key\":\"USAGE\",\"kind\":\"USAGE\",\"source\":\"aa\",\"strength\":\"unproven\",\"target\":\"name:x'y\"},\n\
{\"key\":\"DEFINES\",\"kind\":\"DEFINES\",\"source\":\"aa\",\"target\":\"bb\"}\n\
]}\n";
        assert_eq!(t, want);
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        assert!(v["edges"][2].get("strength").is_none());
    }
}
