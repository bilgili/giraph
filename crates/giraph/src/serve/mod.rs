//! The MCP query server (add-mcp-query-server D1, D2, D15): one per source
//! worktree, read-only for the graph repository. It owns the request
//! pipeline (view, slot advance, working overlay, tool) and the store; the
//! protocol layer passes tool calls in. A [`Session`] holds the server, or no
//! server while the directory has no graph repository
//! (mcp-serve-without-graph D1).
//!
//! The v1 code it calls (`view`, `repo`, `sync`) is synchronous and runs on
//! the blocking pool, so no git child stops the runtime thread.

pub mod advance;
pub mod docs;
pub mod frame;
pub mod http;
pub mod multi;
pub mod protocol;
pub mod registry;
#[cfg(feature = "embed")]
pub mod semantic;
pub mod skill;
pub mod text;
pub mod tools;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Map, Value, json};

use crate::findings::{self, Finding, Outcome};
use crate::graph::analysis::Projection;
use crate::graph::build::fingerprint;
use crate::graph::cache::FoldCache;
use crate::graph::community::{self, Communities};
use crate::graph::model::{NodeId, Records, hex16};
use crate::query::overlay::Overlay;
use crate::read::{Error as ReadError, GraphRead};
use crate::repo::GraphRepo;
use crate::repo::tree::GitTree;
use crate::store::any::AnyRead;
use crate::store::url::{ConnectOptions, StoreUrl, select};
use crate::store::{AnyStore, IndexStore, ReadTxn, SlotKey, connect};
use crate::view::{Base, Skip, ViewCache, WorkingCache};
use tools::ToolError;

/// The git config key of the index store URL (D6).
pub const INDEX_URL_KEY: &str = "giraph.indexUrl";
/// The environment variable of the index store URL (D6).
const INDEX_URL_ENV: &str = "GIRAPH_INDEX_URL";

/// Which local writes a transport allows (add-work-memory D8). The only
/// local write is the append of `record_finding` to `findings.jsonl`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Writes {
    /// No local write: `record_finding` is not listed, so a call of it is
    /// an unknown tool. The default, for a transport of another user.
    #[default]
    No,
    /// The transport of the local user: `giraph mcp` on standard input and
    /// output.
    Local,
}

/// The tools of `tools::list` that `writes` allows, in list order. The one
/// owner of the D8 rule.
fn listed(writes: Writes) -> Vec<(&'static str, &'static str, Value)> {
    let mut v = tools::list();
    if writes == Writes::No {
        v.retain(|(n, _, _)| *n != tools::RECORD_FINDING);
    }
    v
}

pub struct Server {
    repo: Arc<GraphRepo>,
    writes: Writes,
    /// Test seam: the first `record_finding` try fails as a corrupt store
    /// after the finding is built (add-work-memory D11).
    #[cfg(feature = "test-seams")]
    corrupt_once: AtomicBool,
    store: AnyStore,
    /// Why the selected store did not open, when the server fell back to
    /// `memory:` (D14).
    fallback: Option<String>,
    slot: SlotKey,
    views: Arc<Mutex<ViewCache>>,
    working: Arc<Mutex<WorkingCache>>,
    folds: Arc<Mutex<FoldCache>>,
    /// The fold cache of the tools that run apart (`commit_changes`,
    /// `branch_impact`), so a long call never makes the slot advance wait
    /// for `folds` (add-branch-impact-tool D3).
    apart: Arc<Mutex<FoldCache>>,
    /// The commit tree of `get_text`: one per `graph_source`, so a call runs
    /// no `ls-tree` while the view stays (add-rationale-and-section-nodes D6).
    text_tree: Arc<Mutex<Option<(String, GitTree)>>>,
    /// Serializes the slot advance in this process (D15).
    advance: tokio::sync::Mutex<()>,
    /// The communities of one graph commit (add-community-detection D7) and
    /// the report page of that commit (add-orientation-report D7).
    memo: Arc<Mutex<Option<Memo>>>,
    /// The compute gate: at most one `detect` per server at a time (D7).
    gate: Arc<tokio::sync::Mutex<()>>,
    /// Test seam: the count of `detect` runs (add-community-detection test plan).
    #[cfg(feature = "test-seams")]
    detects: Arc<std::sync::atomic::AtomicU64>,
    /// Test seam: the count of report loads (add-orientation-report test plan).
    #[cfg(feature = "test-seams")]
    report_loads: Arc<std::sync::atomic::AtomicU64>,
    /// The document tools (add-document-ingest D9): always present.
    docs: Arc<docs::Tool>,
    /// The tool `semantic_search`, when a vector URL resolves
    /// (add-embedding-store D12).
    #[cfg(feature = "embed")]
    semantic: Option<semantic::Tool>,
}

/// One memo entry: the graph commit that `read_at` pinned, and its value.
struct Memo {
    key: String,
    communities: Arc<Communities>,
    /// The page of `graph_report` (add-orientation-report D7): a pure
    /// function of the graph commit and the binary.
    page: Option<Arc<str>>,
}

/// The memo step of a committed-only call (add-community-detection D7
/// steps 2 and 3): a hit, or a miss that holds the compute gate.
pub(crate) enum Known {
    Hit(Arc<Communities>),
    Miss(tokio::sync::OwnedMutexGuard<()>),
}

/// Sets its flag when the future of a tool call drops: at the deadline, at a
/// cancel, or at the end (add-history-tool D4).
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The apart cache, on the blocking pool. It holds only whole folds, so a
/// poisoned lock is safe to use.
fn lock_apart(folds: &Mutex<FoldCache>) -> std::sync::MutexGuard<'_, FoldCache> {
    let cache = folds.lock().unwrap_or_else(PoisonError::into_inner);
    // Test seam (add-branch-impact-tool D11): hold the apart lock, so a test
    // shows that a call at a new view does not wait. Only with `test-seams`.
    #[cfg(feature = "test-seams")]
    if let Some(ms) = std::env::var("GIRAPH_MCP_APART_PAUSE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        // The marker tells a test that this call holds the lock now.
        log(format_args!("apart pause {ms} ms"));
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    cache
}

fn blocking_err(e: impl std::fmt::Display) -> ToolError {
    ToolError(e.to_string())
}

/// `giraph.indexUrl` from the source common config, like
/// `giraph.graphRepo` (v1 D8), so a worktree config cannot change it.
fn git_config_url(repo: &GraphRepo) -> Result<Option<String>, String> {
    let config = crate::repo::common_dir(&repo.source)
        .map_err(|e| e.to_string())?
        .join("config");
    let out = crate::repo::git(&repo.source)
        .arg("config")
        .arg("--file")
        .arg(&config)
        .args(["--get", INDEX_URL_KEY])
        .output()
        .map_err(|e| e.to_string())?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    Ok((out.status.success() && !v.is_empty()).then_some(v))
}

