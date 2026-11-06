//! `rust-method-chain-callees`: a method call whose receiver is not a name
//! chain records the method name (design D1); a method call on a name chain
//! gives the chain joined by `.` without white space. No callee holds
//! source text. The `rustai` row gives the same rows (D2).
#![cfg(feature = "lang-rust")]

use gg_extract::{FileFacts, QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

const SRC: &str = "\
fn run(out: Out, xs: Vec<u8>, s: &str) {
    String::from_utf8_lossy(&out.stdout).trim().to_owned();
    xs.iter().map(conv);
    self.entries.clear();
    self.0.j();
    Foo::BAR.m();
    xs[0].len();
    x.await.poll();
    y?.g();
    s.parse::<u32>().ok();
    (a).h();
    m!().i();
    \"s\".len();
    fs::OpenOptions::new()
        .write(true)
        .open(p);
    xs.iter().map::<u8, _>(conv);
    f.defs
        .iter()
        .count();
    xs.iter().collect::<Vec<_>>();
    <T as Tr>::X.q();
    Vec::<u8>::X.r();
    crate::a::X.t();
    Self::X.u();
    u8::MAX.v();
    self.0.1.w();
    f.defs // the defs
        .iter()
        .next();
}
";

fn calls(f: &FileFacts) -> Vec<(&str, &str)> {
    f.calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect()
}

fn check(f: &FileFacts) {
    assert!(!f.parse_incomplete, "the source parses");
    // A chain records each call, outermost first. `.write(true)` records
    // nothing: `write` is a keyword of the row (design D1).
    assert_eq!(
        calls(f),
        vec![
            ("to_owned", "a.run"),
            ("trim", "a.run"),
            ("from_utf8_lossy", "a.run"),
            ("map", "a.run"),
            ("xs.iter", "a.run"),
            ("self.entries.clear", "a.run"),
            ("self.0.j", "a.run"),
            ("Foo::BAR.m", "a.run"),
            ("len", "a.run"),
            ("poll", "a.run"),
            ("g", "a.run"),
            ("ok", "a.run"),
            ("s.parse", "a.run"),
            ("h", "a.run"),
            ("i", "a.run"),
            ("m", "a.run"),
            ("len", "a.run"),
            ("open", "a.run"),
            ("new", "a.run"),
            ("map", "a.run"),
            ("xs.iter", "a.run"),
            ("count", "a.run"),
            ("f.defs.iter", "a.run"),
            ("collect", "a.run"),
            ("xs.iter", "a.run"),
            ("q", "a.run"),
            ("r", "a.run"),
            ("crate::a::X.t", "a.run"),
            ("Self::X.u", "a.run"),
            ("u8::MAX.v", "a.run"),
            ("self.0.1.w", "a.run"),
            ("next", "a.run"),
            ("f.defs.iter", "a.run"),
        ]
    );
    for c in &f.calls {
        assert!(
            !c.callee_name.contains(['(', '[', '"', '!', '?', '/']) && !c.callee_name.contains(char::is_whitespace),
            "callee holds source text: {:?}",
            c.callee_name
        );
    }
}

#[test]
fn rust_method_chains_record_method_names() {
    check(&extract("a.rs", SRC.as_bytes(), &QN).unwrap());
}

#[cfg(feature = "lang-rustai")]
#[test]
fn rustai_gives_the_same_rows() {
    check(&extract("a.rai", SRC.as_bytes(), &QN).unwrap());
}
