//! `sqlite:` vector backend (add-embedding-store D3, D13), on `sqlx` with the
//! `sqlite-vec` extension. One file per graph repository; the keys are
//! content-addressed, so every worktree shares the rows. WAL mode lets the
//! drain children write while servers and `giraph search` read.
//!
//! `nearest` is an exact scan of one model: `vec_distance_cosine` in the
//! engine, ordered by distance, then key.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::sqlite::{Sqlite, SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use sqlx::{AssertSqlSafe, QueryBuilder, Row};

use super::{EmbKey, Error, KEY_BATCH, Result, VECTOR_SCHEMA, VectorStore, check_fp};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Registers `sqlite-vec` for every later connection of this process, once,
/// before the first connection (D13). `sqlite-vec` builds with SQLITE_CORE,
/// so it calls the bundled SQLite of `sqlx`.
fn register() {
    static ONCE: Once = Once::new();
    // SAFETY: `sqlite3_vec_init` is an SQLite extension entry point; SQLite
    // calls it with the arguments of an entry point for each connection.
    ONCE.call_once(|| unsafe {
        type Entry = unsafe extern "C" fn(
            *mut libsqlite3_sys::sqlite3,
            *mut *mut std::ffi::c_char,
            *const libsqlite3_sys::sqlite3_api_routines,
        ) -> std::ffi::c_int;
        libsqlite3_sys::sqlite3_auto_extension(Some(std::mem::transmute::<*const (), Entry>(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    });
}

fn data(e: impl std::fmt::Display) -> Error {
    Error::Data(e.to_string())
}

/// By primary result code (the low byte of the extended code): BUSY,
/// LOCKED, IOERR, FULL, CANTOPEN, PROTOCOL. These come from the host, not
/// from the data.
fn transient_code(c: i32) -> bool {
    matches!(c & 0xff, 5 | 6 | 10 | 13 | 14 | 15)
}

fn db(e: sqlx::Error) -> Error {
    match &e {
        sqlx::Error::Io(_)
        | sqlx::Error::Tls(_)
        | sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::WorkerCrashed => Error::Connection(e.to_string()),
        sqlx::Error::Database(d) if d.code().and_then(|c| c.parse().ok()).is_some_and(transient_code) => {
            Error::Connection(e.to_string())
        }
        _ => Error::Data(e.to_string()),
    }
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn key_of(b: &[u8]) -> Result<EmbKey> {
    b.try_into().map_err(|_| data("emb_key is not 16 bytes"))
}

pub struct SqliteVectors {
    pool: SqlitePool,
    /// Dimension count by `model_fp`, from `ensure_schema` (note I1).
    dims: Mutex<HashMap<String, u32>>,
}

impl SqliteVectors {
    /// Opens (creates) the database file `path`. Its parent directory must
    /// be, or become, a private directory of this user, and the file and its
    /// `-wal` and `-shm` files absent or regular files of this user (MCP D7,
    /// finding E12).
    pub async fn open(path: &Path) -> Result<SqliteVectors> {
        let parent = path
            .parent()
            .ok_or_else(|| data(format!("{}: no parent directory", path.display())))?;
        crate::state::private_dir(parent).map_err(data)?;
        crate::store::sqlite::check_files(path).map_err(data)?;
        register();
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(TIMEOUT);
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .acquire_timeout(TIMEOUT)
            .connect_with(opts)
            .await
            .map_err(|e| Error::Connection(e.to_string()))?;
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE TABLE IF NOT EXISTS emb_s{VECTOR_SCHEMA}_rev (
                graph_root TEXT NOT NULL, graph_rev TEXT NOT NULL, model_fp TEXT NOT NULL,
                done_at INTEGER NOT NULL, PRIMARY KEY (graph_root, graph_rev, model_fp)) WITHOUT ROWID"
        )))
        .execute(&pool)
        .await
        .map_err(db)?;
        Ok(SqliteVectors {
            pool,
            dims: Mutex::default(),
        })
    }

    /// `emb_s<V>_<D>` of `model_fp`, after a check of the fingerprint.
    fn table(&self, model_fp: &str) -> Result<(String, u32)> {
        check_fp(model_fp)?;
        let d = self
            .dims
            .lock()
            .map_err(data)?
            .get(model_fp)
            .copied()
            .ok_or_else(|| data(format!("ensure_schema was not called for {model_fp}")))?;
        Ok((format!("emb_s{VECTOR_SCHEMA}_{d}"), d))
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

impl VectorStore for SqliteVectors {
    async fn ensure_schema(&self, dims: u32, model_fp: &str) -> Result<()> {
        check_fp(model_fp)?;
        if dims == 0 {
            return Err(data("dimension count 0"));
        }
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE TABLE IF NOT EXISTS emb_s{VECTOR_SCHEMA}_{dims} (
                model_fp TEXT NOT NULL, emb_key BLOB NOT NULL, v BLOB NOT NULL,
                PRIMARY KEY (model_fp, emb_key)) WITHOUT ROWID"
        )))
        .execute(&self.pool)
        .await
        .map_err(db)?;
        self.dims.lock().map_err(data)?.insert(model_fp.to_owned(), dims);
        Ok(())
    }

    async fn absent_keys(&self, model_fp: &str, keys: &[EmbKey]) -> Result<Vec<EmbKey>> {
        let (t, _) = self.table(model_fp)?;
        let mut present = BTreeSet::new();
        for chunk in keys.chunks(KEY_BATCH) {
            let mut q = QueryBuilder::<Sqlite>::new(format!("SELECT emb_key FROM {t} WHERE model_fp = "));
            q.push_bind(model_fp).push(" AND emb_key IN (");
            let mut sep = q.separated(", ");
            for k in chunk {
                sep.push_bind(k.to_vec());
            }
            q.push(")");
            for r in q.build().fetch_all(&self.pool).await.map_err(db)? {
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
        let sql = format!("INSERT INTO {t} (model_fp, emb_key, v) VALUES (?, ?, ?) ON CONFLICT DO NOTHING");
        for chunk in rows.chunks(KEY_BATCH) {
            let mut tx = self.pool.begin().await.map_err(db)?;
            for (k, v) in chunk {
                sqlx::query(AssertSqlSafe(sql.as_str()))
                    .bind(model_fp)
                    .bind(k.to_vec())
                    .bind(blob(v))
                    .execute(&mut *tx)
                    .await
                    .map_err(db)?;
            }
            tx.commit().await.map_err(db)?;
        }
        Ok(())
    }

    async fn mark_rev(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<()> {
        check_fp(model_fp)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO emb_s{VECTOR_SCHEMA}_rev (graph_root, graph_rev, model_fp, done_at)
             VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING"
        )))
        .bind(graph_root)
        .bind(graph_rev)
        .bind(model_fp)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(db)
        .map(drop)
    }

    async fn rev_done(&self, graph_root: &str, graph_rev: &str, model_fp: &str) -> Result<bool> {
        check_fp(model_fp)?;
        let n: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*) FROM emb_s{VECTOR_SCHEMA}_rev WHERE graph_root = ? AND graph_rev = ? AND model_fp = ?"
        )))
        .bind(graph_root)
        .bind(graph_rev)
        .bind(model_fp)
        .fetch_one(&self.pool)
        .await
        .map_err(db)?;
        Ok(n > 0)
    }

    async fn nearest(&self, model_fp: &str, query: &[f32], limit: usize) -> Result<Vec<(EmbKey, f32)>> {
        let (t, d) = self.table(model_fp)?;
        if query.len() != d as usize {
            return Err(data(format!(
                "query of {} values for a model of {d} dimensions",
                query.len()
            )));
        }
        let rows = sqlx::query(AssertSqlSafe(format!(
            "SELECT emb_key, vec_distance_cosine(v, ?) AS d FROM {t} WHERE model_fp = ? ORDER BY d, emb_key LIMIT ?"
        )))
        .bind(blob(query))
        .bind(model_fp)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        rows.iter()
            .map(|r| {
                let k = key_of(r.try_get::<&[u8], _>(0).map_err(db)?)?;
                let dist: f64 = r.try_get(1).map_err(db)?;
                Ok((k, dist as f32))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_errors_are_transient() {
        // BUSY_SNAPSHOT, BUSY_TIMEOUT, LOCKED_SHAREDCACHE, IOERR_FSYNC, FULL.
        for c in [5, 517, 773, 262, 10, 1034, 13, 14] {
            assert!(super::transient_code(c), "{c}");
        }
        // CONSTRAINT_PRIMARYKEY, ERROR, MISMATCH.
        for c in [1555, 1, 20] {
            assert!(!super::transient_code(c), "{c}");
        }
    }
}