/// The slot of the graph worktree of `repo` (D7): `main`, or the id of a
/// linked graph worktree.
fn slot_of(repo: &GraphRepo, namespace: &str) -> SlotKey {
    let worktree = if repo.worktree == repo.path {
        "main".to_owned()
    } else {
        repo.worktree
            .file_name()
            .map_or_else(|| "main".to_owned(), |n| n.to_string_lossy().into_owned())
    };
    SlotKey {
        ns: namespace.to_owned(),
        worktree,
    }
}

/// The store URL (D6), the connect options, the default SQLite directory,
/// and the slot of `repo`. Synchronous: it runs git children.
fn store_args(repo: &GraphRepo, flag: Option<&str>) -> Result<(StoreUrl, ConnectOptions, PathBuf, SlotKey), String> {
    let env = std::env::var(INDEX_URL_ENV).ok();
    let git = git_config_url(repo)?;
    let default = if cfg!(feature = "store-sqlite") {
        "sqlite:"
    } else {
        "memory:"
    };
    let url = select(
        flag,
        env.as_deref(),
        git.as_deref().map(|u| (INDEX_URL_KEY, u)),
        default,
    )?;
    let mut opts = ConnectOptions::default();
    if !matches!(url, StoreUrl::Sqlite { .. } | StoreUrl::Memory) {
        opts.namespace = std::env::var("GIRAPH_INDEX_NAMESPACE").unwrap_or_else(|_| {
            let host = std::process::Command::new("hostname")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default();
            format!("{host}:{}", repo.path.join(".git").display())
        });
    }
    let common = crate::repo::common_dir(&repo.path).map_err(|e| e.to_string())?;
    let slot = slot_of(repo, &opts.namespace);
    Ok((url, opts, common.join("giraph").join("index"), slot))
}

/// The place that holds the slots of one namespace (add-multi-repo-graph
/// D4): the canonical SQLite directory, or the network URL without its
/// password and the namespace. `memory:` has none. Two servers with one
/// location prune each other's slots, so a start with many repositories
/// refuses equal locations. `dir` is the default SQLite directory of
/// [`store_args`].
pub(crate) fn store_location(url: &StoreUrl, opts: &ConnectOptions, dir: &Path) -> Option<String> {
    match url {
        StoreUrl::Memory => None,
        StoreUrl::Sqlite { dir: d } => {
            let d = d.as_deref().unwrap_or(dir);
            // ponytail: a directory that does not exist yet is compared as
            // written; canonicalize its nearest existing parent if that matters.
            let d = crate::platform::canonical(d).unwrap_or_else(|_| d.to_path_buf());
            Some(d.display().to_string())
        }
        StoreUrl::Postgres { url } => Some(format!("{url} namespace {}", opts.namespace)),
    }
}

impl Server {
    /// Opens the server for the source worktree of `repo`. `flag` is the
    /// `--store` option. A store that does not open makes the server use
    /// `memory:` for the session, with the reason logged (D14).
    pub async fn open(repo: GraphRepo, flag: Option<&str>, writes: Writes) -> Result<Server, String> {
        Server::open_with(repo, flag, Some((None, None)), writes).await
    }

    /// [`Server::open`] with the `--vectors` and `--model` options of
    /// add-embedding-store D12.
    pub async fn open_flags(
        repo: GraphRepo,
        flag: Option<&str>,
        vectors: Option<&str>,
        model: Option<&str>,
        writes: Writes,
    ) -> Result<Server, String> {
        Server::open_with(repo, flag, Some((vectors, model)), writes).await
    }

    /// The open. `embed` is `None` for a late open (mcp-serve-without-graph
    /// D3): no `semantic_search`, and no vector or model config read.
    async fn open_with(
        repo: GraphRepo,
        flag: Option<&str>,
        embed: Option<(Option<&str>, Option<&str>)>,
        writes: Writes,
    ) -> Result<Server, String> {
        // The git children (config, host name) run on the blocking pool, so
        // a late open does not stop the request thread (D2 step 3).
        let owned = flag.map(str::to_owned);
        let (repo, url, opts, default_dir, slot, docs_dir) = tokio::task::spawn_blocking(move || {
            let (url, opts, default_dir, slot) = store_args(&repo, owned.as_deref())?;
            let docs_dir = docs::store_dir(&repo.path)?;
            Ok::<_, String>((repo, url, opts, default_dir, slot, docs_dir))
        })
        .await
        .map_err(|e| e.to_string())??;
        // Open the slot now (codex finding 3): SQLite opens lazily, so an
        // unusable file must fail here, where the server can still fall
        // back to `memory:`, not at the first tool call.
        let opened = match connect(&url, &opts, &default_dir).await {
            Ok(s) => match s.read(&slot).await {
                Ok(r) => {
                    drop(r);
                    Ok(s)
                }
                Err(e) => {
                    s.close().await;
                    Err(e)
                }
            },
            Err(e) => Err(e),
        };
        let (store, fallback) = match opened {
            Ok(s) => (s, None),
            Err(e) => {
                let why = format!("index store {url} not usable ({e}); using memory: for this session");
                log(format_args!("{why}"));
                (
                    connect(&StoreUrl::Memory, &opts, &default_dir)
                        .await
                        .map_err(|e| e.to_string())?,
                    Some(why),
                )
            }
        };
        let repo = Arc::new(repo);
        #[cfg(feature = "embed")]
        let semantic = match embed {
            Some((vectors, model)) => semantic::Tool::open(repo.clone(), vectors, model)?,
            None => None,
        };
        #[cfg(not(feature = "embed"))]
        let _ = embed;
        let server = Server {
            repo,
            writes,
            #[cfg(feature = "test-seams")]
            corrupt_once: AtomicBool::new(std::env::var_os("GIRAPH_MCP_CORRUPT_FINDING").is_some()),
            store,
            fallback,
            slot,
            views: Arc::default(),
            working: Arc::default(),
            folds: Arc::default(),
            apart: Arc::default(),
            text_tree: Arc::default(),
            advance: tokio::sync::Mutex::new(()),
            memo: Arc::default(),
            gate: Arc::default(),
            #[cfg(feature = "test-seams")]
            detects: Arc::default(),
            #[cfg(feature = "test-seams")]
            report_loads: Arc::default(),
            docs: Arc::new(docs::Tool::new(&docs_dir)),
            #[cfg(feature = "embed")]
            semantic,
        };
        server.prune_slots().await;
        Ok(server)
    }

