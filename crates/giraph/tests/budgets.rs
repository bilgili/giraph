//! B2 (Codex re-review): object sizes from git are untrusted. A source blob
//! over the 1 MiB cap must not be allocated at its full size. A counting
//! global allocator measures the peak heap while one blob is read.
#![cfg(unix)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use giraph::graph::build::{Blob, TreeView};
use giraph::repo::tree::GitTree;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = LIVE.fetch_add(l.size(), Ordering::SeqCst) + l.size();
        PEAK.fetch_max(n, Ordering::SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::SeqCst);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// The peak counter is global: tests that measure it run one at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod common;

#[test]
fn oversized_source_blob_is_not_allocated() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const SIZE: usize = 48 << 20;
    let env = common::Env::new();
    let src = env.root().join("src");
    std::fs::create_dir(&src).unwrap();
    env.git(&src, &["init", "-q"]);
    std::fs::write(src.join("big.py"), vec![b'#'; SIZE]).unwrap();
    std::fs::write(src.join("small.py"), "x = 1\n").unwrap();
    env.git(&src, &["add", "big.py", "small.py"]);
    env.git(&src, &["commit", "-q", "-m", "big"]);
    let tree = GitTree::open(&src, "HEAD").unwrap();
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let blob = tree.blob("big.py").unwrap().unwrap();
    let peak = PEAK.load(Ordering::SeqCst) - before;
    assert!(peak < 8 << 20, "reading a {SIZE}-byte blob peaked at {peak} heap bytes");
    // Same content hash as the bytes in memory, so `skipped:size` nodes stay
    // byte-identical (determinism).
    assert_eq!(blob, Blob::of(vec![b'#'; SIZE]));
    // A small blob after the large one: the stream stayed in step.
    assert!(matches!(tree.blob("small.py").unwrap(), Some(Blob::Bytes(b)) if b == b"x = 1\n"));
}

/// Codex round 4: a note fetched from the source remote is untrusted. A
/// forged 64 MiB note blob must be repaired by `fetch` (reconcile, then
/// `write_note`) without reading it into memory.
#[test]
fn oversized_fetched_note_is_repaired_without_reading_it() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const SIZE: usize = 64 << 20;
    let e = common::Env::new();
    let root = e.root();
    let (s, g) = (root.join("S.git"), root.join("G.git"));
    e.git(&root, &["init", "-q", "--bare", "-b", "main", s.to_str().unwrap()]);
    e.git(&root, &["init", "-q", "--bare", g.to_str().unwrap()]);
    let a = root.join("A");
    e.git(&root, &["clone", "-q", s.to_str().unwrap(), a.to_str().unwrap()]);
    common::write(&a, "a.py", "def f():\n    pass\n");
    let sha = e.commit_nohook(&a, "one");
    e.git(&a, &["push", "-q", "origin", "main"]);
    let out = e.giraph(&a, &["init"], &[]);
    assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
    let graph = root.join("A-graph");
    e.git(&graph, &["remote", "add", "origin", g.to_str().unwrap()]);
    let out = e.giraph(&a, &["push"], &[]);
    assert!(out.status.success(), "push: {}", String::from_utf8_lossy(&out.stderr));
    // Forge the remote note, then drop the local notes ref, so the fetch
    // merge takes the forged note.
    let big = root.join("big");
    std::fs::write(&big, vec![b'x'; SIZE]).unwrap();
    e.git(
        &a,
        &[
            "notes",
            "--ref",
            "codegraph",
            "add",
            "-f",
            "-F",
            big.to_str().unwrap(),
            &sha,
        ],
    );
    e.git(&a, &["push", "-q", "-f", "origin", "refs/notes/codegraph"]);
    e.git(&a, &["update-ref", "-d", "refs/notes/codegraph"]);

    let repo = giraph::repo::marker::open(&a).unwrap().unwrap();
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let start = std::time::Instant::now();
    let f = giraph::sync::share::fetch(&repo, "origin").unwrap();
    let (peak, took) = (PEAK.load(Ordering::SeqCst) - before, start.elapsed());
    assert!(
        peak < 8 << 20,
        "fetch with a {SIZE}-byte note peaked at {peak} heap bytes"
    );
    assert!(took < std::time::Duration::from_secs(10), "fetch took {took:?}");
    assert!(f.lines.iter().any(|l| l.contains("notes: 1 written")), "{:?}", f.lines);
    let tag = e.tag(&graph, &sha).unwrap();
    assert_eq!(
        e.git(&a, &["notes", "--ref", "codegraph", "show", &sha]) + "\n",
        giraph::repo::write::note_body(&tag, &sha)
    );
}
