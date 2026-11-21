//! The embed step (add-embedding-store D4, D5, D10) and its two callers:
//! `giraph embed [--rev <rev>]` and the queue drain `giraph embed
//! --queue` (D7, D8). Feature `embed`.
//!
//! Data flow for one graph commit `G`: `rev_done`? → fold of `G`
//! (`sync::fold_at`) → keys of the embeddable live nodes → `absent_keys` →
//! embed text from the blobs at the source sha of `G` → embedder, one call
//! per chunk of `STEP_CHUNK` keys → `insert` per chunk → `mark_rev` last. The
//! fold, the git reads, and the inference run on this thread; each store
//! call runs through `Runtime::block_on` (design note I2).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use tokio::runtime::Runtime;

use super::config::{NO_URL, VectorUrl, vector_url};
use super::key::{EMBEDDABLE, emb_key};
use super::model::{self, TextEmbed, embed_text};
use crate::graph::build::{Blob, TreeView};
use crate::graph::cache::FoldCache;
use crate::graph::model::{Node, Records};
use crate::query::overlay::Overlay;
use crate::query::semantic::{Coverage, Semantic, Space, semantic_search};
use crate::queue::{self, Drained, LineError, Step};
use crate::repo::marker::SOURCE_ROOT_KEY;
use crate::repo::tree::GitTree;
use crate::repo::{self, GraphRepo, common_dir, git, run_opt};
use crate::state;
use crate::store::memory::MemStore;
use crate::store::vector::sqlite::SqliteVectors;
use crate::store::vector::{AnyVectors, EmbKey, Error as VecError, KEY_BATCH, VectorStore};
use crate::store::{IndexStore, SlotKey, reset};
use crate::sync::{self, fold_at};
use crate::view::{self, ViewCache, WorkingCache};

/// Keys per step chunk: one embedder call and one `insert` call
/// (fix-embed-token-batching D1). The embedder splits each call into model
/// calls (embed-memory-budget D1); the store owns the row limit of one
/// commit ("Content-addressed write"), so the chunk only bounds memory.
const STEP_CHUNK: usize = KEY_BATCH;

fn classify(e: VecError) -> LineError {
    match e {
        VecError::Connection(m) => LineError::Transient(m),
        VecError::Data(m) => LineError::Permanent(m),
    }
}

/// Opens the vector store of `url` for the graph repository of `repo`: the
/// one place that maps a URL to a backend (D13).
pub async fn open_store(repo: &GraphRepo, url: &VectorUrl) -> Result<AnyVectors, VecError> {
    match url {
        VectorUrl::Sqlite { path: Some(p) } => SqliteVectors::open(p).await.map(AnyVectors::Sqlite),
        VectorUrl::Sqlite { path: None } => {
            let p = common_dir(&repo.path)
                .map_err(|e| VecError::Data(e.to_string()))?
                .join("giraph/vectors.sqlite");
            SqliteVectors::open(&p).await.map(AnyVectors::Sqlite)
        }
        #[cfg(feature = "vector-postgres")]
        VectorUrl::Postgres { url } => crate::store::vector::postgres::PgVectors::open(url)
            .await
            .map(AnyVectors::Postgres),
        #[cfg(not(feature = "vector-postgres"))]
        VectorUrl::Postgres { .. } => Err(VecError::Data("postgres vector backend not built".into())),
    }
}

/// `giraph.sourceRoot` of the graph repository (D5).
pub fn graph_root(repo: &GraphRepo) -> Result<String, String> {
    run_opt(git(&repo.path).args(["config", "--get", SOURCE_ROOT_KEY]))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{SOURCE_ROOT_KEY} is not set in the graph repository"))
}

pub fn runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()
}

/// What the embed step did for one graph commit.
#[derive(Debug, PartialEq, Eq)]
pub enum Done {
    /// The coverage row existed: no work (D5).
    Covered,
    Embedded(usize),
}

/// The store, the model, and the fold cache of one process.
pub struct Ctx {
    pub rt: Runtime,
    pub store: AnyVectors,
    pub model: Box<dyn TextEmbed + Send>,
    /// `giraph.sourceRoot` of the graph repository (D5).
    pub root: String,
    cache: FoldCache,
}

