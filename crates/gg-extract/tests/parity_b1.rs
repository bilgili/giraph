//! Batch B1 parity suite (US-006): ports of the pinned upstream extraction
//! tests for C, C++, CUDA, Objective-C, ISPC, and D. See `PORTING.md`
//! ("Batch B1") for the inventory rules and the parity bugs.
//!
//! Upstream passes the language explicitly (`cbm_extract_file(..., lang, ...)`),
//! so the port extracts with the row of that language, not by extension.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{Def, FileFacts, LanguagePlugin, QnCtx, TablePlugin, linked_rows};

// ---- helpers (mirror tests/test_extraction.c) ----

fn xl(lang: &str, proj: &str, path: &str, src: &str) -> FileFacts {
    let row = linked_rows()
        .into_iter()
        .find(|r| r.name == lang)
        .unwrap_or_else(|| panic!("{lang}: not linked"));
    TablePlugin(row)
        .extract(path, src.as_bytes(), &QnCtx { project: proj })
        .unwrap_or_else(|e| panic!("{path}: {e}"))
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
fn def_qn<'a>(f: &'a FileFacts, qn: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.qn == qn)
}
fn count_named(f: &FileFacts, label: &str, name: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label && d.name == name).count()
}
fn count_label(f: &FileFacts, label: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label).count()
}
fn find_def<'a>(f: &'a FileFacts, name: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.name == name)
}
fn def<'a>(f: &'a FileFacts, label: &str, name: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.label == label && d.name == name)
}
fn def_at<'a>(f: &'a FileFacts, label: &str, name: &str, line: u32) -> Option<&'a Def> {
    f.defs
        .iter()
        .find(|d| d.label == label && d.name == name && d.start_line == line)
}
fn ret<'a>(f: &'a FileFacts, name: &str) -> Option<&'a str> {
    find_def(f, name).and_then(|d| d.return_type.as_deref())
}
/// Substring match, as upstream `has_call`.
fn has_call(f: &FileFacts, callee: &str) -> bool {
    f.calls.iter().any(|c| c.callee_name.contains(callee))
}
/// Upstream `call_at_line(...)->enclosing_func_qn`: the port keeps no call
/// line (call-site spans are dropped, D4), so the check is "a call of
/// `callee` sourced to `scope` exists".
fn call_in(f: &FileFacts, callee: &str, scope: &str) -> bool {
    f.calls
        .iter()
        .any(|c| c.callee_name == callee && c.enclosing_func_qn == scope)
}
fn call_scope<'a>(f: &'a FileFacts, callee: &str) -> &'a str {
    f.calls
        .iter()
        .find(|c| c.callee_name == callee)
        .map_or("", |c| c.enclosing_func_qn.as_str())
}
fn has_import(f: &FileFacts, sub: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(sub))
}

// ---- case table ----

enum Disp {
    Port(Box<dyn Fn()>),
    /// Reason letter (design D4) and the upstream assertion that justifies it.
    Na(char, &'static str),
}

struct Case {
    id: &'static str,
    disp: Disp,
}

fn port(id: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id,
        disp: Disp::Port(Box::new(f)),
    }
}
fn na(id: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id,
        disp: Disp::Na(letter, why),
    }
}
fn run(f: &dyn Fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}

// ---- tests/test_extraction.c ----

const C1_MACRO_PREFIX_SRC: &str = "#if defined(XXH_IMPLEMENTATION)\n\
XXH_PUBLIC_API XXH_errorcode XXH32_freeState(XXH32_state_t* statePtr)\n\
{\n\
    XXH_free(statePtr);\n\
    return XXH_OK;\n\
}\n\
\n\
XXH_PUBLIC_API XXH32_state_t* XXH32_createState(void)\n\
{\n\
    return (XXH32_state_t*)XXH_malloc(sizeof(XXH32_state_t));\n\
}\n\
\n\
XXH_PUBLIC_API XXH32_hash_t XXH32 (const void* input, size_t len, XXH32_hash_t seed)\n\
{\n\
    return XXH32_endian_align(input, len, seed);\n\
}\n\
#endif\n";

const C1_ENUM_IN_STRUCT_SRC: &str = "struct conn {\n\
    enum state { ST_IDLE, ST_BUSY } st;\n\
    enum { KIND_A, KIND_B } kind;\n\
    int fd;\n\
};\n\
union box {\n\
    enum { BOX_A, BOX_B } tag;\n\
    int v;\n\
};\n";

/// `c1_enumerator_at`: `<module>[.<scope>].<name>` is the one Variable of
/// that name, with parent `<module>.<parent_tail>` (or none).
fn enumerator_at(f: &FileFacts, scope: &str, name: &str, parent_tail: Option<&str>) {
    let qn = if scope.is_empty() {
        format!("{}.{name}", f.module_qn)
    } else {
        format!("{}.{scope}.{name}", f.module_qn)
    };
    let d = def_qn(f, &qn).unwrap_or_else(|| panic!("no def {qn}"));
    assert_eq!(d.label, "Variable", "{qn}");
    assert_eq!(count_named(f, "Variable", name), 1, "{qn}");
    let want = parent_tail.map(|p| format!("{}.{p}", f.module_qn));
    assert_eq!(d.parent, want, "{qn}");
}