    /// The tools of this server, in list order.
    pub fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        #[allow(unused_mut)]
        let mut v = listed(self.writes);
        #[cfg(feature = "embed")]
        if self.semantic.is_some() {
            v.push(semantic::schema());
        }
        v
    }

    pub fn store(&self) -> &AnyStore {
        &self.store
    }

    /// Drops the slots whose graph worktree is gone (D7, best effort).
    async fn prune_slots(&self) {
        let Ok(slots) = self.store.slots().await else { return };
        let repo = self.repo.clone();
        let live: Vec<String> = match tokio::task::spawn_blocking(move || repo.linked_worktrees()).await {
            Ok(Ok(v)) => v
                .into_iter()
                .filter(|(_, live)| *live)
                .filter_map(|(p, _)| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect(),
            _ => return,
        };
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 24 * 3600);
        for (key, used) in slots {
            let gone = key.ns == self.slot.ns && key.worktree != "main" && !live.contains(&key.worktree);
            if gone || (key.ns != self.slot.ns && used < old) {
                let _ = self.store.drop_slot(&key).await;
            }
        }
    }

    async fn base(&self) -> Result<Base, ToolError> {
        let (repo, views) = (self.repo.clone(), self.views.clone());
        tokio::task::spawn_blocking(move || {
            let mut cache = views.lock().map_err(|_| ToolError("view cache lock poisoned".into()))?;
            crate::view::resolve(&repo, &mut cache).map_err(blocking_err)
        })
        .await
        .map_err(blocking_err)?
    }

    async fn working(&self, base: &Base) -> Result<Arc<Records>, Skip> {
        let (repo, cache, base) = (self.repo.clone(), self.working.clone(), base.clone());
        tokio::task::spawn_blocking(move || {
            let mut c = cache
                .lock()
                .map_err(|_| Skip::ProbeError("working cache lock poisoned".into()))?;
            crate::view::working(&repo, &base, &mut c)
        })
        .await
        .unwrap_or_else(|e| Err(Skip::ProbeError(e.to_string())))
    }

    /// The memo value of graph commit `key`.
    fn memo_get(&self, key: &str) -> Option<Arc<Communities>> {
        let m = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        m.as_ref().filter(|m| m.key == key).map(|m| m.communities.clone())
    }

    /// The memo page of graph commit `key`.
    fn memo_page(&self, key: &str) -> Option<Arc<str>> {
        let m = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        m.as_ref().filter(|m| m.key == key).and_then(|m| m.page.clone())
    }

    /// Stores `page` when the memo entry is still the one of `key`.
    fn memo_set_page(&self, key: &str, page: &Arc<str>) {
        let mut m = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(m) = m.as_mut().filter(|m| m.key == key) {
            m.page = Some(page.clone());
        }
    }

    /// `graph_report` (add-orientation-report D7 steps 2 to 5): the memo
    /// page, else the inputs, the communities (memo or compute), and the
    /// page. A page hit runs no load and no `count_edges`.
    async fn report<R: GraphRead>(&self, r: &mut R, known: Known, base: &Base) -> Result<String, ToolError> {
        if let Some(p) = self.memo_page(&base.graph_rev) {
            return Ok(p.to_string());
        }
        #[cfg(feature = "test-seams")]
        self.report_loads.fetch_add(1, Ordering::Relaxed);
        let x = crate::report::inputs(r).await?;
        let (c, guard) = match known {
            Known::Hit(c) => (c, None),
            Known::Miss(gate) => {
                let (c, gate) = self.communities(&base.graph_rev, x.projection.clone(), gate).await?;
                (c, Some(gate))
            }
        };
        let head = crate::report::Head {
            source: base.graph_source.clone(),
            graph: base.graph_rev.clone(),
            engine: crate::graph::build::engine(),
        };
        let page: Arc<str> = crate::report::page(&head, &x, &c).into();
        self.memo_set_page(&base.graph_rev, &page);
        drop(guard);
        Ok(page.to_string())
    }

    /// D7 steps 2 and 3: a hit takes no gate; a miss takes the gate, then
    /// reads the memo again, so a call that waited reads the hit.
    async fn memo_or_gate(&self, key: &str) -> Known {
        if let Some(c) = self.memo_get(key) {
            return Known::Hit(c);
        }
        let gate = self.gate.clone().lock_owned().await;
        match self.memo_get(key) {
            Some(c) => Known::Hit(c),
            None => Known::Miss(gate),
        }
    }

    /// The miss path (D7 step 6). The guard moves into the blocking task, so
    /// a deadline during `detect` does not open the gate, and the task still
    /// writes the memo under `key`. The task returns the guard with the value.
    async fn communities(
        &self,
        key: &str,
        proj: Arc<Projection>,
        gate: tokio::sync::OwnedMutexGuard<()>,
    ) -> Result<(Arc<Communities>, tokio::sync::OwnedMutexGuard<()>), ToolError> {
        let (memo, key) = (self.memo.clone(), key.to_owned());
        #[cfg(feature = "test-seams")]
        let runs = self.detects.clone();
        tokio::task::spawn_blocking(move || {
            #[cfg(feature = "test-seams")]
            runs.fetch_add(1, Ordering::Relaxed);
            let c = Arc::new(community::detect(&proj));
            *memo.lock().unwrap_or_else(PoisonError::into_inner) = Some(Memo {
                key,
                communities: c.clone(),
                page: None,
            });
            (c, gate)
        })
        .await
        .map_err(blocking_err)
    }

    /// The `view` block: every field for `graph_status`, else the compact
    /// block, with `graph_source` only when the view is not exact
    /// (compact-answers D4).
    fn view_block(&self, base: &Base, working: &str, fold_fp: Option<[u8; 16]>, full: bool) -> Value {
        let engine_match = fold_fp.is_some_and(|f| f == fingerprint());
        if !full {
            let mut v = json!({"source_head": base.source_head, "exact": base.exact, "working": working,
                               "engine_match": engine_match});
            if !base.exact {
                v["graph_source"] = json!(base.graph_source);
            }
            return v;
        }
        json!({
            "source_head": base.source_head,
            "graph_rev": base.graph_rev,
            "graph_source": base.graph_source,
            "exact": base.exact,
            "working": working,
            "engine_match": engine_match,
            "store": self.store.backend(),
            "slot": self.slot.worktree,
        })
    }

    /// Runs tool `name` with `args` on the current view (D3, D4, D8): the
    /// result object with its `view` block, or a tool error. A corrupt store
    /// file makes the slot rebuild and the call run once more (codex 5);
    /// [`Server::on_view`] owns that retry.
    pub async fn call(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        // query-answer-economy D1: the one check of the tool name and the
        // argument names, before any tool runs.
        let tools = self.tools();
        let Some((_, _, schema)) = tools.iter().find(|(n, _, _)| *n == name) else {
            return Err(ToolError(format!("unknown tool {name}")));
        };
        check_args(schema, args)?;
        // The history tools read no store, so a store error text in their
        // result (they echo `rev`) must never rebuild the slot.
        match name {
            tools::COMMIT_CHANGES => return self.commit_changes(args).await,
            tools::HISTORY => return self.history(args).await,
            tools::BRANCH_IMPACT => return self.branch_impact(args).await,
            docs::DOC_SEARCH => return self.doc_search(args).await,
            _ => {}
        }
        let out = self.call_once(name, args).await?;
        // add-work-memory D4: the append runs once, after the retry, so no
        // store error runs it twice. It runs on the blocking pool and
        // outlives a deadline or a cancel: the append is at least once.
        if name == tools::RECORD_FINDING {
            let f: Finding = serde_json::from_value(out["finding"].clone()).map_err(blocking_err)?;
            let top = self.repo.source.clone();
            tokio::task::spawn_blocking(move || findings::append(&top, &f))
                .await
                .map_err(blocking_err)?
                .map_err(blocking_err)?;
        }
        Ok(out)
    }

    /// `findings.jsonl` of the source worktree, read on the blocking pool (D5).
    async fn read_findings(&self) -> Result<Vec<Finding>, ToolError> {
        let top = self.repo.source.clone();
        tokio::task::spawn_blocking(move || findings::read(&top))
            .await
            .map_err(blocking_err)?
            .map_err(|e| ToolError(format!("{}: {e}", findings::FILE)))
    }

    /// `findings` (D6): newest first, the stale rule against the view `r`.
    async fn findings<R: GraphRead>(&self, r: &mut R, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let (node, limit) = tools::findings_args(args)?;
        let node = node.map(|n| n.to_string());
        let mut page: Vec<Finding> = self
            .read_findings()
            .await?
            .into_iter()
            .rev()
            .filter(|f| node.as_ref().is_none_or(|n| f.node_ids.contains(n)))
            .collect();
        let truncated = page.len() > limit;
        page.truncate(limit);
        let ids: BTreeSet<NodeId> = page
            .iter()
            .flat_map(|f| &f.node_ids)
            .filter_map(|s| NodeId::parse(s))
            .collect();
        let ids: Vec<NodeId> = ids.into_iter().collect();
        let present: BTreeSet<String> = r.nodes(&ids).await?.into_iter().map(|n| n.id.to_string()).collect();
        Ok(tools::findings_json(
            &page,
            |f| f.node_ids.iter().any(|id| !present.contains(id)),
            truncated,
        ))
    }

    /// The `findings` field of each `get_node` item (D7). A read error of
    /// the file is logged and adds no field.
    async fn add_finding_counts(&self, out: &mut Value) {
        if out["items"].as_array().is_none_or(Vec::is_empty) {
            return;
        }
        let all = match self.read_findings().await {
            Ok(v) => v,
            Err(e) => return log(format_args!("get_node without findings: {}", e.0)),
        };
        for item in out["items"].as_array_mut().into_iter().flatten() {
            let Some(id) = item["node"]["id"].as_str().map(str::to_owned) else {
                continue;
            };
            let counts: Map<String, Value> = Outcome::ALL
                .into_iter()
                .filter_map(|o| {
                    let n = all
                        .iter()
                        .filter(|f| f.outcome == o && f.node_ids.contains(&id))
                        .count();
                    (n > 0).then(|| (o.as_str().to_owned(), json!(n)))
                })
                .collect();
            if !counts.is_empty() {
                item["findings"] = Value::Object(counts);
            }
        }
    }

    /// `commit_changes` (add-commit-changes-tool D1, D7): no view, no store,
    /// no overlay. The resolution runs without the lock; both folds and the
    /// compare run under one lock of the fold cache, on the blocking pool.
    async fn commit_changes(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let (rev, path, limit) = tools::commit_args(args)?;
        // The guard frees the apart lock at the next fold after the
        // deadline, so a queued `branch_impact` does not wait it out.
        let stop = Stop(Arc::new(AtomicBool::new(false)));
        let (repo, folds, flag) = (self.repo.clone(), self.apart.clone(), stop.0.clone());
        let c = tokio::task::spawn_blocking(move || {
            let r = crate::history::resolve(&repo, &rev).map_err(blocking_err)?;
            let mut cache = lock_apart(&folds);
            crate::history::compare(&repo, &mut cache, r, path.as_deref(), limit, &flag).map_err(blocking_err)
        })
        .await
        .map_err(blocking_err)??;
        let mut out = tools::changes_json(&c);
        tools::cap(&mut out, tools::MAX_RESULT);
        Ok(out)
    }

    /// `history` (add-history-tool D1, D4): no view, no store, no overlay,
    /// a private fold cache. The guard stops the walk when this future
    /// drops: at the deadline, at a cancel, or at the end.
    async fn history(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let (rev, filter) = tools::history_args(args)?;
        let stop = Stop(Arc::new(AtomicBool::new(false)));
        let (repo, flag) = (self.repo.clone(), stop.0.clone());
        let h = tokio::task::spawn_blocking(move || {
            crate::history::walk(&repo, &rev, &filter, &flag).map_err(blocking_err)
        })
        .await
        .map_err(blocking_err)??;
        let mut out = tools::history_json(&h);
        tools::cap(&mut out, tools::MAX_RESULT);
        tools::keep_page_commits(&mut out);
        Ok(out)
    }

    /// `branch_impact` (add-branch-impact-tool D2, D3): no view, no store, no
    /// overlay. The resolution runs without the lock; the folds and the walk
    /// run under one lock of the apart cache, on the blocking pool, and stop
    /// at the next check once this future drops.
    async fn branch_impact(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let (base, head, depth, shape, limit) = tools::branch_args(args)?;
        let stop = Stop(Arc::new(AtomicBool::new(false)));
        let (repo, folds, flag) = (self.repo.clone(), self.apart.clone(), stop.0.clone());
        let b = tokio::task::spawn_blocking(move || {
            let b = crate::history::branch_resolve(&repo, &base, &head).map_err(blocking_err)?;
            let mut cache = lock_apart(&folds);
            crate::history::branch_impact(&repo, &mut cache, b, depth, &flag).map_err(blocking_err)
        })
        .await
        .map_err(blocking_err)??;
        let mut out = tools::branch_json(&b, shape, limit);
        tools::cap(&mut out, tools::MAX_RESULT);
        Ok(out)
    }

    /// `get_text` (add-rationale-and-section-nodes D6): the node and its
    /// File node through the overlay `r`, then on the blocking pool the
    /// bytes of the file: through the watcher overlay (the clean rule of the
    /// watcher) when the applied working delta adds the File node, else the
    /// blob at `graph_source`. The hash check of [`tools::text_result`] keeps
    /// bytes of another version out.
    async fn get_text<R: GraphRead>(
        &self,
        r: &mut R,
        args: &Map<String, Value>,
        base: &Base,
        working_ids: &BTreeSet<NodeId>,
    ) -> Result<Value, ToolError> {
        let (id, max_chars) = tools::text_args(args)?;
        let (n, file_hash) = tools::text_target(r, id).await?;
        // Deviation (design D6): the File node, not the node, picks the disk.
        // The working delta re-adds only changed nodes, so an unchanged node
        // of an edited file is absent from it while its file changed.
        let dirty = working_ids.contains(&crate::graph::build::file_id(&n.file));
        let (repo, rev, slot, file) = (
            self.repo.clone(),
            base.graph_source.clone(),
            self.text_tree.clone(),
            n.file.clone(),
        );
        let blob = tokio::task::spawn_blocking(move || -> Result<_, ToolError> {
            use crate::graph::TreeView;
            let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
            let tree = match slot.take() {
                Some((r, t)) if r == rev => t,
                _ => GitTree::open(&repo.source, &rev).map_err(blocking_err)?,
            };
            let (blob, tree) = if dirty {
                // The worktree top of the watcher (`watch::worktree_top`),
                // not `repo.source`: the server can start in a subdirectory,
                // and `Overlay` joins paths and runs git from `top`.
                let top = crate::watch::worktree_top(&repo).map_err(blocking_err)?;
                let o = crate::watch::overlay::Overlay::new(top, tree, BTreeSet::from([file.clone()]))
                    .map_err(blocking_err)?;
                (o.blob(&file), o.into_head())
            } else {
                (tree.blob(&file), tree)
            };
            *slot = Some((rev, tree));
            blob.map_err(blocking_err)
        })
        .await
        .map_err(blocking_err)??;
        tools::text_result(&n, file_hash, blob, max_chars)
    }

    /// The document side of D9 steps 1 to 4 for the view `base`, on the
    /// blocking pool, before any index read transaction.
    /// `concept` is the concept key of `doc_links`: its entry is read there too.
    async fn doc_snapshot(&self, base: &Base, concept: Option<String>) -> Result<docs::Snapshot, ToolError> {
        let (repo, head) = (self.repo.clone(), base.source_head.clone());
        let tool = self.docs.clone();
        tokio::task::spawn_blocking(move || tool.snapshot(&repo.source, &head, concept.as_deref()))
            .await
            .map_err(blocking_err)?
    }

    /// `doc_search` (D9): the view and the document side only. It opens
    /// no read transaction and no overlay, so it works while the index is
    /// busy.
    async fn doc_search(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let base = self.base().await?;
        let snap = self.doc_snapshot(&base, None).await?;
        let mut out = docs::search(&snap, args)?;
        out["view"] = json!({"source_head": base.source_head});
        tools::cap(&mut out, tools::MAX_RESULT);
        Ok(out)
    }

    /// The one owner of the pipeline of one view (add-multi-repo-graph D5):
    /// the view, the gate step of a committed-only call, the step of `op`
    /// before the read transaction (as the document side of
    /// add-document-ingest D9), the slot advance, the working overlay, the
    /// validator, `op`, and the view block. A corrupt store makes the slot
    /// rebuild and every step run once more, so `op` gives its result only
    /// as its return value.
    pub(crate) async fn on_view<O: ViewOp>(&self, opts: ViewOpts, op: &O) -> Result<(O::Out, Value), ToolError> {
        match self.view_attempt(opts, op).await {
            Err(e) if e.0.contains(crate::store::CORRUPT) => {
                log(format_args!("{}; rebuilding slot {}", e.0, self.slot.worktree));
                self.store.mark_corrupt(&self.slot).await;
                self.view_attempt(opts, op).await
            }
            other => other,
        }
    }

    /// One attempt of [`Server::on_view`].
    async fn view_attempt<O: ViewOp>(&self, opts: ViewOpts, op: &O) -> Result<(O::Out, Value), ToolError> {
        // add-community-detection D6, D7: a committed-only call gets no
        // working overlay. The key is the graph commit that `read_at` pins,
        // taken once; the gate comes before `read_at`, so a call that waits
        // holds no reader connection.
        let base = self.base().await?;
        let known = match opts.committed_only {
            true => Some(self.memo_or_gate(&base.graph_rev).await),
            false => None,
        };
        let prepared = op.prep(&base).await?;
        let mut txn = advance::read_at(
            &self.store,
            &self.slot,
            &base.graph_rev,
            &self.repo,
            &self.folds,
            &self.advance,
        )
        .await
        .map_err(|e| match e {
            ReadError::Busy(_) => ToolError("index busy; retry".into()),
            e => ToolError(e.to_string()),
        })?;
        let fold_fp = txn.rev().map(|r| r.fingerprint);
        let (mut applied, mut working) = match opts.committed_only {
            true => (None, "ignored".to_owned()),
            false => match self.working(&base).await {
                Ok(records) => (Some(records), "applied".to_owned()),
                Err(skip) => {
                    if let Skip::ProbeError(e) | Skip::Invalid(e) = &skip {
                        log(format_args!("WORKING.jsonl not applied ({}): {e}", skip.as_str()));
                    }
                    (None, skip.as_str().to_owned())
                }
            },
        };
        let w = applied.as_deref().cloned().unwrap_or_default();
        // D4 step 5: the validator; a rejected delta is left out.
        let mut overlay = match Overlay::new(&mut txn, w).await {
            Ok(o) => o,
            Err(e) => {
                log(format_args!("WORKING.jsonl not applied (invalid): {e}"));
                working = "invalid".into();
                applied = None;
                Overlay::new(&mut txn, Records::default()).await?
            }
        };
        let ctx = ViewCtx {
            base: &base,
            fold_fp,
            applied: applied.as_deref(),
            fallback: self.fallback.as_deref(),
            prep: &prepared,
        };
        let out = op.run(&mut overlay, &ctx, known).await?;
        drop(overlay);
        Ok((out, self.view_block(&base, &working, fold_fp, opts.full_view)))
    }

    /// Tool `name` on the current view, before the size cut: the result
    /// without `view`, and the view block (D6: one part of a fan-out).
    pub(crate) async fn part(&self, name: &str, args: &Map<String, Value>) -> Result<(Value, Value), ToolError> {
        let opts = ViewOpts {
            full_view: name == "graph_status",
            committed_only: tools::COMMITTED_ONLY.contains(&name),
        };
        self.on_view(
            opts,
            &ToolOp {
                server: self,
                name,
                args,
            },
        )
        .await
    }

    async fn call_once(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        // Test seam (cancel, deadline, and ping-during-call tests): live
        // only in builds with the `test-seams` feature.
        #[cfg(feature = "test-seams")]
        if let Some(ms) = std::env::var("GIRAPH_MCP_PAUSE_MS").ok().and_then(|v| v.parse().ok()) {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        // Test seam (add-cli-queries D4 step 9, D10): a pause inside a
        // blocking task, so a deadline test fails if the process waits for
        // the blocking pool at exit. Live only with `test-seams`.
        #[cfg(feature = "test-seams")]
        if let Some(ms) = std::env::var("GIRAPH_MCP_BLOCK_MS").ok().and_then(|v| v.parse().ok()) {
            let _ = tokio::task::spawn_blocking(move || std::thread::sleep(std::time::Duration::from_millis(ms))).await;
        }
        let (mut out, view) = self.part(name, args).await?;
        out["view"] = view;
        tools::cap(&mut out, tools::MAX_RESULT);
        Ok(out)
    }

    /// The `op` of a tool call (D5): every tool that reads one view.
    async fn run_tool(
        &self,
        overlay: &mut Overlay<'_, AnyRead>,
        ctx: &ViewCtx<'_, Option<docs::Snapshot>>,
        known: Option<Known>,
        name: &str,
        args: &Map<String, Value>,
    ) -> Result<Value, ToolError> {
        let base = ctx.base;
        let mut out = if let Some(s) = ctx.prep {
            let (arg, limit) = docs::links_args(args)?;
            docs::links(overlay, s, arg, limit).await?
        } else if name == tools::RECORD_FINDING {
            let out = record_finding(overlay, args, base).await?;
            // Test seam (add-work-memory D11): the first try fails as a
            // corrupt store after the finding is built.
            #[cfg(feature = "test-seams")]
            if self.corrupt_once.swap(false, Ordering::Relaxed) {
                return Err(ToolError(format!("{}test seam", crate::store::CORRUPT)));
            }
            out
        } else if tools::COMMITTED_ONLY.contains(&name) {
            // D7 step 6 with the memo step of `on_view`: the hit value, or
            // the gate that it took before `read_at`. `part` sets
            // `committed_only` for each of these tools, so `known` is `Some`.
            let Some(known) = known else {
                return Err(ToolError(format!("{name} ran without its memo step")));
            };
            if name == tools::GRAPH_REPORT {
                // add-orientation-report D7: the page of the memo entry.
                json!({"text": self.report(overlay, known, base).await?})
            } else {
                let c = match known {
                    Known::Hit(c) => c,
                    Known::Miss(gate) => {
                        let proj = Arc::new(crate::query::analysis::load(overlay).await?);
                        self.communities(&base.graph_rev, proj, gate).await?.0
                    }
                };
                tools::community_call(overlay, &c, name, args).await?
            }
        } else if name == tools::FINDINGS {
            self.findings(overlay, args).await?
        } else if name == tools::GET_TEXT {
            // add-rationale-and-section-nodes D6 step 1: the nodes of the
            // working delta that the validator accepted.
            let ids: BTreeSet<NodeId> = ctx
                .applied
                .map(|w| w.add_nodes.keys().copied().collect())
                .unwrap_or_default();
            self.get_text(overlay, args, base, &ids).await?
        } else if name == "graph_status" {
            let c = overlay.counts().await?;
            let mut v = json!({
                "counts": {"nodes": c.nodes, "edges": c.edges, "deps": c.deps},
                "engine": {"binary": hex16(&fingerprint()), "fold": ctx.fold_fp.map(|f| hex16(&f))},
            });
            if let Some(why) = ctx.fallback {
                v["store_fallback"] = json!(why);
            }
            v
        } else {
            let overlay = &mut *overlay;
            // The working delta of `semantic_search` (add-embedding-store D11
            // step 5), also for the meaning seeds of `query` (add-ranked-query D8).
            #[cfg(feature = "embed")]
            let applied = ctx.applied;
            #[cfg(feature = "embed")]
            let semantic = match (name, self.semantic.as_ref()) {
                (semantic::NAME, Some(t)) => Some(t.call(overlay, args, &base.graph_rev, applied).await?),
                // add-ranked-query D8: the arguments first; then the top 3
                // meaning hits of a loaded tool are extra seeds. A cold tool
                // only starts its load, so `query` never waits on the model
                // or a cold vector store. A semantic error leaves the meaning
                // seeds out and does not fail `query`.
                ("query", Some(t)) => {
                    let ask = tools::query_ask(args)?;
                    let mut extra = Vec::new();
                    if crate::query::ranked::words(&ask.question).is_empty() {
                    } else if !t.ready() {
                        t.warm();
                    } else {
                        let a: Map<String, Value> =
                            [("text".to_owned(), json!(ask.question)), ("k".to_owned(), json!(3))]
                                .into_iter()
                                .collect();
                        match t.call(overlay, &a, &base.graph_rev, applied).await {
                            Ok(v) => {
                                extra = v["items"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|h| {
                                        h["node"]["id"].as_str().and_then(crate::graph::model::NodeId::parse)
                                    })
                                    .collect()
                            }
                            Err(e) => log(format_args!("query: meaning seeds left out: {}", e.0)),
                        }
                    }
                    Some(tools::query_tool(overlay, &ask, &extra).await?)
                }
                _ => None,
            };
            #[cfg(not(feature = "embed"))]
            let semantic = None;
            match semantic {
                Some(v) => v,
                None => tools::call(overlay, name, args).await?,
            }
        };
        if name == "get_node" {
            self.add_finding_counts(&mut out).await;
        }
        Ok(out)
    }
}

