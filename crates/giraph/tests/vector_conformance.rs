//! add-embedding-store task 3.4: the SQLite vector backend passes the
//! generic conformance checks.
#![cfg(feature = "embed")]

use giraph::store::vector::sqlite::SqliteVectors;
use giraph::store::vector::{VectorStore, conformance};

#[test]
fn sqlite_vectors_conform() {
    let t = tempfile::TempDir::new().unwrap();
    let path = t.path().join("giraph/vectors.sqlite");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let s = SqliteVectors::open(&path).await.unwrap();
        conformance::run(&s).await;
        s.close().await;
        // A second open of the same file sees the rows (WAL, shared file).
        let s = SqliteVectors::open(&path).await.unwrap();
        let fp: String = std::iter::repeat_n('a', 64).collect();
        s.ensure_schema(3, &fp).await.unwrap();
        assert!(
            s.absent_keys(&fp, &[[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]])
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn sqlite_vectors_refuse_a_symlinked_file() {
    let t = tempfile::TempDir::new().unwrap();
    let dir = t.path().join("giraph");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(t.path().join("elsewhere"), dir.join("vectors.sqlite")).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(rt.block_on(SqliteVectors::open(&dir.join("vectors.sqlite"))).is_err());
    assert!(!t.path().join("elsewhere").exists());
}
