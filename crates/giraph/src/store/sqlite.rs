//! `sqlite:` backend (add-mcp-query-server D7, D9), on `sqlx`.
//!
//! One file per slot, `<dir>/<worktree>.sqlite`, so a long reset of one
//! worktree never makes another wait for the database lock (N10). Each file
//! has a writer pool of size 1, whose transactions start with
//! `BEGIN IMMEDIATE` through `begin_with` (tracked, so a dropped transaction
//! rolls back), and a read-only reader pool (N7). The file is the slot, so
//! the tables carry no namespace or worktree column.
//!
//! Order rule (D1): `ORDER BY` uses columns whose byte order is the model
//! order: `id`/`from_id` are 16-byte blobs, `kind` is the wire name, and a
//! target is `to_val` (id hex or name) then `to_is_name` (node first).
//! Matching is byte-exact: `=` and `instr`, never `LIKE` (N8).

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gg_extract::Kind;
use sqlx::sqlite::{Sqlite, SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteRow};
use sqlx::{QueryBuilder, Row, Transaction};

use super::url::ConnectOptions;
use super::{CORRUPT, IndexStore, ReadTxn, SCHEMA, SlotKey, SlotRev, WriteTxn};
use crate::graph::model::{Dep, Edge, EdgeKind, Hash16, Node, NodeId, Records, Target};
use crate::platform::{self, FileId};
use crate::read::{Counts, Dir, Error, Field, GraphRead, LastName, Match, NodeQuery, Result, last_segment};

/// Table names carry the schema version (D6); `SCHEMA` is 2. Version 2 adds
/// `lang`, the [`Node::lang`] of the row (query-answer-economy D7).
const DDL: &str = "
CREATE TABLE IF NOT EXISTS gg_s2_slot (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    graph_rev TEXT, fingerprint BLOB, last_used INTEGER NOT NULL, lang_table BLOB);
CREATE TABLE IF NOT EXISTS gg_s2_node (
    id BLOB PRIMARY KEY, kind TEXT NOT NULL, file TEXT NOT NULL, part TEXT NOT NULL,
    qn TEXT NOT NULL, sig TEXT NOT NULL, name TEXT NOT NULL, label TEXT NOT NULL,
    span_start INTEGER NOT NULL, span_end INTEGER NOT NULL, body_hash BLOB NOT NULL,
    exported INTEGER NOT NULL, lang TEXT NOT NULL) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS gg_s2_node_qn ON gg_s2_node (qn);
CREATE INDEX IF NOT EXISTS gg_s2_node_name ON gg_s2_node (name);
CREATE INDEX IF NOT EXISTS gg_s2_node_part ON gg_s2_node (part);
CREATE TABLE IF NOT EXISTS gg_s2_edge (
    kind TEXT NOT NULL, from_id BLOB NOT NULL, to_val TEXT NOT NULL,
    to_is_name INTEGER NOT NULL, to_last TEXT,
    PRIMARY KEY (kind, from_id, to_val, to_is_name)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS gg_s2_edge_from ON gg_s2_edge (from_id, kind);
CREATE INDEX IF NOT EXISTS gg_s2_edge_to ON gg_s2_edge (to_val, to_is_name, kind);
CREATE INDEX IF NOT EXISTS gg_s2_edge_last ON gg_s2_edge (to_last, kind);
CREATE TABLE IF NOT EXISTS gg_s2_dep (
    file TEXT NOT NULL, path TEXT NOT NULL, PRIMARY KEY (file, path)) WITHOUT ROWID;
";
const _: () = assert!(SCHEMA == 2, "rename the gg_s2_ tables and the schema check");
const EDGE_ORDER: &str = " ORDER BY kind, from_id, to_val, to_is_name";
/// Keys per `IN` list; far below the SQLite parameter limit.
const CHUNK: usize = 400;

fn db(e: sqlx::Error) -> Error {
    match &e {
        sqlx::Error::PoolTimedOut => Error::Busy(e.to_string()),
        // SQLITE_BUSY, SQLITE_LOCKED, SQLITE_BUSY_SNAPSHOT.
        sqlx::Error::Database(d) if matches!(d.code().as_deref(), Some("5" | "6" | "517")) => {
            Error::Busy(e.to_string())
        }
        // SQLITE_CORRUPT, SQLITE_NOTADB at any query (codex finding 5).
        _ if is_corrupt(&e) => Error::Backend(format!("{CORRUPT}{e}")),
        _ => Error::Backend(e.to_string()),
    }
}

/// SQLITE_CORRUPT or SQLITE_NOTADB: the file is rebuilt (N10).
fn is_corrupt(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if matches!(d.code().as_deref(), Some("11" | "26")))
}

fn id16(b: &[u8], what: &str) -> Result<[u8; 16]> {
    b.try_into()
        .map_err(|_| Error::Backend(format!("{what} is not 16 bytes")))
}

fn node_of(r: &SqliteRow) -> Result<Node> {
    let g = |c: &str| r.try_get::<String, _>(c).map_err(db);
    let kind = g("kind")?;
    Ok(Node {
        id: NodeId(id16(&r.try_get::<Vec<u8>, _>("id").map_err(db)?, "node id")?),
        kind: Kind::parse(&kind).ok_or_else(|| Error::Backend(format!("unknown node kind {kind}")))?,
        file: g("file")?,
        qn: g("qn")?,
        sig: g("sig")?,
        name: g("name")?,
        label: g("label")?,
        span: [
            r.try_get::<i64, _>("span_start").map_err(db)? as u32,
            r.try_get::<i64, _>("span_end").map_err(db)? as u32,
        ],
        body_hash: id16(&r.try_get::<Vec<u8>, _>("body_hash").map_err(db)?, "body hash")?,
        exported: r.try_get::<bool, _>("exported").map_err(db)?,
    })
}