/// What [`Server::on_view`] reads (add-multi-repo-graph D5).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ViewOpts {
    /// The eight-key view block of `graph_status`.
    pub full_view: bool,
    /// No `WORKING.jsonl` read, and the gate step of the memo
    /// (add-community-detection D6, D7).
    pub committed_only: bool,
}

/// What the `op` of [`Server::on_view`] gets beside the overlay (D5). The
/// state of `view.working` is in the view block.
pub(crate) struct ViewCtx<'a, P = ()> {
    /// The view that `read_at` pinned; the op never resolves it again.
    pub base: &'a Base,
    pub fold_fp: Option<[u8; 16]>,
    /// The working records that the validator accepted.
    pub applied: Option<&'a Records>,
    /// Why the store fell back to `memory:` (D14).
    pub fallback: Option<&'a str>,
    /// The value of the step before the read transaction.
    pub prep: &'a P,
}

/// The `op` of [`Server::on_view`] (D5). Deviation from the `AsyncFn`
/// contract of D5: a trait with `Send` futures, because rustc cannot prove
/// `Send` for the future of a generic async closure at the rmcp handler
/// (E0477). The contract is the same: `run` changes no state that it
/// captures, so the retry cannot apply a result two times.
pub(crate) trait ViewOp: Sync {
    /// The value of the step before the read transaction.
    type Prep: Send + Sync + Default;
    type Out: Send;
    /// The step before the read transaction, at the view `base`. The
    /// default is no step.
    fn prep(&self, _base: &Base) -> impl Future<Output = Result<Self::Prep, ToolError>> + Send {
        async { Ok(Self::Prep::default()) }
    }
    /// The operation on the overlay of the view. `known` is the memo step
    /// of a committed-only call, taken before `read_at`: the hit value, or
    /// the compute gate of a miss. It is `None` for every other call, so
    /// `run` never takes the gate while it holds a reader connection.
    fn run(
        &self,
        o: &mut Overlay<'_, AnyRead>,
        ctx: &ViewCtx<'_, Self::Prep>,
        known: Option<Known>,
    ) -> impl Future<Output = Result<Self::Out, ToolError>> + Send;
}

