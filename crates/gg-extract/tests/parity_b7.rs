//! Batch B7 parity suite (US-006): ports of the pinned upstream tests that
//! extract Assembly, AWK, Bash, Bicep, BitBake, CMake, Dockerfile, Fish, GN,
//! HCL, Jinja2, Just, Kconfig, Makefile, Meson, NASM, Nickel, Nix, PowerShell,
//! Puppet, Starlark, Tcl, and Zsh. The inventory is in `PORTING.md`, section
//! "Batch B7".
//!
//! Upstream tests that run the index pipeline (`cbm_store_t`, `index_repository`)
//! assert node counts and edges. The port keeps the extraction facts behind
//! them: a node is a distinct QN of a definition, and an upstream `Function`
//! or type-like count is the count of those definitions. An edge that the
//! resolver or a later pass makes is N/A with a reason letter of design D4.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{FileFacts, QnCtx, extract, kind_for_label, registry};

#[path = "parity_b7/cases_extract.rs"]
mod cases_extract;
#[path = "parity_b7/cases_probe.rs"]
mod cases_probe;
#[path = "parity_b7/cases_rest.rs"]
mod cases_rest;

// ---------------------------------------------------------------- helpers

/// `extract(src, lang, proj, path)` of upstream; the port selects the grammar
/// from the extension of `path`.
fn x(proj: &str, path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: proj }).unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

fn has_def_any(f: &FileFacts, name: &str) -> bool {
    f.defs.iter().any(|d| d.name == name)
}

fn has_def_qn(f: &FileFacts, qn: &str) -> bool {
    f.defs.iter().any(|d| d.qn == qn)
}

/// Substring match, as upstream `has_call`.
fn has_call(f: &FileFacts, callee: &str) -> bool {
    f.calls.iter().any(|c| c.callee_name.contains(callee))
}

/// Substring match on the module path, as upstream `has_import`.
fn has_import(f: &FileFacts, path_substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(path_substr))
}

fn count_defs_with_label(f: &FileFacts, label: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label).count()
}

/// Nodes with the label: the distinct QNs of its definitions (the store keeps
/// one node per QN).
fn nodes(f: &FileFacts, label: &str) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label == label)
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// `pb_callable_nodes`: the Function and Method nodes.
fn callable_nodes(f: &FileFacts) -> usize {
    nodes(f, "Function") + nodes(f, "Method")
}

/// Type-like nodes (`gpd_type_nodes`): the labels that map to the class kind.
fn type_nodes(f: &FileFacts) -> usize {
    f.defs
        .iter()
        .filter(|d| d.label != "Module" && kind_for_label(&d.label) == Some(gg_extract::Kind::Class))
        .map(|d| d.qn.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// The language row that claims `path` (`cbm_language_for_extension`,
/// `cbm_language_for_filename`).
fn lang_of(path: &str) -> Option<&'static str> {
    registry().for_path(path).map(|p| p.name())
}

/// `grammar_regression_all` row: `defs >= min_defs` and the expected names.
fn gr(path: &str, src: &str, min_defs: usize, expect: &[&str]) {
    let r = x("reg", path, src);
    assert!(r.defs.len() >= min_defs, "defs={} < min={min_defs}", r.defs.len());
    for e in expect {
        assert!(has_def_any(&r, e), "missing def '{e}'");
    }
}

enum Disp {
    /// Ported: the function holds the upstream snippet and assertions.
    Port(fn()),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the
    /// upstream assertion that justifies it.
    Na(char, &'static str),
}

struct Case {
    /// Unique, stable: `<file prefix>:<line>` of the TEST block, plus
    /// `:<language>` for table rows.
    id: &'static str,
    /// Upstream test name, or the table row.
    name: &'static str,
    lang: &'static str,
    disp: Disp,
    /// What a partial port omits.
    note: &'static str,
}

const fn port(id: &'static str, name: &'static str, lang: &'static str, f: fn()) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Port(f),
        note: "",
    }
}

const fn port_note(id: &'static str, name: &'static str, lang: &'static str, f: fn(), note: &'static str) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Port(f),
        note,
    }
}

const fn na(id: &'static str, name: &'static str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id,
        name,
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

/// Run one case body; `Err` carries the panic text.
fn run(f: fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

fn all_cases() -> Vec<Case> {
    let mut v = cases_extract::cases();
    v.extend(cases_probe::cases());
    v.extend(cases_rest::cases());
    v
}

#[test]
fn parity_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = c.disp
            && let Err(e) = run(f)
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

#[test]
fn harness_detects_failures() {
    assert!(run(|| panic!("boom")).is_err());
    assert!(run(|| assert_eq!(1, 2)).is_err());
    assert!(run(|| {}).is_ok());
}

/// Every case has a unique id; every N/A names a reason letter of design D4
/// and a justification; `PORTING.md` lists exactly the cases of the suite
/// with the same disposition.
#[test]
fn inventory_matches_porting_md() {
    let cases = all_cases();
    let mut ids = BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id), "duplicate id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
            assert!(why.len() > 20, "{}: justification too short", c.id);
        }
    }
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B7\n")
        .nth(1)
        .expect("`## Batch B7` section in PORTING.md");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .filter(|l| l.split(" | ").count() == 5)
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id, c)).collect();
    for r in &rows {
        let (id, name, lang, disp, note) = (r[0], r[1], r[2], r[3], r[4]);
        let Some(c) = by_id.get(id) else {
            continue;
        };
        assert_eq!(c.name, name, "{id}: name");
        assert_eq!(c.lang, lang, "{id}: language");
        let want = match &c.disp {
            Disp::Port(_) => "ported".to_owned(),
            Disp::Na(l, _) => format!("N/A({l})"),
        };
        assert_eq!(disp, want, "{id}: disposition");
        if matches!(c.disp, Disp::Port(_)) {
            assert_eq!(note, c.note, "{id}: note");
        }
    }
    for c in &cases {
        assert!(
            rows.iter().any(|r| r[0] == c.id),
            "{} is not listed in PORTING.md",
            c.id
        );
    }
}
