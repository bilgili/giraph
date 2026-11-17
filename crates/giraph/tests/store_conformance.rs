//! Store conformance suite (add-mcp-query-server D5, task 3.4) on every
//! backend built into this binary.

mod graphs;

use giraph::graph::model::{Edge, EdgeKind, Graph, Target};
use giraph::read::{Error, GraphRead};
use giraph::store::conformance::{self, folded, slot};
use giraph::store::memory::MemStore;
use giraph::store::sqlite::SqliteStore;
use giraph::store::url::{ConnectOptions, StoreUrl};
use giraph::store::{IndexStore, ReadTxn, WriteTxn, connect, reset};
use graphs::{NAMES, arb_graph, block_on, node};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn memory_conforms(a in arb_graph(), b in arb_graph()) {
        block_on(conformance::run_all(&MemStore::default(), &a, &b));
    }
}

/// query-answer-economy D6, D7 on the `memory` and the `sqlite` backends.
#[test]
fn filters_and_rank_conform() {
    block_on(conformance::filters_and_rank(&MemStore::default()));
    block_on(conformance::missing_source_has_no_language(&MemStore::default()));
    block_on(conformance::schema_and_package_kinds(&MemStore::default()));
    block_on(conformance::section_and_note_kinds(&MemStore::default()));
    let tmp = tempfile::tempdir().unwrap();
    let store = sqlite_in(tmp.path());
    block_on(async {
        conformance::filters_and_rank(&store).await;
        conformance::missing_source_has_no_language(&store).await;
        conformance::schema_and_package_kinds(&store).await;
        conformance::section_and_note_kinds(&store).await;
        store.close().await;
    });
}

/// query-answer-economy D7: the `lang` column follows the row table of the
/// binary that wrote it. A slot that a binary with another row table wrote
/// has no revision, so the server builds it again; then it answers as the
/// fold. The same row table keeps the slot.
#[test]
fn sqlite_rebuilds_a_slot_of_another_row_table() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("index");
    let opts = ConnectOptions::default();
    let g = fixed(6);
    block_on(async {
        let a = SqliteStore::open_with_lang_table(&dir, &opts, [1; 16]).unwrap();
        reset(&a, &slot("main"), "g1", &folded(&g, 1)).await.unwrap();
        a.close().await;
        let a = SqliteStore::open_with_lang_table(&dir, &opts, [1; 16]).unwrap();
        let r = a.read(&slot("main")).await.unwrap();
        assert_eq!(
            r.rev().map(|r| r.graph_rev.as_str()),
            Some("g1"),
            "same row table: kept"
        );
        drop(r);
        a.close().await;
        // The languages of another row table.
        let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}/main.sqlite", dir.display()))
            .await
            .unwrap();
        sqlx::raw_sql("UPDATE gg_s2_node SET lang = 'zz'")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        let b = SqliteStore::open_with_lang_table(&dir, &opts, [2; 16]).unwrap();
        let r = b.read(&slot("main")).await.unwrap();
        assert_eq!(r.rev(), None, "another row table: no revision");
        drop(r);
        reset(&b, &slot("main"), "g1", &folded(&g, 1)).await.unwrap();
        let mut r = b.read(&slot("main")).await.unwrap();
        assert_eq!(r.rev().map(|r| r.graph_rev.as_str()), Some("g1"));
        conformance::same_reads(&mut r, &g).await;
        drop(r);
        b.close().await;
    });
}

/// A slot whose stored `lang_table` differs only in the routing part (a path
/// rule of `Registry::for_path`) has no revision: the server builds it again.
#[test]
fn sqlite_rebuilds_a_slot_of_another_routing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("index");
    let opts = ConnectOptions::default();
    let g = fixed(3);
    let mut other = gg_extract::plugin::routing_probe();
    other[0].push('x');
    let old = giraph::store::sqlite::lang_table_with(&other);
    let now = giraph::store::sqlite::lang_table();
    assert_ne!(old, now);
    block_on(async {
        let a = SqliteStore::open_with_lang_table(&dir, &opts, old).unwrap();
        reset(&a, &slot("main"), "g1", &folded(&g, 1)).await.unwrap();
        a.close().await;
        let b = SqliteStore::open_with_lang_table(&dir, &opts, now).unwrap();
        let r = b.read(&slot("main")).await.unwrap();
        assert_eq!(r.rev(), None, "another routing: no revision");
        drop(r);
        b.close().await;
    });
}

/// Mode 0700 on Unix, as giraph creates the state directory; no-op elsewhere.
fn private(dir: &std::path::Path) {
    #[cfg(unix)]
    std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    #[cfg(not(unix))]
    let _ = dir;
}

fn sqlite_in(dir: &std::path::Path) -> SqliteStore {
    SqliteStore::open(&dir.join("index"), &ConnectOptions::default()).unwrap()
}

