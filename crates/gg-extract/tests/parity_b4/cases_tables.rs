//! Batch B4 parity cases from the table-driven upstream tests:
//! `test_extraction_imports.c` (Go and Rust import tables, exact counts, zero-import
//! guard), `test_extraction_inheritance.c` (Rust impl table), `test_grammar_imports.c`,
//! `test_grammar_regression.c`, and the extension lookups of `test_language.c`.
//! The id is `<file prefix>:<line of the row>`.

use gg_extract::registry;

use super::support::*;

/// `import_case_t` of `test_extraction_imports.c`: the path, the source, the substrings that
/// each must appear in some module path, and the minimum import count.
struct ImportRow {
    line: u32,
    label: &'static str,
    lang: &'static str,
    path: &'static str,
    src: &'static str,
    expected: &'static [&'static str],
    min_count: usize,
}

const GO_ROWS: &[ImportRow] = &[
    ImportRow {
        line: 178,
        label: "go_simple",
        lang: "go",
        path: "a.go",
        src: "package main\nimport \"fmt\"\nfunc main() {}\n",
        expected: &["fmt"],
        min_count: 1,
    },
    ImportRow {
        line: 183,
        label: "go_grouped_block",
        lang: "go",
        path: "b.go",
        src: "package main\nimport (\n    \"os\"\n    \"net/http\"\n    \"io\"\n)\nfunc f() {}\n",
        expected: &["os", "net/http", "io"],
        min_count: 3,
    },
    ImportRow {
        line: 188,
        label: "go_aliased",
        lang: "go",
        path: "c.go",
        src: "package main\nimport myfmt \"fmt\"\nfunc f() {}\n",
        expected: &["fmt"],
        min_count: 1,
    },
    ImportRow {
        line: 193,
        label: "go_blank",
        lang: "go",
        path: "d.go",
        src: "package main\nimport _ \"database/sql/driver\"\nfunc f() {}\n",
        expected: &["database/sql/driver"],
        min_count: 1,
    },
    ImportRow {
        line: 198,
        label: "go_dot",
        lang: "go",
        path: "e.go",
        src: "package main\nimport . \"math\"\nfunc f() {}\n",
        expected: &["math"],
        min_count: 1,
    },
    ImportRow {
        line: 203,
        label: "go_mixed_block",
        lang: "go",
        path: "f.go",
        src: "package main\nimport (\n    \"fmt\"\n    h \"net/http\"\n    _ \"unsafe\"\n)\nfunc f() {}\n",
        expected: &["fmt", "net/http", "unsafe"],
        min_count: 3,
    },
    ImportRow {
        line: 208,
        label: "go_multiple_decls",
        lang: "go",
        path: "g.go",
        src: "package main\nimport \"sync\"\nimport \"sync/atomic\"\nfunc f() {}\n",
        expected: &["sync", "sync/atomic"],
        min_count: 2,
    },
    ImportRow {
        line: 213,
        label: "go_subpackage",
        lang: "go",
        path: "h.go",
        src: "package main\nimport \"google.golang.org/grpc/codes\"\nfunc f() {}\n",
        expected: &["google.golang.org/grpc/codes"],
        min_count: 1,
    },
    ImportRow {
        line: 218,
        label: "go_stdlib_ext_internal",
        lang: "go",
        path: "i.go",
        src: "package main\nimport (\n    \"context\"\n    \"github.com/pkg/errors\"\n    \"myapp/internal/config\"\n)\nfunc f() {}\n",
        expected: &["context", "github.com/pkg/errors", "myapp/internal/config"],
        min_count: 3,
    },
    ImportRow {
        line: 225,
        label: "go_deeply_nested",
        lang: "go",
        path: "j.go",
        src: "package main\nimport \"a/b/c/d/e/f\"\nfunc f() {}\n",
        expected: &["a/b/c/d/e/f"],
        min_count: 1,
    },
    ImportRow {
        line: 230,
        label: "go_many_imports",
        lang: "go",
        path: "k.go",
        src: "package main\nimport (\n    \"bufio\"\n    \"bytes\"\n    \"errors\"\n    \"fmt\"\n    \"io\"\n    \"log\"\n    \"math\"\n    \"os\"\n    \"path\"\n    \"sort\"\n    \"strconv\"\n    \"strings\"\n)\nfunc f() {}\n",
        expected: &[
            "bufio", "bytes", "errors", "fmt", "io", "log", "math", "os", "path", "sort",
        ],
        min_count: 12,
    },
];