impl Ctx {
    /// Resolves the URL and the model settings (D12, embed-memory-budget
    /// D2, D7), connects, and runs
    /// `ensure_schema`. Every failure here is transient for a queue line:
    /// it is a setting or a host problem, not a problem of the line.
    pub fn open(repo: &GraphRepo, vectors: Option<&str>, flags: model::Flags<'_>) -> Result<Ctx, LineError> {
        let t = LineError::Transient;
        let url = vector_url(&repo.source, vectors)
            .map_err(t)?
            .ok_or_else(|| t(NO_URL.into()))?;
        let settings = model::Settings::resolve(&repo.source, flags).map_err(t)?;
        let root = graph_root(repo).map_err(t)?;
        let rt = runtime().map_err(|e| t(e.to_string()))?;
        let store = rt.block_on(open_store(repo, &url)).map_err(|e| t(e.to_string()))?;
        let model = model::load(&settings).map_err(t)?;
        rt.block_on(store.ensure_schema(model.dims(), model.fp()))
            .map_err(|e| t(e.to_string()))?;
        Ok(Ctx {
            rt,
            store,
            model,
            root,
            cache: FoldCache::default(),
        })
    }

    /// The embed step for graph commit `g` (D4).
    pub fn embed_commit(&mut self, repo: &GraphRepo, g: &str) -> Result<Done, LineError> {
        let p = |e: &dyn std::fmt::Display| LineError::Permanent(e.to_string());
        let fp = self.model.fp().to_owned();
        if self
            .rt
            .block_on(self.store.rev_done(&self.root, g, &fp))
            .map_err(classify)?
        {
            return Ok(Done::Covered);
        }
        let src = repo
            .graph_commit_source(g)
            .map_err(|e| p(&e))?
            .ok_or_else(|| LineError::Permanent(format!("{g} is not a graph commit")))?;
        let folded = fold_at(repo, &mut self.cache, g).map_err(|e| p(&e))?;
        // One node per key: the first in node id order (D2: equal keys,
        // equal definitions).
        let mut by_key: BTreeMap<EmbKey, Node> = BTreeMap::new();
        for n in folded.graph.nodes.values().filter(|n| EMBEDDABLE.contains(&n.kind)) {
            by_key.entry(emb_key(n)).or_insert_with(|| n.clone());
        }
        self.cache.keep_only(g);
        let keys: Vec<EmbKey> = by_key.keys().copied().collect();
        let absent = self.rt.block_on(self.store.absent_keys(&fp, &keys)).map_err(classify)?;
        let mut done = 0;
        if !absent.is_empty() {
            let tree = GitTree::open(&repo.source, &src).map_err(|e| p(&e))?;
            let mut blobs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            for chunk in absent.chunks(STEP_CHUNK) {
                let mut texts = Vec::with_capacity(chunk.len());
                for k in chunk {
                    let n = &by_key[k];
                    if !blobs.contains_key(&n.file) {
                        // A missing source object is permanent for the line
                        // (D7). An empty body would cache a wrong vector under
                        // a content key forever. An oversized file has no nodes.
                        let b = match tree.blob(&n.file).map_err(|e| p(&e))? {
                            Some(Blob::Bytes(b)) => b,
                            Some(Blob::Large(_)) => {
                                return Err(LineError::Permanent(format!("{}: blob over the size cap", n.file)));
                            }
                            None => {
                                return Err(LineError::Permanent(format!("{}: missing at {src}", n.file)));
                            }
                        };
                        blobs.insert(n.file.clone(), b);
                    }
                    texts.push(embed_text(n, &blobs[&n.file]));
                }
                let vecs = self.model.embed(&texts).map_err(LineError::Permanent)?;
                if vecs.len() != chunk.len() {
                    return Err(LineError::Permanent(
                        "the model returned a wrong number of vectors".into(),
                    ));
                }
                let rows: Vec<(EmbKey, Vec<f32>)> = chunk.iter().copied().zip(vecs).collect();
                self.rt.block_on(self.store.insert(&fp, &rows)).map_err(classify)?;
                done += rows.len();
            }
        }
        // Last, after every chunk committed (D5).
        self.rt
            .block_on(self.store.mark_rev(&self.root, g, &fp))
            .map_err(classify)?;
        Ok(Done::Embedded(done))
    }
}

