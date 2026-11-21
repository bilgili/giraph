//! add-document-ingest: `giraph docs` with a fake extractor (task 3.3), the
//! hook and watcher trigger lines (tasks 2.6, 2.7), the queue drain with
//! the livelock and orphan cases, and the tools through `giraph q`.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::{Daemon, Env, WAIT, alive, state_dir, wait_until, write};
use serde_json::Value;

/// The fake extractor. It counts each request in `$FAKE/count`. The
/// version is the text of `$FAKE/version`. An extract answer depends on the
/// path: `fail` exits 1 (until `$FAKE/heal` exists), `hang` writes its pid
/// and sleeps, `big` writes 2 MiB, and `$FAKE/answer-version` overrides the
/// version of an extract answer.
const FAKE: &str = r#"#!/bin/sh
req=$(cat)
op=$(printf '%s' "$req" | sed -n 's/.*"op":"\([a-z]*\)".*/\1/p')
echo "$op" >> "$FAKE/count"
v=$(cat "$FAKE/version")
if [ "$op" = version ]; then printf '{"version": "%s"}' "$v"; exit 0; fi
path=$(printf '%s' "$req" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
[ -f "$FAKE/answer-version" ] && v=$(cat "$FAKE/answer-version")
case "$path" in
  *fail*) if [ ! -f "$FAKE/heal" ]; then echo "model refused $path" >&2; exit 1; fi ;;
  *hang*) echo $$ > "$FAKE/hang.pid"; sleep 300 ;;
  *big*) echo "too much" >&2; head -c 2097152 /dev/zero | tr '\0' 'x'; exit 0 ;;
esac
printf '{"version": "%s", "concepts": [{"name": "Fold cache", "summary": "About %s", "span": [1, 2], "mentions": ["cache::FoldCache()", "parse_config"]}, {"name": "Fold cache", "summary": "About %s", "span": [1, 2], "mentions": ["cache::FoldCache()", "parse_config"]}]}' "$v" "$path" "$path"
"#;

struct Src {
    src: PathBuf,
    fake: PathBuf,
}

/// A source with `docs/design.md`, `a.py` (class `FoldCache`, function
/// `parse_config`), and `notes/b.md`, initialized, with the fake extractor
/// configured when `key`.
fn source(e: &Env, key: bool) -> Src {
    let src = e.bare_source();
    write(&src, "docs/design.md", "# Design\n\nThe fold cache.\n");
    write(&src, "notes/b.md", "# Notes\n");
    write(
        &src,
        "a.py",
        "class FoldCache:\n    pass\n\ndef parse_config():\n    return 1\n",
    );
    e.commit(&src, "one");
    e.init(&src);
    let fake = e.root().join("fake");
    fs::create_dir(&fake).unwrap();
    fs::write(fake.join("fake.sh"), FAKE).unwrap();
    fs::write(fake.join("version"), "fake 1").unwrap();
    if key {
        set_key(e, &src, &fake);
    }
    Src { src, fake }
}

fn set_key(e: &Env, src: &Path, fake: &Path) {
    let line = format!("FAKE={} sh {}/fake.sh", fake.display(), fake.display());
    e.git(src, &["config", "giraph.docExtractor", &line]);
}