/// A tool call as the op of a view (`call_once` and each part of `repo: "*"`).
struct ToolOp<'s> {
    server: &'s Server,
    name: &'s str,
    args: &'s Map<String, Value>,
}

impl ViewOp for ToolOp<'_> {
    type Prep = Option<docs::Snapshot>;
    type Out = Value;

    /// add-document-ingest D9: the document side before the read transaction.
    async fn prep(&self, base: &Base) -> Result<Option<docs::Snapshot>, ToolError> {
        if self.name != docs::DOC_LINKS {
            return Ok(None);
        }
        let key = match docs::links_args(self.args)?.0 {
            docs::LinksArg::Concept(k) => Some(k),
            docs::LinksArg::Node(_) => None,
        };
        Ok(Some(self.server.doc_snapshot(base, key).await?))
    }

    async fn run(
        &self,
        o: &mut Overlay<'_, AnyRead>,
        ctx: &ViewCtx<'_, Option<docs::Snapshot>>,
        known: Option<Known>,
    ) -> Result<Value, ToolError> {
        self.server.run_tool(o, ctx, known, self.name, self.args).await
    }
}

/// `record_finding` up to the append (D6 steps 1 to 4): the arguments, the
/// node ids against the view `r`, and the line size. It never appends;
/// `Server::call` does, after the retry (D4).
async fn record_finding<R: GraphRead>(r: &mut R, args: &Map<String, Value>, base: &Base) -> Result<Value, ToolError> {
    let (question, ids, outcome, note) = tools::finding_args(args)?;
    let found: BTreeSet<NodeId> = r.nodes(&ids).await?.into_iter().map(|n| n.id).collect();
    if let Some(id) = ids.iter().find(|id| !found.contains(id)) {
        return Err(ToolError(format!("unknown node {id}")));
    }
    let f = Finding {
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        commit: Some(base.source_head.clone()),
        node_ids: ids.iter().map(NodeId::to_string).collect(),
        note,
        outcome,
        question,
        v: 1,
    };
    findings::record(&f).map_err(blocking_err)?;
    Ok(json!({"finding": f}))
}

