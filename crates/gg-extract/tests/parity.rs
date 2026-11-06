//! AC-18 parity suite: ports of the pinned upstream extraction tests (Python,
//! TypeScript, TSX). See `PARITY.md` and design D4.

#[path = "parity/cases_basic.rs"]
mod cases_basic;
#[path = "parity/cases_more.rs"]
mod cases_more;
#[path = "parity/cases_tables.rs"]
mod cases_tables;
#[path = "parity/support.rs"]
mod support;
#[path = "parity/tables.rs"]
mod tables;

use support::{Case, Disp, run};

fn all_cases() -> Vec<Case> {
    let mut v = Vec::new();
    v.extend(cases_basic::cases());
    v.extend(cases_more::cases());
    v.extend(cases_tables::cases());
    v
}

#[test]
fn parity_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = &c.disp
            && let Err(e) = run(f.as_ref())
        {
            failures.push(format!("{} {}: {e}", c.id, c.name));
        }
    }
    assert!(
        failures.is_empty(),
        "{} parity failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// Kept for the PARITY.md FAIL process: a future parity bug gets an ignored test calling this.
#[allow(dead_code)]
fn bug_cases(bug_id: &str) {
    let mut failures = Vec::new();
    let mut n = 0;
    for c in all_cases() {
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

/// One row of the inventory table of `PARITY.md`.
struct Row {
    id: String,
    name: String,
    lang: String,
    disp: String,
    note: String,
}

fn inventory_rows() -> Vec<Row> {
    let md = include_str!("../PARITY.md");
    let section = md.split("\n## Inventory\n").nth(1).expect("inventory section");
    let section = section.split("\n## ").next().unwrap();
    section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .map(|l| {
            let c: Vec<&str> = l.trim_matches('|').split(" | ").map(str::trim).collect();
            assert_eq!(c.len(), 6, "row {l}");
            Row {
                id: c[0].to_owned(),
                name: c[2].to_owned(),
                lang: c[3].to_owned(),
                disp: c[4].to_owned(),
                note: c[5].to_owned(),
            }
        })
        .collect()
}

fn md_count(label: &str) -> usize {
    let md = include_str!("../PARITY.md");
    let line = md
        .lines()
        .find(|l| l.starts_with(label))
        .unwrap_or_else(|| panic!("no `{label}` line"));
    line.rsplit(": ").next().unwrap().trim().parse().expect("count")
}

/// Task 6.4: the inventory count equals ported + N/A + parity-bug cases, every N/A row has a
/// reason letter and a justification, and `PARITY.md` lists exactly the cases of the suite.
#[test]
fn inventory_equals_ported_plus_na_plus_bugs() {
    let cases = all_cases();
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
                assert!(id.starts_with("PB-"), "{}: bug id {id}", c.id);
                bugs += 1;
            }
        }
    }
    let rows = inventory_rows();
    assert_eq!(rows.len(), md_count("Inventory count"), "inventory count line");
    assert_eq!(
        rows.len(),
        ported + na + bugs,
        "inventory count = ported + N/A + parity-bug"
    );
    assert_eq!(cases.len(), ported + na + bugs);
    // PARITY.md and the suite list the same cases, with the same disposition.
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    assert_eq!(rows.len(), by_id.len());
    for Row {
        id,
        name,
        lang,
        disp,
        note,
    } in &rows
    {
        let c = by_id
            .get(id.as_str())
            .unwrap_or_else(|| panic!("PARITY.md row {id} has no case"));
        assert_eq!(&c.name, name, "{id}: test name");
        let want_lang = match c.lang {
            support::Lang::Py => "Python",
            support::Lang::Ts => "TypeScript",
            support::Lang::Tsx => "TSX",
        };
        assert_eq!(lang, want_lang, "{id}: language");
        if !matches!(c.disp, Disp::Na(..)) {
            assert_eq!(note, support::note(id), "{id}: notes");
        }
        let want = match &c.disp {
            Disp::Port(_) => "ported".to_owned(),
            Disp::Na(l, _) => format!("N/A({l})"),
            Disp::Bug(b, _) => format!("FAIL {b}"),
        };
        assert_eq!(disp, &want, "{id}: disposition");
    }
    for r in rows.iter().filter(|r| r.disp.starts_with("N/A")) {
        assert!(
            matches!(r.disp.as_str(), "N/A(a)" | "N/A(b)" | "N/A(c)"),
            "{}: N/A row without reason letter",
            r.id
        );
    }
}

/// Every FAIL row of `PARITY.md` has an ignored test for its bug id, and every JavaScript item is
/// counted and has the same id and disposition in the batch B3 inventory of `PORTING.md`.
#[test]
fn bugs_have_ignored_tests_and_js_is_counted() {
    let src = include_str!("parity.rs");
    for Row { id, disp, .. } in inventory_rows().iter().filter(|r| r.disp.starts_with("FAIL")) {
        let bug = disp.trim_start_matches("FAIL ");
        assert!(
            src.contains(&format!("#[ignore = \"parity bug: {bug}\"]")),
            "{id}: no ignored test for {bug}"
        );
    }
    let md = include_str!("../PARITY.md");
    let tail = md
        .split("\n## JavaScript: covered by the batch B3 suite\n")
        .nth(1)
        .expect("JavaScript section");
    let porting = include_str!("../PORTING.md");
    let b3 = porting.split("\n## Batch B3\n").nth(1).expect("Batch B3 section");
    let items: Vec<&str> = tail.lines().filter(|l| l.starts_with("| test_")).collect();
    for l in &items {
        let c: Vec<&str> = l.trim_matches('|').split(" | ").map(str::trim).collect();
        let (head, disp) = (
            format!("| {} | {} | ", c[2], c[0]),
            format!(" | javascript | {} |", c[3]),
        );
        assert!(
            b3.lines().any(|r| r.starts_with(&head) && r.contains(&disp)),
            "PORTING.md Batch B3 has no javascript row {} ({}) with disposition {}",
            c[2],
            c[0],
            c[3]
        );
    }
    assert_eq!(items.len(), md_count("JavaScript items in the B3 suite"));
}
