//! Batch B2 parity suite (US-006): ports of the pinned upstream extraction tests for Java, Kotlin,
//! Scala, Groovy, C#, F#, Swift, Dart, Smali, Apex, SOQL, and SOSL. See the `## Batch B2` section of
//! `PORTING.md` and design D4.

#[path = "parity_b2/cases.rs"]
mod cases;
#[path = "parity_b2/support.rs"]
mod support;
#[path = "parity_b2/tables.rs"]
mod tables;

use support::{Case, Disp, run};

#[test]
fn parity_b2_ported_cases() {
    let mut failures = Vec::new();
    let mut ran = 0;
    for c in cases::cases() {
        if let Disp::Port(f) = &c.disp {
            ran += 1;
            if let Err(e) = run(f.as_ref()) {
                failures.push(format!("{} {}: {e}", c.id, c.name));
            }
        }
    }
    eprintln!("ran {ran} ported cases");
    assert!(
        failures.is_empty(),
        "{} parity failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// Kept for the FAIL process: a parity bug gets an ignored test calling this.
#[allow(dead_code)]
fn bug_cases(bug_id: &str) {
    let mut failures = Vec::new();
    let mut n = 0;
    for c in cases::cases() {
        if let Disp::Bug(id, f) = &c.disp
            && *id == bug_id
        {
            n += 1;
            if let Err(e) = run(f.as_ref()) {
                failures.push(format!("{} {}: {e}", c.id, c.name));
            }
        }
    }
    assert!(n > 0, "no case is marked {bug_id}");
    assert!(
        failures.is_empty(),
        "{} of {n} {bug_id} cases fail:\n{}",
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

/// The section of `PORTING.md` for batch B2.
fn section() -> &'static str {
    let md = include_str!("../PORTING.md");
    md.split("\n## Batch B2\n")
        .nth(1)
        .expect("`## Batch B2` section in PORTING.md")
}

fn disposition(c: &Case) -> String {
    match &c.disp {
        Disp::Port(_) => "ported".to_owned(),
        Disp::Na(l, _) => format!("N/A({l})"),
        Disp::Bug(b, _) => format!("FAIL {b}"),
    }
}

/// Every case has a unique id, every N/A row has a reason letter and a justification, and the
/// inventory table of `PORTING.md` lists exactly the cases of the suite with their dispositions.
#[test]
fn inventory_equals_ported_plus_na_plus_bugs() {
    let cases = cases::cases();
    let (mut ported, mut na, mut bugs) = (0, 0, 0);
    let mut ids = std::collections::BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id.clone()), "duplicate id {}", c.id);
        match &c.disp {
            Disp::Port(_) => ported += 1,
            Disp::Na(letter, why) => {
                assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
                assert!(why.len() > 20, "{}: justification too short", c.id);
                na += 1;
            }
            Disp::Bug(id, _) => {
                assert!(id.starts_with("B2-"), "{}: bug id {id}", c.id);
                bugs += 1;
            }
        }
    }
    assert_eq!(cases.len(), ported + na + bugs);
    let sec = section().split("\n## ").next().unwrap();
    let count: usize = sec
        .lines()
        .find(|l| l.starts_with("Inventory count: "))
        .expect("`Inventory count:` line")
        .trim_start_matches("Inventory count: ")
        .trim()
        .parse()
        .expect("count");
    assert_eq!(count, cases.len(), "inventory count line");
    let table = sec.split("\n| Id |").nth(1).expect("inventory table");
    let rows: Vec<Vec<&str>> = table
        .lines()
        .skip(1)
        .filter(|l| l.starts_with("| ") && !l.starts_with("|---"))
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    assert_eq!(rows.len(), cases.len(), "inventory rows");
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    for r in &rows {
        assert_eq!(r.len(), 6, "row {r:?}");
        let c = by_id
            .get(r[0])
            .unwrap_or_else(|| panic!("PORTING.md row {} has no case", r[0]));
        assert_eq!(c.name, r[2], "{}: test name", r[0]);
        assert_eq!(c.lang, r[3], "{}: language", r[0]);
        assert_eq!(disposition(c), r[4], "{}: disposition", r[0]);
        if !matches!(c.disp, Disp::Na(..)) {
            assert_eq!(c.note, r[5], "{}: notes", r[0]);
        }
    }
}
