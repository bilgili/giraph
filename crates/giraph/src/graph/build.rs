//! Full build of a [`Graph`] from a [`TreeView`] (design D2, D4, D13, D15).
//!
//! # Design note (slice 2)
//!
//! Owner: `graph` (pure). Seams: `TreeView` in (bytes at one commit, from
//! `repo` or a test double), `gg_extract::extract` across the language seam
//! (bytes → `FileFacts` with `NodeKey` inputs), `Graph` / `Delta` out. Ids are
//! hashed here only, through `Node::new` / `NodeId::of`.
//!
//! Per file, [`file_partition`] turns facts into the partition of that file:
//! File CONTAINS Module, Module DEFINES Function / Class / Variable, Class
//! DEFINES Method, Module IMPORTS a name, Class INHERITS or IMPLEMENTS a name, the
//! enclosing node USAGE a callee or value name, a def TYPE_REF each type name of
//! its signature (`signature-type-edges`), and a Function, Method, or Class
//! READS a proven Variable (`proven-variable-reads`). Folder nodes and Folder
//! CONTAINS edges come from the path set alone.
//!
//! # Design note (slice 5: resolution)
//!
//! [`file_part`] runs the plugin's resolver (design D5) with a [`Probe`], the
//! `ModuleView` over the same `TreeView`. The probe records every path the
//! resolver asks for, present or absent, as a `Dep { file, path }` of the
//! partition (self-probes dropped: a file is always in its own changed set).
//! The resolver returns proven `NodeKey`s; this module alone turns them into
//! edges and ids (D6): a proven call is CALLS to the node, an unproven one
//! stays USAGE to the name; a proven import is IMPORTS to the Module node; a
//! proven base is IMPLEMENTS when the target's label is `Interface`, else
//! INHERITS, to the node (`cbm_semantic_base_edge_type`, pass_semantic.c:816).
//! The facts cache ([`Ctx`]) lives for one `build` / `build_partitions` call
//! (D5: no state across runs).
//!
//! Key collisions in one file merge (D2): payload of the lowest start line,
//! span hull. Every map is a `BTreeMap`, so no decision depends on hash order.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

use std::sync::Arc;

use gg_extract::manifest::{self, MANIFEST_NAMES};
use gg_extract::{
    FileFacts, Kind, ModuleView, NodeKey, PackageFact, QnCtx, Resolution, Resolved, kind_for_label, registry,
};

use super::diff::diff;
use super::model::{Delta, DeltaKind, Dep, Edge, EdgeKind, Graph, Hash16, Header, Node, NodeId, Target, trunc16};

/// A git tree at one commit (design D15). Owned by `graph`; `repo` and `watch`
/// implement it.
pub trait TreeView {
    /// Indexable files: regular blobs (`100644`, `100755`) with a registered
    /// extension, valid UTF-8 paths only, sorted.
    fn files(&self) -> io::Result<Vec<String>>;
    /// Content of any regular blob, `None` when the path is not one. A blob
    /// over [`MAX_FILE_BYTES`] is [`Blob::Large`]: an implementation must not
    /// allocate its full size (Codex B2); [`read_blob`] does this.
    fn blob(&self, path: &str) -> io::Result<Option<Blob>>;
}

/// Files above this size yield only a File node labelled `skipped:size` (G12).
pub const MAX_FILE_BYTES: usize = 1 << 20;

/// The content of one blob as the engine sees it (design D15, G12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blob {
    /// At most [`MAX_FILE_BYTES`] bytes.
    Bytes(Vec<u8>),
    /// Over the cap: only the content hash, streamed (the `skipped:size` File node).
    Large(Hash16),
}

impl Blob {
    /// Classifies bytes that are already in memory (test doubles).
    pub fn of(bytes: Vec<u8>) -> Blob {
        if bytes.len() > MAX_FILE_BYTES {
            Blob::Large(hash16(&bytes))
        } else {
            Blob::Bytes(bytes)
        }
    }
}

