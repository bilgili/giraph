//! `postgres://` vector backend (add-embedding-store D3, D11, D13), on `sqlx`
//! with pgvector 0.8 or later. The store for sharing: many machines write one
//! content-addressed table with no lock, because an existing key keeps its
//! row.
//!
//! Tables live in the schema `giraph`: `emb_s<V>_<D>` (`halfvec(D)`) with
//! one partial HNSW index per `model_fp`, and `emb_s<V>_rev`. Every query
//! puts `model_fp` into the SQL text as a checked literal, so the planner
//! matches the partial index (D13). Vectors cross as `halfvec` text
//! (design note I7).

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Duration;

use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{AssertSqlSafe, Postgres, Row, Transaction};

use super::{EmbKey, Error, KEY_BATCH, Result, VECTOR_SCHEMA, VectorStore, check_fp};
use crate::store::url::SecretUrl;

const TIMEOUT: Duration = Duration::from_secs(5);
/// The `pg_advisory_xact_lock` key of `ensure_schema` (D13, finding E13).
const SCHEMA_LOCK: i64 = 0x6767_656d_6200_0001;
/// `hnsw.ef_search` cap, and so the `nearest` cap (D11, finding E1).
const EF_MAX: usize = 1000;
/// pgvector indexes `halfvec` up to 4,000 dimensions.
const DIMS_MAX: u32 = 4000;

fn data(e: impl std::fmt::Display) -> Error {
    Error::Data(e.to_string())
}

