//! Vector store (add-embedding-store D3, D5, D13; the seam of MCP D10, as
//! design note I1 defines it). A content-addressed cache of embeddings:
//! insert-only, keyed by `(model_fp, emb_key)`, plus one coverage row per
//! `(graph_root, graph_rev, model_fp)`. No process updates or deletes a row.
//!
//! Backends own every SQL statement, one file per backend. Callers call
//! [`VectorStore::ensure_schema`] first: the other methods take only the
//! fingerprint, and the backend keeps its dimension count.

use std::fmt;
use std::future::Future;

use crate::graph::model::Hash16;

#[cfg(feature = "test-seams")]
pub mod conformance;
#[cfg(feature = "vector-postgres")]
pub mod postgres;
#[cfg(feature = "embed")]
pub mod sqlite;

pub type EmbKey = Hash16;

/// Version of the vector tables, `V` in `emb_s<V>_<D>` (D13).
pub const VECTOR_SCHEMA: u32 = 1;
/// Keys per `absent_keys` query (task 3.3) and rows per `insert` commit
/// (spec "Content-addressed write"). The backends enforce both.
pub const KEY_BATCH: usize = 1000;

/// The two kinds that the drain classifies (D7 step 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Connect, IO, timeout, pool acquire: transient.
    Connection(String),
    /// Any other error: permanent for the line.
    Data(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Connection(m) => write!(f, "vector store connection: {m}"),
            Error::Data(m) => write!(f, "vector store: {m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// `model_fp` is 64 lowercase hex characters (D9). A backend that puts it
/// into SQL text checks it first (D13).
pub fn check_fp(model_fp: &str) -> Result<()> {
    let ok = model_fp.len() == 64
        && model_fp
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    ok.then_some(())
        .ok_or_else(|| Error::Data(format!("not a model fingerprint: {model_fp:?}")))
}

pub trait VectorStore: Send + Sync {
    fn ensure_schema(&self, dims: u32, model_fp: &str) -> impl Future<Output = Result<()>> + Send;
    /// The keys of `keys` with no row under `model_fp`, in input order, each once.
    fn absent_keys(&self, model_fp: &str, keys: &[EmbKey]) -> impl Future<Output = Result<Vec<EmbKey>>> + Send;
    /// Commits `rows` in groups of at most [`KEY_BATCH`], each on its own.
    /// An existing key keeps its row.
    fn insert(&self, model_fp: &str, rows: &[(EmbKey, Vec<f32>)]) -> impl Future<Output = Result<()>> + Send;
    fn mark_rev(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> impl Future<Output = Result<()>> + Send;
    fn rev_done(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Up to `limit` keys by cosine distance, then key.
    fn nearest(
        &self,
        model_fp: &str,
        query: &[f32],
        limit: usize,
    ) -> impl Future<Output = Result<Vec<(EmbKey, f32)>>> + Send;
}

/// The closed set of vector backends: static dispatch over an enum, like
/// `store::any::AnyStore`, because [`VectorStore`] is not object safe.
#[cfg(feature = "embed")]
pub enum AnyVectors {
    Sqlite(sqlite::SqliteVectors),
    #[cfg(feature = "vector-postgres")]
    Postgres(postgres::PgVectors),
}

#[cfg(feature = "embed")]
macro_rules! each {
    ($self:ident, $s:ident => $body:expr) => {
        match $self {
            AnyVectors::Sqlite($s) => $body,
            #[cfg(feature = "vector-postgres")]
            AnyVectors::Postgres($s) => $body,
        }
    };
}

#[cfg(feature = "embed")]
impl AnyVectors {
    pub async fn close(&self) {
        each!(self, s => s.close().await)
    }
}

#[cfg(feature = "embed")]
impl VectorStore for AnyVectors {
    async fn ensure_schema(&self, dims: u32, model_fp: &str) -> Result<()> {
        each!(self, s => s.ensure_schema(dims, model_fp).await)
    }
    async fn absent_keys(&self, model_fp: &str, keys: &[EmbKey]) -> Result<Vec<EmbKey>> {
        each!(self, s => s.absent_keys(model_fp, keys).await)
    }
    async fn insert(&self, model_fp: &str, rows: &[(EmbKey, Vec<f32>)]) -> Result<()> {
        each!(self, s => s.insert(model_fp, rows).await)
    }
    async fn mark_rev(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<()> {
        each!(self, s => s.mark_rev(graph_root, graph_rev, model_fp).await)
    }
    async fn rev_done(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<bool> {
        each!(self, s => s.rev_done(graph_root, graph_rev, model_fp).await)
    }
    async fn nearest(&self, model_fp: &str, query: &[f32], limit: usize) -> Result<Vec<(EmbKey, f32)>> {
        each!(self, s => s.nearest(model_fp, query, limit).await)
    }
}
