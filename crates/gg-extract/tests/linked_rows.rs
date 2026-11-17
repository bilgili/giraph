//! Grammar linkage smoke test, AC-17, and the row table (US-006).
//!
//! - Every linked row parses its fixture (`tests/fixtures/grammar.rs`) without
//!   a syntax error.
//! - AC-17: where the row has function node types, the generic path yields a
//!   Function (or Method) def; where it has class node types, a class-kind def.
//!   `PENDING` lists the pairs that the generic path cannot yield yet; a port
//!   batch removes its pair when its special case lands. The test fails when a
//!   listed pair starts to pass, so the list stays exact.
//! - Every linked row equals its data row in `data_rows()`: `ALL_ROWS` with
//!   the `PATCHED_ROWS` in place, then `FIRST_PARTY_ROWS`.

use std::collections::BTreeMap;

use gg_extract::{
    ALL_ROWS, Kind, LangSpec, LanguagePlugin, PATCHED_ROWS, QnCtx, TablePlugin, data_rows, kind_for_label, linked_rows,
    registry,
};

#[path = "fixtures/grammar.rs"]
mod grammar;

/// `(row, "Function" | "Class")` that the generic path does not yield yet.
/// Grouped by port batch: a batch edits only its own region.
const PENDING: &[(&str, &str)] = &[
    // --- batch-done ---
    // --- batch-b1 ---
    // --- batch-b2 ---
    // --- batch-b3 ---
    // --- batch-b4 ---
    // --- batch-b5 ---
    // Upstream has no OCaml class-name branch: the class node types carry no
    // `name` field, so upstream emits no OCaml class (PORTING.md, Batch B5).
    ("ocaml", "Class"),
    // --- batch-b6 ---
    // Upstream has no Fortran class-name branch: a `derived_type_definition`
    // has no `name` field, so upstream emits no Fortran class (PORTING.md,
    // Batch B6).
    ("fortran", "Class"), // heavy: tested with `all-languages`
    // Upstream names a SQL `create_table` and `create_view` as `Table` and
    // `View`. Neither label is a node kind in v1 (`kind_for_label`).
    ("sql", "Class"), // heavy: tested with `all-languages`
    // --- batch-b7 ---
    // Upstream lists `function_expression` for Meson, but the grammar has no
    // such node: upstream yields no Meson Function either (PORTING.md, Batch B7).
    ("meson", "Function"),
    // --- batch-b8 ---
    // Upstream labels a heading `Section`, not a class kind (extract_defs.c:7563;
    // PORTING.md, Batch B8).
    ("markdown", "Class"),
    // --- batch-b9 ---
    // --- batch-b10 ---
    // Upstream names no QML class for this fixture: `ui_object_definition` is not a
    // class node type (PORTING.md, Batch B10).
    ("qml", "Class"),
];