/// Reads a blob from `r` with at most `MAX_FILE_BYTES + 1` bytes in memory.
/// `size_hint` sizes the first buffer only, so an untrusted size never
/// drives the allocation. A longer stream is hashed in chunks and becomes
/// [`Blob::Large`] with the same hash as [`Blob::of`] of the whole bytes.
pub fn read_blob(mut r: impl Read, size_hint: u64) -> io::Result<Blob> {
    let cap = MAX_FILE_BYTES + 1;
    let mut head = Vec::with_capacity(usize::try_from(size_hint).unwrap_or(cap).min(cap));
    (&mut r).take(cap as u64).read_to_end(&mut head)?;
    if head.len() <= MAX_FILE_BYTES {
        return Ok(Blob::Bytes(head));
    }
    let mut h = blake3::Hasher::new();
    h.update(&head);
    drop(head);
    io::copy(&mut r, &mut h)?;
    Ok(Blob::Large(trunc16(h.finalize())))
}

/// Production QN context: the empty project prefix (G8).
const QN: QnCtx<'static> = QnCtx { project: "" };

pub fn engine() -> String {
    format!("giraph {}", env!("CARGO_PKG_VERSION"))
}

/// The engine passes of the builder that are no part of one plugin, by name,
/// with their versions (`add-schema-and-package-nodes` D8). `packages`: the
/// package index and the package rule. `domain`: the exclude rule of
/// `.giraphignore` (`add-index-exclude-file` D5).
pub const PASSES: &[(&str, u32)] = &[("domain", super::domain::VERSION), ("packages", 1)];

/// Engine fingerprint (D3): the first 16 bytes of a blake3 hash over the
/// engine version and [`fingerprint_inputs`]. The inputs carry no path, host
/// data, or time.
pub fn fingerprint() -> Hash16 {
    fingerprint_of(&fingerprint_inputs())
}

/// The `gg-extract` inputs (grammar crate versions from `Cargo.lock`, per
/// plugin its name, extensions, version, resolver name, and resolver
/// version, the routing probe, the kinds, labels, and passes), then the
/// builder lines of [`engine_inputs`].
pub fn fingerprint_inputs() -> Vec<String> {
    let mut v = gg_extract::fingerprint_inputs();
    v.extend(engine_inputs(&EdgeKind::ALL, PASSES));
    v
}

/// The engine-wide lines of the builder (D8): the edge list, then one line
/// per pass in name order.
pub fn engine_inputs(edges: &[EdgeKind], passes: &[(&str, u32)]) -> Vec<String> {
    let edges: Vec<&str> = edges.iter().map(|k| k.as_str()).collect();
    let mut out = vec![format!("edges {}", edges.join(","))];
    out.extend(gg_extract::pass_lines(passes));
    out
}

/// The fingerprint of an explicit input list; [`fingerprint`] for a plugin set.
pub fn fingerprint_of(inputs: &[String]) -> Hash16 {
    let mut h = blake3::Hasher::new();
    let mut lp = |s: &str| {
        h.update(&u32::try_from(s.len()).expect("fingerprint field").to_le_bytes());
        h.update(s.as_bytes());
    };
    lp(&engine());
    for i in inputs {
        lp(i);
    }
    trunc16(h.finalize())
}

pub(crate) fn hash16(bytes: &[u8]) -> Hash16 {
    trunc16(blake3::hash(bytes))
}

pub(crate) fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Parent directory without trailing slash; `None` at the root.
fn parent_dir(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(d, _)| d)
}

fn key_id(k: &NodeKey) -> NodeId {
    NodeId::of(k)
}

fn file_key(path: &str) -> NodeKey {
    NodeKey::new(Kind::File, path, &gg_extract::fqn_file(&QN, path), "")
}

/// The id of the File node of `path` (`add-rationale-and-section-nodes` D6).
pub(crate) fn file_id(path: &str) -> NodeId {
    key_id(&file_key(path))
}