fn edge_of(r: &SqliteRow) -> Result<Edge> {
    let kind: String = r.try_get("kind").map_err(db)?;
    let val: String = r.try_get("to_val").map_err(db)?;
    let to = if r.try_get::<bool, _>("to_is_name").map_err(db)? {
        Target::Name(val)
    } else {
        Target::Node(NodeId::parse(&val).ok_or_else(|| Error::Backend(format!("bad target id {val}")))?)
    };
    Ok(Edge {
        kind: EdgeKind::parse(&kind).ok_or_else(|| Error::Backend(format!("unknown edge kind {kind}")))?,
        from: NodeId(id16(&r.try_get::<Vec<u8>, _>("from_id").map_err(db)?, "edge from")?),
        to,
    })
}

fn dep_of(r: &SqliteRow) -> Result<Dep> {
    Ok(Dep {
        file: r.try_get("file").map_err(db)?,
        path: r.try_get("path").map_err(db)?,
    })
}

/// `(to_val, to_is_name)` of a target.
fn target_cols(t: &Target) -> (String, bool) {
    match t {
        Target::Node(id) => (id.to_string(), false),
        Target::Name(n) => (n.clone(), true),
    }
}

fn push_kinds(q: &mut QueryBuilder<Sqlite>, kinds: &[EdgeKind]) {
    if !kinds.is_empty() {
        q.push(" AND kind IN (");
        let mut s = q.separated(", ");
        for k in kinds {
            s.push_bind(k.as_str());
        }
        q.push(")");
    }
}

fn push_limit(q: &mut QueryBuilder<Sqlite>, limit: Option<usize>) {
    if let Some(n) = limit {
        q.push(" LIMIT ").push_bind(n as i64);
    }
}

/// The digest of the row table that [`Node::lang`] reads (query-answer-economy
/// D7): the name and the extensions of each linked plugin, sorted by name,
/// then the routing probe, which the path rules of `Registry::for_path`
/// (`.env.*`, Dockerfile variants, known and compound extensions) change.
/// The plugin versions, the resolvers, and the grammar versions of the
/// engine fingerprint do not change a language, so they stay out.
pub fn lang_table() -> Hash16 {
    lang_table_with(&gg_extract::plugin::routing_probe())
}

/// [`lang_table`] with a given routing probe (a test seam for a binary with
/// other path rules).
pub fn lang_table_with(routing: &[String]) -> Hash16 {
    let mut h = blake3::Hasher::new();
    for p in gg_extract::registry().plugins() {
        let mut exts = p.extensions().to_vec();
        exts.sort_unstable();
        for s in std::iter::once(p.name()).chain(exts).chain(["\n"]) {
            h.update(&(s.len() as u64).to_le_bytes());
            h.update(s.as_bytes());
        }
    }
    for l in routing {
        h.update(&(l.len() as u64).to_le_bytes());
        h.update(l.as_bytes());
    }
    let mut out = [0; 16];
    out.copy_from_slice(&h.finalize().as_bytes()[..16]);
    out
}

/// The `WHERE` of `NodeQuery::matches`, shared by `find_nodes` and
/// `count_nodes`.
fn push_node_where(q: &mut QueryBuilder<Sqlite>, nq: &NodeQuery) {
    let one = |q: &mut QueryBuilder<Sqlite>, col: &str| {
        match nq.mode {
            Match::Exact => q.push(col).push(" = ").push_bind(nq.text.clone()),
            // An empty text is a prefix and a substring of every value, as
            // in Rust; do not rely on what `instr` gives for it.
            Match::Prefix | Match::Substring | Match::Suffix if nq.text.is_empty() => q.push("1"),
            // Bytes, not characters: `substr` and `length` of a BLOB count bytes.
            Match::Suffix => q
                .push(format!("substr(CAST({col} AS BLOB), -length(CAST("))
                .push_bind(nq.text.clone())
                .push(" AS BLOB))) = CAST(")
                .push_bind(nq.text.clone())
                .push(" AS BLOB)"),
            Match::Prefix => q
                .push(format!("instr({col}, "))
                .push_bind(nq.text.clone())
                .push(") = 1"),
            Match::Substring => q
                .push(format!("instr({col}, "))
                .push_bind(nq.text.clone())
                .push(") > 0"),
        };
    };
    // `NodeQuery::matches`: `Any` is `qn` or `name`, `qn` alone for a substring.
    match (nq.field, nq.mode) {
        (Field::Qn, _) | (Field::Any, Match::Substring) => one(q, "qn"),
        (Field::Name, _) => one(q, "name"),
        (Field::Any, _) => {
            q.push("(");
            one(q, "qn");
            q.push(" OR ");
            one(q, "name");
            q.push(")");
        }
    }
    if !nq.kinds.is_empty() {
        q.push(" AND kind IN (");
        let mut s = q.separated(", ");
        for k in &nq.kinds {
            s.push_bind(k.as_str());
        }
        q.push(")");
    }
    if let Some(p) = nq.file_prefix.as_ref().filter(|p| !p.is_empty()) {
        q.push(" AND instr(file, ").push_bind(p.clone()).push(") = 1");
    }
    if !nq.exclude_langs.is_empty() {
        q.push(" AND (kind IN (")
            .push_bind(Kind::File.as_str())
            .push(", ")
            .push_bind(Kind::Folder.as_str())
            .push(") OR lang NOT IN (");
        let mut s = q.separated(", ");
        for l in &nq.exclude_langs {
            s.push_bind(l.clone());
        }
        q.push("))");
    }
}

/// Sorts merged chunk results in the model order, then cuts: the top `n`
/// of a union is the top `n` of the per-chunk top `n`s.
fn merge<T: Ord>(mut v: Vec<T>, limit: Option<usize>) -> Vec<T> {
    v.sort();
    v.dedup();
    v.truncate(limit.unwrap_or(usize::MAX));
    v
}

