//! Graph data model (design D2) and the in-memory delta (design D3).
//!
//! Every collection is a `BTreeMap`/`BTreeSet` whose `Ord` equals the canonical
//! record order of D3, so iteration order is the encode order and no decision
//! depends on hash-map order (D2 order rule).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use gg_extract::{Kind, NodeKey};

/// 128-bit hash value: node id, body hash, engine fingerprint.
pub type Hash16 = [u8; 16];

/// First 16 bytes of a blake3 hash.
pub(crate) fn trunc16(h: blake3::Hash) -> Hash16 {
    let mut out = [0u8; 16];
    out.copy_from_slice(&h.as_bytes()[..16]);
    out
}

/// The bytes of the 1-based inclusive line span `span` of `blob`, with their
/// line ends (`add-rationale-and-section-nodes` D6). Lines split at `\n`; the
/// text after the last `\n` is the last line, empty when the blob ends in
/// `\n`. `None` for a span that starts at 0, ends before it starts, or ends
/// past the last line. The one owner of the span-to-lines rule.
pub fn span_lines(blob: &[u8], span: [u32; 2]) -> Option<&[u8]> {
    let [first, last] = span;
    if first == 0 || last < first {
        return None;
    }
    let ends: Vec<usize> = blob
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
        .collect();
    if last as usize > ends.len() + 1 {
        return None;
    }
    let start = if first == 1 { 0 } else { ends[first as usize - 2] + 1 };
    let end = ends.get(last as usize - 1).map_or(blob.len(), |i| i + 1);
    Some(&blob[start..end])
}

pub fn hex16(h: &Hash16) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(32);
    for b in h {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

/// Parse exactly 32 lowercase hex digits.
pub fn parse_hex16(s: &str) -> Option<Hash16> {
    let b = s.as_bytes();
    if b.len() != 32 {
        return None;
    }
    let nib = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = (nib(b[2 * i])? << 4) | nib(b[2 * i + 1])?;
    }
    Some(out)
}

/// Node id: `blake3(lp(kind) ‖ lp(file) ‖ lp(qn) ‖ lp(sig))[0..16]` (D2).
/// Raw-byte `Ord` equals the byte order of the lowercase hex spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub Hash16);

impl NodeId {
    pub fn of(key: &NodeKey) -> NodeId {
        let mut h = blake3::Hasher::new();
        for f in [key.kind.as_str(), &key.file, &key.qn, &key.sig] {
            let len = u32::try_from(f.len()).expect("node key field exceeds 4 GiB");
            h.update(&len.to_le_bytes());
            h.update(f.as_bytes());
        }
        NodeId(trunc16(h.finalize()))
    }

    pub fn parse(s: &str) -> Option<NodeId> {
        parse_hex16(s).map(NodeId)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex16(&self.0))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: NodeId,
    pub kind: Kind,
    pub file: String,
    pub qn: String,
    pub sig: String,
    pub name: String,
    pub label: String,
    pub span: [u32; 2],
    pub body_hash: Hash16,
    pub exported: bool,
}

impl Node {
    /// Build a node; the id is derived from the key, never passed in.
    pub fn new(key: NodeKey, name: String, label: String, span: [u32; 2], body_hash: Hash16, exported: bool) -> Node {
        Node {
            id: NodeId::of(&key),
            kind: key.kind,
            file: key.file,
            qn: key.qn,
            sig: key.sig,
            name,
            label,
            span,
            body_hash,
            exported,
        }
    }

    pub fn key(&self) -> NodeKey {
        NodeKey {
            kind: self.kind,
            file: self.file.clone(),
            qn: self.qn.clone(),
            sig: self.sig.clone(),
        }
    }

    /// Partition rule (D2): the node's file; a Folder node owns `<dir>/`.
    pub fn partition_key(&self) -> String {
        match self.kind {
            Kind::Folder => format!("{}/", self.file),
            _ => self.file.clone(),
        }
    }

    /// The name of the language row of the path (query-answer-economy D7),
    /// or `""` when no row claims it. Derived from the path, so it is not
    /// part of the graph format; the index stores keep it per row.
    pub fn lang(&self) -> &'static str {
        gg_extract::registry().for_path(&self.file).map_or("", |p| p.name())
    }

    /// The Module node of the file itself (file-graph-outline D2): the
    /// extractor names it by its path. A namespace Module has another name.
    pub fn is_file_module(&self) -> bool {
        self.kind == Kind::Module && self.name == self.file
    }

    /// `qn` inside its file (def-scope-one-owner D5): without the definition
    /// scope of the file (`gg_extract::def_scope`) and its `.`. `module` is the
    /// file module qn of `self.file`. No module, an empty scope, or a `qn`
    /// outside the scope: the whole `qn`.
    pub fn short_qn(&self, module: Option<&str>) -> &str {
        let Some(m) = module else { return &self.qn };
        let scope = gg_extract::def_scope(&self.file, m);
        if scope.is_empty() {
            return &self.qn;
        }
        self.qn
            .strip_prefix(scope)
            .and_then(|q| q.strip_prefix('.'))
            .unwrap_or(&self.qn)
    }
}