const RUST_ROWS: &[ImportRow] = &[
    ImportRow {
        line: 511,
        label: "rust_simple",
        lang: "rust",
        path: "a.rs",
        src: "use std::collections::HashMap;\nfn main() {}\n",
        expected: &["std::collections::HashMap"],
        min_count: 1,
    },
    ImportRow {
        line: 516,
        label: "rust_crate_root",
        lang: "rust",
        path: "b.rs",
        src: "use crate::config::Config;\nfn main() {}\n",
        expected: &["crate::config::Config"],
        min_count: 1,
    },
    ImportRow {
        line: 521,
        label: "rust_grouped_self_write",
        lang: "rust",
        path: "c.rs",
        src: "use std::io::{self, Write};\nfn main() {}\n",
        expected: &["std::io"],
        min_count: 1,
    },
    ImportRow {
        line: 526,
        label: "rust_grouped_3",
        lang: "rust",
        path: "d.rs",
        src: "use std::sync::{Arc, Mutex, RwLock};\nfn main() {}\n",
        expected: &["std::sync"],
        min_count: 1,
    },
    ImportRow {
        line: 531,
        label: "rust_glob",
        lang: "rust",
        path: "e.rs",
        src: "use std::prelude::v1::*;\nfn main() {}\n",
        expected: &["std::prelude"],
        min_count: 1,
    },
    ImportRow {
        line: 536,
        label: "rust_alias",
        lang: "rust",
        path: "f.rs",
        src: "use std::collections::HashMap as Map;\nfn main() {}\n",
        expected: &["std::collections::HashMap"],
        min_count: 1,
    },
    ImportRow {
        line: 541,
        label: "rust_serde_grouped",
        lang: "rust",
        path: "g.rs",
        src: "use serde::{Serialize, Deserialize};\nfn main() {}\n",
        expected: &["serde"],
        min_count: 1,
    },
    ImportRow {
        line: 546,
        label: "rust_super",
        lang: "rust",
        path: "h.rs",
        src: "use super::utils::helper;\nfn main() {}\n",
        expected: &["super::utils::helper"],
        min_count: 1,
    },
    ImportRow {
        line: 551,
        label: "rust_multi",
        lang: "rust",
        path: "i.rs",
        src: "use std::fs;\nuse std::io::Read;\nuse std::path::PathBuf;\nfn main() {}\n",
        expected: &["std::fs", "std::io::Read", "std::path::PathBuf"],
        min_count: 3,
    },
    ImportRow {
        line: 556,
        label: "rust_nested_braces",
        lang: "rust",
        path: "j.rs",
        src: "use std::{collections::HashMap, io::{BufRead, BufReader}};\nfn main() {}\n",
        expected: &["std::"],
        min_count: 1,
    },
    ImportRow {
        line: 561,
        label: "rust_tokio",
        lang: "rust",
        path: "k.rs",
        src: "use tokio::runtime::Runtime;\nuse tokio::sync::mpsc;\nfn main() {}\n",
        expected: &["tokio::runtime::Runtime", "tokio::sync::mpsc"],
        min_count: 2,
    },
    ImportRow {
        line: 566,
        label: "rust_pub_use",
        lang: "rust",
        path: "l.rs",
        src: "pub use crate::error::Error;\nfn main() {}\n",
        expected: &["crate::error::Error"],
        min_count: 1,
    },
    ImportRow {
        line: 571,
        label: "rust_mixed",
        lang: "rust",
        path: "m.rs",
        src: "use std::fmt;\nuse log::info;\nuse crate::db::Database;\nfn main() {}\n",
        expected: &["std::fmt", "log::info", "crate::db::Database"],
        min_count: 3,
    },
    ImportRow {
        line: 576,
        label: "rust_actix",
        lang: "rust",
        path: "n.rs",
        src: "use actix_web::web::{Data, Json, Path};\nfn main() {}\n",
        expected: &["actix_web::web"],
        min_count: 1,
    },
    // use inside a function body: the scan is root-only, so the count may be 0 (no assert upstream).
    ImportRow {
        line: 581,
        label: "rust_use_in_fn",
        lang: "rust",
        path: "o.rs",
        src: "fn main() {\n    use std::collections::BTreeMap;\n    let _ = BTreeMap::<i32,i32>::new();\n}\n",
        expected: &[],
        min_count: 0,
    },
];