fn folder_key(dir: &str) -> NodeKey {
    NodeKey::new(Kind::Folder, dir, &gg_extract::fqn_folder(&QN, dir), "")
}

/// The key of the Package node of the manifest `path` (D5): its QN is the
/// plain package name.
fn package_key(path: &str, name: &str) -> NodeKey {
    NodeKey::new(Kind::Package, path, name, "")
}

/// Accumulates nodes by key and merges collisions (D2).
#[derive(Default)]
struct Part {
    nodes: BTreeMap<NodeKey, Node>,
    edges: BTreeSet<Edge>,
}

impl Part {
    fn add(&mut self, key: NodeKey, name: &str, label: &str, span: [u32; 2], body: Hash16, exported: bool) {
        let new = Node::new(key.clone(), name.to_owned(), label.to_owned(), span, body, exported);
        match self.nodes.get_mut(&key) {
            None => {
                self.nodes.insert(key, new);
            }
            Some(old) => {
                let hull = [old.span[0].min(span[0]), old.span[1].max(span[1])];
                if span[0] < old.span[0] {
                    *old = new;
                }
                old.span = hull;
            }
        }
    }

    fn edge(&mut self, kind: EdgeKind, from: &NodeKey, to: Target) {
        self.edges.insert(Edge {
            kind,
            from: key_id(from),
            to,
        });
    }

    /// Assert unique ids (D2) and hand over as a graph.
    fn into_graph(self) -> Graph {
        let mut g = Graph::default();
        for (key, n) in self.nodes {
            let id = n.id;
            assert!(g.nodes.insert(id, n).is_none(), "node id collision for key {key:?}");
        }
        g.edges = self.edges;
        g
    }
}

