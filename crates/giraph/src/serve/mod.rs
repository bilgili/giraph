//! The MCP query server (add-mcp-query-server D1, D2, D15): one per source
//! worktree, read-only for the graph repository. It owns the request
//! pipeline (view, slot advance, working overlay, tool) and the store; the
//! protocol layer passes tool calls in.
//!
//! The v1 code it calls (`view`, `repo`, `sync`) is synchronous and runs on
//! the blocking pool, so no git child stops the runtime thread.

pub mod advance;
pub mod frame;
pub mod protocol;
#[cfg(feature = "embed")]
pub mod semantic;
pub mod tools;

use std::path::Path;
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
        let env = std::env::var("GIRAPH_INDEX_URL").ok();
        let git = git_config_url(&repo)?;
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
        let default_dir = common.join("giraph").join("index");
        let slot = slot_of(&repo, &opts.namespace);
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
                eprintln!("giraph mcp: {why}");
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
        let semantic = semantic::Tool::open(repo.clone(), vectors, model)?;
        #[cfg(not(feature = "embed"))]
        let _ = (vectors, model);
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
        let live: Vec<String> = match self.repo.linked_worktrees() {
            Ok(v) => v
                .into_iter()
                .filter(|(_, live)| *live)
                .filter_map(|(p, _)| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect(),
            Err(_) => return,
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
                eprintln!("giraph mcp: {}; rebuilding slot {}", e.0, self.slot.worktree);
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
                    eprintln!("giraph mcp: WORKING.jsonl not applied ({}): {e}", skip.as_str());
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
                eprintln!("giraph mcp: WORKING.jsonl not applied (invalid): {e}");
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

/// Opens the server for the source worktree at `source`.
pub async fn open(source: &Path, flag: Option<&str>) -> Result<Server, String> {
    let repo = crate::repo::marker::open(source)
        .map_err(|e| e.to_string())?
        .ok_or("no graph repository: run giraph init")?;
    Server::open(repo, flag).await
}
