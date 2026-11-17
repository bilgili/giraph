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
pub mod frame;
pub mod http;
pub mod protocol;
pub mod registry;
#[cfg(feature = "embed")]
pub mod semantic;
pub mod tools;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Map, Value, json};

use crate::graph::build::fingerprint;
use crate::graph::cache::FoldCache;
use crate::graph::model::{Records, hex16};
use crate::query::overlay::Overlay;
use crate::read::{Error as ReadError, GraphRead};
use crate::repo::GraphRepo;
use crate::store::url::{ConnectOptions, StoreUrl, select};
use crate::store::{AnyStore, IndexStore, ReadTxn, SlotKey, connect};
use crate::view::{Base, Skip, ViewCache, WorkingCache};
use tools::ToolError;

/// The git config key of the index store URL (D6).
pub const INDEX_URL_KEY: &str = "giraph.indexUrl";
/// The environment variable of the index store URL (D6).
const INDEX_URL_ENV: &str = "GIRAPH_INDEX_URL";

pub struct Server {
    repo: Arc<GraphRepo>,
    store: AnyStore,
    /// Why the selected store did not open, when the server fell back to
    /// `memory:` (D14).
    fallback: Option<String>,
    slot: SlotKey,
    views: Arc<Mutex<ViewCache>>,
    working: Arc<Mutex<WorkingCache>>,
    folds: Arc<Mutex<FoldCache>>,
    /// Serializes the slot advance in this process (D15).
    advance: tokio::sync::Mutex<()>,
    /// The tool `semantic_search`, when a vector URL resolves
    /// (add-embedding-store D12).
    #[cfg(feature = "embed")]
    semantic: Option<semantic::Tool>,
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
    pub async fn open(repo: GraphRepo, flag: Option<&str>) -> Result<Server, String> {
        Server::open_flags(repo, flag, None, None).await
    }

    /// [`Server::open`] with the `--vectors` and `--model` options of
    /// add-embedding-store D12.
    pub async fn open_flags(
        repo: GraphRepo,
        flag: Option<&str>,
        vectors: Option<&str>,
        model: Option<&str>,
    ) -> Result<Server, String> {
        Server::open_with(repo, flag, Some((vectors, model))).await
    }