fn fixed(n: usize) -> Graph {
    let mut g = Graph::default();
    for i in 0..n {
        let n = node(i, i, i, i as u8);
        g.nodes.insert(n.id, n);
    }
    let ids: Vec<_> = g.nodes.keys().copied().collect();
    for (i, id) in ids.iter().enumerate() {
        g.edges.insert(Edge {
            kind: EdgeKind::Calls,
            from: *id,
            to: Target::Node(ids[(i + 1) % ids.len()]),
        });
        g.edges.insert(Edge {
            kind: EdgeKind::Usage,
            from: *id,
            to: Target::Name(NAMES[i % 8].into()),
        });
    }
    g
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn sqlite_conforms(a in arb_graph(), b in arb_graph()) {
        let tmp = tempfile::tempdir().unwrap();
        let store = sqlite_in(tmp.path());
        block_on(async {
            conformance::run_all(&store, &a, &b).await;
            store.close().await;
        });
    }
}

/// (e) A process killed inside a write transaction leaves the old state.
/// The parent runs this test binary again as the child (`crash_child`).
#[test]
fn sqlite_kill_during_write_keeps_old_state() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (fixed(5), fixed(8));
    block_on(async {
        let store = sqlite_in(tmp.path());
        reset(&store, &slot("k"), "g1", &folded(&a, 1)).await.unwrap();
        store.close().await;
    });
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child", "--ignored", "--nocapture"])
        .env("GG_CRASH_DIR", tmp.path())
        .status()
        .unwrap();
    assert!(!status.success(), "the child must die inside the write");
    block_on(async {
        let store = sqlite_in(tmp.path());
        let mut r = store.read(&slot("k")).await.unwrap();
        assert_eq!(r.rev().map(|r| r.graph_rev.as_str()), Some("g1"));
        conformance::same_reads(&mut r, &a).await;
        drop(r);
        store.close().await;
    });
    let _ = b;
}

#[test]
#[ignore = "run as a child by sqlite_kill_during_write_keeps_old_state"]
fn crash_child() {
    let Some(dir) = std::env::var_os("GG_CRASH_DIR") else {
        return;
    };
    block_on(async {
        let store = sqlite_in(std::path::Path::new(&dir));
        let mut w = store.write(&slot("k")).await.unwrap();
        w.clear().await.unwrap();
        w.put(&giraph::graph::diff::diff(&Graph::default(), &fixed(8)))
            .await
            .unwrap();
        w.set_rev(None).await.unwrap();
        std::process::abort();
    });
}

/// N10: SQLite opens the side files itself, so a symbolic link is refused.
#[test]
#[cfg(unix)]
fn sqlite_refuses_a_symbolic_link_side_file() {
    let tmp = tempfile::tempdir().unwrap();
    let store = sqlite_in(tmp.path());
    let target = tmp.path().join("elsewhere");
    std::fs::write(&target, b"x").unwrap();
    std::os::unix::fs::symlink(&target, store.dir().join("main.sqlite-wal")).unwrap();
    let err = block_on(store.read(&slot("main"))).err().expect("refused");
    assert!(err.to_string().contains("not a regular file"), "{err}");
    assert_eq!(std::fs::read(&target).unwrap(), b"x");
}

/// D6: a slot file with tables of another schema version is rebuilt; the
/// `gg_s1_` tables are the layout before query-answer-economy D7 (no `lang`).
#[test]
fn sqlite_rebuilds_a_file_of_another_schema_version() {
    for old in [
        "CREATE TABLE gg_s0_node (x)",
        "CREATE TABLE gg_s1_slot (one INTEGER PRIMARY KEY, graph_rev TEXT, fingerprint BLOB, last_used INTEGER);
         INSERT INTO gg_s1_slot VALUES (1, 'g0', x'00000000000000000000000000000000', 0);
         CREATE TABLE gg_s1_node (id BLOB PRIMARY KEY, qn TEXT);",
        // The `gg_s2_` slot row before the digest of the row table (D7).
        "CREATE TABLE gg_s2_slot (one INTEGER PRIMARY KEY, graph_rev TEXT, fingerprint BLOB, last_used INTEGER);
         INSERT INTO gg_s2_slot VALUES (1, 'g0', x'00000000000000000000000000000000', 0);",
    ] {
        rebuilds_from(old);
    }
}

