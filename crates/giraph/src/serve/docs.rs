//! The tools `doc_search` and `doc_links` (add-document-ingest D9). The
//! server reads the store only: it never runs the extractor and never
//! reads `giraph.docExtractor`. The document side runs before the index
//! read transaction; only `doc_links` with `node` or `concept` matches on
//! the overlay of the view.
//!
//! The concept text comes from an external extractor and is not checked.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Map, Value, json};

use super::tools::{self, ToolError};
use crate::docs::domain::{Doc, documents};
use crate::docs::entry::{Concept, Entry};
use crate::docs::links;
use crate::docs::store::{Store, valid_key};
use crate::graph::model::NodeId;
use crate::query;
use crate::read::GraphRead;
use crate::repo::tree::GitTree;

pub const DOC_SEARCH: &str = "doc_search";
pub const DOC_LINKS: &str = "doc_links";
const NO_ENTRIES: &str = "no document entries; run giraph docs";

/// The schemas of the two tools, in list order.
pub fn schemas(limit: &Value) -> Vec<(&'static str, &'static str, Value)> {
    let obj = |props: Value, required: &[&str]| json!({"type": "object", "properties": props, "required": required, "additionalProperties": false});
    vec![
        (
            DOC_SEARCH,
            "Concepts of the committed documents (Markdown, RST, text, PDF, images) of source_head whose name or summary contains query, without ASCII case. Order: name hits first, then first path, span, concept key. Each item: {concept, paths, name, summary, span, mentions}. coverage: {documents, extracted, stale, failed}; reason when no entry exists. The concept text comes from an external extractor and is not checked.",
            obj(json!({"query": {"type": "string"}, "limit": limit}), &["query"]),
        ),
        (
            DOC_LINKS,
            "With node (a node id): the concepts whose mentions name the node (the callers name rule; kinds Class, Function, Method, Variable, Module, Table, View; other kinds give an empty list and reason). With concept (a key <fp>:<blob>:<index>): each mention with the nodes of that name, at most limit per mention. Every link has strength unproven. The concept text comes from an external extractor and is not checked.",
            obj(
                json!({"node": {"type": "string", "description": "node id: 32 lowercase hex"},
                       "concept": {"type": "string", "description": "<fp>:<blob>:<index>"}, "limit": limit}),
                &[],
            ),
        ),
    ]
}

#[derive(Default)]
struct Cache {
    /// The document list of the newest `source_head`.
    tree: Option<(String, Arc<Vec<Doc>>)>,
    /// Immutable entries, so a cached entry is never stale.
    entries: BTreeMap<(String, String), Arc<Entry>>,
    /// Invalid entries already logged.
    logged: BTreeSet<(String, String)>,
}

/// The document side of one call.
pub struct Snapshot {
    /// The fingerprints of `current`, newest first.
    current: Vec<String>,
    /// The entry of each blob of the view that has one.
    chosen: BTreeMap<String, Arc<Entry>>,
    /// The paths of each document blob of the view, in byte order.
    paths: BTreeMap<String, Vec<String>>,
    coverage: Value,
    extracted: usize,
}

pub struct Tool {
    store: Store,
    cache: Mutex<Cache>,
}

impl Tool {
    pub fn new(dir: &Path) -> Tool {
        Tool {
            store: Store::at(dir),
            cache: Mutex::default(),
        }
    }

    /// An entry by key, through the cache. Logs an invalid entry once per
    /// process and treats it as absent.
    fn entry(&self, c: &mut Cache, fp: &str, blob: &str) -> Option<Arc<Entry>> {
        let key = (fp.to_owned(), blob.to_owned());
        if let Some(e) = c.entries.get(&key) {
            return Some(e.clone());
        }
        let parsed = match self.store.read_entry(fp, blob) {
            Ok(Some(b)) => Entry::parse(&b, fp, blob),
            Ok(None) => return None,
            Err(e) => Err(e.to_string()),
        };
        match parsed {
            Ok(e) => {
                let e = Arc::new(e);
                c.entries.insert(key, e.clone());
                Some(e)
            }
            Err(why) => {
                if c.logged.insert(key) {
                    crate::log_line(format_args!(
                        "giraph mcp: document entry {fp}/{blob}.json ignored: {why}"
                    ));
                }
                None
            }
        }
    }