impl Ctx {
    /// `query::semantic_search` over the fold of `g`, loaded into a
    /// `memory:` store, with the working delta `working` on top (D11).
    pub fn search(
        &mut self,
        repo: &GraphRepo,
        g: &str,
        working: Option<&Records>,
        text: &str,
        k: usize,
    ) -> Result<Semantic, String> {
        let q = self
            .model
            .embed(&[text.to_owned()])?
            .pop()
            .ok_or("the model returned no vector")?;
        let folded = fold_at(repo, &mut self.cache, g).map_err(|e| e.to_string())?;
        let fp = self.model.fp().to_owned();
        let space = Space {
            model_fp: &fp,
            graph_root: &self.root,
            graph_rev: g,
        };
        let (store, vectors) = (MemStore::default(), &self.store);
        let slot = SlotKey {
            ns: "search".into(),
            worktree: "main".into(),
        };
        self.rt.block_on(async {
            reset(&store, &slot, g, folded).await.map_err(|e| e.to_string())?;
            let mut txn = store.read(&slot).await.map_err(|e| e.to_string())?;
            let res = match working {
                Some(w) => {
                    let mut o = Overlay::new(&mut txn, w.clone()).await.map_err(|e| e.to_string())?;
                    semantic_search(&mut o, vectors, &q, k, &space, Some(w)).await
                }
                None => semantic_search(&mut txn, vectors, &q, k, &space, None).await,
            };
            res.map_err(|e| e.to_string())
        })
    }
}

/// `giraph search <text> [--rev <rev>] [--k <n>] [--model <name>]
/// [--vectors <url>] [--max-tokens <n>] [--precision <p>]` (task 7.2). Without `--rev`, the view of the source
/// worktree (MCP D3) with its working delta under the v1 reader rule; with
/// it, the accepted tag of `<rev>`, exact, no working delta.
fn search(cwd: &Path, args: &[String]) -> Result<(), String> {
    let (mut text, mut rev, mut k, mut model_flag, mut vectors, mut max_tokens, mut precision) =
        (None, None, 10usize, None, None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--rev" => rev = Some(val()?),
            "--k" => k = val()?.parse().map_err(|_| "--k needs a number")?,
            "--model" => model_flag = Some(val()?),
            "--vectors" => vectors = Some(val()?),
            "--max-tokens" => max_tokens = Some(val()?),
            "--precision" => precision = Some(val()?),
            t if text.is_none() && !t.starts_with("--") => text = Some(t.to_owned()),
            _ => return Err(format!("unknown argument {a}")),
        }
    }
    let text = text.ok_or("usage: giraph search <text> [--rev <rev>] [--k <n>]")?;
    let repo = repo::marker::open(cwd)
        .map_err(|e| e.to_string())?
        .ok_or("no graph repository; run `giraph init`")?;
    let (g, working) = match &rev {
        Some(r) => (accepted_graph(&repo, r)?, None),
        None => {
            let base = view::resolve(&repo, &mut ViewCache::default()).map_err(|e| e.to_string())?;
            let w = view::working(&repo, &base, &mut WorkingCache::default());
            match &w {
                Ok(_) => println!(
                    "view: {} at {}, working delta applied",
                    base.source_head, base.graph_rev
                ),
                Err(skip) => println!(
                    "view: {} at {}, working delta {}",
                    base.source_head,
                    base.graph_rev,
                    skip.as_str()
                ),
            }
            (base.graph_rev, w.ok())
        }
    };
    let flags = model::Flags {
        model: model_flag.as_deref(),
        max_tokens: max_tokens.as_deref(),
        precision: precision.as_deref(),
        ..Default::default()
    };
    let mut ctx = Ctx::open(&repo, vectors.as_deref(), flags).map_err(line_msg)?;
    let r = ctx.search(&repo, &g, working.as_deref(), &text, k)?;
    for h in &r.hits {
        let n = &h.node;
        println!("{:.4}  {} {}  {}:{}", h.distance, n.kind, n.qn, n.file, n.span[0]);
    }
    if r.coverage == Coverage::Gap {
        println!("warning: {g} has no coverage row for this model; run giraph embed");
    }
    if r.exhausted {
        println!("note: fewer than {k} results");
    }
    if let Some(n) = r.unembedded_working_nodes.filter(|n| *n > 0) {
        println!("note: {n} nodes of the working delta have no vector");
    }
    Ok(())
}