/// Edge kinds (D2). Variants are declared in byte order of their wire names, so
/// the derived `Ord` is the canonical byte order (D3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EdgeKind {
    Annotates,
    Calls,
    Contains,
    Defines,
    DependsOn,
    Implements,
    Imports,
    Inherits,
    Reads,
    References,
    RenamedFrom,
    TypeRef,
    Usage,
}

impl EdgeKind {
    pub const ALL: [EdgeKind; 13] = [
        EdgeKind::Annotates,
        EdgeKind::Calls,
        EdgeKind::Contains,
        EdgeKind::Defines,
        EdgeKind::DependsOn,
        EdgeKind::Implements,
        EdgeKind::Imports,
        EdgeKind::Inherits,
        EdgeKind::Reads,
        EdgeKind::References,
        EdgeKind::RenamedFrom,
        EdgeKind::TypeRef,
        EdgeKind::Usage,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            EdgeKind::Annotates => "ANNOTATES",
            EdgeKind::Calls => "CALLS",
            EdgeKind::Contains => "CONTAINS",
            EdgeKind::Defines => "DEFINES",
            EdgeKind::DependsOn => "DEPENDS_ON",
            EdgeKind::Implements => "IMPLEMENTS",
            EdgeKind::Imports => "IMPORTS",
            EdgeKind::Inherits => "INHERITS",
            EdgeKind::Reads => "READS",
            EdgeKind::References => "REFERENCES",
            EdgeKind::RenamedFrom => "RENAMED_FROM",
            EdgeKind::TypeRef => "TYPE_REF",
            EdgeKind::Usage => "USAGE",
        }
    }

    pub fn parse(s: &str) -> Option<EdgeKind> {
        EdgeKind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Edge target: a node id or an unresolved name (D2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Node(NodeId),
    Name(String),
}

/// Canonical order (D3): by the bytes of the `to` / `to_name` value, then
/// `to` before `to_name` on equal bytes (tie-break so the order is total).
impl Ord for Target {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Target::Node(a), Target::Node(b)) => a.cmp(b),
            (Target::Name(a), Target::Name(b)) => a.as_bytes().cmp(b.as_bytes()),
            (Target::Node(a), Target::Name(b)) => a.to_string().as_bytes().cmp(b.as_bytes()).then(Ordering::Less),
            (Target::Name(a), Target::Node(b)) => a.as_bytes().cmp(b.to_string().as_bytes()).then(Ordering::Greater),
        }
    }
}

impl PartialOrd for Target {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Field order is the canonical key order `(kind, from, to|to_name)` (D3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Edge {
    pub kind: EdgeKind,
    pub from: NodeId,
    pub to: Target,
}

/// Resolution dependency: `file` probed `path` (D2). Order `(file, path)` (D3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dep {
    pub file: String,
    pub path: String,
}

/// Node, edge, and dep sets. Lineage is never part of a `Graph` (D3, gap G1),
/// so `==` is the AC-5 comparison.
///
/// Invariant: every edge's `from` is a node of the graph (edges belong to the
/// partition of their `from` node).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: BTreeMap<NodeId, Node>,
    pub edges: BTreeSet<Edge>,
    pub deps: BTreeSet<Dep>,
}

impl Graph {
    /// Split into partitions by the D2 partition rule.
    pub fn partitions(&self) -> BTreeMap<String, Graph> {
        let mut parts: BTreeMap<String, Graph> = BTreeMap::new();
        for (id, n) in &self.nodes {
            parts.entry(n.partition_key()).or_default().nodes.insert(*id, n.clone());
        }
        for e in &self.edges {
            if let Some(n) = self.nodes.get(&e.from) {
                parts.entry(n.partition_key()).or_default().edges.insert(e.clone());
            }
        }
        for d in &self.deps {
            parts.entry(d.file.clone()).or_default().deps.insert(d.clone());
        }
        parts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaKind {
    Root,
    Commit,
    Working,
}

impl DeltaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeltaKind::Root => "root",
            DeltaKind::Commit => "commit",
            DeltaKind::Working => "working",
        }
    }

    pub fn parse(s: &str) -> Option<DeltaKind> {
        [DeltaKind::Root, DeltaKind::Commit, DeltaKind::Working]
            .into_iter()
            .find(|k| k.as_str() == s)
    }
}

/// Delta header (D3). Shas are 40 lowercase hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: DeltaKind,
    pub source_sha: Option<String>,
    pub base_source_sha: Option<String>,
    pub parent_graph_rev: Option<String>,
    pub engine: String,
    pub fingerprint: Hash16,
}

/// Delta body, one field per D3 record group, each in canonical order.
/// `lineage` holds the `RENAMED_FROM` add_edge records, written last in group 5.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    pub remove_edges: BTreeSet<Edge>,
    pub remove_nodes: BTreeSet<NodeId>,
    pub remove_deps: BTreeSet<Dep>,
    pub add_nodes: BTreeMap<NodeId, Node>,
    pub add_edges: BTreeSet<Edge>,
    pub lineage: BTreeSet<Edge>,
    pub add_deps: BTreeSet<Dep>,
}