/// SQLSTATE of a database error.
fn state(e: &sqlx::Error) -> Option<String> {
    match e {
        sqlx::Error::Database(d) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

/// Connection exceptions (08), insufficient resources (53), system and IO
/// errors (58), shutdown and restart (57P01-57P03), statement timeout or
/// cancel (57014), lock timeout (55P03), serialization failure and deadlock
/// (40001, 40P01).
fn transient_state(c: &str) -> bool {
    ["08", "53", "58"].iter().any(|p| c.starts_with(p))
        || matches!(c, "57P01" | "57P02" | "57P03" | "57014" | "55P03" | "40001" | "40P01")
}

fn db(e: sqlx::Error) -> Error {
    let transient = match &e {
        sqlx::Error::Io(_)
        | sqlx::Error::Tls(_)
        | sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::WorkerCrashed => true,
        _ => state(&e).is_some_and(|c| transient_state(&c)),
    };
    if transient {
        Error::Connection(e.to_string())
    } else {
        Error::Data(e.to_string())
    }
}

/// `[x,y,…]`, the text form of `halfvec`.
fn text(v: &[f32]) -> String {
    let mut s = String::with_capacity(v.len() * 8 + 2);
    s.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{x}");
    }
    s.push(']');
    s
}

fn key_of(b: &[u8]) -> Result<EmbKey> {
    b.try_into().map_err(|_| data("emb_key is not 16 bytes"))
}

pub struct PgVectors {
    pool: PgPool,
    /// Dimension count by `model_fp`, from `ensure_schema` (note I1).
    dims: Mutex<HashMap<String, u32>>,
}

impl PgVectors {
    /// Connects to `url`. The password comes from the URL, `PGPASSWORD`, or
    /// `~/.pgpass` (D12). No statement runs before `ensure_schema`.
    pub async fn open(url: &SecretUrl) -> Result<PgVectors> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(TIMEOUT)
            .connect(url.expose())
            .await
            .map_err(|e| match db(e) {
                Error::Connection(m) => Error::Connection(format!("{url}: {m}")),
                Error::Data(m) => Error::Data(format!("{url}: {m}")),
            })?;
        Ok(PgVectors {
            pool,
            dims: Mutex::default(),
        })
    }

    /// `giraph.emb_s<V>_<D>` of `model_fp`, after a check of the fingerprint.
    fn table(&self, model_fp: &str) -> Result<(String, u32)> {
        check_fp(model_fp)?;
        let d = self
            .dims
            .lock()
            .map_err(data)?
            .get(model_fp)
            .copied()
            .ok_or_else(|| data(format!("ensure_schema was not called for {model_fp}")))?;
        Ok((format!("giraph.emb_s{VECTOR_SCHEMA}_{d}"), d))
    }

    async fn schema_once(&self, dims: u32, model_fp: &str) -> std::result::Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(SCHEMA_LOCK)
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql("CREATE EXTENSION IF NOT EXISTS vector")
            .execute(&mut *tx)
            .await?;
        let t = format!("emb_s{VECTOR_SCHEMA}_{dims}");
        let idx = format!("{t}_{}", &model_fp[..16]);
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE SCHEMA IF NOT EXISTS giraph;
             CREATE TABLE IF NOT EXISTS giraph.emb_s{VECTOR_SCHEMA}_rev (
                graph_root text NOT NULL, graph_rev text NOT NULL, model_fp text NOT NULL,
                done_at timestamptz NOT NULL, PRIMARY KEY (graph_root, graph_rev, model_fp));
             CREATE TABLE IF NOT EXISTS giraph.{t} (
                model_fp text NOT NULL, emb_key bytea NOT NULL, v halfvec({dims}) NOT NULL,
                PRIMARY KEY (model_fp, emb_key));
             CREATE INDEX IF NOT EXISTS {idx} ON giraph.{t}
                USING hnsw (v halfvec_cosine_ops) WHERE model_fp = '{model_fp}';"
        )))
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }

    async fn nearest_tx(&self, limit: usize) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.pool.begin().await.map_err(db)?;
        // `SET LOCAL` takes no bind parameter; `limit` is a number.
        sqlx::raw_sql(AssertSqlSafe(format!(
            "SET LOCAL hnsw.ef_search = {limit}; SET LOCAL hnsw.iterative_scan = relaxed_order"
        )))
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        Ok(tx)
    }

    fn nearest_sql(t: &str, d: u32, model_fp: &str) -> String {
        format!(
            "SELECT emb_key, (v <=> $1::halfvec({d}))::float8 AS d FROM {t}
             WHERE model_fp = '{model_fp}' ORDER BY v <=> $1::halfvec({d}) LIMIT $2"
        )
    }

    /// The plan of the `nearest` query (task 3.5).
    #[cfg(feature = "test-seams")]
    pub async fn explain_nearest(&self, model_fp: &str, query: &[f32], limit: usize) -> Result<String> {
        let (t, d) = self.table(model_fp)?;
        let limit = limit.clamp(1, EF_MAX);
        let mut tx = self.nearest_tx(limit).await?;
        let rows = sqlx::query(AssertSqlSafe(format!("EXPLAIN {}", Self::nearest_sql(&t, d, model_fp))))
            .bind(text(query))
            .bind(limit as i64)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
        rows.iter()
            .map(|r| r.try_get::<String, _>(0).map_err(db))
            .collect::<Result<Vec<_>>>()
            .map(|l| l.join("\n"))
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

impl VectorStore for PgVectors {
    async fn ensure_schema(&self, dims: u32, model_fp: &str) -> Result<()> {
        check_fp(model_fp)?;
        if dims == 0 || dims > DIMS_MAX {
            return Err(data(format!("dimension count {dims} (1 to {DIMS_MAX})")));
        }
        // Another session without the lock can still race a `CREATE … IF NOT
        // EXISTS` (42P07, 23505). The transaction then rolls back; the next
        // try sees the objects (D13, finding E13).
        let mut tries = 0;
        loop {
            match self.schema_once(dims, model_fp).await {
                Ok(()) => break,
                Err(e) if tries < 2 && matches!(state(&e).as_deref(), Some("42P07" | "23505")) => tries += 1,
                Err(e) if state(&e).as_deref() == Some("42501") => {
                    return Err(Error::Data(format!(
                        "{e}; a database administrator must run: CREATE EXTENSION IF NOT EXISTS vector; \
                         and grant CREATE on the database"
                    )));
                }
                Err(e) => return Err(db(e)),
            }
        }
        self.dims.lock().map_err(data)?.insert(model_fp.to_owned(), dims);
        Ok(())
    }

    async fn absent_keys(&self, model_fp: &str, keys: &[EmbKey]) -> Result<Vec<EmbKey>> {
        let (t, _) = self.table(model_fp)?;
        let sql = format!("SELECT emb_key FROM {t} WHERE model_fp = '{model_fp}' AND emb_key = ANY($1)");
        let mut present = BTreeSet::new();
        for chunk in keys.chunks(KEY_BATCH) {
            let ks: Vec<Vec<u8>> = chunk.iter().map(|k| k.to_vec()).collect();
            for r in sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(ks)
                .fetch_all(&self.pool)
                .await
                .map_err(db)?
            {
                present.insert(key_of(r.try_get::<&[u8], _>(0).map_err(db)?)?);
            }
        }
        let mut seen = BTreeSet::new();
        Ok(keys
            .iter()
            .filter(|k| !present.contains(*k) && seen.insert(**k))
            .copied()
            .collect())
    }

    async fn insert(&self, model_fp: &str, rows: &[(EmbKey, Vec<f32>)]) -> Result<()> {
        let (t, d) = self.table(model_fp)?;
        if let Some((_, v)) = rows.iter().find(|(_, v)| v.len() != d as usize) {
            return Err(data(format!(
                "vector of {} values for a model of {d} dimensions",
                v.len()
            )));
        }
        let sql = format!(
            "INSERT INTO {t} (model_fp, emb_key, v)
             SELECT '{model_fp}', k, v::halfvec({d}) FROM unnest($1::bytea[], $2::text[]) AS r(k, v)
             ON CONFLICT DO NOTHING"
        );
        for chunk in rows.chunks(KEY_BATCH) {
            let (ks, vs): (Vec<Vec<u8>>, Vec<String>) = chunk.iter().map(|(k, v)| (k.to_vec(), text(v))).unzip();
            // One statement per chunk, so each chunk commits on its own.
            sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(ks)
                .bind(vs)
                .execute(&self.pool)
                .await
                .map_err(db)?;
        }
        Ok(())
    }

    async fn mark_rev(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<()> {
        check_fp(model_fp)?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO giraph.emb_s{VECTOR_SCHEMA}_rev (graph_root, graph_rev, model_fp, done_at)
             VALUES ($1, $2, '{model_fp}', now()) ON CONFLICT DO NOTHING"
        )))
        .bind(graph_root)
        .bind(graph_rev)
        .execute(&self.pool)
        .await
        .map_err(db)
        .map(drop)
    }

    async fn rev_done(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<bool> {
        check_fp(model_fp)?;
        sqlx::query_scalar::<_, bool>(AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM giraph.emb_s{VECTOR_SCHEMA}_rev
             WHERE graph_root = $1 AND graph_rev = $2 AND model_fp = '{model_fp}')"
        )))
        .bind(graph_root)
        .bind(graph_rev)
        .fetch_one(&self.pool)
        .await
        .map_err(db)
    }

    async fn nearest(&self, model_fp: &str, query: &[f32], limit: usize) -> Result<Vec<(EmbKey, f32)>> {
        let (t, d) = self.table(model_fp)?;
        if query.len() != d as usize {
            return Err(data(format!(
                "query of {} values for a model of {d} dimensions",
                query.len()
            )));
        }
        // ponytail: a limit above EF_MAX is cut; the caller then reports
        // `exhausted` (D11).
        let limit = limit.min(EF_MAX);
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut tx = self.nearest_tx(limit).await?;
        let rows = sqlx::query(AssertSqlSafe(Self::nearest_sql(&t, d, model_fp)))
            .bind(text(query))
            .bind(limit as i64)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)?;
        let mut out = rows
            .iter()
            .map(|r| {
                let k = key_of(r.try_get::<&[u8], _>(0).map_err(db)?)?;
                let dist: f64 = r.try_get(1).map_err(db)?;
                Ok((k, dist as f32))
            })
            .collect::<Result<Vec<_>>>()?;
        // `relaxed_order` can return rows slightly out of order.
        out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_errors_are_transient() {
        for c in ["08006", "53300", "53100", "58030", "57P01", "57014", "55P03", "40P01"] {
            assert!(super::transient_state(c), "{c}");
        }
        // Unique violation, undefined table, invalid text, permission.
        for c in ["23505", "42P01", "22P02", "42501"] {
            assert!(!super::transient_state(c), "{c}");
        }
    }
}
