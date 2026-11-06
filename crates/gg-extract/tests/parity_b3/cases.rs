//! Table-driven cases (import tables, inheritance tables, grammar regression, grammar imports,
//! label goldens, call contract rows) and the JavaScript cases. The rows live in `tables.rs`.

use gg_extract::FileFacts;

use super::support::*;
use super::tables::*;
use super::{B3Case, port, port_note};

/// `has_import` of upstream: substring match on the module path.
fn imp_has(f: &FileFacts, substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(substr))
}

/// The label histogram of `label_histogram` (test_grammar_labels.c:23): sorted `Label:count`.
fn label_histogram(f: &FileFacts) -> String {
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for d in &f.defs {
        *counts.entry(d.label.as_str()).or_default() += 1;
    }
    counts
        .iter()
        .map(|(l, n)| format!("{l}:{n}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// `bases_contain`, `bases_contain_substr`, and `find_def_flex` of test_extraction_inheritance.c.
fn run_inherit(row: &InheritRow) {
    let (_, _, path, src, class, expected, bad, min) = *row;
    let f = x("t", path, src);
    let d = ["Class", "Interface", "Struct"]
        .iter()
        .find_map(|l| find_def_labeled(&f, l, class))
        .or_else(|| find_def(&f, class))
        .unwrap_or_else(|| panic!("[{class}] definition not found in extraction result"));
    if expected.is_empty() && min == 0 {
        return;
    }
    assert!(!d.bases.is_empty(), "[{class}] bases is empty (expected non-empty)");
    for e in expected {
        assert!(
            d.bases.iter().any(|b| b == e),
            "[{class}] expected base {e:?} not in {:?}",
            d.bases
        );
    }
    for b in bad {
        assert!(
            !d.bases.iter().any(|x| x.contains(b)),
            "[{class}] bad string {b:?} inside {:?}",
            d.bases
        );
    }
    assert!(d.bases.len() >= min, "[{class}] {} bases, want >= {min}", d.bases.len());
}

fn import_cases(rows: &'static [ImportRow]) -> Vec<B3Case> {
    rows.iter()
        .map(|&(id, lang, path, src, expected, min, label)| {
            port(id, label, lang_static(lang), move || {
                let f = x("testproj", path, src);
                assert!(f.imports.len() >= min, "imports.count={} want>={min}", f.imports.len());
                for e in expected {
                    assert!(
                        imp_has(&f, e),
                        "no import with module_path containing {e:?}: {:?}",
                        f.imports
                    );
                }
            })
        })
        .collect()
}

/// The row name for a language symbol.
pub fn lang_static(lang: &str) -> &'static str {
    match lang {
        "javascript" => "javascript",
        "arkts" => "arkts",
        "php" => "php",
        "ruby" => "ruby",
        "perl" => "perl",
        "lua" => "lua",
        "luau" => "luau",
        "teal" => "teal",
        "squirrel" => "squirrel",
        "gdscript" => "gdscript",
        other => panic!("unknown language {other}"),
    }
}

pub fn cases() -> Vec<B3Case> {
    let mut v = Vec::new();

    // ---- test_extraction_imports.c: javascript_import_table, php_import_table ----
    v.extend(import_cases(JS_IMPORT_ROWS));
    v.extend(import_cases(PHP_IMPORT_ROWS));

    // ---- test_extraction_imports.c: zero_imports_guard (php and javascript rows) ----
    for &(id, lang, path, src, label) in ZERO_IMPORT_ROWS {
        v.push(port(id, label, lang_static(lang), move || {
            let f = x("testproj", path, src);
            assert_eq!(f.imports.len(), 0, "expected 0 imports, got {:?}", f.imports);
        }));
    }

    // ---- test_extraction_inheritance.c: inherit_php, inherit_ruby ----
    for row in PHP_INHERIT_ROWS.iter().chain(RUBY_INHERIT_ROWS) {
        let name = format!("{}_{}", row.1, row.4);
        v.push(port(row.0, &name, lang_static(row.1), move || run_inherit(row)));
    }

    // ---- test_grammar_regression.c: grammar_regression_all (our rows) ----
    for &(id, name, lang, path, src, min_defs, expect) in GRAMMAR_ROWS {
        v.push(port(id, name, lang_static(lang), move || {
            let f = x("reg", path, src);
            assert!(f.defs.len() >= min_defs, "defs={} < min={min_defs}", f.defs.len());
            for e in expect {
                assert!(has_def_any(&f, e), "missing def {e:?} (defs={:?})", f.defs);
            }
        }));
    }

    // ---- test_grammar_imports.c: grammar_imports_extracted (our rows) ----
    for &(id, name, lang, file, content, expected) in GRAMMAR_IMPORT_ROWS {
        v.push(port(id, name, lang_static(lang), move || {
            let f = x("imp", file, content);
            assert!(
                f.imports.len() >= expected,
                "imports={} want>={expected}",
                f.imports.len()
            );
        }));
    }

    // ---- test_grammar_labels.c: grammar_label_goldens (our rows) ----
    for &(id, name, hist) in LABEL_ROWS {
        let &(_, _, _, path, src, _, _) = GRAMMAR_ROWS
            .iter()
            .find(|r| r.1 == name)
            .unwrap_or_else(|| panic!("no fixture for {name}"));
        v.push(port(id, name, lang_static(name), move || {
            assert_eq!(label_histogram(&x("lbl", path, src)), hist);
        }));
    }

    // ---- test_lang_contract.c: contract_calls_breadth (our rows) ----
    // Upstream indexes the fixture and asks for a CALLS edge whose caller is a Function. The
    // extraction facts that feed that edge: a call of `helper` made inside the Function `run`.
    for &(id, lang, file, content) in CALL_ROWS {
        v.push(port_note(
            id,
            lang,
            lang_static(lang),
            "CALLS edge of the graph pass replaced by its extraction inputs: a Call of `helper` inside the Function `run`",
            move || {
                let f = x("lc", file, content);
                let run = f
                    .defs
                    .iter()
                    .find(|d| d.name == "run" && matches!(d.label.as_str(), "Function" | "Method"))
                    .unwrap_or_else(|| panic!("no Function run in {:?}", f.defs));
                assert!(
                    f.calls
                        .iter()
                        .any(|c| c.callee_name == "helper" && c.enclosing_func_qn == run.qn),
                    "no call of helper inside {}: {:?}",
                    run.qn,
                    f.calls
                );
            },
        ));
    }

    v.extend(javascript());
    v
}

/// A JavaScript source of `n` wide-flat lines, as `extract_wide_flat_ms` builds it
/// (test_extraction.c:10100): a comment per line and 10 spread-out variables.
fn wide_flat_source(n: usize) -> String {
    let stride = n / 10;
    let mut s = String::new();
    for i in 0..n {
        s.push_str(&format!("// wide filler {i}\n"));
        if i % stride == 0 {
            s.push_str(&format!("var wide_a{i} = {i};\n"));
        }
    }
    s
}

fn javascript() -> Vec<B3Case> {
    const L: &str = "javascript";
    vec![
        port("ext:1611", "js_function", L, || {
            let r = x(
                "t",
                "util.js",
                "function greet(name) { return `Hello ${name}`; }\nconst add = (a, b) => a + b;\n",
            );
            assert!(has_def(&r, "Function", "greet"));
        }),
        port("ext:1622", "js_class", L, || {
            let r = x(
                "t",
                "counter.js",
                "class Counter {\n  constructor() { this.count = 0; }\n  increment() { this.count++; }\n  get value() { return this.count; }\n}\n",
            );
            assert!(has_def(&r, "Class", "Counter"));
            assert!(has_def(&r, "Method", "increment"));
        }),
        port("ext:3485", "js_arrow_function", L, || {
            let r = x(
                "test",
                "app.js",
                "const greet = (name) => {\n  return \"Hello \" + name;\n};\n\nconst result = greet(\"world\");\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:3911", "js_imports", L, || {
            let r = x(
                "t",
                "app.js",
                "import React from 'react';\nimport { useState } from 'react';\nconst fs = require('fs');\n",
            );
            assert!(!r.imports.is_empty());
        }),
        port("ext:7680", "extract_js_member_call_flags_is_method", L, || {
            let r = x("t", "x.js", "function run(o){ o.commit(); helper(); }\n");
            let (mut member, mut bare) = (0, 0);
            for c in &r.calls {
                if c.callee_name == "o.commit" {
                    member += 1;
                    assert!(c.is_method);
                }
                if c.callee_name == "helper" {
                    bare += 1;
                    assert!(!c.is_method);
                }
            }
            assert!(member >= 1, "o.commit() flagged");
            assert!(bare >= 1, "helper() not flagged");
        }),
        port_note(
            "ext:10156",
            "extract_wide_flat_file_is_linear",
            L,
            "scaling ratio and wall-clock bound omitted (c)",
            || {
                // The breadth guard: the whole wide file is walked at both sizes.
                for n in [20_000, 400_000] {
                    let f = x("proj", "wide.js", &wide_flat_source(n));
                    let defs = f.defs.iter().filter(|d| d.label == "Variable").count();
                    assert!(defs >= 8, "{n} lines: {defs} variables");
                }
            },
        ),
        port_note(
            "pcov:1495",
            "jsx_lone_ampersand_is_not_parse_partial_issue1736",
            L,
            "TSX path of the same table is covered by the TypeScript suite; `error_ranges` printing omitted (a)",
            || {
                const BODIES: &[&str] = &[
                    "<link href=\"https://fonts.x/css2?family=Inter:wght@300;400&family=Syne&display=swap\" />",
                    "<link href='https://x.com/a?a=1&b=2' />",
                    "<p title=\"a&\">x</p>",
                    "<p>Tom &Jerry</p>",
                    "<p>Tom & Jerry</p>",
                    "<p>x &1 y</p>",
                    "<p title=\"x&amp;y&#38;z & w &1\">A&amp;B &#38; C</p>",
                ];
                for path in ["app/page.js", "app/page.jsx"] {
                    for body in BODIES {
                        let src = format!(
                            "export default function Page() {{\n  return (\n    {body}\n  );\n}}\nexport function After() {{\n  return 1;\n}}\n"
                        );
                        let r = x("t", path, &src);
                        assert!(
                            !r.parse_incomplete && has_def_any(&r, "Page") && has_def_any(&r, "After"),
                            "{path} flagged={} body={body}",
                            r.parse_incomplete
                        );
                    }
                }
            },
        ),
        port(
            "pcov:1525",
            "jsx_broken_markup_still_parse_partial_issue1736",
            L,
            || {
                let src = "export default function Page() {\n  return (\n    <p title=\"a\" =>x</p>\n  );\n}\nexport function After() {\n  return 1;\n}\n";
                for path in ["app/page.js", "app/page.jsx"] {
                    assert!(x("t", path, src).parse_incomplete, "{path}");
                }
            },
        ),
        port("so:48", "js_calls_exceed_512", L, || {
            let (funcs, per) = (30, 20);
            let mut src = String::new();
            for f in 0..funcs {
                src.push_str(&format!("function handler_{f}() {{\n"));
                for c in 0..per {
                    src.push_str(&format!("  func_{}();\n", f * per + c));
                }
                src.push_str("}\n");
            }
            let r = x("test", "many_calls.js", &src);
            let matched = r.calls.iter().filter(|c| c.callee_name.starts_with("func_")).count();
            assert_eq!(matched, 600);
        }),
        port("so:171", "express_routes_exceed_512", L, || {
            let mut src = String::from("const express = require('express');\nconst app = express();\n\n");
            for i in 0..150 {
                src.push_str(&format!("app.get('/route_{i}', handler_{i});\n"));
            }
            src.push_str("\napp.listen(3000);\n");
            let r = x("test", "routes.js", &src);
            let gets = r.calls.iter().filter(|c| c.callee_name.contains("get")).count();
            assert_eq!(gets, 150);
        }),
        port("so:245", "js_deeply_nested_calls", L, || {
            let mut src = String::from("function main() {\n  ");
            for i in 0..200 {
                src.push_str(&format!("level_{i}("));
            }
            src.push_str(&")".repeat(200));
            src.push_str(";\n}\n");
            let r = x("test", "nested_calls.js", &src);
            let matched = r.calls.iter().filter(|c| c.callee_name.starts_with("level_")).count();
            assert_eq!(matched, 200);
        }),
        port_note(
            "ext:12390#js",
            "python_namespace_facts_parse_errors_are_complete_unknown",
            L,
            "JavaScript half only: the Python half is in PARITY.md; the upstream `NOT_APPLICABLE` status is `NotCaptured`",
            || {
                let r = x("t", "__init__.js", "const x = 1;\n");
                assert!(r.py_namespace.facts.is_empty());
                assert_eq!(r.py_namespace.status, gg_extract::PyNsStatus::NotCaptured);
            },
        ),
    ]
}