/// The partition of one file (D2 partition rule) from its extracted facts.
/// `deps_targets` is parallel to the dependencies of `facts.package`: the
/// Package node of a dependency, or `None` for a name target
/// (`add-schema-and-package-nodes` D5; [`file_part`] computes it). `dropped`
/// counts labels without a kind (logged by the caller).
pub fn file_partition(
    path: &str,
    bytes: &[u8],
    facts: &FileFacts,
    res: &Resolution,
    deps_targets: &[Option<NodeKey>],
    dropped: &mut BTreeMap<String, usize>,
) -> Graph {
    let mut p = Part::default();
    let file = file_key(path);
    let module = NodeKey::new(Kind::Module, path, &facts.module_qn, "");
    let mut def_keys: Vec<(NodeKey, Option<String>)> = Vec::new();
    for d in &facts.defs {
        let Some(kind) = kind_for_label(&d.label) else {
            *dropped.entry(d.label.clone()).or_default() += 1;
            continue;
        };
        let key = NodeKey::new(kind, path, &d.qn, &d.signature);
        p.add(
            key.clone(),
            &d.name,
            &d.label,
            [d.start_line, d.end_line],
            d.body_hash,
            d.exported,
        );
        // `signature-type-edges` D5: one TYPE_REF to each type name, by name.
        for t in &d.type_refs {
            p.edge(EdgeKind::TypeRef, &key, Target::Name(t.clone()));
        }
        // `add-schema-and-package-nodes` D3: a foreign key is REFERENCES to
        // the Table node of the one `Table` def of that name in this file,
        // else to the name. Defs, not nodes: two defs of one name merge into
        // one node, which proves nothing.
        for t in &d.references {
            let mut tables = facts
                .defs
                .iter()
                .filter(|o| o.name == *t && kind_for_label(&o.label) == Some(Kind::Table));
            let to = match (tables.next(), tables.next()) {
                (Some(o), None) => Target::Node(key_id(&NodeKey::new(Kind::Table, path, &o.qn, &o.signature))),
                _ => Target::Name(t.clone()),
            };
            p.edge(EdgeKind::References, &key, to);
        }
        def_keys.push((key, d.parent.clone()));
    }
    let module_span = p.nodes.get(&module).map_or([1, 1], |n| n.span);
    p.add(file.clone(), basename(path), "File", module_span, hash16(bytes), false);
    p.edge(EdgeKind::Contains, &file, Target::Node(key_id(&module)));
    // `add-schema-and-package-nodes` D5: the Package of a manifest, DEFINES
    // from the Module, one DEPENDS_ON per dependency.
    if let Some(pk) = &facts.package {
        let key = package_key(path, &pk.name);
        p.add(key.clone(), &pk.name, pk.ecosystem, module_span, hash16(bytes), true);
        p.edge(EdgeKind::Defines, &module, Target::Node(key_id(&key)));
        for (i, dep) in pk.deps.iter().enumerate() {
            let to = match deps_targets.get(i).cloned().flatten() {
                Some(t) => Target::Node(key_id(&t)),
                None => Target::Name(dep.clone()),
            };
            p.edge(EdgeKind::DependsOn, &key, to);
        }
    }

    // Containment and the per-def edges.
    for (key, parent) in &def_keys {
        let (kind, from) = match (key.kind, parent) {
            (Kind::Module, _) => continue,
            (Kind::Method, Some(pq)) => {
                let class = NodeKey::new(Kind::Class, path, pq, "");
                if p.nodes.contains_key(&class) {
                    (EdgeKind::Defines, class)
                } else {
                    (EdgeKind::Defines, module.clone())
                }
            }
            // `add-rationale-and-section-nodes` D2: a sub-section is CONTAINS
            // from the Section of its parent QN whose span holds its start
            // line (two parents of one QN stay apart by span).
            (Kind::Section, Some(pq)) => {
                let at = p.nodes[key].span[0];
                let parent = p
                    .nodes
                    .iter()
                    .find(|(k, n)| k.kind == Kind::Section && k.qn == *pq && n.span[0] < at && at <= n.span[1])
                    .map(|(k, _)| k.clone());
                match parent {
                    Some(k) => (EdgeKind::Contains, k),
                    None => (EdgeKind::Defines, module.clone()),
                }
            }
            _ => (EdgeKind::Defines, module.clone()),
        };
        p.edge(kind, &from, Target::Node(key_id(key)));
    }
    // `add-rationale-and-section-nodes` D5: one Note node per note, DEFINES
    // from the Module, ANNOTATES to its target def (a node of this partition).
    for n in &facts.notes {
        let key = NodeKey::new(Kind::Note, path, &n.qn, &n.sig);
        p.add(
            key.clone(),
            &n.name,
            "Note",
            [n.start_line, n.end_line],
            n.body_hash,
            false,
        );
        p.edge(EdgeKind::Defines, &module, Target::Node(key_id(&key)));
        let target = n
            .target
            .and_then(|i| facts.defs.get(i))
            .and_then(|d| kind_for_label(&d.label).map(|k| NodeKey::new(k, path, &d.qn, &d.signature)));
        if let Some(t) = target {
            p.edge(EdgeKind::Annotates, &key, Target::Node(key_id(&t)));
        }
    }
    // A base edge is typed by the declaration first (`declared-implements-
    // edges` D2): a base that an `Impl` of its def names is IMPLEMENTS,
    // proven or not. Otherwise the label of the resolved target decides:
    // Interface gives IMPLEMENTS, else INHERITS (`cbm_semantic_base_edge_type`,
    // pass_semantic.c:816). An unresolved base is INHERITS to its name.
    let proven = |r: Option<&Option<Resolved>>| r.cloned().flatten();
    let declared: BTreeSet<(&str, &str)> = facts
        .impls
        .iter()
        .map(|i| (i.type_qn.as_str(), i.trait_name.as_str()))
        .collect();
    let mut based: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (di, d) in facts.defs.iter().enumerate() {
        if kind_for_label(&d.label) == Some(Kind::Class) {
            let key = NodeKey::new(Kind::Class, path, &d.qn, &d.signature);
            for (bi, b) in d.bases.iter().enumerate() {
                based.insert((d.qn.as_str(), b.as_str()));
                let implements = declared.contains(&(d.qn.as_str(), b.as_str()));
                match proven(res.bases.get(di).and_then(|v| v.get(bi))) {
                    Some(r) if implements || r.label == "Interface" => {
                        p.edge(EdgeKind::Implements, &key, Target::Node(key_id(&r.key)))
                    }
                    Some(r) => p.edge(EdgeKind::Inherits, &key, Target::Node(key_id(&r.key))),
                    None if implements => p.edge(EdgeKind::Implements, &key, Target::Name(b.clone())),
                    None => p.edge(EdgeKind::Inherits, &key, Target::Name(b.clone())),
                }
            }
        }
    }
    // An `Impl` that no base of its def names (Rust `impl Trait for Type`,
    // `rust-qualified-calls-and-impls` D3; a Ruby `include`): IMPLEMENTS from
    // the Class node of the type in this file to the name. The base loop
    // already typed the others; a proven base gets no second edge by name.
    // No node in the partition, no edge: the builder has no cross-file lookup.
    for i in &facts.impls {
        if based.contains(&(i.type_qn.as_str(), i.trait_name.as_str())) {
            continue;
        }
        let key = NodeKey::new(Kind::Class, path, &i.type_qn, "");
        if p.nodes.contains_key(&key) {
            p.edge(EdgeKind::Implements, &key, Target::Name(i.trait_name.clone()));
        }
    }
    // Every import statement, at any depth (`python-proof-coverage` D4); the
    // edge set keeps one edge for two imports of one module.
    for (list, proofs) in [
        (&facts.imports, &res.imports),
        (&facts.scoped_imports, &res.scoped_imports),
    ] {
        for (ii, i) in list.iter().enumerate() {
            let to = proven(proofs.get(ii))
                .map_or_else(|| Target::Name(i.module_path.clone()), |r| Target::Node(key_id(&r.key)));
            p.edge(EdgeKind::Imports, &module, to);
        }
    }

    // Enclosing node of a call or usage: the first Function/Method key with
    // that QN (key order), then a Table or View key (a view reads a table:
    // `add-schema-and-package-nodes` D3), else the Module.
    let mut by_qn: BTreeMap<&str, &NodeKey> = BTreeMap::new();
    for k in p.nodes.keys() {
        if matches!(k.kind, Kind::Function | Kind::Method | Kind::Table | Kind::View) {
            by_qn.entry(k.qn.as_str()).or_insert(k);
        }
    }
    let encl = |qn: &str| by_qn.get(qn).map_or_else(|| module.clone(), |k| (*k).clone());
    let mut edges: Vec<(EdgeKind, NodeKey, Target)> = Vec::new();
    for (ci, c) in facts.calls.iter().enumerate() {
        let (kind, to) = match proven(res.calls.get(ci)) {
            Some(r) => (EdgeKind::Calls, Target::Node(key_id(&r.key))),
            None => (EdgeKind::Usage, Target::Name(c.callee_name.clone())),
        };
        edges.push((kind, encl(&c.enclosing_func_qn), to));
    }
    for u in &facts.usages {
        edges.push((
            EdgeKind::Usage,
            encl(&u.enclosing_func_qn),
            Target::Name(u.ref_name.clone()),
        ));
    }
    // `proven-variable-reads` D1, D3: a proven read is READS from the
    // Function, Method, or Class node of its reader QN whose span holds the
    // first line of the reading definition (two definitions of one QN, such
    // as a property getter and setter, stay apart), else the first such key.
    // The edge set keeps one edge for one pair. A read has no name edge.
    let mut readers: BTreeMap<&str, Vec<(&NodeKey, [u32; 2])>> = BTreeMap::new();
    for (k, n) in &p.nodes {
        if matches!(k.kind, Kind::Function | Kind::Method | Kind::Class) {
            readers.entry(k.qn.as_str()).or_default().push((k, n.span));
        }
    }
    for (ri, r) in facts.reads.iter().enumerate() {
        let Some(t) = proven(res.reads.get(ri)) else {
            continue;
        };
        let Some(cands) = readers.get(r.reader_qn.as_str()) else {
            continue;
        };
        let from = cands
            .iter()
            .find(|(_, s)| s[0] <= r.reader_line && r.reader_line <= s[1])
            .unwrap_or(&cands[0])
            .0;
        edges.push((EdgeKind::Reads, from.clone(), Target::Node(key_id(&t.key))));
    }
    for (kind, from, to) in edges {
        p.edge(kind, &from, to);
    }
    p.into_graph()
}

