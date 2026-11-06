//! US-006 batch B3 parity suite: ports of the pinned upstream tests that extract JavaScript,
//! ArkTS, PHP, Ruby, Perl, Lua, Luau, Teal, Squirrel, or GDScript (codebase-memory-mcp
//! d4980ad7570b). The inventory of every case is the `## Batch B3` section of `PORTING.md`.
//!
//! - A *ported* case asserts the retained fields (definitions, calls, imports, usages) of the
//!   upstream test. An omitted assertion is named in the notes.
//! - A *N/A* case carries a reason letter and a justification (design D4): (a) dropped field,
//!   (b) upstream `lsp/` pass, (c) C memory, IO, environment, or the C store and pipeline.
//! - Run: `cargo test -p gg-extract --test parity_b3`.

#[path = "parity_b3/cases.rs"]
mod cases;
#[path = "parity_b3/cases_langs.rs"]
mod cases_langs;
#[path = "parity_b3/cases_na.rs"]
mod cases_na;
#[allow(dead_code)] // the shared helpers are a superset of what this suite uses
#[path = "parity/support.rs"]
mod support;
#[path = "parity_b3/tables.rs"]
mod tables;

use std::collections::BTreeMap;

use support::{Disp, run};

/// One upstream test (or table row) and what the port does with it.
pub struct B3Case {
    /// Unique, stable: `<file prefix>:<line>` of the test block or of the table row.
    pub id: String,
    pub name: String,
    /// The `LangSpec` row name that the case extracts (`javascript`, `php`, ...).
    pub lang: &'static str,
    pub disp: Disp,
    /// What the port omits from the upstream assertions; empty for a full port.
    pub note: &'static str,
}

pub fn port(id: &str, name: &str, lang: &'static str, f: impl Fn() + 'static) -> B3Case {
    B3Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang,
        disp: Disp::Port(Box::new(f)),
        note: "",
    }
}

/// A ported case that omits part of the upstream assertions.
pub fn port_note(id: &str, name: &str, lang: &'static str, note: &'static str, f: impl Fn() + 'static) -> B3Case {
    B3Case {
        note,
        ..port(id, name, lang, f)
    }
}

pub fn na(id: &str, name: &str, lang: &'static str, letter: char, why: &'static str) -> B3Case {
    B3Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

fn all_cases() -> Vec<B3Case> {
    let mut v = Vec::new();
    v.extend(cases::cases());
    v.extend(cases_langs::cases());
    v.extend(cases_na::cases());
    v
}

#[test]
fn parity_b3_ported_cases() {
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

/// The upstream test file that an id prefix names.
fn upstream_file(prefix: &str) -> &'static str {
    match prefix {
        "ext" => "test_extraction.c",
        "imp" => "test_extraction_imports.c",
        "inh" => "test_extraction_inheritance.c",
        "reg" => "test_grammar_regression.c",
        "gimp" => "test_grammar_imports.c",
        "lbl" => "test_grammar_labels.c",
        "lc" => "test_lang_contract.c",
        "gpb" => "test_grammar_probe_b.c",
        "gpc" => "test_grammar_probe_c.c",
        "so" => "test_stack_overflow.c",
        "pcov" => "test_parse_coverage.c",
        "lang" => "test_language.c",
        "ei" => "test_edge_imports.c",
        "par" => "test_parallel.c",
        "plsp" => "test_php_lsp.c",
        "dmp" => "test_doc_mentions_php.c",
        "dmperl" => "test_doc_mentions_perl.c",
        "es" => "test_edge_structural.c",
        "disc" => "test_discover.c",
        "reg2" => "test_registry.c",
        "ucfg" => "test_userconfig.c",
        "spawn" => "test_spawns.c",
        "pipe" => "test_pipeline.c",
        "mkc" => "test_matrix_known_classes.c",
        "mnc" => "test_matrix_new_constructs.c",
        "crc" => "test_call_reference_contract.c",
        "cv" => "test_conditional_variants.c",
        "tlsp" => "test_ts_lsp.c",
        "perllsp" => "test_perl_lsp.c",
        "infra" => "test_infrascan.c",
        "gpf" => "test_grammar_probe_f.c",
        other => panic!("unknown id prefix {other}"),
    }
}

fn row_of(c: &B3Case) -> String {
    let (prefix, line) = c.id.split_once(':').expect("id is <prefix>:<line>");
    let disp = match &c.disp {
        Disp::Port(_) => "ported".to_owned(),
        Disp::Na(l, _) => format!("N/A({l})"),
        Disp::Bug(b, _) => format!("FAIL {b}"),
    };
    let note = match &c.disp {
        Disp::Na(_, why) => (*why).to_owned(),
        _ => c.note.to_owned(),
    };
    format!(
        "| {} | {}:{} | {} | {} | {} | {} |",
        c.id,
        upstream_file(prefix),
        line.split('#').next().unwrap(),
        c.name,
        c.lang,
        disp,
        note
    )
}

/// The `## Batch B3` section of `PORTING.md` lists exactly the cases of the suite, with the same
/// disposition, language, and notes.
#[test]
fn inventory_matches_porting_md() {
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B3\n")
        .nth(1)
        .expect("PORTING.md has a `## Batch B3` section");
    let section = section.split("\n## ").next().unwrap();
    let section = section
        .split("\n### Inventory\n")
        .nth(1)
        .expect("`### Inventory` subsection");
    let rows: BTreeMap<&str, &str> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .map(|l| (l.trim_start_matches("| ").split(" | ").next().unwrap(), l))
        .collect();
    let cases = all_cases();
    let mut ids = std::collections::BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id.clone()), "duplicate id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
            assert!(why.len() > 20, "{}: justification too short", c.id);
        }
        let want = row_of(c);
        let got = rows
            .get(c.id.as_str())
            .unwrap_or_else(|| panic!("PORTING.md has no row for {}", c.id));
        assert_eq!(*got, want, "{}: PORTING.md row differs from the suite", c.id);
    }
    assert_eq!(rows.len(), cases.len(), "PORTING.md lists a case that the suite lacks");
}

/// A FAIL row of the inventory has an ignored test for its bug id (PARITY.md process).
#[test]
fn bugs_have_ignored_tests() {
    let src = include_str!("parity_b3.rs");
    for c in all_cases() {
        if let Disp::Bug(b, _) = &c.disp {
            assert!(
                src.contains(&format!("#[ignore = \"parity bug: {b}\"]")),
                "{}: no ignored test for {b}",
                c.id
            );
        }
    }
}

#[test]
fn harness_detects_failures() {
    assert!(run(&|| panic!("boom")).is_err());
    assert!(run(&|| {}).is_ok());
}