/// One transaction of one slot file, read or write. A read transaction runs
/// on the read-only pool, so its writes fail.
pub struct SqliteTxn {
    tx: Transaction<'static, Sqlite>,
    rev: Option<SlotRev>,
    /// The [`lang_table`] of this binary, which `set_rev` records.
    lang_table: Hash16,
}

impl SqliteTxn {
    /// A slot that a binary with another row table wrote has no revision
    /// (query-answer-economy D7): its `lang` column holds the languages of
    /// that table, so the server builds the slot again.
    async fn begin(tx: Transaction<'static, Sqlite>, lang_table: Hash16) -> Result<SqliteTxn> {
        let mut t = SqliteTxn {
            tx,
            rev: None,
            lang_table,
        };
        // The first read starts the WAL snapshot (N7).
        let row = sqlx::query("SELECT graph_rev, fingerprint, lang_table FROM gg_s2_slot WHERE one = 1")
            .fetch_optional(&mut *t.tx)
            .await
            .map_err(db)?;
        if let Some(r) = row {
            let rev: Option<String> = r.try_get("graph_rev").map_err(db)?;
            let table: Option<Vec<u8>> = r.try_get("lang_table").map_err(db)?;
            if let Some(graph_rev) = rev.filter(|_| table.as_deref() == Some(&lang_table[..])) {
                let fp: Vec<u8> = r.try_get("fingerprint").map_err(db)?;
                t.rev = Some(SlotRev {
                    graph_rev,
                    fingerprint: id16(&fp, "fingerprint")?,
                    schema: SCHEMA,
                });
            }
        }
        Ok(t)
    }

    async fn rows(&mut self, mut q: QueryBuilder<Sqlite>) -> Result<Vec<SqliteRow>> {
        q.build().fetch_all(&mut *self.tx).await.map_err(db)
    }

    async fn edges_where(
        &mut self,
        head: &str,
        vals: Vec<(String, bool)>,
        kinds: &[EdgeKind],
        limit: Option<usize>,
        bind_flag: bool,
        langs: Option<&[String]>,
    ) -> Result<Vec<Edge>> {
        let mut out = Vec::new();
        for chunk in vals.chunks(CHUNK) {
            let mut q = QueryBuilder::new(head);
            q.push(" IN (");
            let mut s = q.separated(", ");
            for (v, _) in chunk {
                s.push_bind(v.clone());
            }
            q.push(")");
            if bind_flag {
                q.push(" AND to_is_name = ").push_bind(chunk[0].1);
            }
            // The language of the source node, by its primary key.
            if let Some(ls) = langs {
                q.push(" AND EXISTS (SELECT 1 FROM gg_s2_node n WHERE n.id = from_id AND n.lang IN (");
                let mut s = q.separated(", ");
                for l in ls {
                    s.push_bind(l.clone());
                }
                q.push("))");
            }
            push_kinds(&mut q, kinds);
            q.push(EDGE_ORDER);
            push_limit(&mut q, limit);
            for r in self.rows(q).await? {
                out.push(edge_of(&r)?);
            }
        }
        Ok(merge(out, limit))
    }
}