    /// The document side for `source_head` of the source repository at
    /// `source` (steps 2 to 4 of D9). Blocking: runs `ls-tree` and reads files.
    pub fn snapshot(&self, source: &Path, head: &str) -> Result<Snapshot, ToolError> {
        let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let current: Vec<String> = self
            .store
            .current()
            .map_err(|e| ToolError(format!("document store: {e}")))?
            .unwrap_or_default()
            .into_iter()
            .map(|(fp, _)| fp)
            .collect();
        let docs = match &c.tree {
            Some((h, d)) if h == head => d.clone(),
            _ => {
                let tree = GitTree::open(source, head).map_err(|e| ToolError(e.to_string()))?;
                let d = Arc::new(documents(tree.blobs()));
                c.tree = Some((head.to_owned(), d.clone()));
                d
            }
        };
        let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for d in docs.iter() {
            paths.entry(d.blob.clone()).or_default().push(d.path.clone());
        }
        let names: Vec<BTreeSet<String>> = current
            .iter()
            .map(|fp| self.store.names(fp).unwrap_or_default())
            .collect();
        let mut chosen = BTreeMap::new();
        for blob in paths.keys() {
            let file = format!("{blob}.json");
            for (fp, n) in current.iter().zip(&names) {
                if n.contains(&file)
                    && let Some(e) = self.entry(&mut c, fp, blob)
                {
                    chosen.insert(blob.clone(), e);
                    break;
                }
            }
        }
        // Bounded caches: only the fingerprints of `current` and the blobs
        // of this tree.
        let keep = |(fp, blob): &(String, String)| current.contains(fp) && paths.contains_key(blob);
        c.entries.retain(|k, _| keep(k));
        c.logged.retain(keep);
        let newest = current.first();
        let (mut extracted, mut stale, mut failed) = (0, 0, 0);
        for d in docs.iter() {
            match chosen.get(&d.blob) {
                Some(e) => {
                    extracted += 1;
                    if Some(&e.fp) != newest {
                        stale += 1;
                    }
                }
                None if names.first().is_some_and(|n| n.contains(&format!("{}.failed", d.blob))) => failed += 1,
                None => {}
            }
        }
        Ok(Snapshot {
            current,
            chosen,
            paths,
            coverage: json!({"documents": docs.len(), "extracted": extracted, "stale": stale, "failed": failed}),
            extracted,
        })
    }

    /// The entry of a concept key `<fp>:<blob>:<index>`, also for a blob
    /// that is not in the view.
    fn concept(&self, s: &Snapshot, key: &str) -> Result<(Arc<Entry>, usize), ToolError> {
        let bad = || ToolError(format!("concept must be <fp>:<blob>:<index>: {key}"));
        let mut it = key.split(':');
        let (fp, blob, index) = match (it.next(), it.next(), it.next(), it.next()) {
            (Some(f), Some(b), Some(i), None) if valid_key(f, b) => (f, b, i.parse::<usize>().map_err(|_| bad())?),
            _ => return Err(bad()),
        };
        let e = match s.chosen.get(blob).filter(|e| e.fp == fp) {
            Some(e) => e.clone(),
            None => {
                let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
                self.entry(&mut c, fp, blob)
                    .ok_or_else(|| ToolError(format!("no document entry for concept {key}")))?
            }
        };
        if index >= e.concepts.len() {
            return Err(ToolError(format!("no document entry for concept {key}")));
        }
        Ok((e, index))
    }
}

/// One concept with its key and paths.
struct Item<'a> {
    key: String,
    paths: &'a [String],
    c: &'a Concept,
}

impl Item<'_> {
    fn json(&self) -> Value {
        json!({"concept": self.key, "paths": self.paths, "name": self.c.name, "summary": self.c.summary,
               "span": self.c.span, "mentions": self.c.mentions})
    }

    /// The order of D9 after the name rule: first path, span, key.
    fn order(&self) -> (Option<&String>, [u64; 2], &str) {
        (self.paths.first(), self.c.span, &self.key)
    }
}

fn items(s: &Snapshot) -> Vec<Item<'_>> {
    s.chosen
        .iter()
        .flat_map(|(blob, e)| {
            let paths = s.paths.get(blob).map_or(&[][..], Vec::as_slice);
            e.concepts.iter().enumerate().map(move |(i, c)| Item {
                key: format!("{}:{blob}:{i}", e.fp),
                paths,
                c,
            })
        })
        .collect()
}

/// The result with `coverage`, and `reason` when no entry exists.
fn finish(s: &Snapshot, mut out: Value) -> Value {
    out["coverage"] = s.coverage.clone();
    if s.extracted == 0 || s.current.is_empty() {
        out["reason"] = json!(NO_ENTRIES);
    }
    out
}