/// File node only, for a file over [`MAX_FILE_BYTES`] (G12).
fn skipped_partition(path: &str, hash: Hash16) -> Graph {
    let mut p = Part::default();
    p.add(file_key(path), basename(path), "skipped:size", [0, 0], hash, false);
    p.into_graph()
}

/// Folder nodes for every ancestor directory of `files` and the Folder
/// CONTAINS Folder / File edges (D15).
fn folders(files: &[String]) -> Graph {
    let mut p = Part::default();
    for f in files {
        let mut child = file_key(f);
        let mut dir = parent_dir(f);
        while let Some(d) = dir {
            let key = folder_key(d);
            p.add(key.clone(), basename(d), "Folder", [0, 0], [0; 16], false);
            p.edge(EdgeKind::Contains, &key, Target::Node(key_id(&child)));
            child = key;
            dir = parent_dir(d);
        }
    }
    p.into_graph()
}

/// Per-call state of a build (D5): the tree, its indexable paths, and the
/// facts and manifest caches every [`Probe`] shares.
struct Ctx<'t> {
    tree: &'t dyn TreeView,
    indexable: BTreeSet<String>,
    facts: BTreeMap<String, Option<Arc<FileFacts>>>,
    manifests: BTreeMap<String, Option<Arc<[u8]>>>,
    /// The package index (D5): `(ecosystem, package key)` to the Package
    /// keys of the tree domain. Filled by the first manifest partition.
    packages: Option<BTreeMap<(&'static str, String), Vec<NodeKey>>>,
    dropped: BTreeMap<String, usize>,
    /// First I/O error a probe hit; the build fails with it.
    err: Option<io::Error>,
}