impl GraphRead for SqliteTxn {
    async fn nodes(&mut self, ids: &[NodeId]) -> Result<Vec<Node>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(CHUNK) {
            let mut q = QueryBuilder::new("SELECT * FROM gg_s2_node WHERE id IN (");
            let mut s = q.separated(", ");
            for id in chunk {
                s.push_bind(id.0.to_vec());
            }
            q.push(")");
            for r in self.rows(q).await? {
                out.push(node_of(&r)?);
            }
        }
        out.sort_by_key(|n| n.id);
        out.dedup_by_key(|n| n.id);
        Ok(out)
    }

    async fn find_nodes(&mut self, nq: &NodeQuery) -> Result<Vec<Node>> {
        let mut q = QueryBuilder::new("SELECT * FROM gg_s2_node WHERE ");
        push_node_where(&mut q, nq);
        // `NodeQuery::order_key`: the rank of the name, then qn, then id.
        // `instr` of an empty text is not relied on (see `push_node_where`).
        if nq.text.is_empty() {
            q.push(" ORDER BY (name <> ''), qn, id LIMIT ");
        } else {
            q.push(" ORDER BY CASE WHEN name = ")
                .push_bind(nq.text.clone())
                .push(" THEN 0 WHEN instr(name, ")
                .push_bind(nq.text.clone())
                .push(") = 1 THEN 1 ELSE 2 END, qn, id LIMIT ");
        }
        q.push_bind(nq.limit as i64);
        self.rows(q).await?.iter().map(node_of).collect()
    }

    async fn count_nodes(&mut self, nq: &NodeQuery) -> Result<u64> {
        let mut q = QueryBuilder::new("SELECT count(*) AS n FROM (SELECT 1 FROM gg_s2_node WHERE ");
        push_node_where(&mut q, nq);
        q.push(" LIMIT ").push_bind(nq.limit as i64).push(")");
        let rows = self.rows(q).await?;
        let n: i64 = rows[0].try_get("n").map_err(db)?;
        Ok(n as u64)
    }

    async fn nodes_in_files(&mut self, files: &[String]) -> Result<Vec<Node>> {
        let mut out = Vec::new();
        for chunk in files.chunks(CHUNK) {
            let mut q = QueryBuilder::new("SELECT * FROM gg_s2_node WHERE part IN (");
            let mut s = q.separated(", ");
            for f in chunk {
                s.push_bind(f.clone());
            }
            q.push(")");
            for r in self.rows(q).await? {
                out.push(node_of(&r)?);
            }
        }
        out.sort_by_key(|n| n.id);
        out.dedup_by_key(|n| n.id);
        Ok(out)
    }

    async fn edges_from(&mut self, from: &[NodeId], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
        let mut out = Vec::new();
        for chunk in from.chunks(CHUNK) {
            let mut q = QueryBuilder::new("SELECT * FROM gg_s2_edge WHERE from_id IN (");
            let mut s = q.separated(", ");
            for id in chunk {
                s.push_bind(id.0.to_vec());
            }
            q.push(")");
            push_kinds(&mut q, kinds);
            q.push(EDGE_ORDER);
            push_limit(&mut q, limit);
            for r in self.rows(q).await? {
                out.push(edge_of(&r)?);
            }
        }
        Ok(merge(out, limit))
    }

    async fn edges_to(&mut self, to: &[Target], kinds: &[EdgeKind], limit: Option<usize>) -> Result<Vec<Edge>> {
        let (names, ids): (Vec<_>, Vec<_>) = to.iter().map(target_cols).partition(|(_, is_name)| *is_name);
        let mut out = Vec::new();
        for vals in [ids, names].into_iter().filter(|v| !v.is_empty()) {
            out.extend(
                self.edges_where("SELECT * FROM gg_s2_edge WHERE to_val", vals, kinds, limit, true, None)
                    .await?,
            );
        }
        Ok(merge(out, limit))
    }

    /// One query (per chunk) for each distinct language set; the union is
    /// cut in the model order like the chunks.
    async fn edges_to_last(
        &mut self,
        names: &[LastName],
        kinds: &[EdgeKind],
        limit: Option<usize>,
    ) -> Result<Vec<Edge>> {
        let mut groups: BTreeMap<Option<Vec<String>>, Vec<(String, bool)>> = BTreeMap::new();
        for (name, langs) in names {
            let langs = langs.clone().map(|mut ls| {
                ls.sort();
                ls.dedup();
                ls
            });
            groups.entry(langs).or_default().push((name.clone(), true));
        }
        let mut out = Vec::new();
        for (langs, vals) in groups {
            if langs.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            out.extend(
                self.edges_where(
                    "SELECT * FROM gg_s2_edge WHERE to_last",
                    vals,
                    kinds,
                    limit,
                    false,
                    langs.as_deref(),
                )
                .await?,
            );
        }
        Ok(merge(out, limit))
    }

    async fn count_edges(
        &mut self,
        ids: &[NodeId],
        dir: Dir,
        kinds: &[EdgeKind],
    ) -> Result<Vec<(NodeId, EdgeKind, u64)>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(CHUNK) {
            let mut q = match dir {
                Dir::Out => {
                    QueryBuilder::new("SELECT from_id AS k, kind, count(*) AS n FROM gg_s2_edge WHERE from_id IN (")
                }
                Dir::In => QueryBuilder::new(
                    "SELECT to_val AS k, kind, count(*) AS n FROM gg_s2_edge WHERE to_is_name = 0 AND to_val IN (",
                ),
            };
            let mut s = q.separated(", ");
            for id in chunk {
                match dir {
                    Dir::Out => s.push_bind(id.0.to_vec()),
                    Dir::In => s.push_bind(id.to_string()),
                };
            }
            q.push(")");
            push_kinds(&mut q, kinds);
            q.push(" GROUP BY k, kind");
            for r in self.rows(q).await? {
                let id = match dir {
                    Dir::Out => NodeId(id16(&r.try_get::<Vec<u8>, _>("k").map_err(db)?, "edge from")?),
                    Dir::In => {
                        let v: String = r.try_get("k").map_err(db)?;
                        NodeId::parse(&v).ok_or_else(|| Error::Backend(format!("bad target id {v}")))?
                    }
                };
                let kind: String = r.try_get("kind").map_err(db)?;
                let kind = EdgeKind::parse(&kind).ok_or_else(|| Error::Backend(format!("unknown edge kind {kind}")))?;
                out.push((id, kind, r.try_get::<i64, _>("n").map_err(db)? as u64));
            }
        }
        Ok(merge(out, None))
    }

    async fn deps_of(&mut self, files: &[String]) -> Result<Vec<Dep>> {
        let mut out = Vec::new();
        for chunk in files.chunks(CHUNK) {
            let mut q = QueryBuilder::new("SELECT * FROM gg_s2_dep WHERE file IN (");
            let mut s = q.separated(", ");
            for f in chunk {
                s.push_bind(f.clone());
            }
            q.push(")");
            for r in self.rows(q).await? {
                out.push(dep_of(&r)?);
            }
        }
        Ok(merge(out, None))
    }

    async fn has_edges(&mut self, keys: &[Edge]) -> Result<Vec<Edge>> {
        let mut out = Vec::new();
        for chunk in keys.chunks(CHUNK / 4) {
            let mut q =
                QueryBuilder::new("SELECT * FROM gg_s2_edge WHERE (kind, from_id, to_val, to_is_name) IN (VALUES ");
            let mut first = true;
            for e in chunk {
                let (v, is_name) = target_cols(&e.to);
                q.push(if first { "(" } else { ", (" });
                first = false;
                q.push_bind(e.kind.as_str())
                    .push(", ")
                    .push_bind(e.from.0.to_vec())
                    .push(", ");
                q.push_bind(v).push(", ").push_bind(is_name).push(")");
            }
            q.push(")");
            for r in self.rows(q).await? {
                out.push(edge_of(&r)?);
            }
        }
        Ok(merge(out, None))
    }

    async fn has_deps(&mut self, keys: &[Dep]) -> Result<Vec<Dep>> {
        let mut out = Vec::new();
        for chunk in keys.chunks(CHUNK / 2) {
            let mut q = QueryBuilder::new("SELECT * FROM gg_s2_dep WHERE (file, path) IN (VALUES ");
            let mut first = true;
            for d in chunk {
                q.push(if first { "(" } else { ", (" });
                first = false;
                q.push_bind(d.file.clone())
                    .push(", ")
                    .push_bind(d.path.clone())
                    .push(")");
            }
            q.push(")");
            for r in self.rows(q).await? {
                out.push(dep_of(&r)?);
            }
        }
        Ok(merge(out, None))
    }

    async fn counts(&mut self) -> Result<Counts> {
        let mut n = [0u64; 3];
        for (i, t) in ["gg_s2_node", "gg_s2_edge", "gg_s2_dep"].into_iter().enumerate() {
            let c: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {t}")))
                .fetch_one(&mut *self.tx)
                .await
                .map_err(db)?;
            n[i] = c as u64;
        }
        Ok(Counts {
            nodes: n[0],
            edges: n[1],
            deps: n[2],
        })
    }
}