/// Strict tool arguments (query-answer-economy D1): every key of `args` is a
/// property of `schema`. A known key with the value `null` passes; the
/// readers of `tools` treat it as absent.
pub fn check_args(schema: &Value, args: &Map<String, Value>) -> Result<(), ToolError> {
    let props = schema["properties"].as_object();
    let Some(bad) = args.keys().find(|k| !props.is_some_and(|p| p.contains_key(*k))) else {
        return Ok(());
    };
    let mut valid: Vec<&str> = props.into_iter().flat_map(|p| p.keys().map(String::as_str)).collect();
    valid.sort_unstable();
    let valid = if valid.is_empty() {
        "none".to_owned()
    } else {
        valid.join(", ")
    };
    Err(ToolError(format!("unknown argument {bad}; valid arguments: {valid}")))
}

/// One `giraph mcp` session (mcp-serve-without-graph D1): Closed while the
/// cell is empty, Open when it holds the server. It never goes back.
pub struct Session {
    cwd: PathBuf,
    /// The `--store` option, checked at the start, for a late open.
    flag: Option<String>,
    /// The local writes of the transport (add-work-memory D8).
    writes: Writes,
    server: Arc<tokio::sync::OnceCell<Arc<Server>>>,
    /// The workspace mode (add-multi-repo-graph D1): every call goes to it.
    multi: Option<Arc<multi::Multi>>,
}