impl<'t> Ctx<'t> {
    fn new(tree: &'t dyn TreeView, files: &[String]) -> Ctx<'t> {
        Ctx {
            tree,
            indexable: files.iter().cloned().collect(),
            facts: BTreeMap::new(),
            manifests: BTreeMap::new(),
            packages: None,
            dropped: BTreeMap::new(),
            err: None,
        }
    }

    /// Bytes of a blob within the cap. A blob over the cap reads as absent
    /// here (facts and manifests); [`file_part`] handles it as `skipped:size`.
    fn blob(&mut self, path: &str) -> Option<Vec<u8>> {
        match self.tree.blob(path) {
            Ok(Some(Blob::Bytes(b))) => Some(b),
            Ok(_) => None,
            Err(e) => {
                self.err.get_or_insert(e);
                None
            }
        }
    }

    /// Facts of an indexable file within the size cap, cached. A parse
    /// failure is `None` (a function of the bytes, so still deterministic).
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        if let Some(f) = self.facts.get(path) {
            return f.clone();
        }
        let f = if self.indexable.contains(path) {
            self.blob(path)
                .and_then(|b| gg_extract::extract(path, &b, &QN).ok())
                .map(Arc::new)
        } else {
            None
        };
        self.facts.insert(path.to_owned(), f.clone());
        f
    }