impl ReadTxn for SqliteTxn {
    fn rev(&self) -> Option<&SlotRev> {
        self.rev.as_ref()
    }
}

impl WriteTxn for SqliteTxn {
    async fn clear(&mut self) -> Result<()> {
        sqlx::raw_sql("DELETE FROM gg_s2_node; DELETE FROM gg_s2_edge; DELETE FROM gg_s2_dep;")
            .execute(&mut *self.tx)
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn put(&mut self, r: &Records) -> Result<()> {
        let tx = &mut *self.tx;
        for e in &r.remove_edges {
            let (v, is_name) = target_cols(&e.to);
            sqlx::query("DELETE FROM gg_s2_edge WHERE kind = ? AND from_id = ? AND to_val = ? AND to_is_name = ?")
                .bind(e.kind.as_str())
                .bind(e.from.0.to_vec())
                .bind(v)
                .bind(is_name)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        for id in &r.remove_nodes {
            sqlx::query("DELETE FROM gg_s2_node WHERE id = ?")
                .bind(id.0.to_vec())
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        for d in &r.remove_deps {
            sqlx::query("DELETE FROM gg_s2_dep WHERE file = ? AND path = ?")
                .bind(&d.file)
                .bind(&d.path)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        for n in r.add_nodes.values() {
            sqlx::query(
                "INSERT INTO gg_s2_node (id, kind, file, part, qn, sig, name, label, span_start, span_end, body_hash, exported, lang)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(n.id.0.to_vec())
            .bind(n.kind.as_str())
            .bind(&n.file)
            .bind(n.partition_key())
            .bind(&n.qn)
            .bind(&n.sig)
            .bind(&n.name)
            .bind(&n.label)
            .bind(i64::from(n.span[0]))
            .bind(i64::from(n.span[1]))
            .bind(n.body_hash.to_vec())
            .bind(n.exported)
            .bind(n.lang())
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        }
        for e in &r.add_edges {
            let (v, is_name) = target_cols(&e.to);
            let last = is_name.then(|| last_segment(&v).to_owned());
            sqlx::query("INSERT INTO gg_s2_edge (kind, from_id, to_val, to_is_name, to_last) VALUES (?, ?, ?, ?, ?)")
                .bind(e.kind.as_str())
                .bind(e.from.0.to_vec())
                .bind(v)
                .bind(is_name)
                .bind(last)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        for d in &r.add_deps {
            sqlx::query("INSERT INTO gg_s2_dep (file, path) VALUES (?, ?)")
                .bind(&d.file)
                .bind(&d.path)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        Ok(())
    }

    async fn set_rev(&mut self, rev: Option<SlotRev>) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        sqlx::query(
            "INSERT INTO gg_s2_slot (one, graph_rev, fingerprint, last_used, lang_table) VALUES (1, ?, ?, ?, ?)
             ON CONFLICT (one) DO UPDATE SET graph_rev = excluded.graph_rev,
                 fingerprint = excluded.fingerprint, last_used = excluded.last_used,
                 lang_table = excluded.lang_table",
        )
        .bind(rev.as_ref().map(|r| r.graph_rev.clone()))
        .bind(rev.as_ref().map(|r| r.fingerprint.to_vec()))
        .bind(now)
        .bind(self.lang_table.to_vec())
        .execute(&mut *self.tx)
        .await
        .map_err(db)?;
        self.rev = rev;
        Ok(())
    }

    async fn commit(self) -> Result<()> {
        self.tx.commit().await.map_err(db)
    }
}

#[derive(Clone)]
struct Pools {
    writer: SqlitePool,
    reader: SqlitePool,
}

impl Pools {
    /// Waits for the open transactions of both pools to end.
    async fn close(self) {
        self.writer.close().await;
        self.reader.close().await;
    }
}

/// The lifecycle state of one slot in the registry. The registry lock
/// guards only these state changes and is never held across database or
/// file I/O, or across the `corrupt` lock, so one slot never blocks another.
enum Entry {
    Ready(Pools),
    /// A spawned task opens or retires the slot and holds this lock until it
    /// has published the next state. Other callers of the slot wait on it,
    /// outside the registry lock. A caller that is cancelled only drops its
    /// wait: the task, not the caller, owns the transition.
    Busy(Arc<tokio::sync::Mutex<()>>),
}

/// Waits for the holder of `m`. A task that ends replaces or removes its
/// entry, so an entry still `Busy(m)` once the lock is free belongs to a
/// task that panicked or whose runtime shut down. Its pools may still be
/// closing, so the slot stays poisoned (the entry stays): no open or
/// rebuild of that file in this store until the process restarts.
async fn wait_busy(sh: &Shared, worktree: &str, m: Arc<tokio::sync::Mutex<()>>) -> Result<()> {
    drop(m.lock().await);
    let map = sh.pools.lock().await;
    match map.get(worktree) {
        Some(Entry::Busy(x)) if Arc::ptr_eq(x, &m) => Err(Error::Backend(format!(
            "slot {worktree}: an open or close of its file did not finish; restart the server"
        ))),
        _ => Ok(()),
    }
}

/// A new `Busy` entry and its held lock.
fn busy() -> (Arc<tokio::sync::Mutex<()>>, tokio::sync::OwnedMutexGuard<()>) {
    let m = Arc::new(tokio::sync::Mutex::new(()));
    let g = m.clone().try_lock_owned().expect("a new lock is free");
    (m, g)
}

/// The state of a store, shared with the tasks that open and retire slots.
struct Shared {
    dir: PathBuf,
    opts: ConnectOptions,
    /// [`lang_table`] of this binary (or a test seam).
    lang_table: Hash16,
    pools: tokio::sync::Mutex<BTreeMap<String, Entry>>,
    /// Slots found corrupt after open, with the bad file: the next open
    /// replaces that file only if it is still in place.
    corrupt: tokio::sync::Mutex<BTreeMap<String, Bad>>,
    /// Set by `close`: no slot opens after it.
    closed: std::sync::atomic::AtomicBool,
}

/// The file of a slot marked corrupt (codex finding 5): its file id
/// ([`platform::file_id`], the inode on Unix), and an open handle that pins
/// it for as long as the mark is outstanding. Linux file systems reuse an
/// inode number right after unlink, so without the pin
/// the rebuilt file could get the same number, and a mark of the old file
/// would replace it (codex finding 5, Linux). No file gets the number of a
/// file that is still open, even after unlink.
///
/// Costs of the pin. Closing it drops the POSIX `fcntl` locks of this process
/// on that inode (SQLite "howtocorrupt", section 2.2). That is safe here: a
/// mark is consumed only after `retire` closed the pools of this store on the
/// file, and production opens one `SqliteStore` per process, so no other
/// handle of this process holds a lock on it. The pin also keeps the disk
/// space of the corrupt file until the slot opens again, so the space is
/// bounded by the number of worktrees.
#[derive(Clone)]
struct Bad {
    id: FileId,
    pin: Arc<std::fs::File>,
}

/// The same mark, not only the same file: a newer mark has its own pin.
impl PartialEq for Bad {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && Arc::ptr_eq(&self.pin, &other.pin)
    }
}

pub struct SqliteStore(Arc<Shared>);

/// How long an open waits for another process to finish its open or repair.
const REPAIR_LOCK: std::time::Duration = std::time::Duration::from_secs(10);

/// A worktree id as a file name: git ids are `[A-Za-z0-9._-]`; refuse any
/// other name, and a leading `.`, so no id escapes the store directory.
fn file_name(worktree: &str) -> Result<String> {
    let ok = !worktree.is_empty()
        && !worktree.starts_with('.')
        && worktree
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    ok.then(|| format!("{worktree}.sqlite"))
        .ok_or_else(|| Error::Backend(format!("worktree id {worktree:?} is not a safe file name")))
}

fn side_files(db: &Path) -> [PathBuf; 3] {
    let s = db.as_os_str().to_owned();
    let with = |suffix: &str| {
        let mut p = s.clone();
        p.push(suffix);
        PathBuf::from(p)
    };
    [db.to_path_buf(), with("-wal"), with("-shm")]
}

/// SQLite opens the paths itself and `sqlx` cannot pass a no-follow flag, so
/// each of the three files must be absent or a regular file of this user
/// (N10). The 0700 directory is the security boundary.
pub(crate) fn check_files(db: &Path) -> Result<()> {
    for p in side_files(db) {
        match platform::check_owned_file(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::Backend(format!("{}: {e}", p.display()))),
            Ok(true) => {}
            Ok(false) => {
                return Err(Error::Backend(format!(
                    "{} is not a regular file of this user",
                    p.display()
                )));
            }
        }
    }
    Ok(())
}

/// The slot files in `dir` with the newest modification time of each.
fn slot_files(dir: &Path, ns: &str) -> Result<Vec<(SlotKey, SystemTime)>> {
    let mut out = Vec::new();
    let rd = std::fs::read_dir(dir).map_err(|e| Error::Backend(e.to_string()))?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(worktree) = name.strip_suffix(".sqlite") else {
            continue;
        };
        let used = side_files(&entry.path())
            .iter()
            .filter_map(|p| std::fs::symlink_metadata(p).and_then(|m| m.modified()).ok())
            .max()
            .unwrap_or(UNIX_EPOCH);
        let key = SlotKey {
            ns: ns.to_owned(),
            worktree: worktree.to_owned(),
        };
        out.push((key, used));
    }
    Ok(out)
}

fn remove_files(db: &Path) -> Result<()> {
    for p in side_files(db) {
        match platform::unlink(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Error::Backend(format!("{}: {e}", p.display())));
            }
            _ => {}
        }
    }
    Ok(())
}

impl Shared {
    /// Takes the `Ready` pools of `worktree` (if any), publishes `Busy`, and
    /// spawns `work` as its holder, with no `await` between, so the
    /// transition belongs to the task from its first step. The caller holds
    /// the registry lock and has checked that the slot is not `Busy`. The
    /// task publishes `Ready` with the pools that `work` returns, or removes
    /// the entry.
    fn start<T: Send + 'static>(
        self: &Arc<Self>,
        map: &mut BTreeMap<String, Entry>,
        worktree: &str,
        work: impl FnOnce(Arc<Shared>, Option<Pools>) -> Pin<Box<dyn Future<Output = (Result<T>, Option<Pools>)> + Send>>,
    ) -> tokio::task::JoinHandle<Result<T>> {
        let old = match map.remove(worktree) {
            Some(Entry::Ready(p)) => Some(p),
            _ => None,
        };
        let (m, held) = busy();
        map.insert(worktree.to_owned(), Entry::Busy(m.clone()));
        let (sh, w) = (self.clone(), worktree.to_owned());
        let fut = work(sh.clone(), old);
        tokio::spawn(async move {
            let (r, next) = fut.await;
            let mut map = sh.pools.lock().await;
            if matches!(map.get(&w), Some(Entry::Busy(x)) if Arc::ptr_eq(x, &m)) {
                match next {
                    Some(p) => map.insert(w, Entry::Ready(p)),
                    None => map.remove(&w),
                };
            }
            drop(held);
            r
        })
    }

