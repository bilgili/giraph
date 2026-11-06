//! Batch B9 parity suite (US-006): ports of the pinned upstream tests that
//! extract JSON, JSON5, Jsonnet, YAML, TOML, INI, Properties, CSV,
//! Requirements, RON, KDL, DotEnv, Diff, gitattributes, gitignore, SSH config,
//! Hyprlang, Protobuf, Thrift, Cap'n Proto, GraphQL, Prisma, Smithy, Pkl, and
//! WIT. The inventory is in `PORTING.md`, section "Batch B9".
//!
//! Upstream tests that run the index pipeline (`cbm_store_t`,
//! `index_repository`) assert node counts and edges. The port keeps the
//! extraction facts behind them: a node is a distinct QN of a definition, and
//! an upstream type-like count is the count of those definitions. The pipeline
//! half is N/A with a reason letter of design D4.
//!
//! The upstream tests call `cbm_extract_file` with an explicit language. The
//! port selects the row by name for the same reason: `.gitignore` and the
//! generic `config` file name have no extension entry, and `.conf` belongs to
//! INI, so a path alone cannot name the row of a case.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{FileFacts, LanguagePlugin, QnCtx, TablePlugin, linked_rows, registry};

// ---------------------------------------------------------------- helpers

/// `extract(src, lang, proj, path)` of upstream: the row is named, not found
/// by path.
fn xl(lang: &str, proj: &str, path: &str, src: &str) -> FileFacts {
    let row = linked_rows()
        .into_iter()
        .find(|r| r.name == lang)
        .unwrap_or_else(|| panic!("{lang}: not linked"));
    TablePlugin(row)
        .extract(path, src.as_bytes(), &QnCtx { project: proj })
        .unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

fn has_def_any(f: &FileFacts, name: &str) -> bool {
    f.defs.iter().any(|d| d.name == name)
}

fn count_defs_with_label(f: &FileFacts, label: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label).count()
}

/// Substring match on the module path, as upstream `has_import`.
fn has_import(f: &FileFacts, path_substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(path_substr))
}

/// The nodes of a label list: the distinct QNs of the definitions with one of
/// the labels (the store keeps one node per QN and label).
fn nodes(f: &FileFacts, labels: &[&str]) -> usize {
    f.defs
        .iter()
        .filter(|d| labels.contains(&d.label.as_str()))
        .map(|d| (d.label.as_str(), d.qn.as_str()))
        .collect::<BTreeSet<_>>()
        .len()
}

/// `gpe_type_nodes` (test_grammar_probe_e.c:140): the type-like labels.
fn types(f: &FileFacts) -> usize {
    nodes(f, &["Class", "Struct", "Interface", "Enum", "Trait", "Type"])
}

/// `label_histogram` (test_grammar_labels.c:25): `Label:count` of the labels of
/// the definitions, sorted by label, joined by `,`.
fn label_histogram(f: &FileFacts) -> String {
    let mut by: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for d in &f.defs {
        *by.entry(d.label.as_str()).or_default() += 1;
    }
    by.iter().map(|(l, n)| format!("{l}:{n}")).collect::<Vec<_>>().join(",")
}

/// The language row that claims `path` (`cbm_language_for_extension`).
fn lang_of(path: &str) -> Option<&'static str> {
    registry().for_path(path).map(|p| p.name())
}

enum Disp {
    /// Ported: the closure holds the upstream snippet and assertions.
    Port(Box<dyn Fn()>),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the
    /// upstream assertion that justifies it.
    Na(char, &'static str),
}

struct Case {
    /// Unique, stable: `<file prefix>:<line>` of the TEST block, or
    /// `<prefix>:<language>` for a table row.
    id: String,
    /// Upstream test name, or the table row.
    name: String,
    lang: &'static str,
    disp: Disp,
    /// What a partial port omits.
    note: &'static str,
}

fn port(id: &str, name: &str, lang: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang,
        disp: Disp::Port(Box::new(f)),
        note: "",
    }
}

fn port_note(id: &str, name: &str, lang: &'static str, note: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        note,
        ..port(id, name, lang, f)
    }
}