#[test]
fn every_linked_row_parses_its_fixture_and_yields_function_and_class() {
    let rows = linked_rows();
    assert!(!rows.is_empty());
    let mut failures = Vec::new();
    for row in rows {
        let Some((_, src)) = grammar::FIXTURES.iter().find(|f| f.0 == row.name) else {
            failures.push(format!("{}: no fixture in tests/fixtures/grammar.rs", row.name));
            continue;
        };
        let facts = match TablePlugin(row).extract("fixture", src.as_bytes(), &QnCtx { project: "" }) {
            Ok(f) => f,
            Err(e) => {
                failures.push(format!("{}: {e}", row.name));
                continue;
            }
        };
        if facts.parse_incomplete {
            failures.push(format!("{}: the fixture has a syntax error", row.name));
            continue;
        }
        let has = |kinds: &[Kind]| {
            facts
                .defs
                .iter()
                .any(|d| kind_for_label(&d.label).is_some_and(|k| kinds.contains(&k)))
        };
        for (label, wanted, found) in [
            (
                "Function",
                !row.function_node_types.is_empty(),
                has(&[Kind::Function, Kind::Method]),
            ),
            ("Class", !row.class_node_types.is_empty(), has(&[Kind::Class])),
        ] {
            if !wanted {
                continue;
            }
            let pending = PENDING.contains(&(row.name, label));
            if found == pending {
                failures.push(format!(
                    "{}: {label} def {} but PENDING {} it (defs: {:?})",
                    row.name,
                    if found { "found" } else { "missing" },
                    if pending { "lists" } else { "does not list" },
                    facts.defs.iter().map(|d| d.label.as_str()).collect::<Vec<_>>()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The data fields of a linked row equal its data row: a language module
/// adds the grammar and hooks, never other row data (a data change is a
/// patched row, `slang-first-class` D2).
fn same_data(a: &LangSpec, b: &LangSpec) {
    same_data_but(a, b, &[]);
}

/// `same_data` without the fields in `declared` (`extensions`,
/// `class_node_types`): the fields a patched row declares as changed.
fn same_data_but(a: &LangSpec, b: &LangSpec, declared: &[&str]) {
    assert_eq!(a.name, b.name);
    if !declared.contains(&"extensions") {
        assert_eq!(a.extensions, b.extensions, "{}", a.name);
    }
    assert_eq!(a.function_node_types, b.function_node_types, "{}", a.name);
    if !declared.contains(&"class_node_types") {
        assert_eq!(a.class_node_types, b.class_node_types, "{}", a.name);
    }
    assert_eq!(a.field_node_types, b.field_node_types, "{}", a.name);
    assert_eq!(a.module_node_types, b.module_node_types, "{}", a.name);
    assert_eq!(a.call_node_types, b.call_node_types, "{}", a.name);
    assert_eq!(a.import_node_types, b.import_node_types, "{}", a.name);
    assert_eq!(a.import_from_types, b.import_from_types, "{}", a.name);
    assert_eq!(a.branching_node_types, b.branching_node_types, "{}", a.name);
    assert_eq!(a.variable_node_types, b.variable_node_types, "{}", a.name);
    assert_eq!(a.assignment_node_types, b.assignment_node_types, "{}", a.name);
    assert_eq!(a.throw_node_types, b.throw_node_types, "{}", a.name);
    assert_eq!(a.throws_clause_field, b.throws_clause_field, "{}", a.name);
    assert_eq!(a.decorator_node_types, b.decorator_node_types, "{}", a.name);
    assert_eq!(a.embedded.len(), b.embedded.len(), "{}", a.name);
}

#[test]
fn linked_rows_equal_upstream_rows_and_are_the_registered_plugins() {
    let linked = linked_rows();
    for row in &linked {
        assert!(row.grammar.is_some(), "{}: linked without a grammar", row.name);
        let data = data_rows()
            .find(|r| r.name == row.name)
            .unwrap_or_else(|| panic!("{}: no data row", row.name));
        same_data(data, row);
    }
    let rows: Vec<&str> = linked.iter().map(|r| r.name).collect();
    let plugins: Vec<&str> = registry().plugins().iter().map(|p| p.name()).collect();
    assert_eq!(rows, plugins);
}

#[cfg(feature = "lang-python")]
#[test]
fn ac17_extract_by_path_uses_the_registry() {
    let facts = gg_extract::extract("a.py", b"class C:\n    pass\n", &QnCtx { project: "" }).unwrap();
    assert!(facts.defs.iter().any(|d| d.label == "Class"));
}

#[test]
fn rows_have_unique_names_and_extensions() {
    assert!(ALL_ROWS.len() >= 160, "{} rows", ALL_ROWS.len());
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    let mut exts: BTreeMap<&str, &str> = BTreeMap::new();
    for r in data_rows() {
        assert!(r.grammar.is_none(), "{}: a data row has a grammar", r.name);
        *names.entry(r.name).or_default() += 1;
        for e in r.extensions {
            if let Some(other) = exts.insert(e, r.name) {
                panic!("`{e}` is claimed by `{other}` and `{}`", r.name);
            }
        }
    }
    assert!(names.values().all(|n| *n == 1), "{names:?}");
    assert_eq!(exts.get("slangh"), Some(&"slang"));
}

/// Scenario "A patched row" (`slang-first-class` D2): the data row of `slang`
/// is the patched row, in place of the upstream row.
#[test]
fn the_slang_data_row_is_the_patched_row() {
    let slang = data_rows().find(|r| r.name == "slang").unwrap();
    assert!(PATCHED_ROWS.iter().any(|p| std::ptr::eq(*p, slang)));
    assert_eq!(slang.extensions, ["slang", "slangh"]);
    assert_eq!(data_rows().count(), ALL_ROWS.len() + gg_extract::FIRST_PARTY_ROWS.len());
}

/// Each patched row names exactly one upstream row, is in `data_rows()` (an
/// unmatched patched row would vanish), and differs from the upstream row
/// only in the fields declared here.
#[test]
fn each_patched_row_replaces_one_upstream_row_in_declared_fields() {
    for p in PATCHED_ROWS {
        let up: Vec<&&LangSpec> = ALL_ROWS.iter().filter(|r| r.name == p.name).collect();
        assert_eq!(up.len(), 1, "{}: upstream rows of that name", p.name);
        assert!(
            data_rows().any(|r| std::ptr::eq(r, *p)),
            "{}: not in data_rows()",
            p.name
        );
        let declared: &[&str] = match p.name {
            "slang" => {
                assert_eq!(p.extensions, ["slang", "slangh"]);
                let mut want = up[0].class_node_types.to_vec();
                want.push("interface_specifier");
                assert_eq!(p.class_node_types, want);
                &["extensions", "class_node_types"]
            }
            n => panic!("{n}: a patched row with no declared fields"),
        };
        same_data_but(up[0], p, declared);
    }
}