fn rebuilds_from(old: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("index");
    std::fs::create_dir(&dir).unwrap();
    private(&dir);
    block_on(async {
        let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}/main.sqlite?mode=rwc", dir.display()))
            .await
            .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(old.to_owned()))
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        let store = sqlite_in(tmp.path());
        let mut r = store.read(&slot("main")).await.unwrap();
        assert_eq!(r.rev(), None);
        assert_eq!(r.counts().await.unwrap().nodes, 0);
        drop(r);
        reset(&store, &slot("main"), "g1", &folded(&fixed(3), 1)).await.unwrap();
        let mut r = store.read(&slot("main")).await.unwrap();
        assert_eq!(r.rev().map(|r| r.graph_rev.as_str()), Some("g1"));
        conformance::same_reads(&mut r, &fixed(3)).await;
        drop(r);
        store.close().await;
    });
}

/// N10: a corrupt slot file is removed and built again.
#[test]
fn sqlite_rebuilds_a_corrupt_file() {
    let tmp = tempfile::tempdir().unwrap();
    let store = sqlite_in(tmp.path());
    std::fs::write(store.dir().join("main.sqlite"), vec![0x5au8; 8192]).unwrap();
    block_on(async {
        reset(&store, &slot("main"), "g1", &folded(&fixed(3), 1)).await.unwrap();
        let mut r = store.read(&slot("main")).await.unwrap();
        conformance::same_reads(&mut r, &fixed(3)).await;
        drop(r);
        store.close().await;
    });
}

#[test]
fn postgres_url_is_not_built() {
    let tmp = tempfile::tempdir().unwrap();
    let url = StoreUrl::parse("postgres://u:secret@h/db").unwrap();
    let err = block_on(connect(&url, &ConnectOptions::default(), tmp.path()))
        .err()
        .unwrap();
    assert!(
        matches!(&err, Error::Backend(m) if m == "postgres index backend not built"),
        "{err}"
    );
    assert!(!err.to_string().contains("secret"));
}

/// Codex finding 4: two stores that find one stale file repair it once and
/// end on one database, so compare-and-set still covers the slot.
#[test]
fn sqlite_concurrent_repair_keeps_one_database() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("index");
    std::fs::create_dir(&dir).unwrap();
    private(&dir);
    block_on(async {
        let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}/main.sqlite?mode=rwc", dir.display()))
            .await
            .unwrap();
        sqlx::raw_sql("CREATE TABLE gg_s0_node (x)")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        let a = sqlite_in(tmp.path());
        let b = sqlite_in(tmp.path());
        let main = slot("main");
        let (ra, rb) = tokio::join!(a.read(&main), b.read(&main));
        drop((ra.unwrap(), rb.unwrap()));
        reset(&a, &slot("main"), "g1", &folded(&fixed(3), 1)).await.unwrap();
        let r = b.read(&slot("main")).await.unwrap();
        assert_eq!(
            r.rev().map(|r| r.graph_rev.as_str()),
            Some("g1"),
            "both stores use one file"
        );
        drop(r);
        a.close().await;
        b.close().await;
    });
}

/// Stores in many threads (like processes) that open one stale slot file
/// at once all succeed, in every round: each first open, not only the
/// rebuild, runs under the slot lock. Unlocked, the WAL switch of one open
/// races the rebuild or the WAL switch of another, and SQLite answers one
/// with an immediate SQLITE_BUSY (its deadlock check skips the busy handler).
#[test]
fn sqlite_concurrent_first_open_succeeds() {
    const STORES: usize = 8;
    for round in 0..10 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("index");
        std::fs::create_dir(&dir).unwrap();
        private(&dir);
        // A file of another schema version, in rollback mode.
        block_on(async {
            let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}/main.sqlite?mode=rwc", dir.display()))
                .await
                .unwrap();
            sqlx::raw_sql("CREATE TABLE gg_s0_node (x)")
                .execute(&pool)
                .await
                .unwrap();
            pool.close().await;
        });
        let go = std::sync::Barrier::new(STORES);
        let errors: Vec<String> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..STORES)
                .map(|_| {
                    sc.spawn(|| {
                        let s = sqlite_in(tmp.path());
                        go.wait();
                        block_on(async {
                            let r = s.read(&slot("main")).await.map(drop);
                            s.close().await;
                            r.err().map(|e| e.to_string())
                        })
                    })
                })
                .collect();
            hs.into_iter().filter_map(|h| h.join().unwrap()).collect()
        });
        assert!(errors.is_empty(), "round {round}: {errors:?}");
    }
}

/// A `mark_corrupt` that waits for an open transaction of its slot does
/// not block the other slots: the pools close outside the `pools` lock.
#[test]
fn sqlite_mark_corrupt_waits_without_blocking_other_slots() {
    let tmp = tempfile::tempdir().unwrap();
    block_on(async {
        let s = sqlite_in(tmp.path());
        let (a, b) = (slot("main"), slot("other"));
        let main = s.read(&a).await.unwrap();
        let mark = s.mark_corrupt(&a);
        tokio::pin!(mark);
        let other = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            tokio::select! {
                biased;
                () = &mut mark => panic!("the pool closed under an open transaction"),
                r = s.read(&b) => r,
            }
        })
        .await
        .expect("a read of another slot waited for the close of this slot")
        .unwrap();
        drop((other, main));
        mark.await;
        s.close().await;
    });
}

