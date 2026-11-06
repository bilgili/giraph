//! Resource budgets (deliberate deviation from upstream; see PORTING.md).

use std::time::{Duration, Instant};

use gg_simplecpp::{Exhausted, Options, preprocess_checked};

fn run(src: &str) -> (Result<bool, Exhausted>, Duration) {
    let t = Instant::now();
    let r = preprocess_checked(src.as_bytes(), "a.c", &Options::default()).map(|o| o.is_some());
    (r, t.elapsed())
}

fn chain(n: usize) -> String {
    let mut s = String::from("#define M0 x\n");
    for i in 1..n {
        s += &format!("#define M{i} M{}\n", i - 1);
    }
    s + &format!("M{}\n", n - 1)
}

fn check_chain_on_stack(stack: usize) {
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(|| {
            let (r, d) = run(&chain(100_000));
            assert_eq!(r, Err(Exhausted::Depth));
            assert!(d < Duration::from_secs(5), "{d:?}");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn deep_chain_8mib() {
    check_chain_on_stack(8 << 20);
}

#[test]
fn deep_chain_2mib() {
    check_chain_on_stack(2 << 20);
}

#[test]
fn moderate_chain_still_works() {
    let (r, _) = run(&chain(100));
    assert_eq!(r, Ok(true));
}

#[test]
fn exponential_expansion() {
    let mut s = String::from("#define A0 x\n");
    for i in 1..=64 {
        s += &format!("#define A{i} A{} A{}\n", i - 1, i - 1);
    }
    s += "A64\n";
    let (r, d) = run(&s);
    assert!(
        matches!(r, Err(Exhausted::Tokens | Exhausted::Expansions | Exhausted::Bytes)),
        "{r:?}"
    );
    assert!(d < Duration::from_secs(30), "{d:?}");
}

#[test]
fn deep_if_parens_finish_quickly() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let n = 400_000;
            let src = format!("#if {}1{}\nint x;\n#endif\n", "(".repeat(n), ")".repeat(n));
            let (r, d) = run(&src);
            assert!(r.is_ok() || r.is_err());
            assert!(d < Duration::from_secs(5), "{d:?}");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn nested_if_still_evaluates() {
    let src = "#if ((1+(2*3))==7 && (((0)) || (4>3)))\nyes\n#else\nno\n#endif\n";
    let o = preprocess_checked(src.as_bytes(), "a.c", &Options::default())
        .unwrap()
        .unwrap();
    let t = String::from_utf8(o.source).unwrap();
    assert!(t.contains("yes") && !t.contains("no"), "{t}");
}

/// One macro body pastes its argument 12,000 times. Every paste allocates
/// the joined text again, so `setstr` charges about n^2/2 * 4 bytes, well
/// past the 64 MiB budget. Before the fix `setstr` charged nothing and the
/// run finished with `Ok`.
#[test]
fn repeated_paste_exhausts_bytes() {
    let n = 12_000;
    let body = vec!["x"; n + 1].join("##");
    let src = format!("#define P(x) {body}\nP(abcd)\n");
    let (r1, d) = run(&src);
    assert_eq!(r1, Err(Exhausted::Bytes));
    assert!(d < Duration::from_secs(30), "{d:?}");
    // Deterministic: the same input stops on the same limit.
    assert_eq!(run(&src).0, r1);
}