fn docs(e: &Env, s: &Src, args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut a = vec!["docs"];
    a.extend_from_slice(args);
    let out = e.giraph(&s.src, &a, env);
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

fn requests(s: &Src) -> Vec<String> {
    fs::read_to_string(s.fake.join("count"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn store(e: &Env) -> PathBuf {
    e.root().join("src-graph/.git/giraph/docs/v1")
}

/// The entry files of the store: `<fp>/<blob>.json`.
fn entries(e: &Env) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for d in fs::read_dir(store(e)).into_iter().flatten().flatten() {
        if d.path().is_dir() && d.file_name() != "tmp" {
            for f in fs::read_dir(d.path()).unwrap().flatten() {
                if f.path().extension().is_some_and(|x| x == "json") {
                    v.push(f.path());
                }
            }
        }
    }
    v.sort();
    v
}

fn markers(e: &Env) -> usize {
    fs::read_dir(store(e))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|d| d.path().is_dir())
        .flat_map(|d| fs::read_dir(d.path()).unwrap().flatten())
        .filter(|f| f.path().extension().is_some_and(|x| x == "failed"))
        .count()
}

fn q(e: &Env, s: &Src, args: &[&str]) -> Value {
    let mut a = vec!["q"];
    a.extend_from_slice(args);
    a.extend(["--format", "json"]);
    let out = e.giraph(&s.src, &a, &[]);
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("q {args:?}: {}", String::from_utf8_lossy(&out.stderr)))
}

fn queued(src: &Path) -> Vec<String> {
    let d = state_dir(src);
    ["docs.queue.draining", "docs.queue"]
        .iter()
        .flat_map(|n| {
            fs::read_to_string(d.join(n))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn no_extractor_is_an_error() {
    let e = Env::new();
    let s = source(&e, false);
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(!ok);
    assert!(
        text.contains("no document extractor: set git config giraph.docExtractor"),
        "{text}"
    );
    let out = e.giraph(&s.src, &["docs", "--bogus"], &[]);
    assert_eq!(out.status.code(), Some(2), "a usage error");
}

#[test]
fn docs_writes_one_entry_per_blob_and_a_second_run_only_probes() {
    let e = Env::new();
    let s = source(&e, true);
    let before = e.giraph(&s.src, &["index", ".", "--rev", "HEAD"], &[]).stdout;
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(ok, "{text}");
    assert!(
        text.contains("new extractor fingerprint: 2 documents to extract"),
        "{text}"
    );
    assert!(text.contains("extracted 2, cached 0, skipped 0, failed 0"), "{text}");
    assert_eq!(requests(&s), ["version", "extract", "extract"]);
    let files = entries(&e);
    assert_eq!(files.len(), 2);
    // The identical concepts of the answer are one concept.
    let entry: Value = serde_json::from_slice(&fs::read(&files[0]).unwrap()).unwrap();
    assert_eq!(entry["concepts"].as_array().unwrap().len(), 1);
    assert_eq!(entry["schema"], 1);
    let current = fs::read_to_string(store(&e).join("current")).unwrap();
    assert!(current.ends_with(" fake 1\n"), "{current}");

    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(ok, "{text}");
    assert!(text.contains("extracted 0, cached 2"), "{text}");
    assert_eq!(requests(&s).len(), 4, "the second run sends only the version request");

    // The same blob in a new commit: no extract request.
    write(&s.src, "c.py", "x = 1\n");
    e.commit(&s.src, "two");
    let (ok, _) = docs(&e, &s, &[], &[]);
    assert!(ok);
    assert_eq!(requests(&s).len(), 5);
    // The graph does not change.
    let after = e.giraph(&s.src, &["index", ".", "--rev", "HEAD~1"], &[]).stdout;
    assert_eq!(before, after);

    // The tools: search, the node direction, the concept direction.
    let r = q(&e, &s, &["doc_search", "query=FOLD"]);
    let items = r["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{r}");
    assert_eq!(items[0]["paths"][0], "docs/design.md");
    assert_eq!(r["coverage"]["extracted"], 2);
    assert!(r.get("reason").is_none());
    let found = q(&e, &s, &["search_nodes", "query=FoldCache", "field=name", "mode=exact"]);
    let id = found["items"][0]["id"].as_str().unwrap().to_owned();
    let r = q(&e, &s, &["doc_links", &format!("node={id}")]);
    assert_eq!(r["items"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["items"][0]["span"], serde_json::json!([1, 2]));
    assert_eq!(r["items"][0]["strength"], "unproven");
    let key = r["items"][0]["concept"].as_str().unwrap().to_owned();
    let r = q(&e, &s, &["doc_links", &format!("concept={key}")]);
    let m = r["mentions"].as_array().unwrap();
    assert_eq!(m[0]["mention"], "cache::FoldCache()");
    assert_eq!(m[0]["nodes"][0]["name"], "FoldCache", "{r}");
    assert_eq!(m[1]["nodes"][0]["name"], "parse_config");
    // A File node is no link target.
    let file = q(
        &e,
        &s,
        &["search_nodes", "--json", r#"{"query": "a.py", "kinds": ["File"]}"#],
    );
    let fid = file["items"][0]["id"].as_str().unwrap().to_owned();
    let r = q(&e, &s, &["doc_links", &format!("node={fid}")]);
    assert!(
        r["items"].as_array().unwrap().is_empty() && r["reason"].is_string(),
        "{r}"
    );

    // The rename: no node for the old name.
    write(
        &s.src,
        "a.py",
        "class FoldCache:\n    pass\n\ndef load_config():\n    return 1\n",
    );
    e.commit(&s.src, "rename");
    let r = q(&e, &s, &["doc_links", &format!("concept={key}")]);
    assert!(r["mentions"][1]["nodes"].as_array().unwrap().is_empty(), "{r}");

    // An uncommitted edit of a document does not change the result.
    write(&s.src, "docs/design.md", "# Other\n");
    let r = q(&e, &s, &["doc_search", "query=fold"]);
    assert_eq!(r["items"].as_array().unwrap().len(), 2);

    // An extractor upgrade: the old entries serve, and stale counts them.
    fs::write(s.fake.join("version"), "fake 2").unwrap();
    fs::write(s.fake.join("answer-version"), "fake 1").unwrap();
    e.git(&s.src, &["checkout", "--", "docs/design.md"]);
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(!ok && text.contains("new extractor fingerprint"), "{text}");
    let r = q(&e, &s, &["doc_search", "query=fold"]);
    assert_eq!(r["items"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["coverage"]["stale"], 2, "{r}");
}

#[test]
fn empty_store_gives_a_reason() {
    let e = Env::new();
    let s = source(&e, false);
    let r = q(&e, &s, &["doc_search", "query=fold"]);
    assert!(r["items"].as_array().unwrap().is_empty());
    assert_eq!(r["reason"], "no document entries; run giraph docs");
    assert_eq!(r["coverage"]["documents"], 2);
}

#[test]
fn a_failed_document_gets_a_marker_and_the_next_run_retries_it() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, "docs/fail.md", "x\n");
    e.commit(&s.src, "two");
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(!ok);
    assert!(
        text.contains("docs/fail.md") && text.contains("model refused docs/fail.md"),
        "{text}"
    );
    assert!(text.contains("extracted 2, cached 0, skipped 0, failed 1"), "{text}");
    assert_eq!(entries(&e).len(), 2);
    assert_eq!(markers(&e), 1);
    fs::write(s.fake.join("heal"), "").unwrap();
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(ok, "{text}");
    assert_eq!(entries(&e).len(), 3);
    assert_eq!(markers(&e), 0, "the entry write deletes the marker");
}

#[test]
fn a_hang_ends_with_its_process_tree_and_a_big_answer_is_refused() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, "docs/hang.md", "x\n");
    write(&s.src, "docs/big.md", "x\n");
    e.commit(&s.src, "two");
    let start = Instant::now();
    let (ok, text) = docs(&e, &s, &[], &[("GIRAPH_DOCS_TIMEOUT_MS", "2000")]);
    assert!(!ok);
    assert!(start.elapsed() < Duration::from_secs(30), "{:?}", start.elapsed());
    assert!(text.contains("no answer within"), "{text}");
    assert!(text.contains("over 1 MiB") && text.contains("too much"), "{text}");
    let pid: u32 = fs::read_to_string(s.fake.join("hang.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(wait_until(WAIT, || !alive(pid)), "the hung extractor stays");
    assert_eq!(entries(&e).len(), 2);
}

#[test]
fn a_version_change_during_the_run_writes_no_entry() {
    let e = Env::new();
    let s = source(&e, true);
    fs::write(s.fake.join("answer-version"), "fake 9").unwrap();
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(!ok);
    assert!(text.contains("extractor version changed during the run"), "{text}");
    assert!(entries(&e).is_empty());
}

#[test]
fn lfs_pointers_and_large_documents_are_skipped() {
    let e = Env::new();
    let s = source(&e, true);
    write(
        &s.src,
        "paper.pdf",
        "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 1\n",
    );
    fs::write(s.src.join("huge.txt"), vec![b'a'; 9 << 20]).unwrap();
    e.commit(&s.src, "two");
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(ok, "{text}");
    assert!(text.contains("skipped 2, failed 0"), "{text}");
    assert!(
        text.contains("Git LFS pointer") && text.contains("over 8 MiB"),
        "{text}"
    );
    assert_eq!(requests(&s).iter().filter(|r| *r == "extract").count(), 2);
}

/// Merge wiring (add-index-exclude-file with add-document-ingest): the
/// `.giraphignore` of the commit removes documents from `giraph docs`.
#[test]
fn the_exclude_file_removes_documents() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, ".giraphignore", "notes/\n");
    e.commit(&s.src, "two");
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(ok, "{text}");
    assert!(text.contains("extracted 1, cached 0, skipped 0, failed 0"), "{text}");
    assert_eq!(requests(&s), ["version", "extract"]);
}

/// Merge wiring: `repo::read::blob` (through `GitTree::blob_limited`) is
/// the one size-first reader. Over the limit it gives the size only; the
/// next read starts a new batch and still works.
#[test]
fn blob_limited_reads_at_most_the_limit_and_recovers() {
    use giraph::repo::read::Limited;
    let e = Env::new();
    let s = source(&e, false);
    let head = e.git(&s.src, &["rev-parse", "HEAD"]);
    let tree = giraph::repo::tree::GitTree::open(&s.src, &head).unwrap();
    let oid = tree.blobs()["docs/design.md"].clone();
    let body = b"# Design\n\nThe fold cache.\n".to_vec();
    let n = body.len() as u64;
    assert_eq!(tree.blob_limited(&oid, n).unwrap(), Limited::Bytes(body.clone()));
    assert_eq!(tree.blob_limited(&oid, n - 1).unwrap(), Limited::Over(n));
    assert_eq!(tree.blob_limited(&oid, n).unwrap(), Limited::Bytes(body));
}

#[test]
fn two_runs_at_once_leave_whole_entries_and_no_temporary_file() {
    let e = Env::new();
    let s = source(&e, true);
    let spawn = || {
        e.cmd(env!("CARGO_BIN_EXE_giraph"), &s.src)
            .arg("docs")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let (mut a, mut b) = (spawn(), spawn());
    assert!(a.wait().unwrap().success() && b.wait().unwrap().success());
    for f in entries(&e) {
        let v: Value = serde_json::from_slice(&fs::read(f).unwrap()).unwrap();
        assert_eq!(v["concepts"].as_array().unwrap().len(), 1);
    }
    assert_eq!(fs::read_dir(store(&e).join("tmp")).unwrap().count(), 0);
}

#[test]
fn hooks_append_trigger_lines_only_with_the_key() {
    let e = Env::new();
    let s = source(&e, false);
    write(&s.src, "x.md", "x\n");
    e.commit(&s.src, "no key");
    assert!(!state_dir(&s.src).join("docs.queue").exists());
    // A blank key is no key.
    e.git(&s.src, &["config", "giraph.docExtractor", " "]);
    write(&s.src, "x2.md", "x\n");
    e.commit(&s.src, "blank key");
    assert!(!state_dir(&s.src).join("docs.queue").exists());
    set_key(&e, &s.src, &s.fake);
    write(&s.src, "y.md", "y\n");
    let head = e.commit(&s.src, "with key");
    assert_eq!(queued(&s.src), [head]);
    // A branch checkout appends a line; a file checkout does not.
    e.git(&s.src, &["checkout", "-q", "-b", "side"]);
    assert_eq!(queued(&s.src).len(), 2);
    e.git(&s.src, &["checkout", "-q", "--", "y.md"]);
    assert_eq!(queued(&s.src).len(), 2);
    // A rebase of three commits: the post-rewrite hook appends one line.
    // With all hooks, the sequencer also runs post-checkout (flag 1) and
    // post-commit for each pick, and each of them appends a line too; so
    // only post-rewrite is installed for this rebase.
    for i in 0..3 {
        write(&s.src, &format!("r{i}.md"), "r\n");
        e.commit(&s.src, &format!("r{i}"));
    }
    let hooks = s.src.join(e.git(&s.src, &["rev-parse", "--git-path", "hooks"]));
    let only = e.root().join("only-rewrite");
    fs::create_dir(&only).unwrap();
    fs::copy(hooks.join("post-rewrite"), only.join("post-rewrite")).unwrap();
    let before = queued(&s.src).len();
    let path = format!("core.hooksPath={}", only.display());
    e.git(&s.src, &["-c", &path, "rebase", "-q", "--force-rebase", "HEAD~3"]);
    let lines = queued(&s.src);
    let head = e.git(&s.src, &["rev-parse", "HEAD"]);
    assert_eq!(lines.len(), before + 1, "post-rewrite appends one line: {lines:?}");
    assert_eq!(lines.last(), Some(&head), "the line names the new HEAD");
}

#[test]
fn an_unreadable_blob_gets_a_marker_and_the_drain_goes_on() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, "docs/gone.md", "an object that goes away\n");
    let head = e.commit(&s.src, "two");
    let blob = e.git(&s.src, &["rev-parse", "HEAD:docs/gone.md"]);
    fs::remove_file(s.src.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
    fs::write(state_dir(&s.src).join("docs.queue"), format!("{head}\n")).unwrap();
    let (ok, text) = docs(&e, &s, &["--queue"], &[]);
    assert!(ok, "{text}");
    assert!(text.contains("cannot read the blob"), "{text}");
    assert!(queued(&s.src).is_empty(), "the queue drains");
    assert_eq!(entries(&e).len(), 2, "the documents after the blob are extracted");
    assert_eq!(markers(&e), 1);
    // `giraph docs` counts it as a failure and goes on.
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(
        !ok && text.contains("extracted 0, cached 2, skipped 0, failed 1"),
        "{text}"
    );
}

#[test]
fn the_drain_skips_lines_without_the_key_and_keeps_them_when_the_version_request_fails() {
    let e = Env::new();
    let s = source(&e, false);
    let head = e.git(&s.src, &["rev-parse", "HEAD"]);
    let d = state_dir(&s.src);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("docs.queue"), format!("{head}\n{head}\n")).unwrap();
    let (ok, text) = docs(&e, &s, &["--queue"], &[]);
    assert!(ok, "{text}");
    assert!(text.contains("skipped 2"), "{text}");
    assert!(queued(&s.src).is_empty());
    // A failed version request: Transient, the sealed file stays.
    set_key(&e, &s.src, &s.fake);
    fs::write(s.fake.join("version"), "").unwrap();
    fs::write(d.join("docs.queue"), format!("{head}\n")).unwrap();
    let (ok, text) = docs(&e, &s, &["--queue"], &[]);
    assert!(!ok, "{text}");
    assert!(text.contains("the version request failed"), "{text}");
    assert!(d.join("docs.queue.draining").exists());
    assert_eq!(queued(&s.src), [head]);
    assert!(entries(&e).is_empty());
}

#[test]
fn a_deleted_store_is_extracted_again() {
    let e = Env::new();
    let s = source(&e, true);
    assert!(docs(&e, &s, &[], &[]).0);
    fs::remove_dir_all(store(&e).parent().unwrap()).unwrap();
    let r = q(&e, &s, &["doc_search", "query=fold"]);
    assert_eq!(r["reason"], "no document entries; run giraph docs", "{r}");
    let (ok, text) = docs(&e, &s, &[], &[]);
    assert!(ok && text.contains("extracted 2, cached 0"), "{text}");
    let r = q(&e, &s, &["doc_search", "query=fold"]);
    assert_eq!(r["items"].as_array().unwrap().len(), 2, "{r}");
}

#[test]
fn the_drain_extracts_head_once_for_many_lines_and_a_hang_cannot_livelock_it() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, "docs/hang.md", "x\n");
    e.commit(&s.src, "two");
    let head = e.git(&s.src, &["rev-parse", "HEAD"]);
    let d = state_dir(&s.src);
    fs::write(d.join("docs.queue"), format!("{head}\n").repeat(20)).unwrap();
    let env = [("GIRAPH_DOCS_TIMEOUT_MS", "1000")];
    let (ok, text) = docs(&e, &s, &["--queue"], &env);
    assert!(ok, "{text}");
    assert!(text.contains("drained 20 lines"), "{text}");
    assert!(queued(&s.src).is_empty());
    assert_eq!(entries(&e).len(), 2);
    assert_eq!(markers(&e), 1);
    assert_eq!(requests(&s).iter().filter(|r| *r == "extract").count(), 3);
    // The next drain skips the blob with a fresh marker.
    fs::write(d.join("docs.queue"), format!("{head}\n")).unwrap();
    let (ok, _) = docs(&e, &s, &["--queue"], &env);
    assert!(ok);
    assert_eq!(requests(&s).iter().filter(|r| *r == "extract").count(), 3);
}