    async fn pools(self: &Arc<Self>, slot: &SlotKey) -> Result<Pools> {
        let w = &slot.worktree;
        loop {
            let mut map = self.pools.lock().await;
            // Under the registry lock: `close` sets the flag under it too, so
            // no open starts after `close` took its snapshot.
            if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(Error::Backend("the index store is closed".into()));
            }
            match map.get(w) {
                Some(Entry::Ready(p)) => return Ok(p.clone()),
                Some(Entry::Busy(m)) => {
                    let m = m.clone();
                    drop(map);
                    wait_busy(self, w, m).await?;
                }
                None => {
                    let ww = w.clone();
                    let task = self.start(&mut map, w, move |sh, _| {
                        Box::pin(async move {
                            let r = sh.open_pools(&ww).await;
                            let next = r.as_ref().ok().cloned();
                            (r, next)
                        })
                    });
                    drop(map);
                    return task.await.map_err(|e| Error::Backend(e.to_string()))?;
                }
            }
        }
    }

    /// The first open of slot `worktree` in this store, in the task that
    /// holds the slot. The corrupt marker goes only after a successful open,
    /// so a failed open keeps it for the next try.
    async fn open_pools(&self, worktree: &str) -> Result<Pools> {
        let path = self.dir.join(file_name(worktree)?);
        check_files(&path)?;
        // `bad` keeps its pin alive until the end, past `open_slot`.
        let bad = self.corrupt.lock().await.get(worktree).cloned();
        // Every first open runs under the slot lock, not only a repair: the
        // WAL switch of a new or stale rollback-mode file needs an exclusive
        // lock, and two connections that both escalate from SHARED get an
        // immediate SQLITE_BUSY (deadlock check, no busy handler).
        let p = self.open_slot(&path, bad.as_ref().map(|b| b.id)).await?;
        if let Some(b) = bad {
            let mut c = self.corrupt.lock().await;
            if c.get(worktree) == Some(&b) {
                c.remove(worktree);
            }
        }
        Ok(p)
    }

    /// Takes the slot out of service, in the task that holds it: records
    /// `mark` as its corrupt file, closes the old pools, then runs `after`.
    /// The slot opens again only after these end: a closing SQLite
    /// connection that thinks it is the last one checkpoints and unlinks
    /// `<file>-wal` by path, which would hit the file of a new open.
    async fn retire(
        self: &Arc<Self>,
        worktree: &str,
        mark: Option<Bad>,
        after: impl FnOnce() -> Result<()> + Send + 'static,
    ) -> Result<()> {
        loop {
            let mut map = self.pools.lock().await;
            if let Some(Entry::Busy(m)) = map.get(worktree) {
                let m = m.clone();
                drop(map);
                wait_busy(self, worktree, m).await?;
                continue;
            }
            let w = worktree.to_owned();
            let task = self.start(&mut map, worktree, move |sh, old| {
                Box::pin(async move {
                    if let Some(b) = mark {
                        sh.corrupt.lock().await.insert(w, b);
                    }
                    if let Some(p) = old {
                        p.close().await;
                    }
                    // File work (unlink) on the blocking pool, off the runtime thread.
                    let done = tokio::task::spawn_blocking(after)
                        .await
                        .unwrap_or_else(|e| Err(Error::Backend(e.to_string())));
                    (done, None)
                })
            });
            drop(map);
            return task.await.map_err(|e| Error::Backend(e.to_string()))?;
        }
    }

    /// Opens the file at `path` under the per-slot lock, and rebuilds it when
    /// it holds tables of another schema version (D6) or is corrupt (codex
    /// finding 4). So two processes never open a new file at once, and never
    /// replace one slot twice: after the lock, a file that another process
    /// already created or rebuilt opens and is kept. `bad` is the inode found
    /// corrupt after open (finding 5): the file is replaced only while that
    /// inode is still in place.
    async fn open_slot(&self, path: &Path, bad: Option<FileId>) -> Result<Pools> {
        let lock_path = {
            let mut p = path.as_os_str().to_owned();
            p.push(".lock");
            PathBuf::from(p)
        };
        let lock = crate::state::open(
            &lock_path,
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
        )
        .map_err(|e| Error::Backend(format!("{}: {e}", lock_path.display())))?;
        let start = std::time::Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < REPAIR_LOCK => {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err(Error::Busy(format!("{} is held", lock_path.display())));
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(Error::Backend(e.to_string())),
            }
        }
        let replaced_meanwhile = bad.is_some_and(|b| platform::file_id_nofollow(path).ok() != Some(b));
        if bad.is_none() || replaced_meanwhile {
            match self.try_open(path).await {
                Ok(Some(p)) => return Ok(p),
                Ok(None) => {}
                Err(e) if is_corrupt(&e) => {}
                Err(e) => return Err(db(e)),
            }
        }
        remove_files(path)?;
        let p = self
            .try_open(path)
            .await
            .map_err(db)?
            .ok_or_else(|| Error::Backend("schema check failed after a rebuild".into()));
        drop(lock);
        p
    }

    /// `None` when the file holds tables of another schema version.
    async fn try_open(&self, path: &Path) -> std::result::Result<Option<Pools>, sqlx::Error> {
        let base = SqliteConnectOptions::new()
            .filename(path)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(self.opts.statement_timeout)
            .foreign_keys(false);
        let writer = SqlitePoolOptions::new()
            .max_connections(1)
            .acquire_timeout(self.opts.acquire_timeout)
            .connect_with(base.clone().create_if_missing(true))
            .await?;
        // Every error after this point closes the writer first: a dropped
        // pool closes its connections in the background, and the caller may
        // remove the files next (a rebuild).
        let checked = async {
            sqlx::raw_sql(DDL).execute(&writer).await?;
            // Tables of another version, plus a `gg_s2_slot` from before the
            // `lang_table` column (query-answer-economy D7).
            sqlx::query_scalar::<_, i64>(
                "SELECT (SELECT count(*) FROM sqlite_master WHERE type = 'table'
                     AND name LIKE 'gg!_s%' ESCAPE '!' AND name NOT LIKE 'gg!_s2!_%' ESCAPE '!')
                 + (SELECT count(*) = 0 FROM pragma_table_info('gg_s2_slot') WHERE name = 'lang_table')",
            )
            .fetch_one(&writer)
            .await
        }
        .await;
        match checked {
            Ok(0) => {}
            other => {
                writer.close().await;
                return other.map(|_| None);
            }
        }
        match SqlitePoolOptions::new()
            .max_connections(self.opts.max_connections.max(1))
            .acquire_timeout(self.opts.acquire_timeout)
            .connect_with(base.read_only(true))
            .await
        {
            Ok(reader) => Ok(Some(Pools { writer, reader })),
            Err(e) => {
                writer.close().await;
                Err(e)
            }
        }
    }
}