fn na(id: &str, name: &str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id: id.to_owned(),
        name: name.to_owned(),
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

/// Run one case body; `Err` carries the panic text.
fn run(f: &dyn Fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

// ----------------------------------------- test_grammar_regression.c table

/// A row of `CBM_GRAMMAR_CASES` (test_grammar_regression.c:280-354) with the
/// golden histogram of `LABEL_GOLDENS` (test_grammar_labels.c:107-243).
struct Reg {
    lang: &'static str,
    /// Display name of the language in the inventory.
    title: &'static str,
    path: &'static str,
    src: &'static str,
    min_defs: usize,
    expect: &'static [&'static str],
    golden: &'static str,
}

const REG: &[Reg] = &[
    Reg {
        lang: "protobuf",
        title: "Protobuf",
        path: "a.proto",
        src: "syntax = \"proto3\";\n\nmessage Foo {\n  int32 id = 1;\n}\n",
        min_defs: 1,
        expect: &["Foo"],
        golden: "Class:1,Module:1",
    },
    Reg {
        lang: "dotenv",
        title: "DotEnv",
        path: "a.env",
        src: "FOO=bar\nBAZ=qux\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "json",
        title: "JSON",
        path: "a.json",
        src: "{\"a\": 1, \"b\": [2, 3]}\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1,Variable:2",
    },
    Reg {
        lang: "json5",
        title: "JSON5",
        path: "a.json5",
        src: "{a: 1, b: 2}\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "jsonnet",
        title: "Jsonnet",
        path: "a.jsonnet",
        src: "{ a: 1, b: 2 }\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "yaml",
        title: "YAML",
        path: "a.yaml",
        src: "a: 1\nb:\n  - 2\n  - 3\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1,Variable:2",
    },
    Reg {
        lang: "toml",
        title: "TOML",
        path: "a.toml",
        src: "[section]\nkey = 1\n",
        min_defs: 0,
        expect: &[],
        golden: "Class:1,Module:1,Variable:1",
    },
    Reg {
        lang: "ini",
        title: "INI",
        path: "a.ini",
        src: "[section]\nkey=1\n",
        min_defs: 0,
        expect: &[],
        golden: "Class:1,Module:1,Variable:1",
    },
    Reg {
        lang: "csv",
        title: "CSV",
        path: "a.csv",
        src: "a,b,c\n1,2,3\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "graphql",
        title: "GraphQL",
        path: "a.graphql",
        src: "type Foo {\n  id: ID\n}\n",
        min_defs: 0,
        expect: &[],
        golden: "Class:1,Field:1,Module:1",
    },
    Reg {
        lang: "prisma",
        title: "Prisma",
        path: "a.prisma",
        src: "model Foo {\n  id Int @id\n}\n",
        min_defs: 0,
        expect: &[],
        golden: "Class:1,Field:1,Module:1",
    },
    Reg {
        lang: "thrift",
        title: "Thrift",
        path: "a.thrift",
        src: "service Foo {\n  void ping()\n}\n",
        min_defs: 0,
        expect: &[],
        golden: "Function:1,Module:1",
    },
    Reg {
        lang: "capnp",
        title: "Cap'n Proto",
        path: "a.capnp",
        src: "struct Foo {\n  id @0 :Int32;\n}\n",
        min_defs: 0,
        expect: &[],
        golden: "Class:1,Module:1",
    },
    Reg {
        lang: "smithy",
        title: "Smithy",
        path: "a.smithy",
        src: "namespace example\n\nstructure Foo {\n  id: Integer\n}\n",
        min_defs: 1,
        expect: &["Foo"],
        golden: "Class:1,Module:1",
    },
    Reg {
        lang: "wit",
        title: "WIT",
        path: "a.wit",
        src: "interface i {\n  record r { x: u32 }\n  enum e { a, b }\n  f: func() -> u32;\n}\n",
        min_defs: 3,
        expect: &["r", "e", "f"],
        golden: "Class:2,Function:1,Module:1",
    },
    Reg {
        lang: "kdl",
        title: "KDL",
        path: "a.kdl",
        src: "node \"x\" {\n}\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "ron",
        title: "RON",
        path: "a.ron",
        src: "(a: 1, b: 2)\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "pkl",
        title: "Pkl",
        path: "a.pkl",
        src: "foo = 1\nbar = 2\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "diff",
        title: "Diff",
        path: "a.diff",
        src: "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "requirements",
        title: "Requirements",
        path: "requirements.txt",
        src: "flask==1.0\nrequests>=2\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "properties",
        title: "Properties",
        path: "a.properties",
        src: "foo=1\nbar=2\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1,Variable:2",
    },
    Reg {
        lang: "gitignore",
        title: "gitignore",
        path: ".gitignore",
        src: "*.o\nbuild/\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "gitattributes",
        title: "gitattributes",
        path: ".gitattributes",
        src: "*.c text\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "sshconfig",
        title: "SSH config",
        path: "config",
        src: "Host x\n  HostName y\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
    Reg {
        lang: "hyprlang",
        title: "Hyprlang",
        path: "a.conf",
        src: "general {\n  gaps_in = 5\n}\n",
        min_defs: 0,
        expect: &[],
        golden: "Module:1",
    },
];

/// `grammar_regression_all` (test_grammar_regression.c:371) for one row.
fn gr_check(r: &'static Reg) {
    let f = xl(r.lang, "reg", r.path, r.src);
    assert!(
        f.defs.len() >= r.min_defs,
        "{}: defs={} < min={}",
        r.lang,
        f.defs.len(),
        r.min_defs
    );
    for e in r.expect {
        assert!(has_def_any(&f, e), "{}: missing def {e:?}", r.lang);
    }
}

/// `grammar_label_goldens` (test_grammar_labels.c:253) for one row.
fn gl_check(r: &'static Reg) {
    let f = xl(r.lang, "lbl", r.path, r.src);
    assert_eq!(label_histogram(&f), r.golden, "{}", r.lang);
}

// ------------------------------------------------- the case table

fn all_cases() -> Vec<Case> {
    let mut v: Vec<Case> = Vec::new();

    // test_extraction.c: Helm, YAML, and the Group E cases.
    v.push(port("ext:563", "extract_helm_values_toplevel_issue338", "YAML", || {
        let r = xl(
            "yaml",
            "chart",
            "values.yaml",
            "image:\n  repository: nginx\n  tag: latest\nreplicaCount: 3\nservice:\n  port: 80\n",
        );
        assert!(has_def(&r, "Variable", "image"));
        assert!(has_def(&r, "Variable", "replicaCount"));
        assert!(has_def(&r, "Variable", "service"));
        assert!(!has_def(&r, "Variable", "repository"));
        assert!(!has_def(&r, "Variable", "tag"));
        assert!(!has_def(&r, "Variable", "port"));
        assert_eq!(count_defs_with_label(&r, "Variable"), 3);
    }));
    v.push(port("ext:1808", "yaml_variables", "YAML", || {
        let r = xl(
            "yaml",
            "t",
            "config.yml",
            "name: myapp\nversion: 1.0\ndatabase:\n  host: localhost\n  port: 5432\n",
        );
        assert!(!r.defs.is_empty());
    }));
    v.push(port("ext:2992", "toml_basic", "TOML", || {
        let r = xl(
            "toml",
            "t",
            "config.toml",
            "[server]\nhost = \"localhost\"\nport = 8080\n\n[database]\nurl = \"postgres://localhost/db\"\nmax_connections = 10\n",
        );
        assert!(has_def(&r, "Class", "server"));
        assert!(has_def(&r, "Class", "database"));
        assert!(has_def(&r, "Variable", "host"));
        assert!(has_def(&r, "Variable", "port"));
    }));
    v.push(port("ext:3020", "json_object", "JSON", || {
        let r = xl(
            "json",
            "t",
            "config.json",
            "{\"name\": \"myapp\", \"version\": \"1.0.0\", \"scripts\": {\"build\": \"go build\", \"test\": \"go test ./...\"}}",
        );
        assert!(has_def(&r, "Variable", "name"));
        assert!(has_def(&r, "Variable", "version"));
    }));
    v.push(port("ext:3033", "protobuf_message", "Protobuf", || {
        let r = xl(
            "protobuf",
            "t",
            "user.proto",
            "syntax = \"proto3\";\npackage user;\nmessage User { int64 id = 1; string name = 2; string email = 3; }\nservice UserService { rpc GetUser(User) returns (User); }\n",
        );
        assert!(!r.defs.is_empty());
    }));
    v.push(port("ext:3046", "graphql_type", "GraphQL", || {
        let r = xl(
            "graphql",
            "t",
            "schema.graphql",
            "type User {\n  id: ID!\n  name: String!\n  email: String!\n}\ntype Query {\n  user(id: ID!): User\n  users: [User!]!\n}\n",
        );
        assert!(!r.defs.is_empty());
    }));

    // test_extraction.c: config_extraction_test.go ports.
    v.push(port("ext:4512", "toml_basic_table_and_pair", "TOML", || {
        let r = xl(
            "toml",
            "t",
            "config.toml",
            "[database]\nhost = \"localhost\"\nport = 5432\n",
        );
        assert_eq!(count_defs_with_label(&r, "Class"), 1);
        assert!(has_def(&r, "Class", "database"));
        assert!(count_defs_with_label(&r, "Variable") >= 2);
        assert!(has_def(&r, "Variable", "host"));
        assert!(has_def(&r, "Variable", "port"));
    }));
    v.push(port("ext:4526", "toml_nested_table", "TOML", || {
        let r = xl("toml", "t", "config.toml", "[server.http]\nport = 8080\n");
        assert!(count_defs_with_label(&r, "Class") >= 1);
    }));
    v.push(port("ext:4535", "toml_table_array_element", "TOML", || {
        let r = xl(
            "toml",
            "t",
            "config.toml",
            "[[servers]]\nname = \"alpha\"\n[[servers]]\nname = \"beta\"\n",
        );
        assert!(count_defs_with_label(&r, "Class") >= 2);
        assert!(count_defs_with_label(&r, "Variable") >= 2);
    }));
    v.push(port("ext:4546", "toml_dotted_key", "TOML", || {
        let r = xl("toml", "t", "config.toml", "database.host = \"localhost\"\n");
        assert!(count_defs_with_label(&r, "Variable") >= 1);
    }));
    v.push(port("ext:4556", "toml_quoted_key", "TOML", || {
        let r = xl("toml", "t", "config.toml", "\"unusual-key\" = \"value\"\n");
        assert!(count_defs_with_label(&r, "Variable") >= 1);
    }));
    v.push(port("ext:4565", "toml_empty_table", "TOML", || {
        let r = xl("toml", "t", "config.toml", "[empty]\n");
        assert_eq!(count_defs_with_label(&r, "Class"), 1);
        assert!(has_def(&r, "Class", "empty"));
        assert_eq!(count_defs_with_label(&r, "Variable"), 0);
    }));
    v.push(port("ext:4576", "toml_comments_only", "TOML", || {
        let r = xl("toml", "t", "config.toml", "# just a comment\n# another comment\n");
        assert_eq!(count_defs_with_label(&r, "Class"), 0);
        assert_eq!(count_defs_with_label(&r, "Variable"), 0);
    }));
    v.push(port("ext:4587", "toml_boolean_and_integer_values", "TOML", || {
        let r = xl(
            "toml",
            "t",
            "config.toml",
            "enabled = true\ncount = 42\nname = \"test\"\n",
        );
        assert!(count_defs_with_label(&r, "Variable") >= 3);
    }));
    v.push(port("ext:4599", "ini_basic_section_and_setting", "INI", || {
        let r = xl("ini", "t", "config.ini", "[database]\nhost = localhost\nport = 5432\n");
        assert!(count_defs_with_label(&r, "Class") >= 1);
        assert!(count_defs_with_label(&r, "Variable") >= 2);
    }));
    v.push(port("ext:4610", "ini_multiple_sections", "INI", || {
        let r = xl(
            "ini",
            "t",
            "config.ini",
            "[section1]\nkey1 = val1\n[section2]\nkey2 = val2\n",
        );
        assert!(count_defs_with_label(&r, "Class") >= 2);
        assert!(count_defs_with_label(&r, "Variable") >= 2);
    }));
    v.push(port("ext:4621", "ini_global_keys", "INI", || {
        let r = xl("ini", "t", "config.ini", "key1 = value1\nkey2 = value2\n");
        assert_eq!(count_defs_with_label(&r, "Class"), 0);
        assert!(count_defs_with_label(&r, "Variable") >= 2);
    }));
    v.push(port("ext:4631", "ini_comments", "INI", || {
        let r = xl(
            "ini",
            "t",
            "config.ini",
            "; comment\n# another comment\n[section]\nkey = val\n",
        );
        assert!(count_defs_with_label(&r, "Class") >= 1);
        assert!(count_defs_with_label(&r, "Variable") >= 1);
    }));
    v.push(port("ext:4644", "json_basic_pair", "JSON", || {
        let r = xl("json", "t", "config.json", "{\"host\": \"localhost\", \"port\": 5432}");
        assert!(count_defs_with_label(&r, "Variable") >= 2);
        assert!(has_def(&r, "Variable", "host"));
        assert!(has_def(&r, "Variable", "port"));
    }));
    v.push(port("ext:4656", "json_nested_object", "JSON", || {
        let r = xl(
            "json",
            "t",
            "config.json",
            "{\"database\": {\"host\": \"localhost\", \"port\": 5432}}",
        );
        assert!(count_defs_with_label(&r, "Variable") >= 3);
    }));
    v.push(port("ext:4666", "json_empty_object", "JSON", || {
        let r = xl("json", "t", "config.json", "{}");
        assert_eq!(count_defs_with_label(&r, "Variable"), 0);
    }));
    v.push(port("ext:4675", "json_boolean_null_values", "JSON", || {
        let r = xl(
            "json",
            "t",
            "config.json",
            "{\"enabled\": true, \"value\": null, \"name\": \"test\"}",
        );
        assert!(count_defs_with_label(&r, "Variable") >= 3);
    }));
    v.push(port("ext:4685", "json_package_json_deps", "JSON", || {
        let r = xl(
            "json",
            "t",
            "package.json",
            "{\"name\":\"pkg\",\"dependencies\":{\"express\":\"^4.0\",\"lodash\":\"^4.17\"}}",
        );
        assert!(count_defs_with_label(&r, "Variable") >= 4);
        assert!(has_def(&r, "Variable", "name"));
        assert!(has_def(&r, "Variable", "dependencies"));
        assert!(has_def(&r, "Variable", "express"));
        assert!(has_def(&r, "Variable", "lodash"));
    }));
    v.push(port_note(
        "ext:9019",
        "extract_variants_only_in_c_preprocessor_languages_c1",
        "JSON",
        "`variants` property omitted (a); the Python row belongs to another batch",
        || {
            let r = xl(
                "json",
                "p",
                "cmd.json",
                "{\n  \"a\": {\"name\": 1},\n  \"b\": {\"name\": 2}\n}\n",
            );
            // The fixture repeats one (QN, label) on distinct lines: the guard
            // that the upstream test keeps against an inert assertion.
            let repeated = r.defs.iter().enumerate().any(|(i, a)| {
                r.defs[..i]
                    .iter()
                    .any(|b| a.qn == b.qn && a.label == b.label && a.start_line != b.start_line)
            });
            assert!(repeated);
        },
    ));
    for (id, name, why) in [
        (
            "ext:11309",
            "yaml_toplevel_description_promoted_to_module_issue519",
            "asserts `mod->docstring` of the Module def (the top-level `description` promoted to prose); docstrings are dropped (design D4)",
        ),
        (
            "ext:11324",
            "yaml_block_scalar_description_promoted_issue519",
            "asserts `mod->docstring` of the Module def (a block-scalar `description`); docstrings are dropped (design D4)",
        ),
        (
            "ext:11341",
            "yaml_summary_promoted_when_no_description_issue519",
            "asserts `mod->docstring` of the Module def (the `summary` key); docstrings are dropped (design D4)",
        ),
        (
            "ext:11354",
            "json_toplevel_description_promoted_to_module_issue519",
            "asserts `mod->docstring` of the Module def (a JSON `description`); docstrings are dropped (design D4)",
        ),
        (
            "ext:11371",
            "config_description_only_at_top_level_issue519",
            "asserts that a nested `description` stays out of `mod->docstring`; docstrings are dropped (design D4)",
        ),
    ] {
        v.push(na(id, name, if id == "ext:11354" { "JSON" } else { "YAML" }, 'a', why));
    }

    // test_grammar_regression.c and test_grammar_labels.c rows.
    for r in REG {
        v.push(port(
            &format!("gr:{}", r.lang),
            &format!("grammar_regression_all {}", r.lang),
            r.title,
            move || gr_check(r),
        ));
    }
    for (lang, title) in [("k8s", "k8s"), ("kustomize", "Kustomize")] {
        v.push(na(
            &format!("gr:{lang}"),
            &format!("grammar_regression_all {lang}"),
            title,
            'a',
            "the row is a content-detected YAML dialect whose extractor (`extract_k8s.c`) emits Resource nodes and infra edges; both are dropped, and the row has no grammar of its own (design D4)",
        ));
    }
    for r in REG {
        v.push(port(
            &format!("gl:{}", r.lang),
            &format!("grammar_label_goldens {}", r.lang),
            r.title,
            move || gl_check(r),
        ));
    }
    for (lang, title) in [("k8s", "k8s"), ("kustomize", "Kustomize")] {
        v.push(na(
            &format!("gl:{lang}"),
            &format!("grammar_label_goldens {lang}"),
            title,
            'a',
            "the golden is `Module:1` of a content-detected YAML dialect; the row has no grammar of its own and its extractor emits dropped fields (design D4)",
        ));
    }

    // test_grammar_probe_e.c: IDL languages.
    v.push(port("gpe:205", "probe_proto_message_node", "Protobuf", || {
        let f = xl(
            "protobuf",
            "t",
            "user.proto",
            "syntax = \"proto3\";\npackage user;\n\nmessage User {\n  int64  id    = 1;\n  string name  = 2;\n  string email = 3;\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:223", "probe_proto_service_node", "Protobuf", || {
        let f = xl(
            "protobuf",
            "t",
            "svc.proto",
            "syntax = \"proto3\";\npackage svc;\n\nmessage Req  { string query = 1; }\nmessage Resp { string result = 1; }\n\nservice SearchService {\n  rpc Search(Req) returns (Resp);\n  rpc Suggest(Req) returns (Resp);\n}\n",
        );
        assert!(types(&f) >= 2);
        // The `rpc_name` fallback of `func_name_node` (extract_defs.c:241).
        assert!(has_def(&f, "Function", "Search"));
        assert!(has_def(&f, "Function", "Suggest"));
    }));
    v.push(port("gpe:242", "probe_proto_enum_node", "Protobuf", || {
        let f = xl(
            "protobuf",
            "t",
            "status.proto",
            "syntax = \"proto3\";\n\nenum Status {\n  STATUS_UNKNOWN = 0;\n  STATUS_ACTIVE  = 1;\n  STATUS_INACTIVE = 2;\n}\n\nmessage Item {\n  int64  id     = 1;\n  Status status = 2;\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port_note(
        "gpe:266",
        "probe_proto_import_edge",
        "Protobuf",
        "IMPORTS edge omitted (c); the import fact is asserted",
        || {
            let f = xl(
                "protobuf",
                "t",
                "event.proto",
                "syntax = \"proto3\";\npackage event;\nimport \"common.proto\";\nmessage Event {\n  string id = 1;\n  common.Timestamp created_at = 2;\n}\n",
            );
            assert!(has_import(&f, "common.proto"));
        },
    ));
    v.push(port("gpe:300", "probe_thrift_service_function", "Thrift", || {
        let f = xl(
            "thrift",
            "t",
            "calc.thrift",
            "namespace go calc\n\nservice Calculator {\n  i32 add(1: i32 a, 2: i32 b)\n  i32 subtract(1: i32 a, 2: i32 b)\n  i32 multiply(1: i32 a, 2: i32 b)\n}\n",
        );
        assert!(nodes(&f, &["Function"]) >= 1);
    }));
    v.push(port("gpe:319", "probe_thrift_struct_node", "Thrift", || {
        let f = xl(
            "thrift",
            "t",
            "types.thrift",
            "namespace go types\n\nstruct User {\n  1: required i64    id\n  2: required string name\n  3: optional string email\n}\n\nstruct Address {\n  1: required string street\n  2: required string city\n}\n",
        );
        assert!(!f.defs.is_empty());
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:341", "probe_thrift_exception_node", "Thrift", || {
        let f = xl(
            "thrift",
            "t",
            "errors.thrift",
            "namespace go errors\n\nexception NotFound {\n  1: required string message\n}\n\nexception Unauthorized {\n  1: required string reason\n}\n\nservice Auth {\n  void login(1: string user, 2: string pass)\n      throws (1: Unauthorized e)\n}\n",
        );
        assert!(nodes(&f, &["Function"]) >= 1);
    }));
    v.push(port_note(
        "gpe:365",
        "probe_thrift_include_edge",
        "Thrift",
        "IMPORTS edge omitted (c); the import fact is asserted",
        || {
            let f = xl(
                "thrift",
                "t",
                "service.thrift",
                "namespace go service\ninclude \"common.thrift\"\nstruct Event {\n  1: required string id\n  2: required common.Timestamp created_at\n}\nservice EventService {\n  Event getEvent(1: string id)\n}\n",
            );
            assert!(has_import(&f, "common.thrift"));
        },
    ));
    v.push(port("gpe:399", "probe_capnp_struct_node", "Cap'n Proto", || {
        let f = xl(
            "capnp",
            "t",
            "schema.capnp",
            "@0xdbb9ad1f14bf0b36;\n\nstruct Person {\n  id    @0 :UInt32;\n  name  @1 :Text;\n  email @2 :Text;\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:415", "probe_capnp_interface_node", "Cap'n Proto", || {
        let f = xl(
            "capnp",
            "t",
            "service.capnp",
            "@0xabc123def456789a;\n\nstruct Request  { query @0 :Text; }\nstruct Response { result @0 :Text; }\n\ninterface SearchService {\n  search @0 (req :Request) -> (resp :Response);\n}\n",
        );
        assert!(types(&f) >= 2);
    }));
    v.push(port("gpe:432", "probe_capnp_enum_node", "Cap'n Proto", || {
        let f = xl(
            "capnp",
            "t",
            "enums.capnp",
            "@0x1234567890abcdef;\n\nenum Color {\n  red   @0;\n  green @1;\n  blue  @2;\n}\n\nstruct Widget {\n  color @0 :Color;\n  label @1 :Text;\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port_note(
        "gpe:454",
        "probe_capnp_import_edge",
        "Cap'n Proto",
        "IMPORTS edge omitted (c); the import fact is asserted",
        || {
            let f = xl(
                "capnp",
                "t",
                "event.capnp",
                "@0x1122334455667788;\nusing Common = import \"common.capnp\";\nstruct Event {\n  id        @0 :Text;\n  createdAt @1 :Common.Timestamp;\n}\n",
            );
            assert!(has_import(&f, "common.capnp"));
        },
    ));
    v.push(port("gpe:486", "probe_wit_record_enum_function", "WIT", || {
        let f = xl(
            "wit",
            "t",
            "types.wit",
            "interface geometry {\n  record point { x: u32, y: u32 }\n  enum color { red, green, blue }\n  area: func() -> u32;\n}\n",
        );
        assert!(types(&f) >= 2);
        assert!(nodes(&f, &["Function"]) >= 1);
    }));
    v.push(port("gpe:502", "probe_wit_world_node", "WIT", || {
        let f = xl(
            "wit",
            "t",
            "world.wit",
            "world calculator {\n  export add: func(a: u32, b: u32) -> u32;\n  export subtract: func(a: u32, b: u32) -> u32;\n}\n",
        );
        assert!(nodes(&f, &["Function"]) >= 1);
    }));
    v.push(port("gpe:521", "probe_wit_type_alias", "WIT", || {
        let f = xl(
            "wit",
            "t",
            "alias.wit",
            "interface types {\n  type error-code = u32;\n  record error { code: error-code, msg: string }\n  get-error: func(code: error-code) -> error;\n}\n",
        );
        assert!(types(&f) >= 1);
        assert!(nodes(&f, &["Function"]) >= 1);
    }));
    v.push(port("gpe:536", "probe_wit_variant_node", "WIT", || {
        let f = xl(
            "wit",
            "t",
            "result.wit",
            "interface result-types {\n  variant result {\n    ok(u32),\n    err(string),\n  }\n  unwrap: func(r: result) -> u32;\n}\n",
        );
        assert!(!f.defs.is_empty());
    }));
    v.push(port_note(
        "gpe:553",
        "probe_wit_use_edge",
        "WIT",
        "IMPORTS edge omitted (c); the import fact is asserted",
        || {
            let f = xl(
                "wit",
                "t",
                "geometry.wit",
                "interface geometry {\n  use types.{point};\n  distance: func(a: point, b: point) -> u32;\n}\n",
            );
            assert!(has_import(&f, "types"));
        },
    ));
    v.push(port("gpe:583", "probe_smithy_structure_node", "Smithy", || {
        let f = xl(
            "smithy",
            "t",
            "model.smithy",
            "$version: \"2\"\n\nnamespace com.example\n\nstructure User {\n  @required\n  id: String\n  name: String\n  email: String\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:607", "probe_smithy_service_node", "Smithy", || {
        let f = xl(
            "smithy",
            "t",
            "service.smithy",
            "namespace com.example\n\nservice UserService {\n  version: \"2024-01-01\"\n  operations: [GetUser, CreateUser]\n}\n\noperation GetUser {\n  input: GetUserInput\n  output: GetUserOutput\n}\n\noperation CreateUser {\n  input: CreateUserInput\n}\n\nstructure GetUserInput    { @required id: String }\nstructure GetUserOutput   { id: String, name: String }\nstructure CreateUserInput { @required name: String }\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:635", "probe_smithy_enum_node", "Smithy", || {
        let f = xl(
            "smithy",
            "t",
            "enum.smithy",
            "namespace com.example\n\nenum Status {\n  ACTIVE = \"active\"\n  INACTIVE = \"inactive\"\n  PENDING = \"pending\"\n}\n\nstructure Item {\n  id: String\n  status: Status\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port_note(
        "gpe:657",
        "probe_smithy_use_edge",
        "Smithy",
        "IMPORTS edge omitted (c); the import fact is asserted",
        || {
            let f = xl(
                "smithy",
                "t",
                "events.smithy",
                "namespace com.example.events\nuse com.example.common#Timestamp\nstructure Event {\n  id: String\n  createdAt: Timestamp\n}\n",
            );
            assert!(has_import(&f, "com.example.common.Timestamp"));
        },
    ));
    v.push(port("gpe:689", "probe_prisma_model_node", "Prisma", || {
        let f = xl(
            "prisma",
            "t",
            "schema.prisma",
            "generator client {\n  provider = \"prisma-client-js\"\n}\n\ndatasource db {\n  provider = \"postgresql\"\n  url      = env(\"DATABASE_URL\")\n}\n\nmodel User {\n  id    Int    @id @default(autoincrement())\n  name  String\n  email String @unique\n}\n",
        );
        assert!(has_def(&f, "Class", "User"));
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:712", "probe_prisma_multiple_models", "Prisma", || {
        let f = xl(
            "prisma",
            "t",
            "blog.prisma",
            "model User {\n  id    Int    @id @default(autoincrement())\n  name  String\n  posts Post[]\n}\n\nmodel Post {\n  id       Int    @id @default(autoincrement())\n  title    String\n  content  String\n  authorId Int\n  author   User   @relation(fields: [authorId], references: [id])\n}\n",
        );
        assert!(types(&f) >= 2);
    }));
    v.push(port("gpe:734", "probe_prisma_enum_node", "Prisma", || {
        let f = xl(
            "prisma",
            "t",
            "status.prisma",
            "enum Role {\n  USER\n  ADMIN\n  MODERATOR\n}\n\nmodel Account {\n  id   Int  @id @default(autoincrement())\n  role Role @default(USER)\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:753", "probe_prisma_datasource_only", "Prisma", || {
        let f = xl(
            "prisma",
            "t",
            "config.prisma",
            "generator client {\n  provider = \"prisma-client-js\"\n}\n\ndatasource db {\n  provider = \"sqlite\"\n  url      = \"file:./dev.db\"\n}\n",
        );
        assert!(!f.defs.is_empty());
    }));
    v.push(port("gpe:781", "probe_graphql_type_node", "GraphQL", || {
        let f = xl(
            "graphql",
            "t",
            "schema.graphql",
            "type User {\n  id:    ID!\n  name:  String!\n  email: String!\n}\n",
        );
        assert!(has_def(&f, "Class", "User"));
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:795", "probe_graphql_multiple_types", "GraphQL", || {
        let f = xl(
            "graphql",
            "t",
            "schema.gql",
            "type Query {\n  user(id: ID!): User\n  users: [User!]!\n}\n\ntype User {\n  id:    ID!\n  name:  String!\n  posts: [Post!]!\n}\n\ntype Post {\n  id:      ID!\n  title:   String!\n  content: String!\n}\n",
        );
        assert!(types(&f) >= 2);
    }));
    v.push(port("gpe:820", "probe_graphql_interface_node", "GraphQL", || {
        let f = xl(
            "graphql",
            "t",
            "iface.graphql",
            "interface Node {\n  id: ID!\n}\n\ntype User implements Node {\n  id:   ID!\n  name: String!\n}\n",
        );
        assert!(types(&f) >= 1);
    }));
    v.push(port("gpe:837", "probe_graphql_input_type", "GraphQL", || {
        let f = xl(
            "graphql",
            "t",
            "mutations.graphql",
            "input CreateUserInput {\n  name:  String!\n  email: String!\n}\n\ntype Mutation {\n  createUser(input: CreateUserInput!): User!\n}\n\ntype User {\n  id:   ID!\n  name: String!\n}\n",
        );
        assert!(types(&f) >= 2);
    }));

    // test_grammar_probe_g.c: data and config languages.
    v.push(port("gpg:442", "probe_json_variable_nodes", "JSON", || {
        let f = xl(
            "json",
            "t",
            "config.json",
            "{\n  \"name\": \"myproject\",\n  \"version\": \"1.0.0\"\n}\n",
        );
        assert!(count_defs_with_label(&f, "Variable") >= 2);
        assert!(count_defs_with_label(&f, "Module") >= 1);
    }));
    v.push(port("gpg:455", "probe_json_more_variables", "JSON", || {
        let f = xl(
            "json",
            "t",
            "data.json",
            "{\n  \"name\": \"demo\",\n  \"version\": \"0.1.0\",\n  \"description\": \"A demo project\"\n}\n",
        );
        assert!(count_defs_with_label(&f, "Variable") >= 2);
    }));
    v.push(port("gpg:479", "probe_json5_module_only", "JSON5", || {
        let f = xl(
            "json5",
            "t",
            "config.json5",
            "{\n  // comments allowed\n  name: 'myproject',\n  version: '1.0',\n}\n",
        );
        assert_eq!(count_defs_with_label(&f, "Module"), 1);
        assert_eq!(count_defs_with_label(&f, "Variable"), 0);
    }));
    v.push(port("gpg:500", "probe_yaml_variable_nodes", "YAML", || {
        let f = xl("yaml", "t", "config.yaml", "name: myproject\nversion: 1.0.0\n");
        assert!(count_defs_with_label(&f, "Variable") >= 2);
        assert!(count_defs_with_label(&f, "Module") >= 1);
    }));
    v.push(port("gpg:511", "probe_yaml_three_keys", "YAML", || {
        let f = xl("yaml", "t", "app.yaml", "host: localhost\nport: 8080\ndebug: true\n");
        assert!(count_defs_with_label(&f, "Variable") >= 2);
    }));
    v.push(port("gpg:529", "probe_toml_table_and_key", "TOML", || {
        let f = xl(
            "toml",
            "t",
            "Cargo.toml",
            "[package]\nname = \"mylib\"\nversion = \"0.1.0\"\n",
        );
        assert!(count_defs_with_label(&f, "Class") >= 1);
        assert!(count_defs_with_label(&f, "Variable") >= 1);
        assert!(count_defs_with_label(&f, "Module") >= 1);
    }));
    v.push(port("gpg:543", "probe_toml_multiple_tables", "TOML", || {
        let f = xl(
            "toml",
            "t",
            "pyproject.toml",
            "[tool.poetry]\nname = \"demo\"\n\n[tool.poetry.dependencies]\npython = \"^3.9\"\n",
        );
        assert!(count_defs_with_label(&f, "Class") >= 1);
    }));
    v.push(port("gpg:563", "probe_ini_section_and_key", "INI", || {
        let f = xl("ini", "t", "app.ini", "[database]\nhost = localhost\nport = 5432\n");
        assert!(count_defs_with_label(&f, "Class") >= 1);
        assert!(count_defs_with_label(&f, "Variable") >= 1);
        assert!(count_defs_with_label(&f, "Module") >= 1);
    }));
    v.push(port("gpg:577", "probe_ini_conf_extension", "INI", || {
        // The `.conf` extension belongs to INI (`cbm_language_for_extension`).
        assert_eq!(lang_of("server.conf"), Some("ini"));
        let f = xl("ini", "t", "server.conf", "[server]\nlisten = 0.0.0.0\n");
        assert!(count_defs_with_label(&f, "Class") >= 1);
        assert!(count_defs_with_label(&f, "Variable") >= 1);
    }));
    v.push(port("gpg:595", "probe_csv_module_only", "CSV", || {
        let f = xl(
            "csv",
            "t",
            "data.csv",
            "id,name,score\n1,Alice,95\n2,Bob,87\n3,Carol,92\n",
        );
        assert_eq!(count_defs_with_label(&f, "Module"), 1);
        assert_eq!(count_defs_with_label(&f, "Class"), 0);
        assert_eq!(count_defs_with_label(&f, "Variable"), 0);
    }));
    v.push(port_note(
        "gpg:696",
        "probe_dotenv_module_only",
        "DotEnv",
        "file routing of `.env` by `index_repository` omitted (c); the row and the Module def are asserted",
        || {
            assert_eq!(lang_of(".env"), Some("dotenv"));
            let f = xl(
                "dotenv",
                "t",
                ".env",
                "DATABASE_URL=postgres://localhost/mydb\nSECRET_KEY=supersecret\nDEBUG=true\n",
            );
            assert_eq!(count_defs_with_label(&f, "Module"), 1);
            assert_eq!(count_defs_with_label(&f, "Variable"), 0);
        },
    ));
    v.push(port_note(
        "gpg:713",
        "probe_dotenv_local_suffix",
        "DotEnv",
        "file routing of `.env.local` by `index_repository` omitted (c); the row and the Module def are asserted",
        || {
            assert_eq!(lang_of(".env.local"), Some("dotenv"));
            let f = xl("dotenv", "t", ".env.local", "API_KEY=local-test-key\nPORT=3001\n");
            assert!(count_defs_with_label(&f, "Module") >= 1);
        },
    ));
    v.push(na(
        "gpg:734",
        "probe_gitignore_module_only",
        "gitignore",
        'c',
        "asserts `m.modules == 0`: `index_repository` consumes `.gitignore` as ignore rules and never indexes it (discover policy); the extraction half is gr:gitignore and gl:gitignore",
    ));
    v.push(port_note(
        "gpg:761",
        "probe_gitattributes_module_only",
        "gitattributes",
        "file routing by `index_repository` omitted (c); the row and the Module def are asserted",
        || {
            assert_eq!(lang_of(".gitattributes"), Some("gitattributes"));
            let f = xl(
                "gitattributes",
                "t",
                ".gitattributes",
                "*.c text eol=lf\n*.h text eol=lf\n*.png binary\n*.jpg binary\n",
            );
            assert_eq!(count_defs_with_label(&f, "Module"), 1);
            assert_eq!(count_defs_with_label(&f, "Variable"), 0);
        },
    ));
    v.push(port("gpg:785", "probe_properties_module_only", "Properties", || {
        let f = xl(
            "properties",
            "t",
            "app.properties",
            "server.host=localhost\nserver.port=8080\nlog.level=INFO\n",
        );
        assert_eq!(count_defs_with_label(&f, "Module"), 1);
        assert_eq!(count_defs_with_label(&f, "Variable"), 3);
    }));
    v.push(port(
        "gpg:809",
        "probe_requirements_module_only",
        "Requirements",
        || {
            assert_eq!(lang_of("requirements.txt"), Some("requirements"));
            let f = xl(
                "requirements",
                "t",
                "requirements.txt",
                "flask==2.3.0\nrequests>=2.28.0\nsqlalchemy~=2.0\n",
            );
            assert_eq!(count_defs_with_label(&f, "Module"), 1);
        },
    ));
    v.push(na(
        "gpg:821",
        "probe_requirements_depends_on_edge",
        "Requirements",
        'c',
        "asserts `m.depends >= 1`, DEPENDS_ON edges of the index pipeline; the grammar-only extractor emits no dependency fact (the test is RED upstream: no requirements edge resolver)",
    ));
    v.push(port("gpg:839", "probe_diff_module_only", "Diff", || {
        let f = xl(
            "diff",
            "t",
            "changes.diff",
            "--- a/main.c\n+++ b/main.c\n@@ -1,5 +1,6 @@\n #include <stdio.h>\n+#include <stdlib.h>\n \n int main(void) {\n-    printf(\"hello\\n\");\n+    printf(\"hello world\\n\");\n     return 0;\n }\n",
        );
        assert_eq!(count_defs_with_label(&f, "Module"), 1);
        assert_eq!(count_defs_with_label(&f, "Variable"), 0);
    }));
    v.push(port("gpg:916", "probe_sshconfig_module_only", "SSH config", || {
        assert_eq!(lang_of("ssh_config"), Some("sshconfig"));
        let f = xl(
            "sshconfig",
            "t",
            "ssh_config",
            "Host bastion\n  HostName 10.0.0.1\n  User ubuntu\n  IdentityFile ~/.ssh/id_rsa\n\nHost dev\n  HostName dev.example.com\n  User deploy\n",
        );
        assert_eq!(count_defs_with_label(&f, "Module"), 1);
        assert_eq!(count_defs_with_label(&f, "Variable"), 0);
    }));

    // test_grammar_probe_f.c, test_openapi.c: the content-detected YAML rows.
    v.push(na(
        "gpf:330",
        "probe_k8s_* and probe_kustomize_* (the k8s, Kustomize, and infra-scan tests of test_grammar_probe_f.c:330-3768)",
        "k8s",
        'a',
        "index Kubernetes, Kustomize, Flux, Terraform, and Ansible files through the pipeline and assert Resource nodes, INFRA_MAPS and DEPLOYS edges, routes, and MCP traces; those nodes are dropped fields and the extractors (`extract_k8s.c`, `pass_k8s.c`) are out of scope (design D4)",
    ));
    v.push(na(
        "oa:75",
        "openapi_yaml",
        "OpenAPI",
        'a',
        "asserts Route nodes, their properties, and doc links of an OpenAPI document (`openapi.c`); routes and doc links are dropped fields (design D4)",
    ));
    v.push(na(
        "oa:104",
        "openapi_json",
        "OpenAPI",
        'a',
        "asserts Route nodes and links of an OpenAPI JSON document and the OpenAPI row of `cbm_language_for_filename`; the row has no grammar and its nodes are dropped (design D4)",
    ));
    v.push(na(
        "oa:197",
        "openapi_graph",
        "OpenAPI",
        'a',
        "asserts the MENTIONS edges and Route nodes of an indexed OpenAPI document; routes and doc links are dropped fields (design D4)",
    ));

    // test_parse_coverage.c, test_stack_overflow.c, test_lang_contract.c.
    v.push(port_note(
        "pc:451",
        "missing_final_newline_not_flagged_across_grammars_issue1610 (Hyprlang row)",
        "Hyprlang",
        "the Tcl, Fish, and go.mod rows belong to batches B7 and B4",
        || {
            let f = xl("hyprlang", "t", "hypr.conf", "general {\n  gaps_in = 5\n}");
            assert!(!f.parse_incomplete);
        },
    ));
    v.push(port("so:288", "yaml_vars_exceed_256", "YAML", || {
        let mut src = String::new();
        for i in 0..300 {
            src.push_str(&format!("key_{i}: value_{i}\n"));
        }
        let f = xl("yaml", "test", "many_keys.yaml", &src);
        assert_eq!(count_defs_with_label(&f, "Variable"), 300);
    }));
    v.push(port_note(
        "lc:746",
        "contract_all_grammars_in_graph",
        "all B9 rows",
        "the index pipeline and the store are omitted (c); the non-Module definitions of each fixture are asserted",
        || {
            // The rows that discover does not route are allow-listed upstream
            // (test_lang_contract.c:635).
            let allow = ["dotenv", "gitignore", "gitattributes", "sshconfig"];
            for r in REG.iter().filter(|r| !allow.contains(&r.lang)) {
                let f = xl(r.lang, "lc", r.path, r.src);
                let defs = f.defs.iter().filter(|d| d.label != "Module").count();
                assert!(defs >= r.min_defs, "{}: defs={defs} < min={}", r.lang, r.min_defs);
            }
        },
    ));

    // test_language.c: extension and file-name routing.
    for (id, name, lang, paths, want) in [
        ("lang:369", "lang_ext_yaml", "YAML", &["a.yml"][..], "yaml"),
        ("lang:373", "lang_ext_yaml2", "YAML", &["a.yaml"], "yaml"),
        ("lang:377", "lang_ext_toml", "TOML", &["a.toml"], "toml"),
        ("lang:405", "lang_ext_json", "JSON", &["a.json"], "json"),
        ("lang:471", "lang_ext_protobuf", "Protobuf", &["a.proto"], "protobuf"),
        ("lang:475", "lang_ext_graphql", "GraphQL", &["a.graphql"], "graphql"),
        ("lang:479", "lang_ext_gql", "GraphQL", &["a.gql"], "graphql"),
        ("lang:507", "lang_ext_ini", "INI", &["a.ini"], "ini"),
        ("lang:511", "lang_ext_cfg", "INI", &["a.cfg"], "ini"),
        ("lang:515", "lang_ext_conf", "INI", &["a.conf"], "ini"),
        ("lang:1093", "lang_ext_prisma", "Prisma", &["a.prisma"], "prisma"),
        ("lang:1098", "lang_ext_hyprlang", "Hyprlang", &["a.hl"], "hyprlang"),
        ("lang:1103", "lang_ext_diff", "Diff", &["a.diff", "a.patch"], "diff"),
        ("lang:1114", "lang_ext_kdl", "KDL", &["a.kdl"], "kdl"),
        ("lang:1119", "lang_ext_json5", "JSON5", &["a.json5"], "json5"),
        (
            "lang:1124",
            "lang_ext_jsonnet",
            "Jsonnet",
            &["a.jsonnet", "a.libsonnet"],
            "jsonnet",
        ),
        ("lang:1130", "lang_ext_ron", "RON", &["a.ron"], "ron"),
        ("lang:1135", "lang_ext_thrift", "Thrift", &["a.thrift"], "thrift"),
        ("lang:1140", "lang_ext_capnp", "Cap'n Proto", &["a.capnp"], "capnp"),
        (
            "lang:1145",
            "lang_ext_properties",
            "Properties",
            &["a.properties"],
            "properties",
        ),
        ("lang:1166", "lang_ext_csv", "CSV", &["a.csv"], "csv"),
        ("lang:1310", "lang_ext_smithy", "Smithy", &["a.smithy"], "smithy"),
        ("lang:1315", "lang_ext_wit", "WIT", &["a.wit"], "wit"),
        ("lang:1325", "lang_ext_pkl", "Pkl", &["a.pkl"], "pkl"),
    ] {
        v.push(port(id, name, lang, move || {
            for p in paths {
                assert_eq!(lang_of(p), Some(want), "{p}");
            }
        }));
    }
    v.push(na(
        "lang:1436",
        "language_classify table row package.json",
        "JSON",
        'c',
        "asserts that `package.json` yields no language (`IGNORED_JSON_FILES`, language.c:1679): discover policy of the file walk; giraph selects files in its tree domain and routes `package.json` to the JSON row",
    ));
    v.push(port(
        "lang:1437",
        "language_classify table row data.json",
        "JSON",
        || {
            assert_eq!(lang_of("data.json"), Some("json"));
        },
    ));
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

#[test]
fn harness_detects_failures() {
    assert!(run(&|| panic!("boom")).is_err());
    assert!(run(&|| assert_eq!(1, 2)).is_err());
    assert!(run(&|| {}).is_ok());
}

/// Every language of the batch has a regression row and a golden row.
#[test]
fn every_b9_language_has_a_regression_row() {
    let want = [
        "capnp",
        "csv",
        "diff",
        "dotenv",
        "gitattributes",
        "gitignore",
        "graphql",
        "hyprlang",
        "ini",
        "json",
        "json5",
        "jsonnet",
        "kdl",
        "pkl",
        "prisma",
        "properties",
        "protobuf",
        "requirements",
        "ron",
        "smithy",
        "sshconfig",
        "thrift",
        "toml",
        "wit",
        "yaml",
    ];
    let have: Vec<&str> = REG.iter().map(|r| r.lang).collect();
    let mut sorted = have.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, want);
    for l in want {
        assert!(linked_rows().iter().any(|r| r.name == l), "{l}: not linked");
    }
}

/// Every case has a unique id; every N/A names a reason letter of design D4 and a justification; `PORTING.md` lists exactly
/// the cases of the suite with the same disposition.
#[test]
fn inventory_matches_porting_md() {
    let cases = all_cases();
    let mut ids = BTreeSet::new();
    for c in &cases {
        assert!(ids.insert(c.id.clone()), "duplicate id {}", c.id);
        if let Disp::Na(letter, why) = &c.disp {
            assert!(matches!(letter, 'a' | 'b' | 'c'), "{}: reason letter {letter:?}", c.id);
            assert!(why.len() > 20, "{}: justification too short", c.id);
        }
    }
    let md = include_str!("../PORTING.md");
    let section = md
        .split("\n## Batch B9\n")
        .nth(1)
        .expect("`## Batch B9` section in PORTING.md");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Id ") && !l.starts_with("|---"))
        .filter(|l| l.split(" | ").count() == 5)
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    let by_id: std::collections::BTreeMap<_, _> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    for r in &rows {
        let (id, name, lang, disp, note) = (r[0], r[1], r[2], r[3], r[4]);
        let c = by_id
            .get(id)
            .unwrap_or_else(|| panic!("PORTING.md row {id} ({lang}) has no case"));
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