impl Session {
    /// The session of `giraph mcp` in `cwd` (D1, D4). A bad `--store`,
    /// `GIRAPH_INDEX_URL`, or `--vectors` value ends the start; each error
    /// of the marker read gives a closed session. `writes` is the rule of
    /// the transport (add-work-memory D8).
    pub async fn start(
        cwd: &Path,
        flag: Option<&str>,
        vectors: Option<&str>,
        model: Option<&str>,
        writes: Writes,
    ) -> Result<Session, String> {
        if let Some(s) = flag.map(str::to_owned).or_else(|| std::env::var(INDEX_URL_ENV).ok()) {
            StoreUrl::parse(&s)?;
        }
        #[cfg(feature = "embed")]
        if let Some(v) = vectors {
            crate::embed::config::VectorUrl::parse(v)?;
        }
        // add-http-mcp-transport D5: on the blocking pool, so a project open
        // never stops the runtime thread.
        let dir = cwd.to_path_buf();
        let marker = tokio::task::spawn_blocking(move || read_marker(&dir)).await;
        match marker {
            Ok(Ok(Some(repo))) => {
                log(format_args!("serving {}", repo.source.display()));
                let server = Server::open_flags(repo, flag, vectors, model, writes).await?;
                log_opened(&server);
                Ok(Session::opened(server))
            }
            Ok(Ok(None) | Err(_)) | Err(_) => {
                log(format_args!(
                    "no graph repository for {}; tools return an error until \"giraph init\"",
                    cwd.display()
                ));
                Ok(Session {
                    cwd: cwd.to_path_buf(),
                    flag: flag.map(str::to_owned),
                    writes,
                    server: Arc::default(),
                    multi: None,
                })
            }
        }
    }

    fn opened(server: Server) -> Session {
        Session {
            cwd: server.repo.source.clone(),
            flag: None,
            writes: server.writes,
            server: Arc::new(tokio::sync::OnceCell::new_with(Some(Arc::new(server)))),
            multi: None,
        }
    }

    /// The session of `giraph mcp --workspace <file>` in `cwd`
    /// (add-multi-repo-graph D1, D3). The same option checks as
    /// [`Session::start`]; each broken workspace rule ends the start.
    pub async fn workspace(
        file: &Path,
        cwd: &Path,
        flag: Option<&str>,
        vectors: Option<&str>,
        model: Option<&str>,
        writes: Writes,
    ) -> Result<Session, String> {
        if let Some(s) = flag.map(str::to_owned).or_else(|| std::env::var(INDEX_URL_ENV).ok()) {
            StoreUrl::parse(&s)?;
        }
        #[cfg(feature = "embed")]
        if let Some(v) = vectors {
            crate::embed::config::VectorUrl::parse(v)?;
        }
        let m = multi::Multi::open(file, cwd, flag, vectors, model, writes).await?;
        Ok(Session {
            cwd: cwd.to_path_buf(),
            flag: None,
            writes,
            server: Arc::default(),
            multi: Some(Arc::new(m)),
        })
    }

