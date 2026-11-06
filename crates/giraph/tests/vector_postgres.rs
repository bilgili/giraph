//! add-embedding-store task 3.5 and the Postgres part of task 7.4: the
//! Postgres vector backend against pgvector.
//!
//! With `GIRAPH_TEST_PG_URL` (the URL of an admin database on a server with
//! pgvector, no password; give the password in `PGPASSWORD`), the tests use
//! that server. Else each test starts a `pgvector/pgvector:pg17` container
//! through `testcontainers`, which needs a Docker host (`DOCKER_HOST` for
//! Colima). With neither, the tests print a line and pass. Each test uses
//! its own databases `gg_vec_test_*`: dropped and created at the start,
//! dropped at the end.
#![cfg(feature = "vector-postgres")]

mod common;

use std::collections::BTreeMap;
use std::process::Command;

use giraph::store::url::SecretUrl;
use giraph::store::vector::postgres::PgVectors;
use giraph::store::vector::{EmbKey, VectorStore, conformance};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt};

use common::{Env, write};

const SERVER_ENV: &str = "GIRAPH_TEST_PG_URL";

fn server() -> Option<String> {
    std::env::var(SERVER_ENV).ok().filter(|s| !s.is_empty())
}

fn docker() -> bool {
    if server().is_some() {
        return true;
    }
    let ok = Command::new("docker")
        .arg("info")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("skipped: no Docker host");
    }
    ok
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// The admin database URL of the test server, and the container that
/// serves it when [`SERVER_ENV`] is not set.
async fn pg() -> (Option<ContainerAsync<Postgres>>, String) {
    if let Some(url) = server() {
        return (None, url);
    }
    let c = Postgres::default()
        .with_name("pgvector/pgvector")
        .with_tag("pg17")
        .start()
        .await
        .unwrap_or_else(|e| {
            panic!("{e}; testcontainers reads DOCKER_HOST, not the docker context (Colima: unix://$HOME/.colima/default/docker.sock)")
        });
    let port = c.get_host_port_ipv4(5432).await.unwrap();
    (
        Some(c),
        format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres"),
    )
}

/// `admin` with the database `name` in place of its database.
fn url_of(admin: &str, name: &str) -> String {
    let (head, tail) = admin.split_once("://").unwrap();
    let (auth_host, rest) = tail.split_once('/').unwrap_or((tail, ""));
    let query = rest.split_once('?').map_or(String::new(), |(_, q)| format!("?{q}"));
    format!("{head}://{auth_host}/{name}{query}")
}

async fn drop_database(admin: &str, name: &str) {
    assert!(name.starts_with("gg_vec_test_"));
    let pool = sqlx::PgPool::connect(admin).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
    )))
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

/// A new empty database `gg_vec_test_<name>`.
async fn database(admin: &str, name: &str) -> SecretUrl {
    let name = format!("gg_vec_test_{name}");
    drop_database(admin, &name).await;
    let pool = sqlx::PgPool::connect(admin).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    SecretUrl::new(url_of(admin, &name))
}