#[test]
fn a_killed_drain_leaves_no_extractor() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, "docs/hang.md", "x\n");
    let head = e.commit(&s.src, "two");
    fs::write(state_dir(&s.src).join("docs.queue"), format!("{head}\n")).unwrap();
    let mut child = e
        .cmd(env!("CARGO_BIN_EXE_giraph"), &s.src)
        .args(["docs", "--queue"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_until(WAIT, || s.fake.join("hang.pid").exists()));
    let pid: u32 = wait_pid(&s.fake.join("hang.pid"));
    assert!(alive(pid));
    std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    child.wait().unwrap();
    assert!(
        wait_until(Duration::from_secs(5), || !alive(pid)),
        "the extractor outlived the drain"
    );
    assert_eq!(queued(&s.src), [head], "the line stays");
    // The entry of the document before the hang stays, and the next child
    // extracts only the missing documents.
    assert_eq!(entries(&e).len(), 1);
    let (ok, text) = docs(&e, &s, &["--queue"], &[("GIRAPH_DOCS_TIMEOUT_MS", "1000")]);
    assert!(ok, "{text}");
    assert!(queued(&s.src).is_empty());
    assert_eq!((entries(&e).len(), markers(&e)), (2, 1));
    // design.md and hang.md in the first child, hang.md and b.md in the next.
    assert_eq!(requests(&s).iter().filter(|r| *r == "extract").count(), 4);
}

