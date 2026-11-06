//! Batch B4 parity suite (US-006): ports of the pinned upstream extraction tests for Rust, Zig,
//! Odin, Hare, Crystal, Pony, Go, go.mod, Go templates, templ, Elixir, Erlang, and Gleam. See
//! `PORTING.md`, "Batch B4", for the inventory and the dispositions. The helpers copy
//! `tests/parity/support.rs` in minimal form.

#[path = "parity_b4/cases_ext.rs"]
mod cases_ext;
#[path = "parity_b4/cases_groups.rs"]
mod cases_groups;
#[path = "parity_b4/cases_tables.rs"]
mod cases_tables;
#[path = "parity_b4/support.rs"]
mod support;

use std::collections::BTreeSet;

use support::{Case, Disp, run};

fn all_cases() -> Vec<Case> {
    let mut v = Vec::new();
    v.extend(cases_ext::cases());
    v.extend(cases_tables::cases());
    v.extend(cases_groups::cases());
    v
}

#[test]
fn parity_b4_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = &c.disp
            && let Err(e) = run(f.as_ref())
        {
            failures.push(format!("{} {} ({}): {e}", c.id, c.name, c.lang));
        }
    }
    assert!(
        failures.is_empty(),
        "{} parity failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn harness_detects_failures() {
    assert!(run(&|| panic!("boom")).is_err());
    assert!(run(&|| assert_eq!(1, 2)).is_err());
    assert!(run(&|| {}).is_ok());
}

#[test]
fn inventory_ids_are_unique_and_every_na_names_a_reason() {
    let cases = all_cases();
    let mut seen = BTreeSet::new();
    for c in &cases {
        assert!(seen.insert(c.id.clone()), "duplicate case id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason {letter}", c.id);
            assert!(!why.is_empty(), "{}: empty justification", c.id);
        }
    }
}

#[test]
fn every_linked_b4_language_has_a_ported_case() {
    let cases = all_cases();
    for lang in [
        "go",
        "rust",
        "zig",
        "odin",
        "hare",
        "pony",
        "gleam",
        "elixir",
        "erlang",
        "gomod",
        "gotemplate",
    ] {
        assert!(
            cases.iter().any(|c| c.lang == lang && matches!(c.disp, Disp::Port(_))),
            "no ported case for {lang}"
        );
    }
}

/// `PORTING.md` ("Batch B4") records the disposition counts. The Crystal rows need the heavy
/// feature, so the document holds one line for the default build and one for `all-languages`.
#[test]
fn inventory_counts_match_porting_md() {
    let cases = all_cases();
    let (mut p, mut a, mut b, mut c) = (0, 0, 0, 0);
    for case in &cases {
        match &case.disp {
            Disp::Port(_) => p += 1,
            Disp::Na('a', _) => a += 1,
            Disp::Na('b', _) => b += 1,
            Disp::Na(_, _) => c += 1,
        }
    }
    let got = format!("ported={p} na_a={a} na_b={b} na_c={c} total={}", cases.len());
    let key = if cfg!(feature = "lang-crystal") {
        "B4 counts all-languages: "
    } else {
        "B4 counts default: "
    };
    let doc = include_str!("../PORTING.md");
    let line = doc
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap_or_else(|| panic!("PORTING.md has no line that starts with {key:?}"));
    assert_eq!(line.trim(), got, "PORTING.md and tests/parity_b4 disagree");
}