impl SqliteStore {
    /// A store in `dir`, which must be (or become) a private directory.
    pub fn open(dir: &Path, opts: &ConnectOptions) -> Result<SqliteStore> {
        Self::open_as(dir, opts, lang_table())
    }

    /// [`open`](Self::open) as a binary whose row table has the digest
    /// `lang_table` (query-answer-economy D7).
    #[cfg(feature = "test-seams")]
    pub fn open_with_lang_table(dir: &Path, opts: &ConnectOptions, lang_table: Hash16) -> Result<SqliteStore> {
        Self::open_as(dir, opts, lang_table)
    }

    fn open_as(dir: &Path, opts: &ConnectOptions, lang_table: Hash16) -> Result<SqliteStore> {
        let dir = crate::state::private_dir(dir).map_err(|e| Error::Backend(e.to_string()))?;
        Ok(SqliteStore(Arc::new(Shared {
            dir,
            opts: opts.clone(),
            lang_table,
            pools: tokio::sync::Mutex::default(),
            corrupt: tokio::sync::Mutex::default(),
            closed: std::sync::atomic::AtomicBool::new(false),
        })))
    }

    pub fn dir(&self) -> &Path {
        &self.0.dir
    }

    async fn pools(&self, slot: &SlotKey) -> Result<Pools> {
        self.0.pools(slot).await
    }