fn wait_pid(p: &Path) -> u32 {
    let mut pid = 0;
    assert!(wait_until(WAIT, || {
        pid = fs::read_to_string(p)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        pid > 0
    }));
    pid
}

#[test]
fn the_watcher_queues_a_head_that_no_hook_reports() {
    let e = Env::new();
    let s = source(&e, true);
    write(&s.src, "docs/new.md", "# New\n");
    let two = e.commit_nohook(&s.src, "two");
    e.git(&s.src, &["reset", "-q", "--hard", "HEAD~1"]);
    let _d = Daemon::start(&e, &s.src, &[]);
    // `reset --hard` runs no hook; the watcher cycle appends the trigger.
    e.git(&s.src, &["reset", "-q", "--hard", &two]);
    assert!(
        wait_until(WAIT, || entries(&e).len() == 3),
        "no entry for the new document: {:?}",
        entries(&e)
    );
}

#[test]
fn the_watcher_drains_the_document_queue() {
    let e = Env::new();
    let s = source(&e, true);
    let _d = Daemon::start(&e, &s.src, &[]);
    write(&s.src, "docs/new.md", "# New\n");
    e.commit(&s.src, "two");
    assert!(
        wait_until(WAIT, || entries(&e).len() == 3),
        "no entry for the new document: {:?}",
        entries(&e)
    );
    assert!(wait_until(WAIT, || queued(&s.src).is_empty()));
}