    /// The arguments of the status resource (add-http-mcp-transport D7):
    /// every repository of a workspace, so it never needs a default
    /// repository.
    pub fn status_args(&self) -> Map<String, Value> {
        match self.multi {
            Some(_) => Map::from_iter([("repo".to_owned(), json!("*"))]),
            None => Map::new(),
        }
    }

    /// The repository names of a workspace in name order; none without one.
    pub fn repos(&self) -> Vec<&str> {
        self.multi.as_ref().map(|m| m.names()).unwrap_or_default()
    }

    /// The tools in list order; while closed, the tools that need no vector
    /// store (D3).
    pub fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        if let Some(m) = &self.multi {
            return m.tools();
        }
        self.server.get().map_or_else(|| listed(self.writes), |s| s.tools())
    }

    /// [`Server::call`] on the open server. While closed, each call tries the
    /// open first (D2); the cell is not locked while the tool runs.
    pub async fn call(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        if let Some(m) = &self.multi {
            return m.call(name, args).await;
        }
        let server = match self.server.get() {
            Some(s) => s.clone(),
            None => self.open().await?,
        };
        server.call(name, args).await
    }

    /// D2 steps 2 to 8. The open runs in its own task, so a deadline or a
    /// cancel of this call leaves it running. `get_or_try_init` runs one open
    /// at a time, and a waiter reads the cell again when it gets the lock, so
    /// it never opens a second time. A failed open leaves the cell empty.
    async fn open(&self) -> Result<Arc<Server>, ToolError> {
        let (cell, cwd, flag, writes) = (self.server.clone(), self.cwd.clone(), self.flag.clone(), self.writes);
        tokio::spawn(async move {
            let mut installed = false;
            let s = cell
                .get_or_try_init(|| async {
                    let r = open_late(cwd, flag, writes).await;
                    installed = r.is_ok();
                    r
                })
                .await?;
            // Outside the init future: a failed write cannot undo the install.
            if installed {
                log_opened(s);
            }
            Ok(s.clone())
        })
        .await
        .unwrap_or_else(|e| {
            Err(format!(
                "the open of the graph repository failed: {e}; call the tool again"
            ))
        })
        .map_err(ToolError)
    }

    /// Test seam: the count of `detect` runs of the open server.
    #[cfg(feature = "test-seams")]
    pub fn detect_runs(&self) -> u64 {
        self.server.get().map_or(0, |s| s.detects.load(Ordering::Relaxed))
    }

    /// Test seam: the count of `graph_report` loads of the open server.
    #[cfg(feature = "test-seams")]
    pub fn report_loads(&self) -> u64 {
        self.server.get().map_or(0, |s| s.report_loads.load(Ordering::Relaxed))
    }

    /// Closes the store of the open server; a closed session has none.
    pub async fn close(&self) {
        if let Some(m) = &self.multi {
            m.close().await;
        }
        if let Some(s) = self.server.get() {
            s.store().close().await;
        }
    }
}

/// A late open (D2 steps 3, 5, 9): the marker read on the blocking pool, then
/// the server with no vector store (D3). The error is the tool error text.
async fn open_late(cwd: PathBuf, flag: Option<String>, writes: Writes) -> Result<Arc<Server>, String> {
    let dir = cwd.clone();
    let repo = tokio::task::spawn_blocking(move || read_marker(&cwd))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()))
        .and_then(|r| r.ok_or_else(|| format!("no {} key", crate::repo::marker::GRAPH_REPO_KEY)))
        .map_err(|e| {
            format!(
                "no graph repository for {}: run \"giraph init\" there, then call the tool again ({e})",
                dir.display()
            )
        })?;
    let path = repo.path.clone();
    Server::open_with(repo, flag.as_deref(), None, writes)
        .await
        .map(Arc::new)
        .map_err(|e| {
            format!(
                "graph repository {} did not open: {e}; call the tool again",
                path.display()
            )
        })
}

/// The marker read of a start or a late open. Synchronous: it runs git
/// children, so the callers run it on the blocking pool.
fn read_marker(cwd: &Path) -> crate::repo::Result<Option<GraphRepo>> {
    // Test seam (D5, D2 step 9; add-http-mcp-transport D11): inside the
    // blocking closure, so a test of `ping` during the pause fails if this
    // work moves onto the runtime thread. Live only with `test-seams`.
    #[cfg(feature = "test-seams")]
    if let Some(ms) = std::env::var("GIRAPH_MCP_OPEN_PAUSE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    crate::repo::marker::open(cwd)
}

/// A log line on standard error. A failed write (a closed pipe) is ignored,
/// so it never fails the open (D2 step 8).
pub(crate) fn log(line: std::fmt::Arguments) {
    crate::log_line(format_args!("giraph mcp: {line}"));
}

/// The D4 line for one successful install.
fn log_opened(s: &Server) {
    log(format_args!("opened {}", s.repo.path.display()));
}

/// An open session for the source worktree at `source`, with no local
/// writes (add-work-memory D8).
pub async fn open(source: &Path, flag: Option<&str>) -> Result<Session, String> {
    open_writes(source, flag, Writes::No).await
}

/// [`open`] with the local writes `writes`.
pub async fn open_writes(source: &Path, flag: Option<&str>, writes: Writes) -> Result<Session, String> {
    let repo = crate::repo::marker::open(source)
        .map_err(|e| e.to_string())?
        .ok_or("no graph repository: run giraph init")?;
    Server::open(repo, flag, writes).await.map(Session::opened)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// add-multi-repo-graph D4: one directory under two spellings is one
    /// location; a password never shows; `memory:` has no location.
    #[test]
    fn store_location_rules() {
        let tmp = std::env::temp_dir();
        let opts = ConnectOptions::default();
        let sqlite = |d: &Path| StoreUrl::Sqlite {
            dir: Some(d.to_path_buf()),
        };
        let canon = crate::platform::canonical(&tmp).unwrap();
        assert_eq!(
            store_location(&sqlite(&tmp), &opts, Path::new("/x")),
            store_location(&sqlite(&canon), &opts, Path::new("/y"))
        );
        assert_eq!(
            store_location(&StoreUrl::Sqlite { dir: None }, &opts, &tmp),
            store_location(&sqlite(&canon), &opts, Path::new("/y"))
        );
        assert_eq!(store_location(&StoreUrl::Memory, &opts, &tmp), None);
        let pg = StoreUrl::parse("postgres://u:hunter2@db/g").unwrap();
        let ns = ConnectOptions {
            namespace: "n1".into(),
            ..ConnectOptions::default()
        };
        let loc = store_location(&pg, &ns, &tmp).unwrap();
        assert!(!loc.contains("hunter2") && loc.ends_with("namespace n1"), "{loc}");
        assert_eq!(Some(loc), store_location(&pg, &ns, Path::new("/other")));
    }
}
