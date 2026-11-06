//! Parity cases of the batch B2 languages: the `TEST` blocks of the pinned upstream tests that
//! extract Java, Kotlin, Scala, Groovy, C#, F#, Swift, Dart, Smali, Apex, SOQL, or SOSL, and the
//! rows of the table-driven tests. Table rows live in `tables.rs`.

use super::support::*;
use super::tables::*;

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
    for r in INH_JAVA.iter().chain(INH_CSHARP).chain(INH_KOTLIN) {
        v.push(port(&format!("inh:{}", r.line), r.class_name, r.lang, move || {
            run_inh(r)
        }));
    }
    for r in IMP_JAVA.iter().chain(IMP_KOTLIN).chain(IMP_CSHARP) {
        v.push(port(&format!("imp:{}", r.line), r.label, r.lang, move || run_imp(r)));
    }
    for r in ZERO {
        v.push(port(&format!("zero:{}", r.line), r.label, r.lang, move || {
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
        v.push(port(&format!("greg:{}", r.line), r.name, r.lang, move || {
            let f = x("reg", r.path, r.src);
            assert!(f.defs.len() >= r.min_defs, "defs={} < min={}", f.defs.len(), r.min_defs);
            for e in r.expect {
                assert!(has_def_any(&f, e), "missing def {e:?} (defs={})", f.defs.len());
            }
        }));
    }
    for r in GIMP {
        v.push(port(&format!("gimp:{}", r.line), r.name, r.lang, move || {
            let f = x("imp", r.filename, r.content);
            assert!(
                f.imports.len() >= r.expected,
                "imports={} expected>={}",
                f.imports.len(),
                r.expected
            );
        }));
    }
    v.extend(extraction_tests());
    v.extend(other_tests());
    v
}

/// The `TEST` blocks of `tests/test_extraction.c` that use a batch B2 language.
fn extraction_tests() -> Vec<Case> {
    vec![
        port("ext:586", "java_class", "java", || {
            let f = x(
                "t",
                "Animal.java",
                "public class Animal { private String name; public String getName() { return name; } }",
            );
            assert!(has_def(&f, "Class", "Animal"));
        }),
        // Solidity and GDScript parts belong to their batches.
        port("ext:602", "class_field_is_one_field_not_also_a_variable", "java", || {
            let f = x(
                "t",
                "Query.java",
                "package demo.query;\npublic class Query {\n    private Object filters;\n    private static final String PROP = \"v\";\n}\n",
            );
            assert_eq!(count_defs_named(&f, "Field", "filters"), 1);
            assert_eq!(count_defs_named(&f, "Variable", "filters"), 0);
            assert_eq!(count_defs_named(&f, "Field", "PROP"), 1);
            assert_eq!(count_defs_named(&f, "Variable", "PROP"), 0);
            let f = x(
                "t",
                "Q.cs",
                "namespace Demo {\n  public class Q {\n    private int count;\n  }\n}\n",
            );
            assert_eq!(count_defs_named(&f, "Field", "count"), 1);
            assert_eq!(count_defs_named(&f, "Variable", "count"), 0);
            let f = x("t", "Q.swift", "class Q {\n    var count: Int = 0\n}\n");
            assert_eq!(count_defs_named(&f, "Variable", "count"), 1);
        })
        .note("Solidity and GDScript parts belong to batches B9 and B3 (no grammar here)"),
        port("ext:639", "java_method", "java", || {
            let f = x(
                "t",
                "Svc.java",
                "public class Svc { public void doWork() {} public int compute(int x) { return x; } }",
            );
            assert!(has_def(&f, "Method", "doWork"));
            assert!(has_def(&f, "Method", "compute"));
        }),
        port("ext:651", "java_interface", "java", || {
            let f = x(
                "t",
                "Repo.java",
                "public interface Repository { void save(Object o); Object findById(long id); }",
            );
            assert!(has_def_any(&f, "Repository"));
        }),
        port("ext:668", "java_interface_no_duplicate_function_issue1234", "java", || {
            let f = x(
                "t",
                "MarketplaceService.java",
                "public interface MarketplaceService {\n    ReservationDTO createReservation(Authentication auth, RequestDTO req);\n    void cancelReservation(long id);\n}\n",
            );
            assert!(has_def(&f, "Interface", "MarketplaceService"));
            assert!(has_def(&f, "Method", "createReservation"));
            assert!(has_def(&f, "Method", "cancelReservation"));
            assert_eq!(count_defs_with_label(&f, "Function"), 0);
        }),
        port("ext:687", "java_enum_dedup_preserves_calls_issue1234", "java", || {
            let f = x(
                "t",
                "Day.java",
                "package app;\n\nenum Day {\n    MON, TUE, WED, THU, FRI, SAT, SUN;\n\n    public boolean isWeekend() { return this == SAT || this == SUN; }\n    public String label() { return name().toLowerCase(); }\n}\n\nclass DayUtil {\n    static String describe(Day d) {\n        return d.label() + (d.isWeekend() ? \"(rest)\" : \"(work)\");\n    }\n}\n",
            );
            assert!(has_def(&f, "Enum", "Day"));
            assert!(has_def(&f, "Method", "isWeekend"));
            assert!(has_def(&f, "Method", "label"));
            assert!(has_def(&f, "Variable", "MON"));
            assert!(has_def(&f, "Variable", "SUN"));
            assert!(has_def(&f, "Class", "DayUtil"));
            assert!(has_def(&f, "Method", "describe"));
            assert_eq!(count_defs_with_label(&f, "Function"), 0);
        }),
        port("ext:727", "java_class_extends_and_implements", "java", || {
            let f = x(
                "t",
                "DefaultLinkTool.java",
                "public class DefaultLinkTool extends DefaultDiagramTool implements ILinkTool, Closeable { }",
            );
            let cls = find_def_labeled(&f, "Class", "DefaultLinkTool").expect("class");
            assert!(!cls.bases.is_empty());
            for b in &cls.bases {
                assert!(!b.contains("extends") && !b.contains("implements"), "keyword in base {b:?}");
            }
            for want in ["DefaultDiagramTool", "ILinkTool", "Closeable"] {
                assert!(cls.bases.iter().any(|b| b == want), "base {want}");
            }
        }),
        port("ext:860", "csharp_class", "csharp", || {
            let f = x(
                "t",
                "Service.cs",
                "namespace App { public class Service { public void Run() {} public int Compute(int x) => x * 2; } }",
            );
            assert!(has_def(&f, "Class", "Service"));
            assert!(has_def(&f, "Method", "Run"));
        }),
        port("ext:872", "csharp_interface", "csharp", || {
            let f = x(
                "t",
                "IService.cs",
                "public interface IService { void Execute(); string GetStatus(); }",
            );
            assert!(has_def_any(&f, "IService"));
        }),
        port("ext:883", "swift_class", "swift", || {
            let f = x(
                "t",
                "Vehicle.swift",
                "class Vehicle {\n    var speed: Int = 0\n    func accelerate() { speed += 10 }\n    func stop() { speed = 0 }\n}\n",
            );
            assert!(has_def(&f, "Class", "Vehicle"));
            assert!(has_def(&f, "Method", "accelerate"));
        }),
        port("ext:895", "swift_protocol", "swift", || {
            let f = x(
                "t",
                "StudyRunning.swift",
                "protocol StudyRunning {\n    func generate() -> String\n}\n",
            );
            assert!(has_def(&f, "Interface", "StudyRunning"));
            assert!(has_def(&f, "Method", "generate"));
        }),
        port("ext:911", "kotlin_function", "kotlin", || {
            let f = x(
                "t",
                "main.kt",
                "fun greet(name: String): String = \"Hello $name\"\nfun main() { println(greet(\"World\")) }\n",
            );
            assert!(has_def(&f, "Function", "greet"));
            assert!(has_def(&f, "Function", "main"));
        }),
        port("ext:923", "kotlin_class", "kotlin", || {
            let f = x(
                "t",
                "User.kt",
                "class User(val name: String) {\n    fun display(): String = \"User: $name\"\n}\n",
            );
            assert!(has_def(&f, "Class", "User"));
        }),
        port("ext:935", "scala_function", "scala", || {
            let f = x(
                "t",
                "Main.scala",
                "object Main {\n  def greet(name: String): String = s\"Hello $name\"\n  def main(args: Array[String]): Unit = println(greet(\"World\"))\n}\n",
            );
            assert!(has_def(&f, "Method", "greet"));
        }),
        port("ext:947", "scala_class", "scala", || {
            let f = x(
                "t",
                "Animal.scala",
                "class Animal(val name: String) {\n  def speak(): String = s\"I am $name\"\n}\n",
            );
            assert!(has_def(&f, "Class", "Animal"));
        }),
        port("ext:959", "dart_class", "dart", || {
            let f = x(
                "t",
                "animal.dart",
                "class Animal {\n  String name;\n  Animal(this.name);\n  String speak() => 'I am $name';\n}\n",
            );
            assert!(has_def(&f, "Class", "Animal"));
            assert!(has_def(&f, "Method", "speak"));
        }),
        port("ext:972", "dart_extension_members", "dart", || {
            let f = x(
                "t",
                "a.dart",
                "class Holder {\n  final int value;\n  const Holder(this.value);\n}\n\nextension HolderMath on Holder {\n  int doubled() => value + value;\n  int tripled() => value + value + value;\n  String describeHolder() => 'holder';\n}\n\nint topLevelHelper(int x) => x + 1;\n",
            );
            assert!(has_def(&f, "Class", "Holder"));
            assert!(has_def(&f, "Function", "topLevelHelper"));
            assert!(has_def(&f, "Class", "HolderMath"));
            assert!(has_def(&f, "Method", "doubled"));
            assert!(has_def(&f, "Method", "tripled"));
            assert!(has_def(&f, "Method", "describeHolder"));
            for d in f.defs.iter().filter(|d| d.name == "doubled") {
                assert_eq!(d.parent.as_deref(), Some("t.a.HolderMath"));
            }
            let f = x("t", "b.dart", "extension on String {\n  bool isShout() => this == toUpperCase();\n}\n");
            assert!(has_def_any(&f, "isShout"));
        }),
        port("ext:1009", "groovy_class", "groovy", || {
            let f = x(
                "t",
                "Greeter.groovy",
                "class Greeter {\n    String name\n    String greet() { \"Hello, $name\" }\n    static void main(args) { println new Greeter(name:'World').greet() }\n}\n",
            );
            assert!(has_def(&f, "Class", "Greeter"));
            assert!(has_def(&f, "Method", "greet"));
        }),
        port("ext:2136", "fsharp_function", "fsharp", || {
            let f = x(
                "t",
                "Greeter.fs",
                "module Greeter\nlet greet name = sprintf \"Hello %s\" name\n",
            );
            assert!(!f.defs.is_empty());
        }),
        port("ext:2429", "swift_struct", "swift", || {
            let f = x(
                "t",
                "Point.swift",
                "struct Point {\n    var x: Double\n    var y: Double\n    func distance() -> Double { return (x*x + y*y).squareRoot() }\n}\n",
            );
            assert!(has_def(&f, "Method", "distance"));
        }),
        port("ext:2441", "swift_simple_call", "swift", || {
            let f = x("t", "main.swift", "func main() { greet() }\nfunc greet() { print(\"hello\") }\n");
            assert!(has_call(&f, "greet"));
        }),
        port("ext:2451", "swift_method_call", "swift", || {
            let f = x("t", "Foo.swift", "class Foo {\n    func bar() { baz.run() }\n}\n");
            assert!(has_call(&f, "baz.run"));
        }),
        port("ext:2461", "swift_constructor_call", "swift", || {
            let f = x("t", "create.swift", "func create() { let x = MyClass() }\n");
            assert!(has_call(&f, "MyClass"));
        }),
        port("ext:2471", "swift_chained_call", "swift", || {
            let f = x(
                "t",
                "setup.swift",
                "func setup() { AlarmScheduler.shared.startKeepAlive() }\n",
            );
            assert!(!f.calls.is_empty());
        }),
        port("ext:2490", "swift_force_unwrap_scanner_shift", "swift", || {
            let f = x("t", "Load.swift", "func load() { let u = cached! }\n");
            assert!(!f.parse_incomplete);
        })
        .note("the scanner shift is a C undefined-behaviour check; the parse is the check (c)"),
        port("ext:2523", "dart_top_level_function", "dart", || {
            let f = x(
                "t",
                "main.dart",
                "void main() {\n  print('Hello');\n}\nString greet(String name) => 'Hello $name';\n",
            );
            assert!(has_def(&f, "Function", "main"));
            assert!(has_def(&f, "Function", "greet"));
        }),
        port("ext:4032", "java_imports", "java", || {
            let f = x(
                "t",
                "Foo.java",
                "import java.util.List;\nimport java.util.ArrayList;\nimport static java.lang.Math.PI;\npublic class Foo {}\n",
            );
            assert!(!f.imports.is_empty());
            assert!(has_import(&f, "java.util.List"));
        }),
        port("ext:5185", "extract_java_method_annotations_issue382", "java", || {
            let f = x(
                "t",
                "C.java",
                "public class C {\n  @GetMapping(\"/x\")\n  public String cmd(String c) { return c; }\n}\n",
            );
            let m = find_def(&f, "cmd").expect("cmd");
            assert!(m.decorators.iter().any(|d| d.contains("GetMapping")));
            assert!(!m.signature.is_empty());
        }),
        na("ext:5419", "extract_java_jaxrs_path_composition_issue1005", "java", 'a', "asserts `route_path` and `route_method` of `list` and `count`; the definitions exist only to carry them"),
        na("ext:5451", "extract_java_jaxrs_relative_path_templates", "java", 'a', "asserts `route_path` and `route_method` of three methods; the definitions exist only to carry them"),
        na("ext:5492", "extract_java_jaxrs_empty_path_means_class_path", "java", 'a', "asserts `route_path` and `route_method` of `root` and `index`; the definitions exist only to carry them"),
        na("ext:5527", "extract_java_spring_relative_string_not_route_path", "java", 'a', "asserts `route_path` \"/\" and `route_method` of `listOrders`; the definition exists only to carry them"),
        port("ext:5619", "extract_blazor_page_directive_routes_component", "csharp", || {
            let f = x(
                "t",
                "Pages/Counter.razor",
                "@page \"/counter\"\n@inject NavigationManager Nav\n\n<h1>Counter</h1>\n<button @onclick=\"Increment\">Click</button>\n\n@code {\n    private int count;\n    private void Increment() { count++; }\n}\n",
            );
            assert!(has_def_any(&f, "Increment"));
        })
        .note("`route_path` and `route_method` of the Module definition omitted (a)"),
        na("ext:5649", "extract_blazor_component_without_page_has_no_route", "csharp", 'a', "asserts that the Module `route_path` is NULL; the Module definition exists only to carry it"),
        na("ext:5676", "extract_razor_page_directive_routes_cshtml_view", "csharp", 'a', "asserts `route_path` \"/orders\" and `route_method` of the Module definition"),
        na("ext:5699", "extract_razor_layout_without_page_has_no_route", "csharp", 'a', "asserts that the Module `route_path` is NULL; the Module definition exists only to carry it"),
        na("ext:5750", "swift_call_string_arg_issue1892", "swift", 'a', "asserts `first_string_arg` of the `AF.request` call; the call exists only to carry it"),
        na("ext:5767", "swift_labeled_call_string_arg_issue1892", "swift", 'a', "asserts `first_string_arg` of the `URLSession.shared.dataTask` call; the call exists only to carry it"),
        na("ext:5783", "swift_nested_url_constructor_issue1892", "swift", 'a', "asserts `first_string_arg` of the `URLSession.shared.dataTask` call; the call exists only to carry it"),
        na("ext:5799", "swift_nested_url_no_bang_issue1892", "swift", 'a', "asserts `first_string_arg` of the `client.send` call; the call exists only to carry it"),
        na("ext:5815", "swift_non_url_constructor_untouched_issue1892", "swift", 'a', "asserts that `first_string_arg` of the `log.write` call is NULL; the call exists only to carry it"),
        port("ext:6621", "extract_java_no_double_class_qn", "java", || {
            let f = x(
                "t",
                "Outer.java",
                "class Outer {\n    int helper(int x) { return x + 2; }\n    class Inner {\n        int run(int v) { return helper(v); }\n    }\n}\n",
            );
            assert_eq!(f.module_qn, "t");
            for d in &f.defs {
                assert!(!d.qn.contains("Outer.Outer"), "doubled class name in {}", d.qn);
            }
            assert_eq!(find_def(&f, "Outer").expect("Outer").qn, "t.Outer");
            let run = find_def(&f, "run").expect("run");
            assert_eq!(run.qn, "t.Outer.Inner.run");
            let call = f.calls.iter().find(|c| c.callee_name == "helper").expect("helper call");
            assert_eq!(call.enclosing_func_qn, run.qn);
        }),
        port("ext:8656", "field_named_like_method_is_fenced", "java", || {
            let f = x(
                "t",
                "Starter.java",
                "package demo;\npublic class Starter {\n    private String executable;\n    private String dir;\n    public Starter executable(String p) { return this; }\n    public void size() {}\n    static class Inner { int size; }\n}\n",
            );
            let ends = |d: Option<&gg_extract::Def>, suffix: &str| d.is_some_and(|d| d.qn.ends_with(suffix));
            assert!(ends(find_def_labeled(&f, "Field", "executable"), "Starter.executable#field"));
            assert!(ends(find_def_labeled(&f, "Method", "executable"), "Starter.executable"));
            assert!(ends(find_def_labeled(&f, "Field", "dir"), "Starter.dir"));
            assert!(ends(find_def_labeled(&f, "Field", "size"), "Inner.size"));
        }),
        na("ext:9868", "doc_csharp_xml_doc_run_and_top_level_function", "csharp", 'a', "asserts the `docstring` of `Turn` and `AddOne`; the definitions exist only to carry it"),
        na("ext:9892", "doc_java_javadoc_over_line_comment_and_field", "java", 'a', "asserts the `docstring` of `turn` and `steps`; the definitions exist only to carry it"),
        na("ext:9914", "doc_kotlin_kdoc_folded_after_imports", "kotlin", 'a', "asserts the `docstring` of `BaseKnob`; the definition exists only to carry it"),
        port("ext:10336", "extract_csharp_argument_values_use_the_walk_cursor", "csharp", || {
            for n in [128usize, 1024] {
                let mut src = String::from(
                    "class C {\n  static void Sink(object o) {}\n  static void Target() {}\n  static void Wide() {\n",
                );
                for _ in 0..n {
                    src.push_str("    Sink((Target));\n");
                }
                src.push_str("  }\n}\n");
                let f = x("proj", "Wide.cs", &src);
                assert_eq!(f.usages.iter().filter(|u| u.ref_name == "Target").count(), n);
            }
        })
        .note("the work counters and the slow-parent counter are test seams of the C walk (c)"),
        na("ext:10926", "call_args_skip_comments_between_arguments", "java", 'a', "asserts the `args` of the `get` and `TestCase` calls (argument text and count); the call args are a dropped field"),
    ]
}

/// Blocks of the other upstream test files that use a batch B2 language.
fn other_tests() -> Vec<Case> {
    vec![
        port("lc:276", "contract_kotlin_imports_extracted", "kotlin", || {
            let f = x(
                "lc",
                "a.kt",
                "import kotlin.io.path.Path\nimport java.util.ArrayList\n\nfun build(): ArrayList<String> {\n    val xs = ArrayList<String>()\n    xs.add(Path(\"/tmp/x\").toString())\n    return xs\n}\n",
            );
            assert!(!f.imports.is_empty());
        }),
        port("lc:328", "contract_java_extract_no_crash", "java", || {
            let src = "package zip;\nimport java.io.Closeable;\nimport java.lang.ref.Cleaner.Cleanable;\nimport java.util.ArrayList;\nimport java.util.List;\nclass Tracker {\n    private final List<Cleanable> clean = new ArrayList<>();\n    private final List<Closeable> close = new ArrayList<>();\n    void assertAllClosed() throws Exception {\n        for (Closeable closeable : this.close) {\n            closeable.close();\n        }\n        this.clean.forEach(Cleanable::clean);\n    }\n    void added(Object obj, Cleanable cleanable) {\n        if (obj instanceof Closeable closeable) {\n            this.close.add(closeable);\n        }\n    }\n}\n";
            let f = x("lc", "Tracker.java", src);
            assert!(has_def(&f, "Class", "Tracker"));
        })
        .note("upstream forks and checks for a signal; Rust has no crash to observe (c)"),
        port("so:516", "lsp_java_deep_nesting_no_crash", "java", || {
            deep_calls("class X { static int f(int a) { return a; } static int g() { return ", "; } }\n", "X.java");
        })
        .note("upstream forks and checks for a signal; the check here is that the extractor returns (c)"),
        port("so:650", "lsp_java_lambda_args_exceed_params_no_crash", "java", || {
            let f = x(
                "so",
                "A.java",
                "class A {\n    void run(Runnable r) {}\n    void go() {\n        run(() -> {}, () -> {}, () -> {}, () -> {}, () -> {}, () -> {});\n    }\n}\n",
            );
            assert!(has_def(&f, "Class", "A"));
        })
        .note("upstream forks and checks for a signal; Rust has no crash to observe (c)"),
        port("so:753", "lsp_kotlin_deep_nesting_no_crash", "kotlin", || {
            deep_calls("fun f(a: Int): Int { return a }\nfun g(): Int { return ", " }\n", "deep.kt");
        })
        .note("upstream forks and checks for a signal; the check here is that the extractor returns (c)"),
        port("pcv:1557", "cs_collection_expression_in_conditional_is_complete_issue1748", "csharp", || {
            let wrap = |body: &str| {
                format!(
                    "class M\n{{\n    async Task Go(bool c, List<int> items)\n    {{\n{body}\n    }}\n    Task<List<int>> F() => null;\n    void AfterConditional() {{ }}\n}}\n"
                )
            };
            let bodies = [
                "        var x = c\n            ? []\n            : await F();",
                "        var x = c ? []\n            : await F();",
                "        List<int> x = c\n            ? []\n            : [items.First()];",
                "        List<int> x = c ? [] : [1];",
                "        var x = c ? [] : items;",
                "        var x = c ? [] : await F();",
                "        return c ? [] : items;",
                "        if (c) return c ? [] : items;",
                "        var x = c ? items : [];",
                "        var x = c switch { true => [], _ => items };",
                "        int[] a = [1, 2, ..items];",
                "        var x = c\n            ? null\n            : await F();",
            ];
            for (i, b) in bodies.iter().enumerate() {
                let f = x("proj", "M.cs", &wrap(b));
                assert!(!f.parse_incomplete, "case {i}: partial");
                assert!(has_def_any(&f, "AfterConditional"), "case {i}: no AfterConditional");
            }
        })
        .note("`error_ranges` of the failure message omitted (a)"),
        port("pcv:1599", "cs_calls_inside_collection_expression_extracted_issue1748", "csharp", || {
            let f = x(
                "proj",
                "M.cs",
                "class M\n{\n    int[] Build(bool c)\n    {\n        return c ? [] : [Head(), ..Tail()];\n    }\n    int Head() => 1;\n    int[] Tail() => null;\n}\n",
            );
            assert!(!f.parse_incomplete);
            assert!(f.calls.iter().any(|c| c.callee_name == "Head"));
            assert!(f.calls.iter().any(|c| c.callee_name == "Tail"));
        }),
        port("pcv:1631", "cs_malformed_conditional_remains_partial_issue1748", "csharp", || {
            let f = x(
                "proj",
                "M.cs",
                "class M\n{\n    async Task Go(bool c, List<int> items)\n    {\n        var x = c ? ] : ;\n    }\n    Task<List<int>> F() => null;\n    void AfterConditional() { }\n}\n",
            );
            assert!(f.parse_incomplete);
        })
        .note("`error_ranges` assertion omitted (a)"),
        port("imp:1126", "import_count_java_exact", "java", || {
            let f = x("testproj", "A.java", "import java.util.List;\nimport java.util.Map;\npublic class A {}\n");
            assert_eq!(f.imports.len(), 2);
        }),
        port("imp:1138", "import_count_kotlin_exact", "kotlin", || {
            let f = x("testproj", "A.kt", "import java.util.Date\nimport java.io.File\nfun main() {}\n");
            assert_eq!(f.imports.len(), 2);
        }),
        port("imp:1150", "import_count_csharp_exact", "csharp", || {
            let f = x("testproj", "A.cs", "using System;\nusing System.IO;\npublic class A {}\n");
            assert_eq!(f.imports.len(), 2);
        }),
        port("imp:1227", "java_local_name_last_segment", "java", || {
            let f = x("testproj", "A.java", "import java.util.ArrayList;\npublic class A {}\n");
            assert!(!f.imports.is_empty());
            assert!(f.imports.iter().any(|i| i.local_name == "ArrayList"));
        }),
        port("imp:1244", "csharp_local_name_last_segment", "csharp", || {
            let f = x("testproj", "A.cs", "using System.Collections.Generic;\npublic class A {}\n");
            assert!(!f.imports.is_empty());
            assert!(f.imports.iter().any(|i| i.local_name == "Generic"));
        }),
        na("cs:191", "callable_sig_cap_keeps_identity", "java", 'a', "asserts the callable signature suffix (`cbm_callable_sig`), a dropped identity descriptor"),
        na("cs:227", "callable_sig_every_language_is_none", "java", 'a', "asserts `cbm_callable_identity` and `cbm_callable_sig`, a dropped identity descriptor"),
        na("sp:103", "spawn_program_rules", "kotlin", 'a', "asserts the spawned program name that `sp_program` derives (Kotlin, Swift, Groovy rows); spawn programs are a dropped field"),
        na("lrp:1502", "lrp_kotlin_s8_field_type_hint", "kotlin", 'b', "asserts the call edges that the Kotlin language-server pass resolves across files"),
        na("dm:41", "doc_mentions_extract_cs_tokens", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:99", "doc_mentions_cs_scope_blob", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:179", "doc_mentions_cs_declarator_modifiers", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:253", "doc_mentions_cs_namespace_scopes", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:348", "doc_mentions_cs_namespace_publication", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:507", "doc_mentions_cs_namespace_boundaries", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:633", "doc_mentions_cs_control_scopes", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:703", "doc_mentions_cs_control_publication", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:901", "doc_mentions_cs_utf8_surfaces", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:4247", "doc_mentions_ship_gate", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:5591", "doc_mentions_incremental_project_files", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:5937", "doc_mentions_parallel_equals_sequential", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6004", "doc_mentions_cs_scan_nested_holes", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6053", "doc_mentions_cs_scan_holes_stack", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6169", "doc_mentions_cs_scan_declarator_modifier_work", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6205", "doc_mentions_cs_shared_doc_work", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6246", "doc_mentions_cs_shared_doc_allocation_failure", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6288", "doc_mentions_cs_shared_doc_replay", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:6633", "doc_mentions_cs_shared_doc_sources", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:8334", "doc_mentions_cs_text_forms", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:10119", "doc_mentions_cs_scanner_output_reads_back", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dm:10442", "doc_mentions_directives_only_failure", "csharp", 'a', "asserts the documentation mentions that the scanner reads from C# doc comments (doc links), a dropped field"),
        na("dmj:25", "doc_mentions_jvm_java_tokens", "java", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:101", "doc_mentions_jvm_kotlin_tokens", "kotlin", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:199", "doc_mentions_jvm_malformed_and_oversized", "java", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:312", "doc_mentions_jvm_java_scope_blob", "java", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:385", "doc_mentions_jvm_kotlin_scope_blob", "kotlin", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:2235", "doc_mentions_jvm_scope_parse_errors", "java", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:2532", "doc_mentions_jvm_family_names", "java", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("dmj:2598", "doc_mentions_jvm_scope_delta_rules", "java", 'a', "asserts the documentation mentions that the scanner reads from Java and Kotlin doc comments (doc links), a dropped field"),
        na("par:2913", "parallel_kotlin_external_protocol_does_not_use_project_class_method_tail", "kotlin", 'b', "asserts the edges of the Kotlin language-server rows (`lsp_kt_iterator`, `lsp_kt_destructure`) that the pipeline resolves"),
        na("par:3051", "parallel_kotlin_nonbinary_operator_carriers_reach_graph", "kotlin", 'b', "asserts the `lsp_kt_operator` rows that join the Kotlin operator call carriers; the carriers exist only for the language-server pass"),
        na("bench:190", "cslsp_bench_resolution_ratio", "csharp", 'b', "asserts the resolution ratio of the C# language-server pass"),
    ]
}

/// A call `f(f(...f(1)...))` nested 30000 deep, wrapped by `prefix` and `suffix`: upstream feeds
/// it to `cbm_extract_file` in a forked process and checks that no signal ends it.
fn deep_calls(prefix: &str, suffix: &str, path: &str) {
    const DEPTH: usize = 30000;
    let mut src = String::from(prefix);
    for _ in 0..DEPTH {
        src.push_str("f(");
    }
    src.push('1');
    src.push_str(&")".repeat(DEPTH));
    src.push_str(suffix);
    let f = x("so", path, &src);
    assert!(!f.defs.is_empty());
}