fn page(mut v: Vec<Value>, limit: usize) -> Value {
    let truncated = v.len() > limit;
    v.truncate(limit);
    json!({"items": v, "truncated": truncated})
}

/// `doc_search` (D9 step 5): a filter of the entries, no read transaction.
pub fn search(s: &Snapshot, args: &Map<String, Value>) -> Result<Value, ToolError> {
    let q = tools::str_arg(args, "query")?
        .ok_or_else(|| ToolError("missing argument query".into()))?
        .to_ascii_lowercase();
    let limit = query::clamp_limit(tools::usize_arg(args, "limit")?);
    let mut hits: Vec<(bool, Item)> = items(s)
        .into_iter()
        .filter_map(|it| {
            let name = it.c.name.to_ascii_lowercase().contains(&q);
            (name || it.c.summary.to_ascii_lowercase().contains(&q)).then_some((!name, it))
        })
        .collect();
    hits.sort_by(|(a, x), (b, y)| (a, x.order()).cmp(&(b, y.order())));
    let v = hits.into_iter().map(|(_, it)| it.json()).collect();
    Ok(finish(s, page(v, limit)))
}

/// The arguments of `doc_links`: exactly one of `node` and `concept`.
pub enum LinksArg {
    Node(NodeId),
    Concept(String),
}

pub fn links_args(args: &Map<String, Value>) -> Result<(LinksArg, usize), ToolError> {
    let limit = query::clamp_limit(tools::usize_arg(args, "limit")?);
    let arg = match (tools::str_arg(args, "node")?, tools::str_arg(args, "concept")?) {
        (Some(n), None) => {
            LinksArg::Node(NodeId::parse(&n).ok_or_else(|| ToolError(format!("node must be 32 lowercase hex: {n}")))?)
        }
        (None, Some(c)) => LinksArg::Concept(c),
        _ => return Err(ToolError("doc_links takes exactly one of node and concept".into())),
    };
    Ok((arg, limit))
}

/// `doc_links` (D9 step 6) on the overlay `r` of the view.
pub async fn links<R: GraphRead>(
    tool: &Tool,
    r: &mut R,
    s: &Snapshot,
    args: &Map<String, Value>,
) -> Result<Value, ToolError> {
    let (arg, limit) = links_args(args)?;
    match arg {
        LinksArg::Node(id) => {
            let n = r
                .nodes(&[id])
                .await?
                .pop()
                .ok_or_else(|| ToolError(format!("unknown node {id}")))?;
            if !links::is_target(n.kind) {
                let mut out = finish(s, page(Vec::new(), limit));
                out["reason"] = json!(format!("a {} node is not a link target of a document", n.kind.as_str()));
                return Ok(out);
            }
            // ponytail: O(concepts) per call; add a mention index by last
            // name segment if a profile shows the need.
            let mut hits: Vec<Item> = items(s)
                .into_iter()
                .filter(|it| links::mentions(it.c, &n.name))
                .collect();
            hits.sort_by(|a, b| a.order().cmp(&b.order()));
            let v = hits
                .into_iter()
                .map(|it| {
                    let mut j = it.json();
                    j["strength"] = json!("unproven");
                    j
                })
                .collect();
            Ok(finish(s, page(v, limit)))
        }
        LinksArg::Concept(key) => {
            let (e, i) = tool.concept(s, &key)?;
            let c = &e.concepts[i];
            let paths = match s.chosen.get(&e.blob) {
                Some(x) if x.fp == e.fp => s.paths.get(&e.blob).map_or(&[][..], Vec::as_slice),
                _ => &[][..],
            };
            let item = Item { key, paths, c }.json();
            let mut mentions = Vec::new();
            for m in &c.mentions {
                let (nodes, truncated) = links::nodes_of(r, m, limit).await?;
                let nodes: Vec<Value> = nodes
                    .iter()
                    .map(|n| {
                        json!({"id": n.id.to_string(), "kind": n.kind.as_str(), "name": n.name, "qn": n.qn,
                               "file": n.file, "line": n.span[0], "strength": "unproven"})
                    })
                    .collect();
                mentions.push(json!({"mention": m, "nodes": nodes, "truncated": truncated}));
            }
            Ok(finish(s, json!({"concept": item, "mentions": mentions})))
        }
    }
}

/// The store directory of the graph repository at `graph`.
pub fn store_dir(graph: &Path) -> Result<PathBuf, String> {
    crate::repo::common_dir(graph)
        .map(|c| crate::docs::store::dir_of(&c))
        .map_err(|e| e.to_string())
}
