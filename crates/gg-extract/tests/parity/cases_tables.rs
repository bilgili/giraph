//! Parity cases from the table-driven upstream tests: inheritance, imports,
//! the zero-import guard, and the grammar tables. One case per Python,
//! TypeScript, or TSX row; the rows live in `tables.rs`.

use super::support::*;
use super::tables::*;
use Lang::*;

/// `run_inherit_case` of `tests/test_extraction_inheritance.c`.
fn run_inh(r: &InhRow) {
    let f = x("t", r.path, r.src);
    // find_def_flex: Class, Interface, Struct, then any label.
    let cls = ["Class", "Interface", "Struct"]
        .iter()
        .find_map(|l| find_def_labeled(&f, l, r.class_name))
        .or_else(|| find_def(&f, r.class_name))
        .unwrap_or_else(|| panic!("[{}] definition not found", r.class_name));
    if r.expected.is_empty() && r.min == 0 {
        return;
    }
    assert!(!cls.bases.is_empty(), "[{}] bases is empty", r.class_name);
    for want in r.expected {
        assert!(
            cls.bases.iter().any(|b| b == want),
            "[{}] base {want:?} not in {:?}",
            r.class_name,
            cls.bases
        );
    }
    for bad in r.bad {
        assert!(
            !cls.bases.iter().any(|b| b.contains(bad)),
            "[{}] bad string {bad:?} in {:?}",
            r.class_name,
            cls.bases
        );
    }
    if r.min > 0 {
        assert!(
            cls.bases.len() >= r.min,
            "[{}] {} bases, want >= {}",
            r.class_name,
            cls.bases.len(),
            r.min
        );
    }
}

/// `run_import_case` of `tests/test_extraction_imports.c`; the upstream project is `testproj`.
fn run_imp(r: &ImpRow) {
    let f = x("testproj", r.path, r.src);
    assert!(
        f.imports.len() >= r.min,
        "[{}] imports {} want >= {}",
        r.label,
        f.imports.len(),
        r.min
    );
    for want in r.expected {
        assert!(
            has_import(&f, want),
            "[{}] no import with module_path containing {want:?}: {:?}",
            r.label,
            f.imports
        );
    }
}

pub fn cases() -> Vec<Case> {
    let mut v = Vec::new();
    for (rows, lang) in [(INH_PY, Py), (INH_TS, Ts), (INH_TSX, Tsx)] {
        for r in rows {
            v.push(port(&format!("inh:{}", r.line), r.class_name, lang, move || run_inh(r)));
        }
    }
    for (rows, lang) in [(IMP_PY, Py), (IMP_TS, Ts)] {
        for r in rows {
            // The one TSX row of the TypeScript table keeps its own grammar tag.
            let lang = if r.path.ends_with(".tsx") { Tsx } else { lang };
            v.push(port(&format!("imp:{}", r.line), r.label, lang, move || run_imp(r)));
        }
    }
    for r in ZERO {
        let lang = if r.path.ends_with(".py") { Py } else { Ts };
        v.push(port(&format!("zero:{}", r.line), r.label, lang, move || {
            let f = x("testproj", r.path, r.src);
            assert_eq!(
                f.imports.len(),
                0,
                "[{}] expected 0 imports, got {:?}",
                r.label,
                f.imports
            );
        }));
    }
    for r in REG {
        let lang = match r.path.rsplit('.').next() {
            Some("py") => Py,
            Some("tsx") => Tsx,
            _ => Ts,
        };
        v.push(port(&format!("greg:{}", r.line), r.name, lang, move || {
            let f = x("reg", r.path, r.src);
            assert!(f.defs.len() >= r.min_defs, "defs={} < min={}", f.defs.len(), r.min_defs);
            for e in r.expect {
                assert!(has_def_any(&f, e), "missing def {e:?} (defs={})", f.defs.len());
            }
        }));
    }
    for r in GIMP {
        let lang = match r.filename.rsplit('.').next() {
            Some("py") => Py,
            Some("tsx") => Tsx,
            _ => Ts,
        };
        v.push(port(&format!("gimp:{}", r.line), r.name, lang, move || {
            let f = x("imp", r.filename, r.content);
            assert!(
                f.imports.len() >= r.expected,
                "imports={} expected>={}",
                f.imports.len(),
                r.expected
            );
        }));
    }
    v.extend(import_tests());
    v
}

/// The three non-table TEST blocks of `tests/test_extraction_imports.c` that use Python or TypeScript.
fn import_tests() -> Vec<Case> {
    vec![
        port("imp:1091", "import_count_python_exact", Py, || {
            let f = x(
                "testproj",
                "a.py",
                "import os\nimport sys\nfrom typing import List\nfrom collections import defaultdict\n",
            );
            assert_eq!(f.imports.len(), 4);
        }),
        port("imp:1102", "import_count_ts_exact", Ts, || {
            let f = x(
                "testproj",
                "a.ts",
                "import React from 'react';\nimport { useState } from 'react';\nimport * as _ from 'lodash';\n",
            );
            assert!(f.imports.len() >= 2);
        }),
        // Upstream also compacts the result and checks arena addresses (reason c). The member
        // checks are ported.
        port("imp:1274", "es_named_import_member_survives_compaction", Ts, || {
            let f = x(
                "testproj",
                "member.ts",
                "import ax from 'axios';\nimport * as ns from 'axios';\nimport { get as navigate, post } from 'axios';\n",
            );
            let imp = |l: &str| import_by_local(&f, l).unwrap_or_else(|| panic!("import {l}"));
            assert_eq!(imp("navigate").module_path, "axios");
            assert_eq!(imp("navigate").member.as_deref(), Some("get"));
            assert_eq!(imp("post").member.as_deref(), Some("post"));
            assert!(imp("ax").member.is_none());
            assert!(imp("ns").member.is_none());
            let py = x("testproj", "member.py", "from paho.mqtt import publish as send\n");
            let send = import_by_local(&py, "send").expect("send");
            assert_eq!(send.module_path, "paho.mqtt.publish");
            assert!(send.member.is_none());
        }),
    ]
}