    /// The package index of the tree domain (D5): every indexable manifest
    /// path in sorted order, through the facts cache, into a `BTreeMap`.
    fn fill_packages(&mut self) {
        if self.packages.is_some() {
            return;
        }
        let manifests: Vec<String> = self
            .indexable
            .iter()
            .filter(|p| MANIFEST_NAMES.contains(&basename(p)))
            .cloned()
            .collect();
        let mut index: BTreeMap<(&'static str, String), Vec<NodeKey>> = BTreeMap::new();
        for path in manifests {
            if let Some(pk) = self.facts(&path).and_then(|f| f.package.clone()) {
                index
                    .entry((pk.ecosystem, manifest::package_key(pk.ecosystem, &pk.name)))
                    .or_default()
                    .push(package_key(&path, &pk.name));
            }
        }
        self.packages = Some(index);
    }

    /// The node target of each dependency of the manifest `path` (D5): the
    /// one Package key of the index with its key, when that is not the
    /// Package of `path`; else `None`, a name target.
    fn deps_targets(&self, path: &str, pk: &PackageFact) -> Vec<Option<NodeKey>> {
        let own = package_key(path, &pk.name);
        let index = self.packages.as_ref().expect("package index is filled");
        pk.deps
            .iter()
            .map(
                |d| match index.get(&(pk.ecosystem, manifest::package_key(pk.ecosystem, d))) {
                    Some(keys) if keys.len() == 1 && keys[0] != own => Some(keys[0].clone()),
                    _ => None,
                },
            )
            .collect()
    }

    fn log_dropped(&self) {
        if !self.dropped.is_empty() {
            eprintln!("giraph: debug: dropped definition labels {:?}", self.dropped);
        }
    }
}

/// The `ModuleView` of one file's resolution: records every probe (D5).
struct Probe<'c, 't> {
    cx: &'c mut Ctx<'t>,
    probes: BTreeSet<String>,
}

impl ModuleView for Probe<'_, '_> {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.probes.insert(path.to_owned());
        self.cx.facts(path)
    }

    fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>> {
        self.probes.insert(path.to_owned());
        if let Some(m) = self.cx.manifests.get(path) {
            return m.clone();
        }
        let m: Option<Arc<[u8]>> = self.cx.blob(path).map(Into::into);
        self.cx.manifests.insert(path.to_owned(), m.clone());
        m
    }
}

/// Full index of a tree (D13 `index`): the union of all partitions over
/// the domain ([`super::domain::files`]).
pub fn build(tree: &dyn TreeView) -> io::Result<Graph> {
    build_files(tree, &super::domain::files(tree)?)
}

/// [`build`] over the domain `files` of `tree`, so `incremental` reads the
/// exclude file once per delta.
pub(crate) fn build_files(tree: &dyn TreeView, files: &[String]) -> io::Result<Graph> {
    let mut g = folders(files);
    let mut cx = Ctx::new(tree, files);
    for path in files {
        let part = file_part(&mut cx, path)?;
        for (id, n) in part.nodes {
            assert!(g.nodes.insert(id, n).is_none(), "node id collision across partitions");
        }
        g.edges.extend(part.edges);
        g.deps.extend(part.deps);
    }
    cx.log_dropped();
    Ok(g)
}

/// The partition of one indexable file at `tree` (shared by [`build`] and
/// [`build_partitions`], so an incremental build equals a full one).
fn file_part(cx: &mut Ctx, path: &str) -> io::Result<Graph> {
    let bytes = match cx.tree.blob(path)? {
        Some(Blob::Bytes(b)) => b,
        Some(Blob::Large(hash)) => return Ok(skipped_partition(path, hash)),
        None => return Err(io::Error::other(format!("listed file {path} has no blob"))),
    };
    let plugin = registry()
        .for_path(path)
        .ok_or_else(|| io::Error::other(format!("{path}: no language for path")))?;
    let facts = match cx.facts.get(path) {
        Some(Some(f)) => f.clone(),
        _ => {
            let f = Arc::new(
                plugin
                    .extract(path, &bytes, &QN)
                    .map_err(|e| io::Error::other(format!("{path}: {e}")))?,
            );
            cx.facts.insert(path.to_owned(), Some(f.clone()));
            f
        }
    };
    let mut probe = Probe {
        cx,
        probes: BTreeSet::new(),
    };
    let res = plugin
        .resolver()
        .map(|r| r.resolve(&facts, &mut probe))
        .unwrap_or_default();
    let probes = probe.probes;
    if let Some(e) = cx.err.take() {
        return Err(e);
    }
    let deps_targets = match &facts.package {
        Some(pk) => {
            cx.fill_packages();
            if let Some(e) = cx.err.take() {
                return Err(e);
            }
            cx.deps_targets(path, pk)
        }
        None => Vec::new(),
    };
    let mut g = file_partition(path, &bytes, &facts, &res, &deps_targets, &mut cx.dropped);
    g.deps = probes
        .into_iter()
        .filter(|p| p != path)
        .map(|p| Dep {
            file: path.to_owned(),
            path: p,
        })
        .collect();
    Ok(g)
}