fn extraction_cases() -> Vec<Case> {
    vec![
        port("ext:225", || {
            let r = xl(
                "c",
                "t",
                "macro_call.c",
                "void target(void) {}\n#define INVOKE() target()\nvoid caller(void) { INVOKE(); }\n",
            );
            assert!(has_call(&r, "target"));
        }),
        port("ext:237", || {
            // Macro defs omitted: label `Macro` has no kind (a).
            let r = xl(
                "c",
                "p",
                "macros.c",
                "#define SIMPLE_MACRO 1\n#define FN_MACRO(x) (2 * (x))\n#define EMPTY_MACRO\n\
                 int main(void) { return FN_MACRO(SIMPLE_MACRO); }\n",
            );
            assert!(has_def(&r, "Function", "main"));
        }),
        na(
            "ext:253",
            'a',
            "has_def(r, \"Macro\", \"MAX\"): the Macro label has no kind in v1",
        ),
        port("ext:273", || {
            let r = xl(
                "cpp",
                "t",
                "alloc.cpp",
                "#include <cstddef>\n#include <cstdlib>\n\n#define SYNTH_ALLOC_ARRAY(Type, Count) \\\n  \
                 ((Type*)std::malloc(sizeof(Type) * (Count)))\n\nstruct Buffer {\n  char* data;\n  \
                 std::size_t size;\n};\n\nBuffer make_buffer(std::size_t n) {\n  Buffer b;\n  \
                 b.data = SYNTH_ALLOC_ARRAY(char, n);\n  b.size = n;\n  return b;\n}\n",
            );
            assert!(!r.parse_incomplete);
            assert!(has_def(&r, "Function", "make_buffer"));
        }),
        port("ext:303", || {
            let r = xl("cpp", "t", "broken.cpp", "int foo() {\n  int x = ;\n  return x;\n}\n");
            assert!(r.parse_incomplete);
        }),
        na("ext:324", 'c', "cbm_test_macro_line_scan_bytes(): a test seam counter"),
        na("ext:345", 'c', "cbm_test_macro_line_scan_bytes(): a test seam counter"),
        port("ext:1100", || {
            let r = xl(
                "c",
                "t",
                "math.c",
                "int add(int a, int b) { return a + b; }\nvoid greet() { printf(\"Hello\"); }\n",
            );
            assert!(has_def(&r, "Function", "add"));
            assert!(has_def(&r, "Function", "greet"));
        }),
        port("ext:1112", || {
            let r = xl(
                "c",
                "t",
                "point.c",
                "struct Point { int x; int y; };\nvoid init_point(struct Point *p) { p->x = 0; }\n",
            );
            assert!(has_def(&r, "Function", "init_point"));
        }),
        port("ext:1128", || {
            let r = xl(
                "c",
                "t",
                "tally.h",
                "typedef struct {\n    int count;\n    const char *label;\n} Tally;\n\ntypedef union {\n    \
                 int as_int;\n    float as_float;\n} Slot;\n\ntypedef enum { SHADE_RED, SHADE_GREEN } Shade;\n\n\
                 typedef struct Named {\n    int id;\n} Named;\n\ntypedef struct {\n    int raw;\n} *TallyRef;\n",
            );
            assert!(has_def(&r, "Class", "Tally"));
            assert!(has_def_qn(&r, "t.tally.Tally.count"));
            assert!(has_def_qn(&r, "t.tally.Tally.label"));
            assert!(has_def(&r, "Class", "Slot"));
            assert!(has_def_qn(&r, "t.tally.Slot.as_int"));
            assert!(has_def_qn(&r, "t.tally.Slot.as_float"));
            assert!(has_def_any(&r, "Shade"));
            assert_eq!(count_named(&r, "Class", "Named"), 1);
            assert!(has_def_qn(&r, "t.tally.Named.id"));
            assert!(!has_def(&r, "Class", "TallyRef"));
            assert!(!has_def(&r, "Field", "raw"));
        }),
        port("ext:1172", || {
            // `variants` omitted (a).
            let r = xl(
                "c",
                "t",
                "tally.h",
                "typedef struct {\n    int count;\n} Tally;\ntypedef enum { SHADE_RED, SHADE_GREEN } Shade;\n",
            );
            assert_eq!(count_named(&r, "Class", "Tally"), 1);
            assert_eq!(count_named(&r, "Field", "count"), 1);
            assert_eq!(count_named(&r, "Enum", "Shade"), 1);
        }),
        port("ext:1197", || {
            let r = xl(
                "c",
                "t",
                "ops.h",
                "struct Ops {\n    int flags;\n    void (*open)(int fd);\n    \
                 int (*cmp)(const void *, const void *);\n    char *(*name_of)(int id);\n    \
                 void (*handlers[4])(void);\n};\n",
            );
            for q in ["flags", "open", "cmp", "name_of", "handlers"] {
                assert!(has_def_qn(&r, &format!("t.ops.Ops.{q}")), "{q}");
            }
            assert_eq!(count_label(&r, "Field"), 5);
            for d in r.defs.iter().filter(|d| d.label == "Field") {
                assert!(d.return_type.as_deref().is_some_and(|t| !t.is_empty()), "{}", d.name);
            }
            let r = xl(
                "cpp",
                "t",
                "widget.hpp",
                "class Widget {\npublic:\n    void resize(int w);\n    int (*hook)(int);\n    int width;\n};\n",
            );
            assert!(has_def(&r, "Field", "hook"));
            assert!(has_def(&r, "Field", "width"));
            assert!(!has_def(&r, "Field", "resize"));
        }),
        port("ext:1261", || {
            let r = xl(
                "c",
                "t",
                "shapes.h",
                "struct Shapes {\n    char **argv;\n    int seen[8];\n    struct Node *next, *prev;\n    \
                 int a, b;\n    const char *label;\n    unsigned flags : 3;\n    char *const fixed;\n    \
                 char *names[4];\n    int plain;\n};\n",
            );
            assert_eq!(count_label(&r, "Field"), 11);
            for (n, t) in [
                ("argv", "char **"),
                ("seen", "int [8]"),
                ("next", "struct Node *"),
                ("prev", "struct Node *"),
                ("a", "int"),
                ("b", "int"),
                ("label", "const char *"),
                ("flags", "unsigned"),
                ("fixed", "char *const"),
                ("names", "char *[4]"),
                ("plain", "int"),
            ] {
                assert_eq!(ret(&r, n), Some(t), "{n}");
            }
            for d in r.defs.iter().filter(|d| d.label == "Field") {
                assert!(!d.name.contains(['*', '[', ']', '(', ')', ' ']), "{}", d.name);
            }
            let r = xl(
                "c",
                "t",
                "ops.h",
                "struct Ops {\n    void (*open)(int fd);\n    char *(*name_of)(int id);\n    \
                 void (*handlers[4])(void);\n    int (*cmp)(const void *,\n               const void *);\n};\n",
            );
            assert_eq!(ret(&r, "open"), Some("void (*)(int fd)"));
            assert_eq!(ret(&r, "name_of"), Some("char *(*)(int id)"));
            assert_eq!(ret(&r, "handlers"), Some("void (*[4])(void)"));
            assert_eq!(ret(&r, "cmp"), Some("int (*)(const void *, const void *)"));
            let r = xl(
                "cpp",
                "t",
                "widget.hpp",
                "class Widget {\npublic:\n    Widget *parent, *child;\n    const Text &title;\n    \
                 int *ids() const;\n    void (resize)(int w);\n};\n",
            );
            assert_eq!(count_label(&r, "Field"), 3);
            assert_eq!(ret(&r, "parent"), Some("Widget *"));
            assert_eq!(ret(&r, "child"), Some("Widget *"));
            assert_eq!(ret(&r, "title"), Some("const Text &"));
            for lang in ["c", "cpp"] {
                let r = xl(
                    lang,
                    "t",
                    "arena.h",
                    "struct arena_s {\n    ql_head(tcache_slow_t) tcache_ql;\n    malloc_mutex_t mtx;\n};\n",
                );
                assert!(!has_def(&r, "Field", "tcache_slow_t"), "{lang}");
                assert!(!has_def(&r, "Field", "(tcache_slow_t)"), "{lang}");
                assert!(has_def(&r, "Field", "tcache_ql"), "{lang}");
                assert_eq!(ret(&r, "tcache_ql"), Some("ql_head(tcache_slow_t)"), "{lang}");
                assert!(has_def(&r, "Field", "mtx"), "{lang}");
            }
        }),
        port("ext:1356", || {
            let r = xl(
                "c",
                "t",
                "returns.c",
                "static const char *text_end(const char *text) { return text; }\n\
                 char **table(void) { return 0; }\nchar const *east_const(void) { return 0; }\n\
                 const struct Point *find_point(void) { return 0; }\n\
                 volatile unsigned long *reg(void) { return 0; }\nchar *const *frozen(void) { return 0; }\n",
            );
            assert_eq!(ret(&r, "text_end"), Some("const char *"));
            assert_eq!(ret(&r, "table"), Some("char **"));
            assert_eq!(ret(&r, "east_const"), Some("const char *"));
            assert_eq!(ret(&r, "find_point"), Some("const struct Point *"));
            assert_eq!(ret(&r, "reg"), Some("volatile unsigned long *"));
            assert_eq!(ret(&r, "frozen"), Some("char *const *"));
        }),
        port("ext:1378", || {
            let r = xl(
                "c",
                "t",
                "plain.c",
                "int scalar(void) { return 0; }\nvoid nothing(void) {}\nunsigned long wide(void) { return 0; }\n\
                 struct Point make_point(void) { struct Point p; return p; }\n\
                 static inline size_t count(void) { return 0; }\n_Noreturn void die(void) { for (;;) {} }\n",
            );
            assert_eq!(ret(&r, "scalar"), Some("int"));
            assert_eq!(ret(&r, "nothing"), Some("void"));
            assert_eq!(ret(&r, "wide"), Some("unsigned long"));
            assert_eq!(ret(&r, "make_point"), Some("struct Point"));
            assert_eq!(ret(&r, "count"), Some("size_t"));
            assert_eq!(ret(&r, "die"), Some("void"));
        }),
        port("ext:1400", || {
            let r = xl(
                "cpp",
                "t",
                "widget.cpp",
                "class Widget {\npublic:\n    void draw() {}\n    int width() const { return 0; }\n};\n",
            );
            assert!(has_def(&r, "Class", "Widget"));
            assert!(has_def(&r, "Method", "draw"));
        }),
        port("ext:1415", || {
            let r = xl(
                "cpp",
                "t",
                "text.cpp",
                "class Text {\npublic:\n    const char *end() { return nullptr; }\n    \
                 char **table() { return nullptr; }\n    Text &self() { return *this; }\n    \
                 const Text &cself() const { return *this; }\n    Text *&slot() { return next_; }\n    \
                 Text *next_;\n    int width() const { return 0; }\n    \
                 constexpr int square(int x) const { return x * x; }\n};\n\
                 const Text &shared() { static Text t; return t; }\n\
                 Text &&moved(Text &t) { return static_cast<Text &&>(t); }\n\
                 const char *Text::c_str() const { return nullptr; }\n",
            );
            for (n, t) in [
                ("end", "const char *"),
                ("table", "char **"),
                ("self", "Text &"),
                ("cself", "const Text &"),
                ("slot", "Text *&"),
                ("width", "int"),
                ("square", "int"),
                ("shared", "const Text &"),
                ("moved", "Text &&"),
                ("c_str", "const char *"),
            ] {
                assert_eq!(ret(&r, n), Some(t), "{n}");
            }
        }),
        port("ext:2500", || {
            let r = xl(
                "objc",
                "t",
                "Animal.h",
                "@interface Animal : NSObject\n- (NSString *)name;\n- (void)speak;\n@end\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:2511", || {
            let r = xl(
                "objc",
                "t",
                "Animal.m",
                "@implementation Animal\n- (NSString *)name { return @\"Animal\"; }\n\
                 - (void)speak { NSLog(@\"...\"); }\n@end\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:2559", || {
            let r = xl(
                "cpp",
                "t",
                "main.cpp",
                "#include <string>\nstd::string greet(const std::string& name) { return \"Hello \" + name; }\n\
                 int main() { return 0; }\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:2573", || {
            let r = xl(
                "cpp",
                "t",
                "direct_test.cpp",
                "namespace demo { int assembleWidget(int s) { return s * 2; } }\n\
                 TEST(WidgetSuite, DoublesSmallSize) { demo::assembleWidget(1); }\n\
                 TEST(WidgetSuite, DoublesZero) { demo::assembleWidget(0); }\n\
                 TEST(WidgetSuite, DoublesLargeSize) {\n  demo::assembleWidget(1000);\n}\n",
            );
            assert!(has_def(&r, "Function", "TEST_WidgetSuite_DoublesSmallSize"));
            assert!(has_def(&r, "Function", "TEST_WidgetSuite_DoublesZero"));
            assert!(has_def(&r, "Function", "TEST_WidgetSuite_DoublesLargeSize"));
            assert!(!has_def(&r, "Function", "TEST"));
        }),
        port("ext:2591", || {
            let r = xl(
                "cpp",
                "t",
                "fixture_test.cpp",
                "TEST_F(MyFixture, FirstTest) { doStuff(); }\nTEST_F(MyFixture, SecondTest) { doOtherStuff(); }\n",
            );
            assert!(has_def(&r, "Function", "TEST_F_MyFixture_FirstTest"));
            assert!(has_def(&r, "Function", "TEST_F_MyFixture_SecondTest"));
            assert!(!has_def(&r, "Function", "TEST_F"));
        }),
        port("ext:2611", || {
            let r = xl(
                "cpp",
                "t",
                "foo.cpp",
                "void Foo::bar() {}\nint Foo::baz() { return 0; }\n",
            );
            assert!(has_def(&r, "Method", "bar"));
            assert!(has_def(&r, "Method", "baz"));
            assert!(!has_def(&r, "Function", "bar"));
            let bar = def(&r, "Method", "bar").unwrap();
            assert!(bar.parent.as_deref().is_some_and(|p| p.contains("Foo")));
        }),
        port("ext:2660", || {
            let r = xl(
                "cuda",
                "t",
                "vector.cu",
                "__global__ void vectorAdd(float *a, float *b, float *c, int n) {\n    \
                 int i = blockIdx.x * blockDim.x + threadIdx.x;\n    if (i < n) c[i] = a[i] + b[i];\n}\n\
                 int main() { return 0; }\n",
            );
            assert!(!r.defs.is_empty());
        }),
        port("ext:3336", || {
            let r = xl(
                "c",
                "t",
                "main.c",
                "int helper(int x) { return x; }\nint caller(void) { return helper(1); }\n",
            );
            let c = r.calls.iter().find(|c| c.callee_name == "helper").expect("helper call");
            assert!(!c.enclosing_func_qn.is_empty());
            assert_ne!(c.enclosing_func_qn, "t.main");
        }),
        port("ext:3365", || {
            let r = xl(
                "cpp",
                "t",
                "m.cpp",
                "struct Foo { void bar(); };\nint helper(int x) { return x; }\nvoid Foo::bar() { helper(1); }\n",
            );
            let c = r.calls.iter().find(|c| c.callee_name == "helper").expect("helper call");
            assert!(!c.enclosing_func_qn.is_empty());
            assert_ne!(c.enclosing_func_qn, "t.m");
        }),
        port("ext:3391", || {
            let r = xl(
                "cpp",
                "t",
                "m.cpp",
                "struct Foo { Foo(); ~Foo(); };\nint helper(int x) { return x; }\n\
                 Foo::Foo() { helper(1); }\nFoo::~Foo() { helper(2); }\n",
            );
            let calls: Vec<_> = r.calls.iter().filter(|c| c.callee_name == "helper").collect();
            assert!(!calls.is_empty());
            for c in calls {
                assert!(!c.enclosing_func_qn.is_empty());
                assert_ne!(c.enclosing_func_qn, "t.m");
            }
        }),
        port("ext:4058", || {
            let r = xl(
                "c",
                "t",
                "main.c",
                "#include <stdio.h>\n#include <stdlib.h>\n#include \"mylib.h\"\n\nint main() { return 0; }\n",
            );
            assert!(!r.imports.is_empty());
            assert!(has_import(&r, "stdio.h"));
        }),
        port("ext:4073", || {
            for lang in ["c", "cpp"] {
                let r = xl(
                    lang,
                    "t",
                    "guard.h",
                    "#ifndef GUARD_H\n#define GUARD_H\n#include \"first.h\"\n#include <second.h>\n\
                     #if defined(USE_X)\n#include \"x_only.h\"\n#elif defined(USE_Z)\n#include \"z_only.h\"\n\
                     #else\n#include \"y_only.h\"\n#endif\nint guarded(void);\n#endif\n",
                );
                for h in ["first.h", "second.h", "x_only.h", "z_only.h", "y_only.h"] {
                    assert!(has_import(&r, h), "{lang} {h}");
                }
                assert_eq!(r.imports.len(), 5, "{lang}");
            }
            let r = xl(
                "c",
                "t",
                "top.c",
                "#include \"top.h\"\n#ifdef WITH_EXTRA\n#include \"extra.h\"\n#endif\nint f(void) { return 0; }\n",
            );
            assert_eq!(r.imports.len(), 2);
            assert!(has_import(&r, "top.h"));
            assert!(has_import(&r, "extra.h"));
        }),
        na(
            "ext:5955",
            'a',
            "any_call_arg_resolves_to(r, ...): call arguments are dropped",
        ),
        port("ext:7085", || {
            // CBM_WALK_DEFS_MAX (env seam) omitted (c): the port has no cap.
            let src: String = (0..1000)
                .map(|i| format!("int wd{i}(void) {{ return {i}; }}\n"))
                .collect();
            let r = xl("c", "t", "wide_defs.c", &src);
            for i in 0..1000 {
                assert!(find_def(&r, &format!("wd{i}")).is_some(), "wd{i}");
            }
        }),
        na(
            "ext:7136",
            'a',
            "ASSERT_EQ(d->complexity, WIDE_STMTS): complexity is dropped",
        ),
        na(
            "ext:7154",
            'c',
            "cbm_count_branching(...): a C helper, and complexity is dropped",
        ),
        na(
            "ext:7178",
            'a',
            "ASSERT_MEM_EQ(d->body_tokens, ...): body tokens are dropped",
        ),
        port("ext:7711", || {
            let r = xl(
                "c",
                "t",
                "split.c",
                "static int a(void) { return 1; }\nstatic int b(void) { return 2; }\nint split_brace_fn(int x) {\n\
                 #ifdef _WIN32\n    if (a() && b()) {\n#else\n    if (a() || b()) {\n#endif\n        x += 1;\n    }\n    \
                 return x;\n}\nint after_fn(int x) { return x; }\n",
            );
            let d = find_def(&r, "split_brace_fn").expect("split_brace_fn");
            assert_eq!(d.start_line, 3);
            assert!(find_def(&r, "a").is_some());
            assert!(find_def(&r, "after_fn").is_some());
        }),
        port("ext:7777", || {
            // The `extra_defines` iteration is a configuration seam (c); the
            // port runs the iteration without defines.
            let r = xl("cpp", "t", "SurfaceFlinger.cpp", CPP_PREPROC_SIGNATURE_GAP_SRC);
            let add = find_def(&r, "addRegionSamplingListener").expect("add");
            let commit = find_def(&r, "commit").expect("commit");
            let composite = find_def(&r, "composite").expect("composite");
            assert_eq!((add.start_line, add.end_line), (22, 27));
            assert_eq!((commit.start_line, commit.end_line), (29, 29));
            assert_eq!((composite.start_line, composite.end_line), (31, 31));
        }),
        port("ext:7803", || {
            // `extra_defines` omitted (c); error_region_count dropped (a).
            let r = xl(
                "cpp",
                "t",
                "macro.cpp",
                "#define MAKE_FN(name) int name() { return 1; }\n#ifdef ENABLE_GENERATED\nMAKE_FN(generated)\n\
                 #endif\nint visible() { return 0; }\n",
            );
            assert!(find_def(&r, "generated").is_none());
            assert!(find_def(&r, "visible").is_some());
            assert!(r.parse_incomplete);
        }),
        na(
            "ext:7826",
            'c',
            "cbm_mkdtemp / include_paths: the case writes a header to disk",
        ),
        port("ext:7875", || {
            let r = xl(
                "c",
                "t",
                "clean.c",
                "#ifdef _WIN32\nstatic int w(void) { return 1; }\n#else\nstatic int u(void) { return 2; }\n#endif\n\
                 int use(int x) { return x; }\n",
            );
            assert_eq!(r.defs.iter().filter(|d| d.name == "use").count(), 1);
        }),
        port("ext:7909", || {
            let r = xl(
                "cpp",
                "t",
                "box.h",
                "#ifndef BOX_H\n#define BOX_H\nnamespace ns {\ntemplate <typename T, int M> struct box {\n    \
                 static void sort(T *p);\n};\ntemplate<> struct box<int, 2> {\n    \
                 static INLINE void first(int *p) { p[0] = 0; }\n    static INLINE void second(int *p) { first(p); }\n\
                 };\n}\n#endif\n",
            );
            let spaced = |q: &str| q.contains("box <") || q.contains("< int") || q.contains("int ,");
            assert!(r.defs.iter().all(|d| !spaced(&d.qn)));
            assert_eq!(r.defs.iter().filter(|d| d.name == "first").count(), 1);
            assert_eq!(r.defs.iter().filter(|d| d.name == "second").count(), 1);
            let first = find_def(&r, "first").unwrap();
            assert!(first.qn.contains("ns.box<int, 2>.first"), "{}", first.qn);
            assert!(r.calls.iter().all(|c| !spaced(&c.enclosing_func_qn)));
        }),
        port("ext:7983", || {
            let r = xl("c", "t", "mixed.c", MISNESTED_SRC);
            for (label, name, line, qn) in [
                ("Class", "mixed_shuffled", 18, "t.mixed.mixed_shuffled"),
                ("Class", "contains_untouched", 22, "t.mixed.contains_untouched"),
                ("Field", "before", 23, "t.mixed.contains_untouched.before"),
                ("Field", "after", 28, "t.mixed.contains_untouched.after"),
                ("Class", "nested_real", 24, "t.mixed.contains_untouched.nested_real"),
                ("Field", "deep", 25, "t.mixed.contains_untouched.nested_real.deep"),
                ("Function", "check_layout", 36, "t.mixed.check_layout"),
            ] {
                let hits: Vec<_> = r
                    .defs
                    .iter()
                    .filter(|d| d.label == label && d.name == name && d.start_line == line)
                    .collect();
                assert_eq!(hits.len(), 1, "{name}");
                assert_eq!(hits[0].qn, qn);
            }
            let chain = "mixed_untouched.mixed_shuffled";
            assert!(r.defs.iter().all(|d| !d.qn.contains(chain)));
            assert!(r.calls.iter().all(|c| !c.enclosing_func_qn.contains(chain)));
            assert!(call_in(&r, "helper", "t.mixed.check_layout"));
        }),
        port("ext:8088", || {
            let r = xl(
                "cpp",
                "t",
                "ns.h",
                "#define OPEN_NS namespace inner {\n#define CLOSE_NS }\nOPEN_NS\n\
                 template <typename T, int M> struct box {};\ntemplate<> struct box<int, 2> {\n    \
                 static INLINE void first(int *p) { p[0] = 0; }\n};\nCLOSE_NS\n",
            );
            assert_eq!(r.defs.iter().filter(|d| d.name == "first").count(), 1);
        }),
        port("ext:8119", || {
            let r = xl(
                "cpp",
                "t",
                "holder.h",
                "class BaseWrapper : public BaseHolder<TYPE, BASE, DEFAULTVALUE, IS_NULL>\n{\n    \
                 class AddressInitHolder\n    {\n        \
                 FORCEINLINE AddressInitHolder(BaseWrapper<TYPE,BASE,DEFAULTVALUE,IS_NULL> &holder)\n        {\n            \
                 unknown = static_cast<IUnknown*>(m_holder.m_value);\n        }\n\
                 #if defined(FEATURE_COMINTEROP) && !defined(STRIKE)\n        FORCEINLINE operator IInspectable **()\n\
                 #endif // FEATURE_COMINTEROP\n    {\n    }\n    }\n",
            );
            assert!(r.defs.iter().any(|d| d.name == "AddressInitHolder"
                && d.label == "Class"
                && d.qn.contains("BaseWrapper.AddressInitHolder")
                && !d.qn.contains("AddressInitHolder.AddressInitHolder")));
        }),
        port("ext:8163", || {
            let r = xl(
                "cpp",
                "p",
                "ue.h",
                "#pragma once\nUCLASS()\nclass DUMMY_API UFoo : public UObject\n{\n    GENERATED_BODY()\npublic:\n    \
                 int32 X = 0;\n};\n",
            );
            let cls = find_def(&r, "UFoo").expect("UFoo");
            assert_eq!(cls.start_line, 3);
            assert!(find_def(&r, "DUMMY_API").is_none());
            assert!(find_def(&r, "UObject").is_none());
        }),
        port("ext:8187", || {
            let r = xl(
                "cpp",
                "p",
                "ue_struct.h",
                "#pragma once\nUSTRUCT()\nstruct DUMMY_API FBar\n{\n    int32 Y;\n};\n",
            );
            assert_eq!(find_def(&r, "FBar").expect("FBar").label, "Class");
            assert!(find_def(&r, "DUMMY_API").is_none());
        }),
        port("ext:8206", || {
            let r = xl(
                "cpp",
                "p",
                "ue_enum.h",
                "#pragma once\nUENUM()\nenum class DUMMY_API EKind : uint8\n{\n    A,\n    B\n};\n",
            );
            assert!(find_def(&r, "EKind").is_some());
        }),
        port("ext:8222", || {
            let r = xl(
                "cpp",
                "p",
                "ue_fn.h",
                "#pragma once\nDUMMY_API int Add(int a, int b)\n{\n    return a + b;\n}\n",
            );
            assert!(find_def(&r, "Add").is_some());
        }),
        port("ext:8237", || {
            let r = xl(
                "cpp",
                "p",
                "ue_inline.h",
                "#pragma once\nclass DUMMY_API FCalc\n{\npublic:\n    int Add(int a, int b) { return a + b; }\n};\n",
            );
            assert_eq!(find_def(&r, "FCalc").expect("FCalc").label, "Class");
            assert_eq!(find_def(&r, "Add").expect("Add").label, "Method");
        }),
        port("ext:8262", || {
            let r = xl(
                "cpp",
                "p",
                "caps.h",
                "#pragma once\n#define MAX_CONNECTIONS 16\nconst int TIMEOUT_MS = 250;\n\
                 enum class State { IDLE, RUNNING };\nstruct Config { int MAX_RETRIES; };\n",
            );
            assert!(find_def(&r, "Config").is_some());
            assert!(has_def(&r, "Variable", "TIMEOUT_MS"));
        }),
        port("ext:8277", || {
            let r = xl(
                "c",
                "p",
                "db.c",
                "typedef struct sqlite3 sqlite3;\nSQLITE_API int sqlite3_open(const char *path)\n{\n    return 0;\n}\n",
            );
            assert!(find_def(&r, "sqlite3_open").is_some());
        }),
        port("ext:8354", || {
            let r = xl("cpp", "p", "xxhash.h", C1_MACRO_PREFIX_SRC);
            let free = def(&r, "Function", "XXH32_freeState").expect("freeState");
            assert_eq!(count_named(&r, "Method", "XXH32_freeState"), 0);
            let want = format!("{}.XXH32_freeState", r.module_qn);
            assert_eq!(free.qn, want);
            assert_eq!(call_scope(&r, "XXH_free"), want);
            let create = def(&r, "Function", "XXH32_createState").expect("createState");
            assert_eq!((create.start_line, create.end_line), (8, 11));
            let xxh32 = def(&r, "Function", "XXH32").expect("XXH32");
            assert!(!has_def_any(&r, "XXH32_hash_t"));
            assert_eq!(call_scope(&r, "XXH32_endian_align"), xxh32.qn);
        }),
        port("ext:8385", || {
            // resolved_calls (C LSP) omitted (b).
            let r = xl(
                "cpp",
                "p",
                "je.h",
                "static int je_helper(int v) { return v; }\nJE_ALWAYS_INLINE je_errorcode je_reset(je_state_t *st)\n\
                 {\n    return je_helper(1);\n}\nJE_ALWAYS_INLINE je_hash_t je_hash (const void *in, size_t n)\n{\n    \
                 return je_helper(2);\n}\n",
            );
            assert!(def(&r, "Function", "je_reset").is_some());
            assert!(def(&r, "Function", "je_hash").is_some());
        }),
        port("ext:8419", || {
            let r = xl(
                "c",
                "p",
                "lapi.c",
                "#if defined(LUA_CORE)\nLUA_API lua_CFunction lua_atpanic (lua_State *L, lua_CFunction panicf) {\n  \
                 lua_CFunction old = G(L)->panic;\n  return old;\n}\n\n\
                 XXH_TEST_API XXH32_hash_t TEST_BEGIN (test_alignment) {\n  helper(1);\n}\n#endif\n",
            );
            assert!(def(&r, "Function", "lua_atpanic").is_some());
            assert!(!has_def_any(&r, "lua_CFunction"));
            assert!(!has_def_any(&r, "TEST_BEGIN"));
        }),
        port("ext:8445", || {
            let r = xl(
                "c",
                "p",
                "list.c",
                "struct node {\n    int value;\n    struct node *next;\n};\nstruct node *head;\nstruct timeval tv;\n\
                 enum color { RED, GREEN };\nenum color paint(enum color c);\nvoid walk(struct node *n);\nstruct opaque;\n",
            );
            assert_eq!(count_named(&r, "Class", "node"), 1);
            let node = def(&r, "Class", "node").unwrap();
            assert_eq!((node.start_line, node.end_line), (1, 4));
            assert_eq!(count_named(&r, "Enum", "color"), 1);
            assert_eq!(def(&r, "Enum", "color").unwrap().start_line, 7);
            assert!(!has_def_any(&r, "timeval"));
            assert!(!has_def_any(&r, "opaque"));
            let r = xl(
                "cpp",
                "p",
                "widget.h",
                "class Widget;\nstruct Config;\nWidget *make_widget(struct Config *cfg);\nclass Widget {\n    int size;\n};\n",
            );
            assert_eq!(count_named(&r, "Class", "Widget"), 1);
            assert_eq!(def(&r, "Class", "Widget").unwrap().start_line, 4);
            assert!(!has_def_any(&r, "Config"));
        }),
        port("ext:8489", || {
            let r = xl(
                "cpp",
                "p",
                "sched.h",
                "#ifndef SCHED_H\n#define SCHED_H\nstruct task_struct;\ntypedef struct task_struct *(*pick_f)(int cpu);\n\n\
                 /* Per-task scheduler state. */\nstruct task_struct {\n\tint state;\n#ifdef CONFIG_SMP\n\tstruct {\n\
                 #else\n\tunion {\n#endif\n\t\tint on_cpu;\n\t};\n\tint prio;\n};\n#endif\n",
            );
            assert_eq!(count_named(&r, "Class", "task_struct"), 1);
            let ts = def(&r, "Class", "task_struct").unwrap();
            assert_eq!((ts.start_line, ts.end_line), (7, 17));
            assert!(def(&r, "Type", "pick_f").is_some());
        }),
        port("ext:8523", || {
            let r = xl(
                "c",
                "p",
                "openssl.c",
                "#ifdef USE_OPENSSL\nstatic int check(int lib, int reason)\n{\n  int result = 0;\n  if(lib == 1) {\n\
                 #ifndef HAVE_BORINGSSL_LIKE\n    result = 1; {\n#else\n    result = 2; {\n#endif\n  }\n  };\n  \
                 else if(reason == 2) {\n    result = trace_retry(reason);\n  }\n  return result;\n}\n#endif\n",
            );
            assert!(!has_def_any(&r, "if"));
            assert!(has_call(&r, "trace_retry"));
        }),
        port("ext:8556", || {
            let r = xl(
                "c",
                "p",
                "openssl.c",
                "#ifdef USE_OPENSSL\nstatic int ossl_step(int lib, int reason)\n{\n  int result = 0;\n  \
                 if(lib == 1) {\n    result = 1;\n  }\n  else if((lib == 2) &&\n#ifndef HAVE_BORINGSSL_LIKE\n          \
                 (reason == 3)) {\n#else\n          (reason == 4)) {\n#endif\n    result = trace_retry(reason);\n  }\n  \
                 return result;\n}\n\nint ossl_after(void)\n{\n  return ossl_step(1, 2);\n}\n#endif\n",
            );
            let step = def(&r, "Function", "ossl_step").expect("ossl_step");
            assert_eq!((step.start_line, step.end_line), (2, 17));
            assert_eq!(count_named(&r, "Function", "ossl_after"), 1);
        }),
        port("ext:8595", || {
            let r = xl(
                "c",
                "p",
                "xxhash.c",
                "typedef struct XXH32_state_s XXH32_state_t;\ntypedef struct {\n    unsigned char digest[4];\n\
                 } XXH32_canonical_t;\ntypedef enum { XXH_OK = 0, XXH_ERROR = 1 } XXH_errorcode;\n\
                 typedef unsigned int XXH32_hash_t;\ntypedef int (*cmp_fn)(const void *a, const void *b);\n\
                 typedef struct opaque_s opaque_s;\ntypedef struct node node;\nstruct node { int v; };\n\
                 typedef struct named_s { int y; } named_t;\ntypedef struct same { int z; } same;\n",
            );
            let m = r.module_qn.clone();
            assert!(def(&r, "Type", "XXH32_state_t").is_some());
            let canon = def(&r, "Class", "XXH32_canonical_t").expect("canon");
            assert_eq!(canon.start_line, 2);
            assert!(has_def_qn(&r, &format!("{m}.XXH32_canonical_t.digest")));
            assert!(def(&r, "Enum", "XXH_errorcode").is_some());
            assert!(has_def_qn(&r, &format!("{m}.XXH_OK")));
            assert!(def(&r, "Type", "XXH32_hash_t").is_some());
            assert!(def(&r, "Type", "cmp_fn").is_some());
            assert!(def(&r, "Type", "opaque_s").is_some());
            assert_eq!(count_named(&r, "Class", "node"), 1);
            assert_eq!(count_named(&r, "Type", "node"), 0);
            assert!(def(&r, "Class", "named_s").is_some());
            assert!(def(&r, "Type", "named_t").is_some());
            assert_eq!(count_named(&r, "Class", "same"), 1);
            assert_eq!(count_named(&r, "Type", "same"), 0);
        }),
        port("ext:8699", || {
            // Macro defs and `variants` omitted (a): label `Macro` has no kind.
            // The GLSL row is batch B10.
            for (lang, file) in [
                ("c", "cfg.c"),
                ("cpp", "cfg.h"),
                ("objc", "cfg.m"),
                ("cuda", "cfg.cu"),
                ("ispc", "cfg.ispc"),
            ] {
                let r = xl(
                    lang,
                    "p",
                    file,
                    "#define MAX_LEN 10\n#define SQUARE(x) ((x) * (x))\n#define MAX_LEN 20\n",
                );
                assert!(def_qn(&r, &format!("{}.MAX_LEN", r.module_qn)).is_none(), "{lang}");
            }
            let r = xl(
                "c",
                "p",
                "proxy.c",
                "#ifdef USE_PROXY\nint match_proxy(int a) { return a; }\n#else\n#define match_proxy(a) 1\n#endif\n",
            );
            let f = def(&r, "Function", "match_proxy").expect("match_proxy");
            assert_eq!(f.qn, format!("{}.match_proxy", r.module_qn));
        }),
        port("ext:8755", || {
            let r = xl(
                "c",
                "p",
                "e.c",
                "enum color { RED, GREEN = 2 };\nenum { ANON_A, ANON_B };\ntypedef enum { TD_A, TD_B } td_t;\n",
            );
            let m = r.module_qn.clone();
            let red = def_qn(&r, &format!("{m}.RED")).expect("RED");
            assert_eq!(red.label, "Variable");
            assert_eq!(red.parent.as_deref(), Some(format!("{m}.color").as_str()));
            assert!(def_qn(&r, &format!("{m}.GREEN")).is_some());
            assert!(def_qn(&r, &format!("{m}.color.RED")).is_none());
            assert!(def_qn(&r, &format!("{m}.color")).is_some());
            let anon = def_qn(&r, &format!("{m}.ANON_A")).expect("ANON_A");
            assert_eq!(anon.label, "Variable");
            assert!(anon.parent.is_none());
            assert!(def_qn(&r, &format!("{m}.ANON_B")).is_some());
            let td = def_qn(&r, &format!("{m}.TD_A")).expect("TD_A");
            assert_eq!(td.parent.as_deref(), Some(format!("{m}.td_t").as_str()));
            assert_eq!(count_named(&r, "Variable", "TD_A"), 1);
        }),
        port("ext:8799", || {
            let r = xl(
                "cpp",
                "p",
                "shapes.hpp",
                "enum Color { RED, GREEN };\nnamespace gfx {\nenum Blend { ADD, MULTIPLY };\nclass Brush {\npublic:\n    \
                 enum Shape { ROUND, SQUARE };\n};\n}\nenum class Mode { FAST, SLOW };\nenum struct Level { LOW, HIGH };\n",
            );
            let m = r.module_qn.clone();
            for (q, p) in [
                ("RED", "Color"),
                ("GREEN", "Color"),
                ("gfx.ADD", "gfx.Blend"),
                ("gfx.MULTIPLY", "gfx.Blend"),
                ("gfx.Brush.ROUND", "gfx.Brush.Shape"),
                ("gfx.Brush.SQUARE", "gfx.Brush.Shape"),
                ("Mode.FAST", "Mode"),
                ("Mode.SLOW", "Mode"),
                ("Level.LOW", "Level"),
                ("Level.HIGH", "Level"),
            ] {
                let d = def_qn(&r, &format!("{m}.{q}")).unwrap_or_else(|| panic!("no {q}"));
                assert_eq!(d.label, "Variable");
                assert_eq!(d.parent.as_deref(), Some(format!("{m}.{p}").as_str()), "{q}");
            }
            assert!(def_qn(&r, &format!("{m}.Color.RED")).is_none());
            assert!(def_qn(&r, &format!("{m}.FAST")).is_none());
        }),
        port("ext:8887", || {
            for (lang, file) in [("c", "link.c"), ("objc", "link.m")] {
                let r = xl(lang, "p", file, C1_ENUM_IN_STRUCT_SRC);
                enumerator_at(&r, "", "ST_IDLE", Some("conn.state"));
                enumerator_at(&r, "", "ST_BUSY", Some("conn.state"));
                enumerator_at(&r, "", "KIND_A", None);
                enumerator_at(&r, "", "KIND_B", None);
                enumerator_at(&r, "", "BOX_A", None);
                enumerator_at(&r, "", "BOX_B", None);
            }
        }),
        port("ext:8909", || {
            for (lang, file) in [("cpp", "link.h"), ("cuda", "link.cu")] {
                let r = xl(lang, "p", file, C1_ENUM_IN_STRUCT_SRC);
                enumerator_at(&r, "conn", "ST_IDLE", Some("conn.state"));
                enumerator_at(&r, "conn", "ST_BUSY", Some("conn.state"));
                enumerator_at(&r, "conn", "KIND_A", None);
                enumerator_at(&r, "conn", "KIND_B", None);
                enumerator_at(&r, "box", "BOX_A", None);
                enumerator_at(&r, "box", "BOX_B", None);
            }
        }),
        port("ext:8935", || {
            // Docstrings omitted (a).
            let r = xl(
                "c",
                "p",
                "opts.c",
                "typedef enum {\n  /* doc of the first option */\n  OPT(OPT_FIRST, TYPE_LONG, 1),\n  \
                 OPT(OPT_SECOND, TYPE_STRING, 2),\n  OPT_THIRD DEPRECATED(1.0, \"Use OPT_FIRST instead\")\n      \
                 = BASE_LONG + 3,\n  OPT_LAST\n} option_t;\n",
            );
            for n in ["OPT_FIRST", "OPT_SECOND", "OPT_THIRD", "OPT_LAST"] {
                assert_eq!(count_named(&r, "Variable", n), 1, "{n}");
            }
            for n in ["TYPE_LONG", "TYPE_STRING", "BASE_LONG", "Use", "instead", "OPT"] {
                assert_eq!(count_named(&r, "Variable", n), 0, "{n}");
            }
        }),
        port("ext:8968", || {
            // `variants` omitted (a).
            let r = xl(
                "c",
                "p",
                "v.c",
                "#if A\nint pick(int a) { return a; }\n#else\nint pick(int a) {\n    return a + 1;\n}\n#endif\n\
                 #ifdef B\n#define LIMIT 1\n#else\n#define LIMIT 2\n#endif\nint once(void) { return 0; }\n",
            );
            assert_eq!(count_named(&r, "Function", "pick"), 2);
            assert!(def_at(&r, "Function", "pick", 4).is_some());
            assert!(def_at(&r, "Function", "pick", 2).is_some());
            assert!(def(&r, "Function", "once").is_some());
        }),
        port("ext:9065", || {
            let src = format!(
                "class MOD_API First {{ int v; }};\nclass {}_API Long {{ int w; }};\n",
                "A".repeat(100)
            );
            let r = xl("cpp", "p", "overlong.h", &src);
            assert_eq!(find_def(&r, "First").expect("First").label, "Class");
        }),
        port("ext:9084", || {
            let mut src: String = (0..31).map(|n| format!("// see DOC{n:02}_API notes\n")).collect();
            src.push_str("static const char *kRef = \"STRING_DOC_API\";\nclass REALMOD_API Real { int v; };\n");
            let r = xl("cpp", "p", "budget.h", &src);
            assert_eq!(find_def(&r, "Real").expect("Real").label, "Class");
        }),
        port("ext:9108", || {
            let src: String = (0..33)
                .map(|n| format!("class CAP{n:02}_API K{n:02} {{}};\n"))
                .collect();
            let r = xl("cpp", "p", "cap.h", &src);
            let recovered = (0..33)
                .filter(|n| find_def(&r, &format!("K{n:02}")).is_some_and(|d| d.label == "Class"))
                .count();
            assert_eq!(recovered, 32);
            assert!(find_def(&r, "K32").is_some_and(|d| d.label != "Class"));
        }),
        port("ext:9144", || {
            let mut src: String = (0..31).map(|n| format!("// fake \\\nFAKE{n:02}_API notes\n")).collect();
            src.push_str("// last \\\r\nSPLICEFAKE_API notes\nclass REALMOD_API Real { int v; };\n");
            let r = xl("cpp", "p", "spliced.h", &src);
            assert_eq!(find_def(&r, "Real").expect("Real").label, "Class");
        }),
        port("ext:9172", || {
            let r = xl(
                "cpp",
                "p",
                "raw.h",
                "const char *s = R\"(foo \" BAR_API)\";\nclass REALMOD_API Real { int v; };\n",
            );
            assert_eq!(find_def(&r, "Real").expect("Real").label, "Class");
        }),
        port("ext:9184", || {
            let r = xl(
                "cpp",
                "p",
                "raw_delim.h",
                "auto log = R\"log(FOO_API \"quote\")log\";\nclass DELIMMOD_API Delim { int v; };\n",
            );
            assert_eq!(find_def(&r, "Delim").expect("Delim").label, "Class");
        }),
        port("ext:9198", || {
            let r = xl(
                "cpp",
                "p",
                "suffix.h",
                "class LIB_EXPORT A1 { int v; };\nclass LIB_IMPORT B2 { int v; };\n\
                 class LIB_DLLEXPORT C3 { int v; };\nclass LIB_DEPRECATED D4 { int v; };\n",
            );
            for n in ["A1", "B2", "C3", "D4"] {
                assert_eq!(find_def(&r, n).expect(n).label, "Class", "{n}");
            }
        }),
        na(
            "ext:9220",
            'c',
            "cbm_extract_file(..., empty_defines, NULL): caller-provided defines, a configuration seam",
        ),
        port("ext:9309", || {
            // param_count dropped (a); call lines dropped (call_in).
            let r = xl(
                "cpp",
                "p",
                "player.cpp",
                "#include \"precompiled.h\"\nvoid helper();\nclass CBasePlayer {\npublic:\n    \
                 void ReloadWeapons(int slot);\n    void Spawn();\n};\n\
                 void CBasePlayer::__API_HOOK(ReloadWeapons)(int slot)\n{\n    helper();\n}\n\
                 void EXT_FUNC CBasePlayer::__API_HOOK(Spawn)()\n{\n    ReloadWeapons(0);\n}\n\
                 void EXT_FUNC __API_HOOK(PM_Move)(int server)\n{\n    helper();\n}\n",
            );
            assert_eq!(count_named(&r, "Method", "__API_HOOK"), 0);
            assert_eq!(count_named(&r, "Function", "__API_HOOK"), 0);
            assert!(has_def_qn(&r, "p.player.CBasePlayer.ReloadWeapons"));
            assert!(has_def_qn(&r, "p.player.CBasePlayer.Spawn"));
            assert!(has_def_qn(&r, "p.player.PM_Move"));
            let reload = find_def(&r, "ReloadWeapons").expect("ReloadWeapons");
            assert_eq!(reload.label, "Method");
            assert_eq!((reload.start_line, reload.end_line), (8, 11));
            assert!(call_in(&r, "helper", "p.player.CBasePlayer.ReloadWeapons"));
            assert!(call_in(&r, "ReloadWeapons", "p.player.CBasePlayer.Spawn"));
            assert!(call_in(&r, "helper", "p.player.PM_Move"));
        }),
        port("ext:9363", || {
            let r = xl(
                "c",
                "p",
                "controls.c",
                "int (*get_handler(int k))(int);\nint (*pick(int k))(int)\n{\n    return 0;\n}\nREGISTER(on_boot);\n\
                 void WRAP(proto_only)(void);\nvoid PAIR(alpha, beta)(void)\n{\n}\nvoid run(int v)\n{\n    \
                 get_handler(v)(v);\n    TRACE(v_trace);\n}\n",
            );
            assert!(has_def(&r, "Function", "pick"));
            assert!(has_def(&r, "Function", "run"));
            for n in ["on_boot", "proto_only", "alpha", "beta", "v", "v_trace"] {
                assert!(!has_def_any(&r, n), "{n}");
            }
            assert!(call_in(&r, "get_handler", "p.controls.run"));
        }),
        port("ext:9403", || {
            // resolved_calls (C LSP) omitted (b).
            let r = xl(
                "c",
                "p",
                "repro.c",
                "#define FNAME(x) x\n\nstatic void sink(void)\n{\n}\n\nstatic void FNAME(first_caller)(void)\n{\n    \
                 sink();\n}\n\nstatic void FNAME(later_function)(void)\n{\n}\n\nint main(void)\n{\n    \
                 first_caller();\n    return 0;\n}\n",
            );
            assert_eq!(count_named(&r, "Function", "FNAME"), 0);
            let first = find_def(&r, "first_caller").expect("first_caller");
            assert_eq!((first.start_line, first.end_line), (7, 10));
            assert_eq!(find_def(&r, "later_function").expect("later").start_line, 12);
            assert!(call_in(&r, "sink", "p.repro.first_caller"));
            let t = xl(
                "c",
                "p",
                "paging_tmpl.h",
                "#if PTTYPE == 64\n\t#define FNAME(name) paging##64_##name\n#else\n\t#error Invalid PTTYPE value\n\
                 #endif\nstatic int FNAME(is_present)(unsigned long pte)\n{\n\treturn test_bit(pte);\n}\n\
                 static int FNAME(walk)(unsigned long pte)\n{\n\treturn check_pte(pte);\n}\n",
            );
            assert_eq!(count_named(&t, "Function", "FNAME"), 0);
            assert!(has_def_qn(&t, "p.paging_tmpl.is_present"));
            assert!(has_def_qn(&t, "p.paging_tmpl.walk"));
            assert!(call_in(&t, "test_bit", "p.paging_tmpl.is_present"));
            assert!(call_in(&t, "check_pte", "p.paging_tmpl.walk"));
        }),
        na(
            "ext:9552",
            'a',
            "ASSERT(r1->defs.items[...].is_test): test roles are dropped",
        ),
        na(
            "ext:9933",
            'a',
            "ASSERT_STR_EQ(d->docstring, ...): docstrings are dropped",
        ),
        na("ext:10052", 'a', "ASSERT_NULL(d->docstring): docstrings are dropped"),
    ]
}

const CPP_PREPROC_SIGNATURE_GAP_SRC: &str = "struct Rect {};\nstruct IBinder {};\nstruct IRegionSamplingListener {};\n\
typedef int status_t;\n\nclass SurfaceFlinger {\npublic:\n    \
status_t addRegionSamplingListener(const Rect&, const IBinder&,\n                                       \
const IRegionSamplingListener&, bool);\n    status_t addRegionSamplingListener(const Rect&, const IBinder&,\n\
                                       const IRegionSamplingListener&);\n    void commit();\n    \
void composite();\n};\n\n#ifdef FLYME_GRAPHICS_EXTEND_LUMARGB\n\
status_t SurfaceFlinger::addRegionSamplingListener(const Rect& samplingArea,\n\
                                                   const IBinder& stopLayerHandle,\n\
                                                   const IRegionSamplingListener& listener,\n\
                                                   const bool rgbSample) {\n#else\n\
status_t SurfaceFlinger::addRegionSamplingListener(const Rect& samplingArea,\n\
                                                   const IBinder& stopLayerHandle,\n\
                                                   const IRegionSamplingListener& listener) {\n#endif\n    \
return 0;\n}\n\nvoid SurfaceFlinger::commit() {}\n\nvoid SurfaceFlinger::composite() {}\n";

const MISNESTED_SRC: &str = "#define DO_MEMBERS(macro) macro(a) macro(b)\n#define long_member(x) unsigned long x;\n\
struct plain {\n\tDO_MEMBERS(long_member)\n};\n\n#define mixed_members \\\n\tint a __aligned(16); \\\n\t\
union {       \\\n\t\tchar c;   \\\n\t\tlong g;   \\\n\t};\n\nstruct mixed_untouched {\n\tmixed_members\n};\n\n\
struct mixed_shuffled {\n\tmixed_members\n} __randomize_layout;\n\nstruct contains_untouched {\n\tint before;\n\t\
struct nested_real {\n\t\tint deep;\n\t} real;\n\tstruct mixed_shuffled inner;\n\tint after;\n};\n\n\
static int helper(int x)\n{\n\treturn x + 1;\n}\n\nstatic int check_layout(struct contains_untouched *c)\n{\n\t\
return helper(c->before) + c->real.deep;\n}\n";

// ---- tests/test_extraction_inheritance.c (cpp_cases) ----

/// `(row line, src, class, expected bases, bad substrings, min count)`.
type InhRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    usize,
);

const INHERIT_CPP: &[InhRow] = &[
    (
        "inh:691",
        "class Dog : public Animal { };",
        "Dog",
        &["Animal"],
        &["public", "private", "protected", ":"],
        1,
    ),
    (
        "inh:699",
        "class Impl : private Base { };",
        "Impl",
        &["Base"],
        &["public", "private", "protected", ":"],
        1,
    ),
    (
        "inh:707",
        "class C : public A, public B { };",
        "C",
        &["A", "B"],
        &["public", "private", "protected", ":"],
        2,
    ),
    (
        "inh:715",
        "struct Derived : Base { int x; };",
        "Derived",
        &["Base"],
        &[":"],
        1,
    ),
    (
        "inh:723",
        "class D : public virtual B1, public virtual B2 { };",
        "D",
        &["B1", "B2"],
        &["virtual", "public", ":"],
        2,
    ),
    (
        "inh:731",
        "template<typename T> class Stack : public std::vector<T> { };",
        "Stack",
        &["vector"],
        &["public", "template"],
        1,
    ),
    (
        "inh:741",
        "template<typename Derived> class Base { };\nclass Concrete : public Base<Concrete> { };",
        "Concrete",
        &["Base"],
        &["public", ":"],
        1,
    ),
    (
        "inh:750",
        "class AbstractLogger : public ILogger { public: virtual void log(const char*) = 0; };",
        "AbstractLogger",
        &["ILogger"],
        &["public", ":"],
        1,
    ),
    (
        "inh:758",
        "namespace net { class Socket : public BaseSocket { }; }",
        "Socket",
        &["BaseSocket"],
        &["public", ":"],
        1,
    ),
    (
        "inh:766",
        "class A { }; class B : public A { }; class C : public A { };\nclass D : public B, public C { };",
        "D",
        &["B", "C"],
        &["public", ":"],
        2,
    ),
    (
        "inh:775",
        "class MyStream : public std::ostream { public: MyStream() : std::ostream(nullptr) {} };",
        "MyStream",
        &["ostream"],
        &["public"],
        1,
    ),
    (
        "inh:784",
        "class Node : protected TreeNode { };",
        "Node",
        &["TreeNode"],
        &["protected", ":"],
        1,
    ),
    (
        "inh:792",
        "class Widget : public Drawable, private EventHandler, protected Serializable { };",
        "Widget",
        &["Drawable", "EventHandler", "Serializable"],
        &["public", "private", "protected", ":"],
        3,
    ),
    (
        "inh:800",
        "#include <stdexcept>\nclass AppError : public std::runtime_error { public: AppError(const char* m) : std::runtime_error(m) {} };",
        "AppError",
        &["runtime_error"],
        &["public"],
        1,
    ),
    (
        "inh:810",
        "template<typename K, typename V>\nclass LruCache : public Cache<K,V>, public Observable { };",
        "LruCache",
        &["Cache", "Observable"],
        &["public", ":"],
        2,
    ),
    (
        "inh:819",
        "class Outer { public: class Inner : public Base { }; };",
        "Inner",
        &["Base"],
        &["public", ":"],
        1,
    ),
    (
        "inh:827",
        "class Leaf final : public Node { };",
        "Leaf",
        &["Node"],
        &["public", "final", ":"],
        1,
    ),
    (
        "inh:835",
        "struct MyVisitor : public boost::static_visitor<int> { int operator()(int x) { return x; } };",
        "MyVisitor",
        &["static_visitor"],
        &["public"],
        1,
    ),
    (
        "inh:845",
        "template<class StoragePolicy, class LogPolicy>\nclass Engine : public StoragePolicy, public LogPolicy { };",
        "Engine",
        &["StoragePolicy", "LogPolicy"],
        &["public", ":"],
        2,
    ),
    (
        "inh:854",
        "class EboContainer : private Allocator, public ContainerBase { };",
        "EboContainer",
        &["Allocator", "ContainerBase"],
        &["private", "public", ":"],
        2,
    ),
];

/// `run_inherit_case` with `find_def_flex` (Class, Interface, Struct, any).
fn run_inherit(row: &'static InhRow) -> impl Fn() {
    move || {
        let (_, src, class, expected, bad, min) = *row;
        let f = xl("cpp", "t", "svc.cpp", src);
        let d = ["Class", "Interface", "Struct"]
            .iter()
            .find_map(|l| def(&f, l, class))
            .or_else(|| find_def(&f, class))
            .unwrap_or_else(|| panic!("[{class}] not found"));
        for want in expected {
            assert!(
                d.bases.iter().any(|b| b == want),
                "[{class}] {want} not in {:?}",
                d.bases
            );
        }
        for b in bad {
            assert!(!d.bases.iter().any(|x| x.contains(b)), "[{class}] {b} in {:?}", d.bases);
        }
        assert!(d.bases.len() >= min, "[{class}] {:?}", d.bases);
    }
}

// ---- grammar tables, probes, conditional variants ----

fn table_cases() -> Vec<Case> {
    let mut v: Vec<Case> = INHERIT_CPP.iter().map(|r| port(r.0, run_inherit(r))).collect();
    // tests/test_grammar_imports.c `grammar_imports_extracted` (project `imp`).
    for (id, lang, path, src, min) in [
        (
            "gimp:36",
            "c",
            "imports_fixture.c",
            "#include <stdio.h>\n#include \"mymodule.h\"\n\nint main(void) {\n    return 0;\n}\n",
            2,
        ),
        (
            "gimp:38",
            "cpp",
            "main.cpp",
            "#include <iostream>\n#include \"widget.h\"\n\nint main() {\n    std::cout << \"hi\\n\";\n    return 0;\n}\n",
            2,
        ),
        (
            "gimp:84",
            "objc",
            "fixture_imports.m",
            "#import <Foundation/Foundation.h>\n#import \"AppModel.h\"\n",
            2,
        ),
    ] {
        v.push(port(id, move || {
            let r = xl(lang, "imp", path, src);
            assert!(r.imports.len() >= min, "{lang}: {:?}", r.imports);
        }));
    }
    // tests/test_grammar_regression.c `grammar_regression_all` (project `reg`)
    // and tests/test_grammar_labels.c (the label histogram of the same rows).
    type Reg = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        usize,
        &'static [&'static str],
    );
    const REG: &[Reg] = &[
        (
            "greg:42",
            "c",
            "a.c",
            "int foo(void){return 0;}\nint bar(void){return 1;}\n",
            2,
            &["foo", "bar"],
        ),
        (
            "greg:47",
            "cpp",
            "a.cpp",
            "struct A {};\nint foo(){return 0;}\n",
            2,
            &["A", "foo"],
        ),
        (
            "greg:49",
            "cuda",
            "a.cu",
            "__global__ void foo(){}\nint bar(){return 0;}\n",
            1,
            &["bar"],
        ),
        ("greg:147", "dlang", "a.d", "void foo() {}\nvoid bar() {}\n", 1, &[]),
        ("greg:159", "ispc", "a.ispc", "void foo() {}\nvoid bar() {}\n", 1, &[]),
        (
            "greg:160",
            "objc",
            "a.m",
            "@implementation A\n- (void)foo {}\n@end\n",
            0,
            &[],
        ),
    ];
    for &(id, lang, path, src, min, expect) in REG {
        v.push(port(id, move || {
            let r = xl(lang, "reg", path, src);
            assert!(r.defs.len() >= min, "{lang}");
            for e in expect {
                assert!(has_def_any(&r, e), "{lang}: {e}");
            }
        }));
    }
    const LABELS: &[(&str, &str, &str)] = &[
        ("glab:81", "c", "Function:2,Module:1"),
        ("glab:82", "cpp", "Class:1,Function:1,Module:1"),
        ("glab:83", "cuda", "Function:2,Module:1"),
        ("glab:122", "dlang", "Function:2,Module:1"),
        ("glab:134", "ispc", "Function:2,Module:1"),
        ("glab:135", "objc", "Class:1,Method:1,Module:1"),
    ];
    for &(id, lang, want) in LABELS {
        let &(_, _, path, src, _, _) = REG.iter().find(|r| r.1 == lang).expect("row");
        v.push(port(id, move || {
            let r = xl(lang, "reg", path, src);
            let mut hist: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
            for d in &r.defs {
                *hist.entry(d.label.as_str()).or_default() += 1;
            }
            let got = hist
                .iter()
                .map(|(l, n)| format!("{l}:{n}"))
                .collect::<Vec<_>>()
                .join(",");
            assert_eq!(got, want, "{lang}");
        }));
    }
    v.extend(probe_cases());
    v.extend(variant_cases());
    v
}

/// tests/test_grammar_probe_a.c (D) and test_grammar_probe_d.c (ObjC): the
/// graph metrics checked on the extractor output. IMPORTS and INHERITS edges
/// are the resolver's (design D5); the port checks the facts they come from.
fn probe_cases() -> Vec<Case> {
    vec![
        port("gpa:623", || {
            let r = xl(
                "dlang",
                "t",
                "math.d",
                "int square(int x)\n{\n    return x * x;\n}\n\nint cube(int x)\n{\n    return x * square(x);\n}\n",
            );
            assert!(count_label(&r, "Function") >= 2);
        }),
        port("gpa:643", || {
            let r = xl(
                "dlang",
                "t",
                "point.d",
                "struct Point\n{\n    double x;\n    double y;\n}\n\ndouble dist(Point a, Point b)\n{\n    \
                 import std.math : sqrt;\n    return sqrt((a.x-b.x)^^2 + (a.y-b.y)^^2);\n}\n",
            );
            assert!(has_def(&r, "Struct", "Point"));
        }),
        port("gpa:667", || {
            let r = xl(
                "dlang",
                "t",
                "pets.d",
                "class Animal\n{\n    void breathe() {}\n}\n\nclass Dog : Animal\n{\n    void bark() {}\n}\n",
            );
            assert!(has_def(&r, "Class", "Animal"));
            let dog = def(&r, "Class", "Dog").expect("Dog");
            assert_eq!(dog.bases, ["Animal"]);
        }),
        port("gpa:687", || {
            let r = xl(
                "dlang",
                "t",
                "iface.d",
                "interface IWriter\n{\n    void write(string s);\n    void flush();\n}\n\nvoid noop() {}\n",
            );
            assert!(has_def(&r, "Interface", "IWriter"));
        }),
        port("gpa:704", || {
            let r = xl(
                "dlang",
                "t",
                "main.d",
                "module main;\n\nimport util;\n\nvoid run() {\n    int y = double_val(21);\n}\n",
            );
            assert!(has_import(&r, "util"));
        }),
        port("gpd:996", || {
            let r = xl(
                "objc",
                "t",
                "Animal.m",
                "#import <Foundation/Foundation.h>\n\n@interface Animal : NSObject\n- (NSString *)speak;\n\
                 - (NSString *)name;\n@end\n\n@implementation Animal\n- (NSString *)speak { return @\"...\"; }\n\
                 - (NSString *)name { return @\"Animal\"; }\n@end\n",
            );
            assert!(has_def(&r, "Class", "Animal"));
        }),
        port("gpd:1016", || {
            let r = xl(
                "objc",
                "t",
                "Calc.m",
                "@interface Calc : NSObject\n- (int)square:(int)n;\n- (int)cube:(int)n;\n@end\n\n\
                 @implementation Calc\n- (int)square:(int)n { return n * n; }\n- (int)cube:(int)n { return n * n * n; }\n@end\n",
            );
            assert!(count_label(&r, "Method") >= 1);
        }),
        port("gpd:1038", || {
            let r = xl(
                "objc",
                "t",
                "Dog.m",
                "@interface Animal : NSObject\n- (NSString *)speak;\n@end\n\n@interface Dog : Animal\n- (void)bark;\n@end\n\n\
                 @implementation Dog\n- (NSString *)speak { return @\"Woof\"; }\n- (void)bark { NSLog(@\"Woof!\"); }\n@end\n",
            );
            assert!(r.defs.iter().any(|d| d.name == "Dog" && d.bases == ["Animal"]));
        }),
        port("gpd:1060", || {
            let r = xl(
                "objc",
                "t",
                "Main.m",
                "#import \"Utils.m\"\n\n@interface Main : NSObject\n+ (int)run:(int)n;\n@end\n@implementation Main\n\
                 + (int)run:(int)n { return [Utils double:n]; }\n@end\n",
            );
            assert!(has_import(&r, "Utils.m"));
        }),
    ]
}

/// tests/test_conditional_variants.c, C-family rows: the graph merges the
/// `pick` twins and keeps `variants` (a); the port checks the facts the merge
/// reads: two `pick` defs on one QN, each branch's call sourced to it, and the
/// caller's call to `pick`.
fn variant_cases() -> Vec<Case> {
    fn check(lang: &'static str, path: &'static str, src: &'static str, label: &'static str) -> impl Fn() {
        move || {
            let r = xl(lang, "p", path, src);
            let picks: Vec<_> = r.defs.iter().filter(|d| d.name == "pick" && d.label == label).collect();
            assert_eq!(picks.len(), 2, "{lang}: {:?}", r.defs);
            assert_eq!(picks[0].qn, picks[1].qn);
            let qn = &picks[0].qn;
            assert!(!qn.contains(['#', '[', ']', '(', ')']), "{qn}");
            assert!(call_in(&r, "alpha", qn), "{lang}");
            assert!(call_in(&r, "beta", qn), "{lang}");
            assert!(
                r.calls
                    .iter()
                    .any(|c| c.callee_name == "pick" && c.enclosing_func_qn.ends_with("caller"))
            );
        }
    }
    vec![
        port(
            "cv:215",
            check(
                "c",
                "pick.c",
                "void alpha(void) {}\nvoid beta(void) {}\n#ifdef _WIN32\nvoid pick(void) { alpha(); }\n\
                 #else\nvoid pick(void) { beta(); }\n#endif\nvoid caller(void) { pick(); }\n",
                "Function",
            ),
        ),
        port(
            "cv:222",
            check(
                "cpp",
                "pick.cpp",
                "void alpha() {}\nvoid beta() {}\n#if defined(_WIN32)\nvoid pick() { alpha(); }\n\
                 #elif defined(__linux__)\nvoid pick() { beta(); }\n#endif\nvoid caller() { pick(); }\n",
                "Function",
            ),
        ),
        port(
            "cv:230",
            check(
                "cpp",
                "pick.cpp",
                "struct P {\n  void alpha() {}\n  void beta() {}\n#ifdef _WIN32\n  void pick() { alpha(); }\n\
                 #else\n  void pick() { beta(); }\n#endif\n  void caller() { pick(); }\n};\n",
                "Method",
            ),
        ),
        port(
            "cv:238",
            check(
                "objc",
                "P.m",
                "@implementation P\n- (void)alpha {}\n- (void)beta {}\n#if TARGET_OS_IPHONE\n\
                 - (void)pick { alpha(); }\n#else\n- (void)pick { beta(); }\n#endif\n\
                 - (void)caller { pick(); }\n@end\nvoid alpha(void) {}\nvoid beta(void) {}\nvoid pick(void);\n",
                "Method",
            ),
        ),
        port(
            "cv:247",
            check(
                "cuda",
                "pick.cu",
                "__device__ void alpha() {}\n__device__ void beta() {}\n#ifdef USE_FAST\n\
                 __device__ void pick() { alpha(); }\n#else\n__device__ void pick() { beta(); }\n#endif\n\
                 __device__ void caller() { pick(); }\n",
                "Function",
            ),
        ),
    ]
}

fn all_cases() -> Vec<Case> {
    let mut v = extraction_cases();
    v.extend(table_cases());
    v
}

#[test]
fn parity_b1_ported_cases() {
    let mut failures = Vec::new();
    for c in all_cases() {
        if let Disp::Port(f) = &c.disp
            && let Err(e) = run(f.as_ref())
        {
            failures.push(format!("{}: {e}", c.id));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Inventory = ported + N/A; ids are unique; every N/A names a reason.
#[test]
fn parity_b1_inventory() {
    let cases = all_cases();
    let mut ids = std::collections::BTreeSet::new();
    let (mut ported, mut na) = (0, 0);
    for c in &cases {
        assert!(ids.insert(c.id), "duplicate id {}", c.id);
        match &c.disp {
            Disp::Port(_) => ported += 1,
            Disp::Na(l, why) => {
                assert!(matches!(l, 'a' | 'b' | 'c') && !why.is_empty(), "{}", c.id);
                na += 1;
            }
        }
    }
    assert_eq!(cases.len(), ported + na);
    assert_eq!((cases.len(), ported, na), INVENTORY, "update PORTING.md (Batch B1)");
}

/// `(inventory, ported, N/A)`; PORTING.md "Batch B1" lists the same counts.
const INVENTORY: (usize, usize, usize) = (128, 116, 12);