    /// The open. `embed` is `None` for a late open (mcp-serve-without-graph
    /// D3): no `semantic_search`, and no vector or model config read.
    async fn open_with(
        repo: GraphRepo,
        flag: Option<&str>,
        embed: Option<(Option<&str>, Option<&str>)>,
    ) -> Result<Server, String> {
        // The git children (config, host name) run on the blocking pool, so
        // a late open does not stop the request thread (D2 step 3).
        let owned = flag.map(str::to_owned);
        let (repo, url, opts, default_dir, slot) = tokio::task::spawn_blocking(move || {
            let (url, opts, default_dir, slot) = store_args(&repo, owned.as_deref())?;
            Ok::<_, String>((repo, url, opts, default_dir, slot))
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
            store,
            fallback,
            slot,
            views: Arc::default(),
            working: Arc::default(),
            folds: Arc::default(),
            advance: tokio::sync::Mutex::new(()),
            #[cfg(feature = "embed")]
            semantic,
        };
        server.prune_slots().await;
        Ok(server)
    }

    /// The tools of this server, in list order.
    pub fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        #[allow(unused_mut)]
        let mut v = tools::list();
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
    /// file makes the slot rebuild and the call run once more (codex 5).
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
            _ => {}
        }
        match self.call_once(name, args).await {
            Err(e) if e.0.contains(crate::store::CORRUPT) => {
                log(format_args!("{}; rebuilding slot {}", e.0, self.slot.worktree));
                self.store.mark_corrupt(&self.slot).await;
                self.call_once(name, args).await
            }
            other => other,
        }
    }

    /// `commit_changes` (add-commit-changes-tool D1, D7): no view, no store,
    /// no overlay. The resolution runs without the lock; both folds and the
    /// compare run under one lock of the fold cache, on the blocking pool.
    async fn commit_changes(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let (rev, path, limit) = tools::commit_args(args)?;
        let (repo, folds) = (self.repo.clone(), self.folds.clone());
        let c = tokio::task::spawn_blocking(move || {
            let r = crate::history::resolve(&repo, &rev).map_err(blocking_err)?;
            // The cache holds only whole folds, so a poisoned lock is safe to use.
            let mut cache = folds.lock().unwrap_or_else(PoisonError::into_inner);
            crate::history::compare(&repo, &mut cache, r, path.as_deref(), limit).map_err(blocking_err)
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
        struct Stop(Arc<AtomicBool>);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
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

    async fn call_once(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        // Test seam (cancel, deadline, and ping-during-call tests): live
        // only in builds with the `test-seams` feature.
        #[cfg(feature = "test-seams")]
        if let Some(ms) = std::env::var("GIRAPH_MCP_PAUSE_MS").ok().and_then(|v| v.parse().ok()) {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        let base = self.base().await?;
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
        let (w, mut working) = match self.working(&base).await {
            Ok(records) => ((*records).clone(), "applied".to_owned()),
            Err(skip) => {
                if let Skip::ProbeError(e) | Skip::Invalid(e) = &skip {
                    log(format_args!("WORKING.jsonl not applied ({}): {e}", skip.as_str()));
                }
                (Records::default(), skip.as_str().to_owned())
            }
        };
        // The working delta of `semantic_search` (add-embedding-store D11 step 5).
        #[cfg(feature = "embed")]
        let mut applied = (name == "semantic_search" && working == "applied").then(|| w.clone());
        // D4 step 5: the validator; a rejected delta is left out.
        let mut overlay = match Overlay::new(&mut txn, w).await {
            Ok(o) => o,
            Err(e) => {
                log(format_args!("WORKING.jsonl not applied (invalid): {e}"));
                working = "invalid".into();
                #[cfg(feature = "embed")]
                {
                    applied = None;
                }
                Overlay::new(&mut txn, Records::default()).await?
            }
        };
        let mut out = if name == "graph_status" {
            let c = overlay.counts().await?;
            let mut v = json!({
                "counts": {"nodes": c.nodes, "edges": c.edges, "deps": c.deps},
                "engine": {"binary": hex16(&fingerprint()), "fold": fold_fp.map(|f| hex16(&f))},
            });
            if let Some(why) = &self.fallback {
                v["store_fallback"] = json!(why);
            }
            v
        } else {
            #[cfg(feature = "embed")]
            let semantic = match (name, self.semantic.as_ref()) {
                (semantic::NAME, Some(t)) => Some(t.call(&mut overlay, args, &base.graph_rev, applied.as_ref()).await?),
                _ => None,
            };
            #[cfg(not(feature = "embed"))]
            let semantic = None;
            match semantic {
                Some(v) => v,
                None => tools::call(&mut overlay, name, args).await?,
            }
        };
        out["view"] = self.view_block(&base, &working, fold_fp, name == "graph_status");
        tools::cap(&mut out, tools::MAX_RESULT);
        Ok(out)
    }
}

/// Strict tool arguments (query-answer-economy D1): every key of `args` is a
/// property of `schema`. A known key with the value `null` passes; the
/// readers of `tools` treat it as absent.
fn check_args(schema: &Value, args: &Map<String, Value>) -> Result<(), ToolError> {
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
    server: Arc<tokio::sync::OnceCell<Arc<Server>>>,
}

impl Session {
    /// The session of `giraph mcp` in `cwd` (D1, D4). A bad `--store`,
    /// `GIRAPH_INDEX_URL`, or `--vectors` value ends the start; each error
    /// of the marker read gives a closed session.
    pub async fn start(
        cwd: &Path,
        flag: Option<&str>,
        vectors: Option<&str>,
        model: Option<&str>,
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
                let server = Server::open_flags(repo, flag, vectors, model).await?;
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
                    server: Arc::default(),
                })
            }
        }
    }

    fn opened(server: Server) -> Session {
        Session {
            cwd: server.repo.source.clone(),
            flag: None,
            server: Arc::new(tokio::sync::OnceCell::new_with(Some(Arc::new(server)))),
        }
    }

    /// The tools in list order; while closed, the tools that need no vector
    /// store (D3).
    pub fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        self.server.get().map_or_else(tools::list, |s| s.tools())
    }

    /// [`Server::call`] on the open server. While closed, each call tries the
    /// open first (D2); the cell is not locked while the tool runs.
    pub async fn call(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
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
        let (cell, cwd, flag) = (self.server.clone(), self.cwd.clone(), self.flag.clone());
        tokio::spawn(async move {
            let mut installed = false;
            let s = cell
                .get_or_try_init(|| async {
                    let r = open_late(cwd, flag).await;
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

    /// Closes the store of the open server; a closed session has none.
    pub async fn close(&self) {
        if let Some(s) = self.server.get() {
            s.store().close().await;
        }
    }
}

/// A late open (D2 steps 3, 5, 9): the marker read on the blocking pool, then
/// the server with no vector store (D3). The error is the tool error text.
async fn open_late(cwd: PathBuf, flag: Option<String>) -> Result<Arc<Server>, String> {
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
    Server::open_with(repo, flag.as_deref(), None)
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

/// An open session for the source worktree at `source`.
pub async fn open(source: &Path, flag: Option<&str>) -> Result<Session, String> {
    let repo = crate::repo::marker::open(source)
        .map_err(|e| e.to_string())?
        .ok_or("no graph repository: run giraph init")?;
    Server::open(repo, flag).await.map(Session::opened)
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