/// A slot opens again only after its retired pools have closed: a closing
/// SQLite connection that thinks it is the last one unlinks `<file>-wal`
/// by path, which would hit the file of the new open.
#[test]
fn sqlite_reopen_waits_for_the_retired_pools() {
    let tmp = tempfile::tempdir().unwrap();
    block_on(async {
        let s = sqlite_in(tmp.path());
        let a = slot("main");
        reset(&s, &a, "g1", &folded(&fixed(3), 1)).await.unwrap();
        let old = s.read(&a).await.unwrap();
        let mark = s.mark_corrupt(&a);
        let reopen = s.read(&a);
        tokio::pin!(mark, reopen);
        let early = tokio::time::timeout(std::time::Duration::from_millis(300), async {
            tokio::select! {
                biased;
                () = &mut mark => "the pool closed under an open transaction",
                _ = &mut reopen => "the slot opened while its old pool was open",
            }
        })
        .await;
        assert!(early.is_err(), "{}", early.unwrap_or_default());
        drop(old);
        mark.await;
        // The rebuilt slot is empty.
        let r = reopen.await.unwrap();
        assert_eq!(r.rev(), None);
        drop(r);
        s.close().await;
    });
}

/// A `mark_corrupt` whose caller is cancelled still retires the slot: the
/// retirement runs in a task of its own, so the slot does not open again
/// while its old pool is open.
#[test]
fn sqlite_cancelled_mark_corrupt_still_retires() {
    let tmp = tempfile::tempdir().unwrap();
    block_on(async {
        let s = sqlite_in(tmp.path());
        let a = slot("main");
        let old = s.read(&a).await.unwrap();
        let cancelled = tokio::time::timeout(std::time::Duration::from_millis(50), s.mark_corrupt(&a)).await;
        assert!(cancelled.is_err(), "the close did not wait for the open transaction");
        let reopen = s.read(&a);
        tokio::pin!(reopen);
        let early = tokio::time::timeout(std::time::Duration::from_millis(300), &mut reopen).await;
        assert!(early.is_err(), "the slot opened while its old pool was open");
        drop(old);
        drop(reopen.await.unwrap());
        s.close().await;
    });
}

/// `close` waits for the open transactions, and no slot opens after it.
#[test]
fn sqlite_close_waits_and_refuses_new_opens() {
    let tmp = tempfile::tempdir().unwrap();
    block_on(async {
        let s = sqlite_in(tmp.path());
        let a = slot("main");
        let old = s.read(&a).await.unwrap();
        let close = s.close();
        tokio::pin!(close);
        let early = tokio::time::timeout(std::time::Duration::from_millis(300), &mut close).await;
        assert!(early.is_err(), "close returned while a transaction was open");
        drop(old);
        close.await;
        assert!(s.read(&a).await.is_err(), "a slot opened after close");
    });
}

/// Codex finding 5: a slot marked corrupt after open is rebuilt as a new,
/// empty file on the next read, and a second mark of the old inode does
/// not replace the rebuilt file. The mark pins the old file open, so
/// `assert_ne!(new, old)` holds on file systems that reuse inode numbers.
#[test]
#[cfg(unix)]
fn sqlite_rebuilds_a_slot_marked_corrupt_once() {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir().unwrap();
    let store = sqlite_in(tmp.path());
    let file = store.dir().join("main.sqlite");
    block_on(async {
        reset(&store, &slot("main"), "g1", &folded(&fixed(3), 1)).await.unwrap();
        let old = std::fs::metadata(&file).unwrap().ino();
        let other = sqlite_in(tmp.path());
        drop(other.read(&slot("main")).await.unwrap());
        store.mark_corrupt(&slot("main")).await;
        other.mark_corrupt(&slot("main")).await;
        let r = store.read(&slot("main")).await.unwrap();
        assert_eq!(r.rev(), None, "rebuilt empty");
        drop(r);
        let new = std::fs::metadata(&file).unwrap().ino();
        assert_ne!(new, old);
        reset(&store, &slot("main"), "g2", &folded(&fixed(2), 1)).await.unwrap();
        let r = other.read(&slot("main")).await.unwrap();
        assert_eq!(
            r.rev().map(|r| r.graph_rev.as_str()),
            Some("g2"),
            "the second mark kept the rebuilt file"
        );
        drop(r);
        assert_eq!(std::fs::metadata(&file).unwrap().ino(), new);
        store.close().await;
        other.close().await;
    });
}
