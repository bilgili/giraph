//! `giraph report` (add-orientation-report D6): the command, its exit codes,
//! and the rule that it never writes the graph repository.
#![cfg(unix)]

mod common;

use std::fs;

use common::{Env, write};

fn fixture(e: &Env) -> (std::path::PathBuf, std::path::PathBuf) {
    let src = e.bare_source();
    write(&src, "a.py", "from b import g\n\ndef f():\n    g()\n    missing()\n");
    write(&src, "b.py", "def g():\n    return 1\n");
    e.commit(&src, "c0");
    let graph = e.init(&src);
    (src, graph)
}

fn run(e: &Env, src: &std::path::Path, args: &[&str]) -> std::process::Output {
    let mut a = vec!["report"];
    a.extend_from_slice(args);
    e.giraph(src, &a, &[])
}

#[test]
fn page_is_deterministic_and_has_six_sections() {
    let e = Env::new();
    let (src, graph) = fixture(&e);
    let before = e.git(&graph, &["rev-parse", "--all"]);
    let (a, b) = (run(&e, &src, &[]), run(&e, &src, &[]));
    assert!(a.status.success(), "{}", String::from_utf8_lossy(&a.stderr));
    assert_eq!(a.stdout, b.stdout);
    let page = String::from_utf8(a.stdout).unwrap();
    for s in [
        "Summary",
        "Hubs",
        "Cycles",
        "Communities",
        "Bridges",
        "Suggested questions",
    ] {
        assert!(page.contains(&format!("\n## {s}\n")), "{s}: {page}");
    }
    assert!(page.len() <= 16_000);
    assert_eq!(
        before,
        e.git(&graph, &["rev-parse", "--all"]),
        "the command wrote the graph repository"
    );
}

#[test]
fn rev_and_output_file() {
    let e = Env::new();
    let (src, graph) = fixture(&e);
    let head = e.git(&src, &["rev-parse", "HEAD"]);
    let out = e.root().join("report.md");
    let o = run(&e, &src, &["--rev", &head, "-o", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stdout.is_empty());
    let file = fs::read_to_string(&out).unwrap();
    assert_eq!(file.as_bytes(), run(&e, &src, &[]).stdout.as_slice());
    assert!(file.contains(&format!("Source `{head}`")), "{file}");
    assert!(
        fs::read_dir(e.root())
            .unwrap()
            .all(|d| !d.unwrap().file_name().to_string_lossy().contains(".giraph-tmp"))
    );
    // A path inside the graph repository is refused.
    let inside = graph.join("report.md");
    let o = run(&e, &src, &["-o", inside.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!inside.exists());
}

#[test]
fn errors_and_exit_codes() {
    let e = Env::new();
    let (src, _) = fixture(&e);
    write(&src, "c.py", "def c():\n    pass\n");
    e.commit_nohook(&src, "untagged");
    let o = run(&e, &src, &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("no graph commit for"),
        "{:?}",
        o
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("giraph backfill"));
    let o = run(&e, &src, &["--rev", "nope"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("unknown revision nope"));
    for bad in [&["--rev"][..], &["--nope"], &["-o"]] {
        let o = run(&e, &src, bad);
        assert_eq!(o.status.code(), Some(2), "{bad:?}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("usage: giraph report"));
    }
}