    /// Records that the slot file is corrupt (codex finding 5): closes its
    /// pools, so the next open rebuilds the file from an empty slot. The
    /// marker is in place before the slot can open again (see `retire`).
    /// The marker pins the file (see `Bad`); the inode comes from the pinned
    /// handle, so both are the same file. A symlink or a missing file gives
    /// no marker, and `check_files` refuses a symlink on the next open.
    pub async fn mark_corrupt(&self, slot: &SlotKey) {
        let Ok(name) = file_name(&slot.worktree) else { return };
        let bad = crate::state::open(&self.0.dir.join(name), std::fs::OpenOptions::new().read(true))
            .and_then(|f| {
                Ok(Bad {
                    id: platform::file_id(&f)?,
                    pin: Arc::new(f),
                })
            })
            .ok();
        let _ = self.0.retire(&slot.worktree, bad, || Ok(())).await;
    }

    /// Closes the store: no slot opens after it, and every slot is retired,
    /// so `close` also waits for the tasks that open or retire a slot.
    pub async fn close(&self) {
        let slots: Vec<String> = {
            let map = self.0.pools.lock().await;
            self.0.closed.store(true, std::sync::atomic::Ordering::SeqCst);
            map.keys().cloned().collect()
        };
        for w in slots {
            let _ = self.0.retire(&w, None, || Ok(())).await;
        }
    }
}

impl IndexStore for SqliteStore {
    type Read<'a> = SqliteTxn;
    type Write<'a> = SqliteTxn;

    fn backend(&self) -> &'static str {
        "sqlite"
    }

    async fn read(&self, slot: &SlotKey) -> Result<SqliteTxn> {
        let p = self.pools(slot).await?;
        SqliteTxn::begin(p.reader.begin().await.map_err(db)?, self.0.lang_table).await
    }

    async fn write(&self, slot: &SlotKey) -> Result<SqliteTxn> {
        let p = self.pools(slot).await?;
        SqliteTxn::begin(
            p.writer.begin_with("BEGIN IMMEDIATE").await.map_err(db)?,
            self.0.lang_table,
        )
        .await
    }

    async fn slots(&self) -> Result<Vec<(SlotKey, SystemTime)>> {
        // The directory scan and the stats run on the blocking pool.
        let (dir, ns) = (self.0.dir.clone(), self.0.opts.namespace.clone());
        tokio::task::spawn_blocking(move || slot_files(&dir, &ns))
            .await
            .map_err(|e| Error::Backend(e.to_string()))?
    }

    async fn drop_slot(&self, slot: &SlotKey) -> Result<()> {
        let path = self.0.dir.join(file_name(&slot.worktree)?);
        // The files go after the old pools close (see `retire`).
        self.0.retire(&slot.worktree, None, move || remove_files(&path)).await
    }
}