fn import_case(row: &'static ImportRow) -> Case {
    port(
        &format!("imp:{}#{}", row.line, row.label),
        row.label,
        row.lang,
        move || {
            let r = x("testproj", row.path, row.src);
            assert!(
                r.imports.len() >= row.min_count,
                "imports.count={} want>={}",
                r.imports.len(),
                row.min_count
            );
            for e in row.expected {
                assert!(has_import(&r, e), "no import with module_path containing {e:?}");
            }
        },
    )
}

/// `grammar_cases` row of `test_grammar_regression.c`: the fixture, the floor of definitions
/// (the Module definition counts), and the names that must exist.
struct RegRow {
    line: u32,
    lang: &'static str,
    path: &'static str,
    src: &'static str,
    min_defs: usize,
    expect: &'static [&'static str],
}

const REG_ROWS: &[RegRow] = &[
    RegRow {
        line: 35,
        lang: "go",
        path: "a.go",
        src: "package m\nfunc Foo() {}\nfunc Bar() int { return 0 }\n",
        min_defs: 2,
        expect: &["Foo", "Bar"],
    },
    RegRow {
        line: 75,
        lang: "rust",
        path: "a.rs",
        src: "fn foo() {}\nstruct A;\n",
        min_defs: 2,
        expect: &["foo", "A"],
    },
    RegRow {
        line: 104,
        lang: "zig",
        path: "a.zig",
        src: "fn foo() void {}\nfn bar() void {}\n",
        min_defs: 1,
        expect: &["foo"],
    },
    RegRow {
        line: 146,
        lang: "crystal",
        path: "a.cr",
        src: "def foo\nend\nclass A\nend\n",
        min_defs: 1,
        expect: &[],
    },
    RegRow {
        line: 148,
        lang: "elixir",
        path: "a.ex",
        src: "defmodule A do\n  def foo do\n  end\nend\n",
        min_defs: 1,
        expect: &[],
    },
    RegRow {
        line: 149,
        lang: "erlang",
        path: "a.erl",
        src: "-module(a).\nfoo() -> ok.\nbar() -> ok.\n",
        min_defs: 1,
        expect: &[],
    },
    RegRow {
        line: 154,
        lang: "gleam",
        path: "a.gleam",
        src: "pub fn foo() { 1 }\npub fn bar() { 2 }\n",
        min_defs: 1,
        expect: &[],
    },
    RegRow {
        line: 156,
        lang: "hare",
        path: "a.ha",
        src: "fn foo() void = void;\nfn bar() void = void;\n",
        min_defs: 1,
        expect: &[],
    },
    RegRow {
        line: 162,
        lang: "odin",
        path: "a.odin",
        src: "foo :: proc() {}\nbar :: proc() {}\n",
        min_defs: 1,
        expect: &[],
    },
    RegRow {
        line: 164,
        lang: "pony",
        path: "a.pony",
        src: "actor Main\n  fun foo(): U32 => 1\n",
        min_defs: 2,
        expect: &["Main", "foo"],
    },
    RegRow {
        line: 315,
        lang: "gomod",
        path: "go.mod",
        src: "module example.com/x\n\ngo 1.21\n",
        min_defs: 0,
        expect: &[],
    },
    RegRow {
        line: 316,
        lang: "gotemplate",
        path: "a.tmpl",
        src: "{{ if .X }}{{ .Y }}{{ end }}\n",
        min_defs: 0,
        expect: &[],
    },
    RegRow {
        line: 364,
        lang: "templ",
        path: "a.templ",
        src: "templ foo() {\n  <div></div>\n}\n",
        min_defs: 0,
        expect: &[],
    },
];

/// `grammar_regression_all` row: `defs >= min_defs` and each expected name is a def.
fn regression_case(row: &'static RegRow) -> Case {
    port(
        &format!("greg:{}", row.line),
        "grammar_regression_all",
        row.lang,
        move || {
            let r = x("reg", row.path, row.src);
            assert!(
                r.defs.len() >= row.min_defs,
                "defs={} < min={}",
                r.defs.len(),
                row.min_defs
            );
            for e in row.expect {
                assert!(has_def_any(&r, e), "missing def {e:?}");
            }
        },
    )
}

