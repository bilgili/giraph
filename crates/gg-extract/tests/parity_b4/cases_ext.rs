//! Batch B4 parity cases from `test_extraction.c` (Go, Rust, Zig, Elixir, Erlang,
//! Go templates), `test_stack_overflow.c`, `test_parse_coverage.c`, and
//! `test_grammar_probe_b.c`. The id is `<file prefix>:<line of the TEST block>`.

use super::support::*;

/// `lsp_go_deep_nesting_no_crash`: `f(f(f(...1...)))` nested `depth` levels inside a Go function.
/// Upstream guards the Go language server against deep recursion; the port has no such pass, so
/// the check is that the extraction finishes with the function found.
fn deep_go_nesting(depth: usize) {
    let mut src = String::from("package p\nfunc f(a int) int { return a }\nfunc g() int { return ");
    for _ in 0..depth {
        src.push_str("f(");
    }
    src.push('1');
    src.push_str(&")".repeat(depth));
    src.push_str(" }\n");
    let r = x("test", "deep.go", &src);
    assert!(has_def(&r, "Function", "g"));
}

pub fn cases() -> Vec<Case> {
    vec![
        port("ext:541", "extract_helm_templates_issue338", "gotemplate", || {
            let r = x(
                "chart",
                "templates/_helpers.tpl",
                "{{- define \"chart.fullname\" -}}\n{{- .Release.Name -}}\n{{- end -}}\n\n{{- define \"chart.labels\" -}}\napp: {{ include \"chart.fullname\" . }}\nchart: {{ template \"chart.fullname\" . }}\n{{- end -}}\n",
            );
            // define -> Function nodes
            assert!(has_def(&r, "Function", "chart.fullname"));
            assert!(has_def(&r, "Function", "chart.labels"));
            // include / template -> CALLS to the named template (not to "include")
            assert!(has_call(&r, "chart.fullname"));
            assert!(!r.calls.iter().any(|c| c.callee_name == "include"));
        }),
        port("ext:1027", "rust_function", "rust", || {
            let r = x(
                "t",
                "main.rs",
                "fn main() { println!(\"Hello\"); }\npub fn add(a: i32, b: i32) -> i32 { a + b }\n",
            );
            assert!(has_def(&r, "Function", "main"));
            assert!(has_def(&r, "Function", "add"));
        }),
        port("ext:1039", "rust_struct", "rust", || {
            let r = x(
                "t",
                "point.rs",
                "pub struct Point { pub x: f64, pub y: f64 }\nimpl Point { pub fn new(x: f64, y: f64) -> Self { Point { x, y } } }\n",
            );
            assert!(has_def(&r, "Struct", "Point"));
            assert!(has_def(&r, "Method", "new"));
        }),
        port("ext:1052", "go_function", "go", || {
            let r = x(
                "t",
                "main.go",
                "package main\nfunc Greet(name string) string { return \"Hello, \" + name }\nfunc main() { Greet(\"World\") }\n",
            );
            assert!(has_def(&r, "Function", "Greet"));
            assert!(has_def(&r, "Function", "main"));
        }),
        port("ext:1064", "go_struct", "go", || {
            let r = x(
                "t",
                "server.go",
                "package main\ntype Server struct { Host string; Port int }\nfunc (s *Server) Start() error { return nil }\n",
            );
            assert!(has_def(&r, "Struct", "Server"));
            assert!(has_def(&r, "Method", "Start"));
        }),
        port("ext:1076", "go_interface", "go", || {
            let r = x(
                "t",
                "handler.go",
                "package main\ntype Handler interface { ServeHTTP() error; Close() }\n",
            );
            assert!(has_def_any(&r, "Handler"));
        }),
        port("ext:1088", "zig_function", "zig", || {
            let r = x(
                "t",
                "main.zig",
                "const std = @import(\"std\");\npub fn add(a: i32, b: i32) i32 { return a + b; }\n",
            );
            assert!(has_def(&r, "Function", "add"));
        }),
        port("ext:1730", "elixir_function", "elixir", || {
            let r = x(
                "t",
                "greeter.ex",
                "defmodule Greeter do\n  def greet(name), do: \"Hello #{name}\"\n  defp helper, do: nil\nend\n",
            );
            assert!(has_def(&r, "Function", "greet"));
        }),
        // Upstream asserts `first_string_arg` of the `get` call (dropped field, reason a). The
        // retained part is ported: one call `get` exists, inside `run`.
        port("ext:1745", "elixir_call_string_argument", "elixir", || {
            let r = x(
                "t",
                "sample.ex",
                "defmodule Sample do\n  def run do\n    get(\"/wallets\", WalletController)\n  end\nend\n",
            );
            let gets: Vec<_> = r.calls.iter().filter(|c| c.callee_name == "get").collect();
            assert_eq!(gets.len(), 1);
            assert_eq!(gets[0].enclosing_func_qn, "t.sample.run");
        }),
        port("ext:1792", "erlang_function", "erlang", || {
            let r = x(
                "t",
                "math.erl",
                "-module(math).\n-export([add/2]).\nadd(X, Y) -> X + Y.\nmultiply(X, Y) -> X * Y.\n",
            );
            assert!(has_def(&r, "Function", "add"));
        }),
        port("ext:2536", "rust_enum", "rust", || {
            let r = x("t", "dir.rs", "pub enum Direction { North, South, East, West }\n");
            assert!(!r.defs.is_empty());
            assert!(has_def(&r, "Enum", "Direction"));
        }),
        port("ext:2547", "zig_struct", "zig", || {
            let r = x(
                "t",
                "point.zig",
                "const Point = struct { x: f32, y: f32, pub fn dist(self: Point) f32 { return self.x + self.y; } };\n",
            );
            assert!(!r.defs.is_empty());
            assert!(has_def(&r, "Class", "Point"));
        }),
        port("ext:3471", "go_function_extraction", "go", || {
            let r = x(
                "test",
                "main.go",
                "package main\n\n// Greet returns a greeting.\nfunc Greet(name string) string {\n\treturn \"Hello, \" + name\n}\n\nfunc main() {\n\tGreet(\"world\")\n}\n",
            );
            assert!(has_def(&r, "Function", "Greet"));
            assert!(has_def(&r, "Function", "main"));
            assert!(has_call(&r, "Greet"));
        }),
        port("ext:3847", "go_calls", "go", || {
            let r = x(
                "t",
                "main.go",
                "package main\nimport \"fmt\"\nfunc main() { fmt.Println(\"hello\") }\n",
            );
            assert!(has_call(&r, "fmt.Println"));
        }),
        port("ext:3922", "go_imports", "go", || {
            let r = x(
                "t",
                "main.go",
                "package main\n\nimport \"fmt\"\nimport (\n    \"os\"\n    net \"net/http\"\n)\n",
            );
            assert!(!r.imports.is_empty());
            assert!(has_import(&r, "fmt"));
        }),
        port("ext:3937", "go_cgo_pseudo_import_dropped", "go", || {
            let r = x(
                "t",
                "cgo.go",
                "package m\n\n/*\nstatic int helper(void) { return 1; }\n*/\nimport \"C\"\n\nimport \"fmt\"\n\nfunc Run() { fmt.Println(C.helper()) }\n",
            );
            assert!(has_import(&r, "fmt"));
            assert!(r.imports.iter().all(|i| i.module_path != "C"));
        }),
        port("ext:3986", "extract_go_struct_fields_have_nodes", "go", || {
            let r = x(
                "t",
                "cfg.go",
                "package fxf\n\ntype Config struct {\n\tName    string\n\tTimeout int\n\tNested  *Config\n\t_       [8]byte\n}\n\ntype Reader interface {\n\tRead(p []byte) (int, error)\n\tClose() error\n}\n",
            );
            assert_eq!(count_defs_with_label(&r, "Field"), 3);
            assert!(has_def(&r, "Field", "Name"));
            assert!(has_def(&r, "Field", "Timeout"));
            assert!(has_def(&r, "Field", "Nested"));
            assert!(!has_def(&r, "Field", "_"));
            // Each field carries its declared type in return_type.
            for d in r.defs.iter().filter(|d| d.label == "Field") {
                let rt = d.return_type.as_deref().expect("a Field has a return_type");
                match d.name.as_str() {
                    "Name" => assert_eq!(rt, "string"),
                    "Timeout" => assert_eq!(rt, "int"),
                    "Nested" => assert_eq!(rt, "*Config"),
                    other => panic!("unexpected Field {other}"),
                }
            }
            // Interface members keep extracting exactly as before.
            assert!(has_def(&r, "Method", "Read"));
            assert!(has_def(&r, "Method", "Close"));
        }),
        port("ext:4045", "rust_imports", "rust", || {
            let r = x(
                "t",
                "main.rs",
                "use std::collections::HashMap;\nuse std::io::{self, Write};\nuse serde::Serialize;\nfn main() {}\n",
            );
            assert!(!r.imports.is_empty());
            assert!(has_import(&r, "std::collections::HashMap"));
        }),
        port("ext:4138", "import_stress_go", "go", || {
            // 5,000 single-line Go imports: the walk stays linear.
            const N: usize = 5000;
            let mut src = String::from("package stress\n");
            for k in 0..N {
                src.push_str(&format!("import \"pkg/{k:05}\"\n"));
            }
            let r = x("t", "stress.go", &src);
            assert_eq!(r.imports.len(), N);
        }),
        na(
            "ext:6136",
            "extract_go_binary_concat_url_issue1249",
            "go",
            'a',
            "asserts `first_string_arg` of the `mux.HandleFunc` and `http.Get` calls (route and URL args are dropped)",
        ),
        na(
            "ext:6166",
            "extract_go_binary_concat_url_no_literal_suffix_issue1249",
            "go",
            'a',
            "asserts `ASSERT_NULL(reg->first_string_arg)` (dropped call args)",
        ),
        port("ext:6669", "extract_go_no_filename_in_module_qn", "go", || {
            let r = x(
                "proj",
                "myapp/db/conn.go",
                "package db\n\ntype Conn struct{}\n\nfunc (c *Conn) Query() {}\n",
            );
            // Module is the directory `myapp/db`, NOT `myapp/db/conn`.
            assert_eq!(r.module_qn, "proj.myapp.db");
            let conn = find_def(&r, "Conn").expect("Conn");
            assert_eq!(conn.qn, "proj.myapp.db.Conn");
            // Upstream keeps a FLAT QN (`proj.myapp.db.Query`) with a separate parent link.
            // Deliberate deviation (`node-key-collisions` D1, PORTING.md "Batch B4"): the QN
            // holds the receiver type, so two methods of one name on two types are two nodes.
            let query = find_def(&r, "Query").expect("Query");
            assert_eq!(query.qn, "proj.myapp.db.Conn.Query");
            assert!(!query.qn.contains(".conn."));
            assert_eq!(query.parent.as_deref(), Some("proj.myapp.db.Conn"));
        }),
        na(
            "ext:6741",
            "complexity_nested_loops_depth",
            "go",
            'a',
            "asserts `loop_depth` and `loop_count` (complexity fields)",
        ),
        na(
            "ext:6763",
            "complexity_loop_with_branch",
            "go",
            'a',
            "asserts `loop_depth`, `complexity`, `cognitive`",
        ),
        na(
            "ext:6787",
            "complexity_flat_no_loops",
            "go",
            'a',
            "asserts `loop_depth == 0` and `loop_count == 0`",
        ),
        na(
            "ext:6805",
            "complexity_linear_scan_in_loop",
            "go",
            'a',
            "asserts `linear_scan_in_loop`",
        ),
        na(
            "ext:6827",
            "complexity_recursion_in_loop_unguarded",
            "go",
            'a',
            "asserts `is_recursive`, `recursion_in_loop`, `unguarded_recursion`",
        ),
        na(
            "ext:6847",
            "complexity_guarded_recursion",
            "go",
            'a',
            "asserts `is_recursive` and `unguarded_recursion`",
        ),
        na(
            "ext:6959",
            "complexity_go_method_receiver_self_recursion",
            "go",
            'a',
            "asserts `is_recursive` and `unguarded_recursion` of the method",
        ),
        na(
            "ext:7062",
            "complexity_access_depth_and_params",
            "go",
            'a',
            "asserts `max_access_depth` and `param_count`",
        ),
        port(
            "ext:7326",
            "extract_rust_generic_impl_call_scope_matches_def",
            "rust",
            || {
                let r = x(
                    "t",
                    "src/lib.rs",
                    "pub struct Plain;\nimpl Plain {\n    pub fn in_plain(&self) -> u32 { helper() }\n}\npub struct Gen<T> { v: T }\nimpl<T> Gen<T> {\n    pub fn in_generic(&self) -> u32 { helper() }\n}\npub struct Life<'a> { s: &'a str }\nimpl<'a> Life<'a> {\n    pub fn in_lifetime(&self) -> u32 { helper() }\n}\npub fn helper() -> u32 { 1 }\n",
                );
                for m in ["in_plain", "in_generic", "in_lifetime"] {
                    let def_qn = r.defs.iter().rfind(|d| d.name == m).map(|d| d.qn.clone()).expect("def");
                    let scope_qn = r
                        .calls
                        .iter()
                        .rfind(|c| c.callee_name == "helper" && c.enclosing_func_qn.contains(m))
                        .map(|c| c.enclosing_func_qn.clone())
                        .expect("call scope");
                    assert_eq!(scope_qn, def_qn, "{m}");
                }
            },
        ),
        port(
            "ext:7358",
            "extract_flag_exempt_method_call_not_flagged_is_method",
            "go",
            || {
                // Languages outside the is_method flag set must be unaffected: a Go method call never sets it.
                let r = x("t", "x.go", "package m\nfunc run(o Obj) { o.Commit(); helper() }\n");
                assert!(!r.calls.is_empty());
                assert!(r.calls.iter().all(|c| !c.is_method));
            },
        ),
        na(
            "ext:9511",
            "extract_rust_test_attr_marks_is_test_issue855",
            "rust",
            'a',
            "asserts `is_test` of the three functions (test roles are dropped)",
        ),
        na(
            "ext:9657",
            "docstring_utf8_truncation_boundary_issue1017",
            "go",
            'a',
            "asserts the `docstring` of `Compute` (docstrings are dropped)",
        ),
        na(
            "ext:9743",
            "doc_go_comment_group_without_directives",
            "go",
            'a',
            "asserts `docstring` of `Turn`",
        ),
        na(
            "ext:9760",
            "doc_go_struct_field",
            "go",
            'a',
            "asserts `docstring` of the struct and the field",
        ),
        na(
            "ext:9779",
            "doc_go_detached_comment_is_not_doc",
            "go",
            'a',
            "asserts `ASSERT_NULL(docstring)`",
        ),
        na(
            "ext:9816",
            "doc_rust_attribute_impl_method_and_inner_doc",
            "rust",
            'a',
            "asserts `docstring` of `add`, `turn`, and `Knob`",
        ),
        na(
            "ext:10029",
            "doc_long_comment_kept_whole",
            "go",
            'a',
            "asserts `docstring` of `Long`",
        ),
        port("so:132", "go_calls_exceed_1024", "go", || {
            const N: usize = 1024;
            let mut src = String::from("package main\n\nfunc main() {\n");
            for i in 0..N {
                src.push_str(&format!("\tfunc_{i}()\n"));
            }
            src.push_str("}\n");
            let r = x("test", "many_calls.go", &src);
            let matched = r.calls.iter().filter(|c| c.callee_name.starts_with("func_")).count();
            assert_eq!(matched, N);
        }),
        port(
            "so:711#depth2000",
            "lsp_go_deep_nesting_no_crash (2000 levels)",
            "go",
            || deep_go_nesting(2000),
        ),
        // Former parity bug B4-1: `usage_site` reads the ancestors of the unified walk, as upstream
        // climbs with the walk cursor, so the 30000-level input runs in linear time.
        port("so:711", "lsp_go_deep_nesting_no_crash", "go", || {
            deep_go_nesting(30000)
        }),
        port(
            "cov:451",
            "missing_final_newline_not_flagged_across_grammars_issue1610 (gomod row)",
            "gomod",
            || {
                let r = x("t", "go.mod", "module example.com/m\n\ngo 1.21");
                assert!(
                    !r.parse_incomplete,
                    "an unterminated final line must not be parse_incomplete"
                );
            },
        ),
        port("probe_b:265", "hare_use_import_extracted", "hare", || {
            let r = x(
                "lc",
                "greet.ha",
                "use fmt;\nuse strings;\n\nfn greet(name: str) void = {\n    fmt::println(name);\n};\n",
            );
            assert!(!r.imports.is_empty(), "hare `use` not extracted");
        }),
        port("probe_b:693", "odin_import_extracted", "odin", || {
            let r = x(
                "lc",
                "main.odin",
                "package main\n\nimport \"core:fmt\"\nimport \"core:os\"\nimport math \"core:math\"\n\nmain :: proc() {\n    fmt.println(\"hello\")\n}\n",
            );
            assert!(!r.imports.is_empty(), "odin `import` not extracted");
        }),
    ]
}
