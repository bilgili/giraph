//! Delta JSON Lines codec (design D3).
//!
//! `encode` is a hand-rolled writer: fixed key order, no spaces, no floats, one
//! record per line. String escaping goes through `serde_json`, which is
//! deterministic. `decode` accepts only canonical bytes: it parses, re-encodes,
//! and rejects input that differs. So every chain has exactly one byte form.

use std::fmt;

use gg_extract::Kind;
use serde_json::{Map, Value};

use super::model::{Delta, DeltaKind, Dep, Edge, EdgeKind, Header, Node, NodeId, Records, Target, hex16, parse_hex16};

#[derive(Debug, PartialEq, Eq)]
pub struct CodecError {
    /// 1-based line number; 0 for whole-file errors.
    pub line: usize,
    pub msg: String,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "delta line {}: {}", self.line, self.msg)
    }
}

impl std::error::Error for CodecError {}

pub fn encode(d: &Delta) -> Vec<u8> {
    let mut o = String::new();
    let h = &d.header;
    o.push_str(r#"{"t":"header","v":1,"kind":"#);
    jstr(&mut o, h.kind.as_str());
    for (k, v) in [
        ("source_sha", &h.source_sha),
        ("base_source_sha", &h.base_source_sha),
        ("parent_graph_rev", &h.parent_graph_rev),
    ] {
        o.push_str(&format!(r#","{k}":"#));
        match v {
            Some(s) => jstr(&mut o, s),
            None => o.push_str("null"),
        }
    }
    o.push_str(r#","engine":"#);
    jstr(&mut o, &h.engine);
    o.push_str(&format!(r#","fingerprint":"{}"}}"#, hex16(&h.fingerprint)));
    o.push('\n');

    let r = &d.records;
    r.remove_edges.iter().for_each(|e| edge(&mut o, "remove_edge", e));
    for id in &r.remove_nodes {
        o.push_str(&format!("{{\"op\":\"remove_node\",\"id\":\"{id}\"}}\n"));
    }
    r.remove_deps.iter().for_each(|x| dep(&mut o, "remove_dep", x));
    r.add_nodes.values().for_each(|n| node(&mut o, n));
    r.add_edges
        .iter()
        .chain(&r.lineage)
        .for_each(|e| edge(&mut o, "add_edge", e));
    r.add_deps.iter().for_each(|x| dep(&mut o, "add_dep", x));
    o.into_bytes()
}

fn jstr(o: &mut String, s: &str) {
    o.push_str(&serde_json::to_string(s).expect("string serialisation cannot fail"));
}

fn edge(o: &mut String, op: &str, e: &Edge) {
    o.push_str(&format!(
        r#"{{"op":"{op}","kind":"{}","from":"{}","#,
        e.kind.as_str(),
        e.from
    ));
    match &e.to {
        Target::Node(id) => o.push_str(&format!(r#""to":"{id}""#)),
        Target::Name(s) => {
            o.push_str(r#""to_name":"#);
            jstr(o, s);
        }
    }
    o.push_str("}\n");
}

fn dep(o: &mut String, op: &str, d: &Dep) {
    o.push_str(&format!(r#"{{"op":"{op}","file":"#));
    jstr(o, &d.file);
    o.push_str(r#","path":"#);
    jstr(o, &d.path);
    o.push_str("}\n");
}

fn node(o: &mut String, n: &Node) {
    o.push_str(&format!(
        r#"{{"op":"add_node","id":"{}","kind":"{}","file":"#,
        n.id, n.kind
    ));
    jstr(o, &n.file);
    for (k, v) in [("qn", &n.qn), ("sig", &n.sig), ("name", &n.name), ("label", &n.label)] {
        o.push_str(&format!(r#","{k}":"#));
        jstr(o, v);
    }
    o.push_str(&format!(
        r#","span":[{},{}],"body_hash":"{}","exported":{}}}"#,
        n.span[0],
        n.span[1],
        hex16(&n.body_hash),
        n.exported
    ));
    o.push('\n');
}

/// Largest delta (design D17 budget table). `repo` refuses a larger blob
/// from its header before it allocates; `sync` refuses to write one.
pub const MAX_DELTA_BYTES: u64 = 512 << 20;
/// Largest record line, LF excluded. Bounds the JSON value of one parse.
/// A node line holds four strings from one file of at most 1 MiB, each at
/// most 6 bytes per input byte after escaping, so a line of this engine
/// stays far below it in practice; `sync` refuses to write a delta that
/// breaks it, so every written chain stays readable.
pub const MAX_LINE_BYTES: usize = 8 << 20;

/// The size limits of a delta: [`MAX_DELTA_BYTES`] and [`MAX_LINE_BYTES`].
pub fn check_limits(bytes: &[u8]) -> Result<(), CodecError> {
    if bytes.len() as u64 > MAX_DELTA_BYTES {
        return Err(err(
            0,
            &format!(
                "delta of {} bytes is over the budget of {MAX_DELTA_BYTES} bytes",
                bytes.len()
            ),
        ));
    }
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.len() > MAX_LINE_BYTES {
            return Err(err(
                i + 1,
                &format!(
                    "line of {} bytes is over the budget of {MAX_LINE_BYTES} bytes",
                    line.len()
                ),
            ));
        }
    }
    Ok(())
}

pub fn decode(bytes: &[u8]) -> Result<Delta, CodecError> {
    check_limits(bytes)?;
    let text = std::str::from_utf8(bytes).map_err(|_| err(0, "not UTF-8"))?;
    let mut lines = text.split_terminator('\n').enumerate().map(|(i, l)| (i + 1, l));
    let (_, first) = lines.next().ok_or_else(|| err(0, "empty delta"))?;
    let header = parse_header(&obj(1, first)?).map_err(|m| err(1, &m))?;
    let mut records = Records::default();
    for (no, line) in lines {
        parse_record(&obj(no, line)?, &mut records).map_err(|m| err(no, &m))?;
    }
    // Edge `from` checks that one delta can decide alone (D2 invariant):
    // a root delta is the whole graph; a later delta must not add an edge
    // from a node it removes and does not add back. The fold checks the rest.
    let r = &records;
    let bad_from = |e: &&Edge| match header.kind {
        DeltaKind::Root => !r.add_nodes.contains_key(&e.from),
        _ => r.remove_nodes.contains(&e.from) && !r.add_nodes.contains_key(&e.from),
    };
    if let Some(e) = r.add_edges.iter().find(bad_from) {
        return Err(err(0, &format!("edge from missing node {}", e.from)));
    }
    let d = Delta { header, records };
    if encode(&d) != bytes {
        return Err(err(
            0,
            "not in canonical form (key order, record order, spacing, or duplicates)",
        ));
    }
    Ok(d)
}

fn err(line: usize, msg: &str) -> CodecError {
    CodecError {
        line,
        msg: msg.to_owned(),
    }
}

fn obj(no: usize, line: &str) -> Result<Map<String, Value>, CodecError> {
    match serde_json::from_str(line) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(err(no, "not a JSON object")),
        Err(e) => Err(err(no, &e.to_string())),
    }
}

type R<T> = Result<T, String>;

fn s<'a>(m: &'a Map<String, Value>, k: &str) -> R<&'a str> {
    m.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string field `{k}`"))
}

fn id(m: &Map<String, Value>, k: &str) -> R<NodeId> {
    NodeId::parse(s(m, k)?).ok_or_else(|| format!("`{k}` is not 32 lowercase hex"))
}

fn sha(m: &Map<String, Value>, k: &str) -> R<Option<String>> {
    match m.get(k) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(v)) if v.len() == 40 && v.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) => {
            Ok(Some(v.clone()))
        }
        _ => Err(format!("`{k}` is not null or 40 lowercase hex")),
    }
}

fn parse_header(m: &Map<String, Value>) -> R<Header> {
    if s(m, "t")? != "header" || m.get("v") != Some(&Value::from(1)) {
        return Err("expected header with v 1".into());
    }
    Ok(Header {
        kind: DeltaKind::parse(s(m, "kind")?).ok_or("unknown delta kind")?,
        source_sha: sha(m, "source_sha")?,
        base_source_sha: sha(m, "base_source_sha")?,
        parent_graph_rev: sha(m, "parent_graph_rev")?,
        engine: s(m, "engine")?.to_owned(),
        fingerprint: parse_hex16(s(m, "fingerprint")?).ok_or("`fingerprint` is not 32 lowercase hex")?,
    })
}

fn parse_edge(m: &Map<String, Value>) -> R<Edge> {
    let kind = s(m, "kind")?;
    let kind = EdgeKind::parse(kind).ok_or_else(|| format!("unknown edge kind {kind}"))?;
    let to = match (m.contains_key("to"), m.contains_key("to_name")) {
        (true, false) => Target::Node(id(m, "to")?),
        (false, true) => Target::Name(s(m, "to_name")?.to_owned()),
        _ => return Err("edge needs exactly one of `to`, `to_name`".into()),
    };
    Ok(Edge {
        kind,
        from: id(m, "from")?,
        to,
    })
}

fn parse_dep(m: &Map<String, Value>) -> R<Dep> {
    Ok(Dep {
        file: s(m, "file")?.to_owned(),
        path: s(m, "path")?.to_owned(),
    })
}

fn parse_node(m: &Map<String, Value>) -> R<Node> {
    let line = |v: &Value| v.as_u64().and_then(|x| u32::try_from(x).ok());
    let span = match m.get("span").and_then(Value::as_array).map(Vec::as_slice) {
        Some([a, b]) => [line(a).ok_or("bad span")?, line(b).ok_or("bad span")?],
        _ => return Err("bad span".into()),
    };
    let kind = s(m, "kind")?;
    let n = Node {
        id: id(m, "id")?,
        kind: Kind::parse(kind).ok_or_else(|| format!("unknown node kind {kind}"))?,
        file: s(m, "file")?.to_owned(),
        qn: s(m, "qn")?.to_owned(),
        sig: s(m, "sig")?.to_owned(),
        name: s(m, "name")?.to_owned(),
        label: s(m, "label")?.to_owned(),
        span,
        body_hash: parse_hex16(s(m, "body_hash")?).ok_or("`body_hash` is not 32 lowercase hex")?,
        exported: m.get("exported").and_then(Value::as_bool).ok_or("bad `exported`")?,
    };
    if NodeId::of(&n.key()) != n.id {
        return Err("node id does not match its key".into());
    }
    Ok(n)
}

fn parse_record(m: &Map<String, Value>, r: &mut Records) -> R<()> {
    match s(m, "op")? {
        "remove_edge" => {
            let e = parse_edge(m)?;
            if e.kind == EdgeKind::RenamedFrom {
                return Err("lineage records are never removed".into());
            }
            r.remove_edges.insert(e);
        }
        "remove_node" => {
            r.remove_nodes.insert(id(m, "id")?);
        }
        "remove_dep" => {
            r.remove_deps.insert(parse_dep(m)?);
        }
        "add_node" => {
            let n = parse_node(m)?;
            r.add_nodes.insert(n.id, n);
        }
        "add_edge" => {
            let e = parse_edge(m)?;
            match (e.kind, &e.to) {
                (EdgeKind::RenamedFrom, Target::Node(_)) => r.lineage.insert(e),
                (EdgeKind::RenamedFrom, Target::Name(_)) => return Err("lineage needs a node target".into()),
                _ => r.add_edges.insert(e),
            };
        }
        "add_dep" => {
            r.add_deps.insert(parse_dep(m)?);
        }
        other => return Err(format!("unknown op `{other}`")),
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use gg_extract::NodeKey;

    pub(crate) fn header(kind: DeltaKind) -> Header {
        Header {
            kind,
            source_sha: Some("a".repeat(40)),
            base_source_sha: (kind != DeltaKind::Root).then(|| "b".repeat(40)),
            parent_graph_rev: (kind != DeltaKind::Root).then(|| "c".repeat(40)),
            engine: "giraph 0.1.0".into(),
            fingerprint: [7; 16],
        }
    }

    #[test]
    fn line_over_budget_is_refused_before_parse() {
        let mut bytes = encode(&Delta {
            header: header(DeltaKind::Root),
            records: Records::default(),
        });
        bytes.extend(vec![b' '; MAX_LINE_BYTES + 1]);
        bytes.push(b'\n');
        let e = decode(&bytes).unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.msg.contains("over the budget"), "{e}");
    }

    fn sample() -> Delta {
        let f = Node::new(
            NodeKey::new(Kind::Function, "b.py", "b.g", "( )"),
            "g".into(),
            "Function".into(),
            [1, 3],
            [9; 16],
            true,
        );
        let old = NodeId([1; 16]);
        let mut r = Records::default();
        r.remove_edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: old,
            to: Target::Node(f.id),
        });
        r.remove_edges.insert(Edge {
            kind: EdgeKind::Usage,
            from: old,
            to: Target::Name("f\"\n é".into()),
        });
        r.remove_nodes.insert(old);
        r.remove_deps.insert(Dep {
            file: "a.py".into(),
            path: "b.py".into(),
        });
        r.add_edges.insert(Edge {
            kind: EdgeKind::Usage,
            from: f.id,
            to: Target::Name("f".into()),
        });
        r.lineage.insert(Edge {
            kind: EdgeKind::RenamedFrom,
            from: f.id,
            to: Target::Node(old),
        });
        r.add_deps.insert(Dep {
            file: "a.py".into(),
            path: "c.py".into(),
        });
        r.add_nodes.insert(f.id, f);
        Delta {
            header: header(DeltaKind::Commit),
            records: r,
        }
    }

    #[test]
    fn encode_decode_encode_is_byte_equal() {
        let bytes = encode(&sample());
        let d = decode(&bytes).unwrap();
        assert_eq!(d, sample());
        assert_eq!(encode(&d), bytes);
    }

    #[test]
    fn group_order_and_lineage_last() {
        let text = String::from_utf8(encode(&sample())).unwrap();
        let ops: Vec<&str> = text.lines().skip(1).map(|l| l.split('"').nth(3).unwrap()).collect();
        assert_eq!(
            ops,
            [
                "remove_edge",
                "remove_edge",
                "remove_node",
                "remove_dep",
                "add_node",
                "add_edge",
                "add_edge",
                "add_dep"
            ]
        );
        let last_edge = text.lines().nth(7).unwrap();
        assert!(last_edge.contains("RENAMED_FROM"), "{last_edge}");
        assert!(
            text.lines()
                .next()
                .unwrap()
                .ends_with(r#""fingerprint":"07070707070707070707070707070707"}"#)
        );
    }

    #[test]
    fn header_shape_is_fixed() {
        let mut d = sample();
        d.header = header(DeltaKind::Root);
        d.records = Records::default();
        let text = String::from_utf8(encode(&d)).unwrap();
        assert_eq!(
            text,
            format!(
                "{{\"t\":\"header\",\"v\":1,\"kind\":\"root\",\"source_sha\":\"{}\",\"base_source_sha\":null,\"parent_graph_rev\":null,\"engine\":\"giraph 0.1.0\",\"fingerprint\":\"{}\"}}\n",
                "a".repeat(40),
                "07".repeat(16)
            )
        );
        assert_eq!(decode(text.as_bytes()).unwrap(), d);
    }

    #[test]
    fn rejects_non_canonical_input() {
        let bytes = encode(&sample());
        let text = String::from_utf8(bytes.clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        // swapped record order
        let mut swapped = lines.clone();
        swapped.swap(1, 2);
        assert!(decode((swapped.join("\n") + "\n").as_bytes()).is_err());
        // duplicated record
        let dup = format!("{text}{}\n", lines[1]);
        assert!(decode(dup.as_bytes()).is_err());
        // spacing / key order
        assert!(decode(text.replacen("\"op\":", "\"op\": ", 1).as_bytes()).is_err());
        // missing final newline
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        // float span
        assert!(decode(text.replace("\"span\":[1,3]", "\"span\":[1.0,3]").as_bytes()).is_err());
        // tampered id
        let t = text.replace("\"qn\":\"b.g\"", "\"qn\":\"b.h\"");
        assert_ne!(t, text);
        assert!(decode(t.as_bytes()).unwrap_err().msg.contains("does not match"));
    }

    /// `add-schema-and-package-nodes` D2: the new kinds round-trip, and an
    /// unknown node kind fails closed with its name.
    #[test]
    fn schema_and_package_kinds_round_trip() {
        let mut d = sample();
        d.header = header(DeltaKind::Root);
        d.records = Records::default();
        let mut ids = Vec::new();
        for (kind, qn) in [(Kind::Table, "orders"), (Kind::View, "v"), (Kind::Package, "core")] {
            let n = Node::new(
                NodeKey::new(kind, "s.sql", qn, ""),
                qn.into(),
                kind.as_str().into(),
                [1, 2],
                [3; 16],
                true,
            );
            ids.push(n.id);
            d.records.add_nodes.insert(n.id, n);
        }
        for (kind, to) in [
            (EdgeKind::References, Target::Node(ids[0])),
            (EdgeKind::DependsOn, Target::Name("serde".into())),
        ] {
            d.records.add_edges.insert(Edge { kind, from: ids[0], to });
        }
        let bytes = encode(&d);
        assert_eq!(decode(&bytes).unwrap(), d);
        let text = String::from_utf8(bytes).unwrap();
        for s in [
            "\"kind\":\"Table\"",
            "\"kind\":\"View\"",
            "\"kind\":\"Package\"",
            "REFERENCES",
            "DEPENDS_ON",
        ] {
            assert!(text.contains(s), "{s}");
        }
        let bad = text.replacen("\"kind\":\"Table\"", "\"kind\":\"Tabel\"", 1);
        assert!(
            decode(bad.as_bytes())
                .unwrap_err()
                .msg
                .contains("unknown node kind Tabel")
        );
    }

    /// `add-rationale-and-section-nodes` D1: Section, Note, and ANNOTATES
    /// round-trip with no codec change.
    #[test]
    fn section_and_note_kinds_round_trip() {
        let mut d = sample();
        d.header = header(DeltaKind::Root);
        d.records = Records::default();
        let mut ids = Vec::new();
        for (kind, qn, sig) in [(Kind::Section, "R.Install", ""), (Kind::Note, "a.f.SAFETY", "#2")] {
            let n = Node::new(
                NodeKey::new(kind, "a.md", qn, sig),
                qn.into(),
                kind.as_str().into(),
                [1, 2],
                [3; 16],
                false,
            );
            ids.push(n.id);
            d.records.add_nodes.insert(n.id, n);
        }
        d.records.add_edges.insert(Edge {
            kind: EdgeKind::Annotates,
            from: ids[1],
            to: Target::Node(ids[0]),
        });
        let bytes = encode(&d);
        assert_eq!(decode(&bytes).unwrap(), d);
        let text = String::from_utf8(bytes).unwrap();
        for s in [
            "\"kind\":\"Section\"",
            "\"kind\":\"Note\"",
            "ANNOTATES",
            "\"sig\":\"#2\"",
        ] {
            assert!(text.contains(s), "{s}");
        }
    }

    #[test]
    fn rejects_edge_from_missing_node_where_determinable() {
        // Root: the delta is the whole graph, so `from` must be an added node.
        let mut root = sample();
        root.header = header(DeltaKind::Root);
        root.records.remove_edges.clear();
        root.records.remove_nodes.clear();
        root.records.remove_deps.clear();
        root.records.lineage.clear();
        assert!(decode(&encode(&root)).is_ok());
        root.records.add_edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: NodeId([5; 16]),
            to: Target::Name("x".into()),
        });
        assert!(decode(&encode(&root)).unwrap_err().msg.contains("from"));
        // Commit: `from` must not be a node this delta removes and does not add back.
        let mut d = sample();
        let old = *d.records.remove_nodes.iter().next().unwrap();
        d.records.add_edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: old,
            to: Target::Name("x".into()),
        });
        assert!(decode(&encode(&d)).unwrap_err().msg.contains("from"));
    }
}