impl Records {
    pub fn is_empty(&self) -> bool {
        *self == Records::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub header: Header,
    pub records: Records,
}

#[cfg(test)]
mod tests {
    #[test]
    fn span_lines_rule() {
        use super::span_lines;
        let b = b"a\nbb\r\nc";
        assert_eq!(span_lines(b, [2, 2]), Some(&b"bb\r\n"[..]));
        assert_eq!(span_lines(b, [2, 3]), Some(&b"bb\r\nc"[..]));
        assert_eq!(span_lines(b, [1, 1]), Some(&b"a\n"[..]));
        assert_eq!(span_lines(b, [3, 4]), None);
        assert_eq!(span_lines(b, [0, 1]), None);
        assert_eq!(span_lines(b, [2, 1]), None);
        // A final line end opens an empty last line.
        assert_eq!(span_lines(b"a\n", [2, 2]), Some(&b""[..]));
    }

    use super::*;

    #[test]
    fn edge_kind_ord_is_wire_byte_order() {
        let mut by_name = EdgeKind::ALL;
        by_name.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        assert_eq!(by_name, EdgeKind::ALL);
        let mut sorted = EdgeKind::ALL;
        sorted.sort();
        assert_eq!(sorted, EdgeKind::ALL);
    }

    #[test]
    fn node_id_is_length_prefixed() {
        // Without length prefixes these two keys would hash the same bytes.
        let a = NodeKey::new(Kind::Function, "ab", "c", "");
        let b = NodeKey::new(Kind::Function, "a", "bc", "");
        assert_ne!(NodeId::of(&a), NodeId::of(&b));
        assert_eq!(NodeId::of(&a), NodeId::of(&a.clone()));
    }

    #[test]
    fn short_qn_and_file_module() {
        let n = |kind, file: &str, qn: &str, name: &str| {
            Node::new(
                NodeKey::new(kind, file, qn, ""),
                name.into(),
                String::new(),
                [1, 1],
                [0; 16],
                false,
            )
        };
        let short = |file, qn, module| n(Kind::Function, file, qn, "f").short_qn(module).to_owned();
        assert_eq!(short("a.py", "pkg.a.C.m", Some("pkg.a")), "C.m");
        assert_eq!(short("pkg/__init__.py", "pkg.f", Some("pkg.__init__")), "f");
        assert_eq!(short("src/index.ts", "t.src.f", Some("t.src.index")), "f");
        assert_eq!(
            short("a.py", "other.f", Some("pkg.a")),
            "other.f",
            "no prefix: whole qn"
        );
        assert_eq!(
            short("a.py", "pkg.ab", Some("pkg.a")),
            "pkg.ab",
            "a prefix ends at a dot"
        );
        assert_eq!(short("a.py", "pkg.a.f", None), "pkg.a.f");
        assert_eq!(
            short("src/index.ts", "t.src.index", Some("t.src.index")),
            "index",
            "a def named index"
        );
        assert_eq!(
            short("src/index.ts", "t.src.index.m", Some("t.src.index")),
            "index.m",
            "a member of a type named index"
        );
        assert_eq!(
            short("pkg/index/index.go", "pkg.index.F", Some("pkg.index")),
            "F",
            "Go: the module is the folder"
        );
        assert_eq!(short("index.ts", "f", Some("index")), "f", "empty scope");
        assert!(n(Kind::Module, "a.ts", "t.a", "a.ts").is_file_module());
        assert!(
            !n(Kind::Module, "a.ts", "t.a.Outer", "Outer").is_file_module(),
            "a namespace"
        );
        assert!(!n(Kind::File, "a.ts", "", "a.ts").is_file_module());
    }

    #[test]
    fn node_id_hex_roundtrip_and_order() {
        let a = NodeId::of(&NodeKey::new(Kind::File, "a.py", "", ""));
        let b = NodeId::of(&NodeKey::new(Kind::File, "b.py", "", ""));
        assert_eq!(NodeId::parse(&a.to_string()), Some(a));
        assert_eq!(a.cmp(&b), a.to_string().cmp(&b.to_string()));
        assert_eq!(NodeId::parse("ABCDEF00000000000000000000000000"), None);
    }

    #[test]
    fn target_order_is_value_bytes() {
        let id = NodeId([0xab; 16]);
        let same = Target::Name(id.to_string());
        assert!(Target::Node(id) < same);
        assert!(Target::Name("0".into()) < Target::Node(id));
        assert!(Target::Node(id) < Target::Name("b".into()));
    }

    #[test]
    fn folder_partition_has_trailing_slash() {
        let n = Node::new(
            NodeKey::new(Kind::Folder, "pkg", "pkg", ""),
            "pkg".into(),
            "Folder".into(),
            [0, 0],
            [0; 16],
            false,
        );
        assert_eq!(n.partition_key(), "pkg/");
    }
}