/// `IMPORT_CASES` row of `test_grammar_imports.c`: `imports.count >= expected`.
struct GImpRow {
    line: u32,
    lang: &'static str,
    path: &'static str,
    src: &'static str,
    expected: usize,
}

const GIMP_ROWS: &[GImpRow] = &[
    GImpRow {
        line: 49,
        lang: "elixir",
        path: "imports_fixture.ex",
        src: "import Enum\nalias MyApp.Accounts.User\nrequire Logger\n",
        expected: 3,
    },
    GImpRow {
        line: 51,
        lang: "erlang",
        path: "greeter.erl",
        src: "-module(greeter).\n-import(lists, [foldl/3]).\n-include_lib(\"kernel/include/file.hrl\").\n\nsum(Ns) -> foldl(fun(X, A) -> X + A end, 0, Ns).\n",
        expected: 1,
    },
    GImpRow {
        line: 55,
        lang: "go",
        path: "imports_fixture.go",
        src: "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n\tmrand \"math/rand\"\n)\n\nfunc main() {\n\tfmt.Fprintln(os.Stdout, mrand.Int())\n}\n",
        expected: 3,
    },
    GImpRow {
        line: 98,
        lang: "rust",
        path: "imports.rs",
        src: "use std::collections::HashMap;\nuse std::fmt::{self, Display};\nuse serde::Serialize;\n\nfn main() {\n    let _m: HashMap<String, i32> = HashMap::new();\n}\n",
        expected: 3,
    },
    GImpRow {
        line: 121,
        lang: "zig",
        path: "imports.zig",
        src: "const std = @import(\"std\");\nconst builtin = @import(\"builtin\");\n\npub fn main() void {}\n",
        expected: 2,
    },
];

fn gimp_case(row: &'static GImpRow) -> Case {
    port(
        &format!("gimp:{}", row.line),
        "grammar_imports_extracted",
        row.lang,
        move || {
            let r = x("imp", row.path, row.src);
            assert!(
                r.imports.len() >= row.expected,
                "imports={} expected>={}",
                r.imports.len(),
                row.expected
            );
        },
    )
}

/// A `rust_impl_case_t` row of `test_extraction_inheritance.c`: (line, trait, struct).
const INH_ROWS: &[(u32, &str, &str)] = &[
    (1564, "Greet", "Dog"),
    (1568, "fmt::Display", "Point"),
    (1573, "Iterator", "Counter"),
    (1578, "From", "Meters"),
    (1582, "Default", "Config"),
    (1586, "PartialEq", "Id"),
    (1590, "Clone", "Tag"),
    (1593, "Serializable", "Buffer"),
    (1598, "Drop", "Resource"),
    (1602, "io::Write", "Socket"),
    (1607, "Producer", "Factory"),
    (1612, "std::error::Error", "AppError"),
    (1619, "Ord", "Priority"),
    (1625, "Index", "Matrix"),
    (1630, "Add", "Vec2"),
    (1635, "Send", "SharedState"),
    (1639, "Deref", "Wrapper"),
    (1643, "AsRef", "Path"),
    (1646, "Hash", "Key"),
    (1650, "Serialize", "JsonRecord"),
];

/// The extension, filename, and path lookups of `test_language.c`: the language (row name)
/// that claims `path`.
fn lang_case(id: &str, name: &'static str, lang: &'static str, path: &'static str) -> Case {
    port(id, name, lang, move || {
        let p = registry()
            .for_path(path)
            .unwrap_or_else(|| panic!("no plugin claims {path}"));
        assert_eq!(p.name(), lang, "{path}");
    })
}

