//! add-http-mcp-transport D11: after the call of a 9th project, the file
//! handles of the evicted SQLite slot are closed. This checks the drop
//! assumption of D5 (the drop of the last `Arc` closes the store). Its own
//! test binary, so no other test opens descriptors at the same time.
#![cfg(unix)]

mod common;

use std::path::PathBuf;

use common::{Env, WAIT, wait_until, write};
use giraph::serve::registry::{CAP, Registry};
use serde_json::{Map, json};

fn open_fds() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
}

#[test]
fn an_evicted_session_closes_its_store() {
    let e = Env::new();
    let projects: Vec<(String, PathBuf)> = (0..=CAP)
        .map(|i| {
            let dir = e.root().join(format!("p{i}"));
            std::fs::create_dir(&dir).unwrap();
            e.git(&dir, &["init", "-q", "-b", "main"]);
            write(&dir, "a.py", "def f():\n    return 1\n");
            e.commit(&dir, "one");
            let out = e.giraph(&dir, &["init"], &[]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            (format!("p{i}"), dir)
        })
        .collect();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    // The default store: one SQLite directory per graph repository (D6).
    let r = Registry::many(projects, None);
    let call = |p: &str| {
        let mut args = Map::new();
        args.insert("project".into(), json!(p));
        let v = rt.block_on(r.call("graph_status", args)).unwrap();
        assert_eq!(v["view"]["store"], json!("sqlite"), "{v}");
    };
    // Twice, so each pool has opened what it keeps open.
    for _ in 0..2 {
        (0..CAP).for_each(|i| call(&format!("p{i}")));
    }
    let resident = open_fds();
    call(&format!("p{CAP}"));
    call(&format!("p{CAP}"));
    assert!(
        wait_until(WAIT, || open_fds() <= resident),
        "the evicted store kept its files open: {} > {resident}",
        open_fds()
    );
}