/// Rebuilt partitions for the partition keys `keys` (D2 partition rule, D7
/// step 6): a file path or a folder key `<dir>/`. A key with no content at
/// `tree` maps to the empty graph, which deletes the partition in
/// `diff_partitions`. `files` is the domain of `tree`
/// ([`super::domain::files`]).
pub fn build_partitions(
    tree: &dyn TreeView,
    files: &[String],
    keys: &BTreeSet<String>,
) -> io::Result<BTreeMap<String, Graph>> {
    let indexable: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let mut folder_parts = if keys.iter().any(|k| k.ends_with('/')) {
        folders(files).partitions()
    } else {
        BTreeMap::new()
    };
    let mut cx = Ctx::new(tree, files);
    let mut out = BTreeMap::new();
    for key in keys {
        let part = if key.ends_with('/') {
            folder_parts.remove(key).unwrap_or_default()
        } else if indexable.contains(key.as_str()) {
            file_part(&mut cx, key)?
        } else {
            Graph::default()
        };
        out.insert(key.clone(), part);
    }
    cx.log_dropped();
    Ok(out)
}

/// The root delta of a tree at commit `source_sha` (D3 `kind:"root"`).
pub fn root_delta(tree: &dyn TreeView, source_sha: &str) -> io::Result<Delta> {
    let g = build(tree)?;
    Ok(Delta {
        header: Header {
            kind: DeltaKind::Root,
            source_sha: Some(source_sha.to_owned()),
            base_source_sha: None,
            parent_graph_rev: None,
            engine: engine(),
            fingerprint: fingerprint(),
        },
        records: diff(&Graph::default(), &g),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `add-schema-and-package-nodes` D5: `file_partition` reads no `Ctx`;
    /// a literal `deps_targets` gives the node and name targets in order.
    #[test]
    fn package_partition_with_literal_targets() {
        let path = "app/Cargo.toml";
        let bytes = b"[package]\nname = \"app\"\n[dependencies]\ncore = \"1\"\nserde = \"1\"\n";
        let facts = gg_extract::extract(path, bytes, &QN).unwrap();
        let pk = facts.package.clone().unwrap();
        assert_eq!(pk.deps, ["core", "serde"]);
        let core = package_key("core/Cargo.toml", "core");
        let g = file_partition(
            path,
            bytes,
            &facts,
            &Resolution::default(),
            &[Some(core.clone()), None],
            &mut BTreeMap::new(),
        );
        let app = key_id(&package_key(path, "app"));
        let n = &g.nodes[&app];
        assert_eq!(
            (n.kind, n.qn.as_str(), n.label.as_str(), n.exported),
            (Kind::Package, "app", "cargo", true)
        );
        let deps: Vec<&Target> = g
            .edges
            .iter()
            .filter(|e| e.kind == EdgeKind::DependsOn && e.from == app)
            .map(|e| &e.to)
            .collect();
        assert_eq!(deps.len(), 2);
        assert!(deps.contains(&&Target::Node(key_id(&core))));
        assert!(deps.contains(&&Target::Name("serde".into())));
        let module = key_id(&NodeKey::new(Kind::Module, path, &facts.module_qn, ""));
        assert!(g.edges.contains(&Edge {
            kind: EdgeKind::Defines,
            from: module,
            to: Target::Node(app)
        }));
    }
}