pub fn cases() -> Vec<Case> {
    let mut v = Vec::new();
    v.extend(GO_ROWS.iter().map(import_case));
    v.extend(RUST_ROWS.iter().map(import_case));
    v.push(port("imp:1046#rust_no_imports", "zero_imports_guard", "rust", || {
        let r = x("testproj", "a.rs", "fn main() { println!(\"hello\"); }\n");
        assert!(r.imports.is_empty());
    }));
    v.push(port("imp:1046#go_no_imports", "zero_imports_guard", "go", || {
        let r = x("testproj", "a.go", "package main\nfunc main() {}\n");
        assert!(r.imports.is_empty());
    }));
    v.push(port("imp:1079", "import_count_go_exact", "go", || {
        let r = x(
            "testproj",
            "a.go",
            "package main\nimport (\n    \"fmt\"\n    \"os\"\n    \"io\"\n)\nfunc main() {}\n",
        );
        assert_eq!(r.imports.len(), 3);
    }));
    v.push(port("imp:1114", "import_count_rust_exact", "rust", || {
        // 3 use declarations at module root
        let r = x(
            "testproj",
            "a.rs",
            "use std::fs;\nuse std::io::Read;\nuse std::path::PathBuf;\nfn main() {}\n",
        );
        assert_eq!(r.imports.len(), 3);
    }));
    v.push(port("imp:1210", "rust_local_name_last_segment", "rust", || {
        let r = x("testproj", "a.rs", "use std::collections::HashMap;\nfn main() {}\n");
        assert!(!r.imports.is_empty());
        // local_name should be "HashMap" (last segment after "::")
        assert!(r.imports.iter().any(|i| i.local_name == "HashMap"));
    }));
    v.extend(INH_ROWS.iter().map(|(line, tr, st)| {
        let _ = (tr, st);
        na(
            &format!("inh:{line}"),
            "inherit_rust_impls",
            "rust",
            'a',
            "asserts `impl_traits` ({trait, struct} pairs of `impl Trait for Struct`), a dropped field",
        )
    }));
    v.extend(GIMP_ROWS.iter().map(gimp_case));
    // The Crystal grammar is heavy and opt-in: its row runs with `--features all-languages`.
    v.extend(
        REG_ROWS
            .iter()
            .filter(|r| r.lang != "crystal" || cfg!(feature = "lang-crystal"))
            .map(regression_case),
    );
    // test_language.c: extension and filename lookup, through the registry.
    v.push(lang_case("lang:14", "language_for_extension .go", "go", "a.go"));
    v.push(lang_case("lang:50", "language_for_extension .rs", "rust", "a.rs"));
    v.push(lang_case("lang:156", "language_for_extension .zig", "zig", "a.zig"));
    v.push(lang_case("lang:160", "language_for_extension .ex", "elixir", "a.ex"));
    v.push(lang_case("lang:164", "language_for_extension .exs", "elixir", "a.exs"));
    v.push(lang_case("lang:204", "language_for_extension .erl", "erlang", "a.erl"));
    v.push(lang_case("lang:614", "language_for_filename main.go", "go", "main.go"));
    v.push(lang_case(
        "lang:896",
        "language_for_extension .gleam",
        "gleam",
        "a.gleam",
    ));
    v.push(lang_case("lang:983", "language_for_extension .odin", "odin", "a.odin"));
    v.push(lang_case("lang:1014", "language_for_extension .ha", "hare", "a.ha"));
    v.push(lang_case("lang:1019", "language_for_extension .pony", "pony", "a.pony"));
    v.push(lang_case(
        "lang:1040",
        "language_for_extension .tpl",
        "gotemplate",
        "a.tpl",
    ));
    v.push(lang_case(
        "lang:1071",
        "language_for_extension .tmpl",
        "gotemplate",
        "a.tmpl",
    ));
    v.push(lang_case(
        "lang:1072",
        "language_for_extension .gotmpl",
        "gotemplate",
        "a.gotmpl",
    ));
    v.push(lang_case(
        "lang:1077",
        "language_for_extension .templ",
        "templ",
        "a.templ",
    ));
    v.push(lang_case("lang:1482", "language_classify main.go", "go", "main.go"));
    v.push(lang_case(
        "userconfig:207",
        "language_for_extension .go (user config suite)",
        "go",
        "a.go",
    ));
    #[cfg(feature = "lang-crystal")]
    v.push(lang_case("lang:1004", "language_for_extension .cr", "crystal", "a.cr"));
    v.push(na(
        "lang:629",
        "language_name GO is \"Go\"",
        "go",
        'a',
        "asserts the display-name table of language.c, which the port replaces with the lower-case row name",
    ));
    v.push(na(
        "userconfig:134",
        "userconfig_lookup .xyz maps to RUST",
        "rust",
        'c',
        "reads the user configuration file (userconfig.c), an environment and IO seam the port does not have",
    ));
    v
}