fn fp(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

fn key(i: u32) -> EmbKey {
    let mut k = [0u8; 16];
    k[..4].copy_from_slice(&i.to_be_bytes());
    k
}

#[test]
fn postgres_vectors_conform() {
    if !docker() {
        return;
    }
    runtime().block_on(async {
        let (_c, admin) = pg().await;
        let base = admin.as_str();

        // The generic checks (task 3.4).
        let s = PgVectors::open(&database(base, "conform").await).await.unwrap();
        conformance::run(&s).await;
        s.close().await;

        // Two concurrent first `ensure_schema` calls both succeed (E13).
        let url = database(base, "race").await;
        let (a, b) = (
            PgVectors::open(&url).await.unwrap(),
            PgVectors::open(&url).await.unwrap(),
        );
        let f = fp('d');
        let (ra, rb) = tokio::join!(a.ensure_schema(3, &f), b.ensure_schema(3, &f));
        ra.unwrap();
        rb.unwrap();

        // `nearest(200)` returns 200 rows: more than the default
        // `hnsw.ef_search` of 40 (E1).
        let rows: Vec<(EmbKey, Vec<f32>)> = (0..600u32)
            .map(|i| {
                (
                    key(i),
                    vec![1.0 + i as f32, 1.0 + (i * 7 % 600) as f32, 1.0 + (i % 13) as f32],
                )
            })
            .collect();
        for chunk in rows.chunks(100) {
            a.insert(&f, chunk).await.unwrap();
        }
        let hits = a.nearest(&f, &[1.0, 2.0, 3.0], 200).await.unwrap();
        assert_eq!(hits.len(), 200);
        assert!(hits.windows(2).all(|w| w[0].1 <= w[1].1));

        // `EXPLAIN` shows the partial HNSW index of this model, once the
        // planner has statistics.
        let pool = sqlx::PgPool::connect(url.expose()).await.unwrap();
        sqlx::raw_sql("ANALYZE giraph.emb_s1_3").execute(&pool).await.unwrap();
        let plan = a.explain_nearest(&f, &[1.0, 2.0, 3.0], 10).await.unwrap();
        assert!(plan.contains(&format!("emb_s1_3_{}", &f[..16])), "{plan}");

        // No vector table collides with the index tables `gg_s*` (D13).
        let names: Vec<String> =
            sqlx::query_scalar("SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'giraph'")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert!(!names.is_empty());
        assert!(
            names.iter().all(|n| n.starts_with("emb_s1_") && !n.starts_with("gg_s")),
            "{names:?}"
        );
        pool.close().await;
        a.close().await;
        b.close().await;
        drop_database(base, "gg_vec_test_conform").await;
        drop_database(base, "gg_vec_test_race").await;
    });
}

/// `kind qn` → distance, from the output of `giraph search`.
fn hits(text: &str) -> BTreeMap<String, f32> {
    text.lines()
        .filter_map(|l| {
            let (d, rest) = l.split_once("  ")?;
            let d: f32 = d.parse().ok()?;
            let (node, _) = rest.split_once("  ")?;
            Some((node.to_owned(), d))
        })
        .collect()
}

/// Test of 7.4: the SQLite and Postgres backends return the same node set
/// on a small fixture, where HNSW is exact; distances agree within the
/// rounding of `halfvec`.
#[test]
fn sqlite_and_postgres_agree() {
    if !docker() {
        return;
    }
    let rt = runtime();
    // The container drops inside the runtime.
    let _rt = rt.enter();
    let (_c, admin) = rt.block_on(pg());
    let pg_url = rt.block_on(database(&admin, "agree")).expose().to_owned();
    let e = Env::new();
    let src = e.bare_source();
    write(
        &src,
        "a.py",
        "def parse(text):\n    return text.split()\n\n\
         def render(page):\n    return page.html()\n\n\
         class Cache:\n    def get(self, key):\n        return self.items[key]\n\n\
         LIMIT = 10\n",
    );
    write(&src, "b.py", "def parse_args(argv):\n    return argv[1:]\n");
    e.commit(&src, "one");
    e.init(&src);
    e.git(&src, &["config", "giraph.embedModel", "test:8"]);
    let mut out = Vec::new();
    for url in ["sqlite:", pg_url.as_str()] {
        let o = e.giraph(&src, &["embed", "--vectors", url], &[]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let o = e.giraph(
            &src,
            &["search", "parse text split", "--k", "50", "--vectors", url],
            &[],
        );
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success(), "{text}{}", String::from_utf8_lossy(&o.stderr));
        assert!(!text.contains("warning:"), "{text}");
        out.push(hits(&text));
    }
    let (lite, pg) = (&out[0], &out[1]);
    assert!(lite.len() >= 5, "{lite:?}");
    assert_eq!(lite.keys().collect::<Vec<_>>(), pg.keys().collect::<Vec<_>>());
    for (n, d) in lite {
        assert!((d - pg[n]).abs() < 0.01, "{n}: {d} vs {}", pg[n]);
    }
    rt.block_on(drop_database(&admin, "gg_vec_test_agree"));
}
