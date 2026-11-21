//! The MCP tool `semantic_search` (add-embedding-store D11, task 7.3).
//! Feature `embed`. `Server` lists it only when the vector URL resolves
//! (D12). The store opens and the model loads on the first call, so the
//! server starts fast; a failure is a tool error, and the next call tries
//! again. The load runs in its own task: a request that times out or is
//! cancelled leaves it running, and the next call gets its result. The model
//! runs on the blocking pool (D15).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use super::tools::{Result, ToolError, node_json};
use crate::embed::config::{VectorUrl, vector_url};
use crate::embed::model::{self, TextEmbed};
use crate::embed::run::{graph_root, open_store};
use crate::graph::model::Records;
use crate::query::semantic::{Coverage, Space, semantic_search};
use crate::query::{LIMIT_MAX, clamp_limit};
use crate::read::GraphRead;
use crate::repo::GraphRepo;
use crate::store::vector::{AnyVectors, VectorStore};

pub const NAME: &str = "semantic_search";
const K_DEFAULT: usize = 10;

pub fn schema() -> (&'static str, &'static str, Value) {
    (
        NAME,
        "Nodes whose code is nearest in meaning to a text query (embedding search) in the same view as the other tools. \
         Reports coverage (gap: the graph commit is not embedded yet) and exhausted (fewer than k results).",
        json!({"type": "object", "properties": {
            "text": {"type": "string"},
            "k": {"type": "integer", "minimum": 1, "maximum": LIMIT_MAX, "default": K_DEFAULT}},
            "required": ["text"], "additionalProperties": false}),
    )
}

struct Loaded {
    store: AnyVectors,
    model: Arc<Mutex<Box<dyn TextEmbed + Send>>>,
    fp: String,
}

async fn load(repo: Arc<GraphRepo>, url: VectorUrl, settings: model::Settings) -> Result<Arc<Loaded>> {
    let store = open_store(&repo, &url).await?;
    let model = tokio::task::spawn_blocking(move || model::load(&settings))
        .await
        .map_err(ToolError::from)?
        .map_err(ToolError)?;
    let fp = model.fp().to_owned();
    store.ensure_schema(model.dims(), &fp).await?;
    Ok(Arc::new(Loaded {
        store,
        model: Arc::new(Mutex::new(model)),
        fp,
    }))
}

pub struct Tool {
    repo: Arc<GraphRepo>,
    url: VectorUrl,
    /// The model settings; the memory budget is the default, as one query
    /// text needs no split (embed-memory-budget D2).
    settings: model::Settings,
    loaded: Arc<tokio::sync::OnceCell<Arc<Loaded>>>,
    /// One background load of `warm` at a time.
    warming: Arc<AtomicBool>,
}

impl Tool {
    /// `None` when no vector URL resolves (D12) or a model setting is bad
    /// (embed-memory-budget D8): the tool is not listed.
    pub fn open(
        repo: Arc<GraphRepo>,
        vectors: Option<&str>,
        model_flag: Option<&str>,
    ) -> std::result::Result<Option<Tool>, String> {
        let Some(url) = vector_url(&repo.source, vectors)? else {
            return Ok(None);
        };
        let flags = model::Flags {
            model: model_flag,
            max_memory: Some("8g"),
            max_tokens: None,
            precision: None,
        };
        // A bad embed setting leaves the tool unlisted; the other tools stay.
        let settings = match model::Settings::resolve(&repo.source, flags) {
            Ok(s) => s,
            Err(e) => {
                super::log(format_args!("semantic search off: {e}"));
                return Ok(None);
            }
        };
        Ok(Some(Tool {
            repo,
            url,
            settings,
            loaded: Arc::default(),
            warming: Arc::default(),
        }))
    }

    /// The model and the store are loaded (add-ranked-query D8).
    pub fn ready(&self) -> bool {
        self.loaded.initialized()
    }

    /// Starts one background load and returns at once (add-ranked-query
    /// D8). A call while a load runs does nothing; a failed load is logged,
    /// and the next call tries again.
    pub fn warm(&self) {
        if self.ready() || self.warming.swap(true, Ordering::AcqRel) {
            return;
        }
        let (cell, repo, url, settings, warming) = (
            self.loaded.clone(),
            self.repo.clone(),
            self.url.clone(),
            self.settings.clone(),
            self.warming.clone(),
        );
        tokio::spawn(async move {
            if let Err(e) = cell.get_or_try_init(|| load(repo, url, settings)).await {
                super::log(format_args!("semantic search: load failed: {}", e.0));
            }
            warming.store(false, Ordering::Release);
        });
    }

    async fn loaded(&self) -> Result<Arc<Loaded>> {
        if let Some(l) = self.loaded.get() {
            return Ok(l.clone());
        }
        let (cell, repo, url, settings) = (
            self.loaded.clone(),
            self.repo.clone(),
            self.url.clone(),
            self.settings.clone(),
        );
        // `OnceCell` runs one load at a time; after a failed load, the next
        // waiter tries again.
        tokio::spawn(async move { cell.get_or_try_init(|| load(repo, url, settings)).await.cloned() })
            .await
            .map_err(ToolError::from)?
    }

    /// The tool over `read`, the view at graph commit `graph_rev`, with the
    /// working delta `working` when `read` applies it.
    pub async fn call<R: GraphRead>(
        &self,
        read: &mut R,
        args: &Map<String, Value>,
        graph_rev: &str,
        working: Option<&Records>,
    ) -> Result<Value> {
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError("text is required".into()))?
            .to_owned();
        let k = clamp_limit(Some(
            args.get("k")
                .and_then(Value::as_u64)
                .map_or(K_DEFAULT, |k| usize::try_from(k).unwrap_or(LIMIT_MAX)),
        ));
        let l = self.loaded().await?;
        let model = l.model.clone();
        let q = tokio::task::spawn_blocking(move || {
            let mut m = model.lock().map_err(|_| "model lock poisoned".to_owned())?;
            m.embed(&[text])
        })
        .await
        .map_err(ToolError::from)?
        .map_err(ToolError)?
        .pop()
        .ok_or_else(|| ToolError("the model returned no vector".into()))?;
        let repo = self.repo.clone();
        let root = tokio::task::spawn_blocking(move || graph_root(&repo))
            .await
            .map_err(ToolError::from)?
            .map_err(ToolError)?;
        let space = Space {
            model_fp: &l.fp,
            graph_root: &root,
            graph_rev,
        };
        let r = semantic_search(read, &l.store, &q, k, &space, working).await?;
        let hits: Vec<Value> = r
            .hits
            .iter()
            .map(|h| json!({"node": node_json(&h.node), "distance": h.distance}))
            .collect();
        let mut out = json!({
            "items": hits,
            "exhausted": r.exhausted,
            "coverage": if r.coverage == Coverage::Covered { "covered" } else { "gap" },
        });
        if let Some(n) = r.unembedded_working_nodes {
            out["unembedded_working_nodes"] = json!(n);
        }
        Ok(out)
    }
}