/// `giraph search`.
pub fn search_main(cwd: &Path, args: &[String]) -> ExitCode {
    match search(cwd, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("giraph search: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The drain step: opens the store and the model on the first line only
/// (finding E9).
struct Drainer<'r> {
    repo: &'r GraphRepo,
    ctx: Option<Ctx>,
}

impl Step for Drainer<'_> {
    fn run(&mut self, g: &str) -> Result<(), LineError> {
        if self.ctx.is_none() {
            self.ctx = Some(Ctx::open(self.repo, None, model::Flags::default())?);
        }
        let ctx = self.ctx.as_mut().expect("opened above");
        match ctx.embed_commit(self.repo, g)? {
            Done::Covered => println!("{g}: already covered"),
            Done::Embedded(n) => println!("{g}: embedded {n} nodes"),
        }
        Ok(())
    }
}

/// `giraph embed --queue` (D7 drain, D8): the drain child of the watcher,
/// or a manual run. Exit 0 when the queue is empty or another drain runs.
fn drain(cwd: &Path) -> Result<(), String> {
    // An orphaned drain ends its own group (finding E3).
    crate::supervise::worker_init();
    let top = repo::toplevel(cwd)
        .map_err(|e| e.to_string())?
        .ok_or("embed --queue needs a worktree")?;
    let dir = state::dir(&top).map_err(|e| e.to_string())?;
    if cfg!(feature = "test-seams")
        && let Some(ms) = std::env::var("GIRAPH_EMBED_PAUSE_MS").ok().and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    if !queue::pending(&queue::EMBED, &dir) {
        return Ok(());
    }
    let repo = repo::marker::open(cwd)
        .map_err(|e| e.to_string())?
        .ok_or("no graph repository; run `giraph init`")?;
    let mut step = Drainer { repo: &repo, ctx: None };
    match queue::drain(&queue::EMBED, &dir, &mut step).map_err(|e| e.to_string())? {
        Drained::Busy => println!("another drain runs"),
        Drained::Done { done, skipped } if done + skipped > 0 => {
            println!("drained {done} commits, skipped {skipped}");
        }
        Drained::Done { .. } => {}
    }
    Ok(())
}

/// `giraph embed [--rev <rev>] [--model <name>] [--vectors <url>]
/// [--max-memory <size>] [--max-tokens <n>] [--precision <p>]` (task 4.1). The view is the accepted tag of
/// `<rev>` (default `HEAD`).
fn embed(cwd: &Path, args: &[String]) -> Result<(), String> {
    let (mut rev, mut model_flag, mut vectors, mut max_memory, mut max_tokens, mut precision) =
        ("HEAD".to_owned(), None, None, None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--rev" => rev = val()?,
            "--model" => model_flag = Some(val()?),
            "--vectors" => vectors = Some(val()?),
            "--max-memory" => max_memory = Some(val()?),
            "--max-tokens" => max_tokens = Some(val()?),
            "--precision" => precision = Some(val()?),
            _ => return Err(format!("unknown option {a}")),
        }
    }
    let repo = repo::marker::open(cwd)
        .map_err(|e| e.to_string())?
        .ok_or("no graph repository; run `giraph init`")?;
    let g = accepted_graph(&repo, &rev)?;
    let flags = model::Flags {
        model: model_flag.as_deref(),
        max_memory: max_memory.as_deref(),
        max_tokens: max_tokens.as_deref(),
        precision: precision.as_deref(),
    };
    let mut ctx = Ctx::open(&repo, vectors.as_deref(), flags).map_err(line_msg)?;
    match ctx.embed_commit(&repo, &g).map_err(line_msg)? {
        Done::Covered => println!("{g}: already covered"),
        Done::Embedded(n) => println!("{g}: embedded {n} nodes"),
    }
    Ok(())
}

fn line_msg(e: LineError) -> String {
    match e {
        LineError::Permanent(m) | LineError::Transient(m) => m,
    }
}

/// The accepted tag target of the source commit `rev` (D8 rule).
pub fn accepted_graph(repo: &GraphRepo, rev: &str) -> Result<String, String> {
    let sha = repo::resolve_commit(&repo.source, rev).map_err(|e| e.to_string())?;
    let tags = repo.tags().map_err(|e| e.to_string())?;
    sync::accepted_tag(repo, &tags, &sha).ok_or_else(|| format!("no graph for {rev}; run giraph backfill"))
}

/// The `giraph embed` command line.
pub fn main(cwd: &Path, args: &[String]) -> ExitCode {
    let res = if args == ["--queue"] {
        drain(cwd)
    } else {
        embed(cwd, args)
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("giraph embed: {e}");
            ExitCode::FAILURE
        }
    }
}
