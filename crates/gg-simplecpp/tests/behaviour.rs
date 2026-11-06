//! Table-driven simplecpp behaviour on the surface the glue uses. Upstream has
//! no unit tests for these; every expected string is derived by hand from
//! simplecpp.cpp (cited per row) and the glue's `stringify_source_spacing`.

use std::collections::BTreeMap;

use gg_simplecpp::{Options, PreprocessedSource, preprocess_with_map};

fn run(src: &str, cpp: bool, headers: Option<&BTreeMap<String, Vec<u8>>>, defines: &[String]) -> PreprocessedSource {
    let opts = Options {
        cpp_mode: cpp,
        headers,
        extra_defines: defines,
        ..Default::default()
    };
    preprocess_with_map(src.as_bytes(), "main.c", &opts).expect("second pass runs")
}

fn text(p: &PreprocessedSource) -> String {
    String::from_utf8(p.source.clone()).unwrap()
}

#[test]
fn expansion_table() {
    // (source, cpp_mode, expected expanded text, upstream reference)
    let rows: &[(&str, bool, &str, &str)] = &[
        (
            "#define N 3\nint a = N;\n",
            true,
            "\nint a = 3 ;",
            "object-like, cpp:1825",
        ),
        (
            "#define ADD(a,b) ((a)+(b))\nx = ADD(1, 2);\n",
            true,
            "\nx = ( ( 1 ) + ( 2 ) ) ;",
            "function-like, cpp:1576",
        ),
        (
            "#define S(x) #x\nconst char *s = S(a b);\n",
            true,
            "\nconst char *s = \"a b\" ;",
            "expandHash, cpp:2236",
        ),
        (
            "#define CAT(a,b) a##b\nint CAT(x,y) = 1;\n",
            true,
            "\nint xy = 1;",
            "expandHashHash, cpp:2264",
        ),
        (
            "#define F(fmt, ...) printf(fmt, __VA_ARGS__)\nF(\"a\", 1, 2);\n",
            true,
            "\nprintf ( \"a\" , 1 , 2 ) ;",
            "variadic, cpp:1661",
        ),
        (
            "#define G(fmt, ...) f(fmt, ##__VA_ARGS__)\nG(x);\n",
            true,
            "\nf ( x ) ;",
            "GNU comma, cpp:2015",
        ),
        (
            "#define F(a, ...) f(a __VA_OPT__(,) __VA_ARGS__)\nF(1);\nF(1, 2);\n",
            true,
            "\nf ( 1 ) ;\nf ( 1 , 2 ) ;",
            "__VA_OPT__, cpp:1990",
        ),
        (
            "#define f(x) f(x+1)\nf(2);\n",
            true,
            "\nf ( 2 + 1 ) ;",
            "self-reference, cpp:2134",
        ),
        ("#define A B\n#define B A\nA;\n", true, "\n\nA ;", "mutual reference"),
        (
            "#define L __LINE__\nint a = L;\n",
            true,
            "\nint a = 2 ;",
            "__LINE__, cpp:1838",
        ),
        (
            "#define X a\nX->b; x<<=1; y&&z;\n",
            true,
            "\na ->b; x<<=1; y&&z;",
            "combineOperators, cpp:1017",
        ),
        (
            "#define F(a) a\nint x = F(\n1);\nint y;\n",
            true,
            "\nint x = 1\n;\nint y;",
            "multi-line call, cpp:1588",
        ),
        (
            "#define A 1 + \\\n 2\nint a = A;\n",
            true,
            "\n\nint a = 1 + 2 ;",
            "line splice, cpp:676",
        ),
        (
            "// caf\u{e9}\n#define X 1\nint x = X;\n",
            true,
            "\n\nint x = 1 ;",
            "non-ASCII inside a comment",
        ),
        // Conditionals.
        (
            "#if 1 + 2 * 3 == 7\nyes\n#else\nno\n#endif\n",
            true,
            "\nyes",
            "constFold, cpp:966",
        ),
        (
            "#define A\n#if defined(A) && !defined B\nyes\n#endif\n",
            true,
            "\n\nyes",
            "defined, cpp:3628",
        ),
        (
            "#if 0\na\n#elif 1\nb\n#else\nc\n#endif\n",
            true,
            "\n\n\nb",
            "#elif, cpp:3718",
        ),
        (
            "#define A 1\n#undef A\n#ifdef A\nx\n#endif\ny\n",
            true,
            "\n\n\n\n\ny",
            "#undef, cpp:3735",
        ),
        (
            "#if 0\n#if 1\nx\n#endif\n#else\ny\n#endif\n",
            true,
            "\n\n\n\n\ny",
            "AlwaysFalse nesting",
        ),
        (
            "#if 'A' == 65\nok\n#endif\n",
            true,
            "\nok",
            "characterLiteralToLL, cpp:2761",
        ),
        (
            "#if 0x10 == 16 && 010 == 8\nok\n#endif\n",
            true,
            "\nok",
            "simplifyNumbers, cpp:2958",
        ),
        (
            "#if 1 ? 0 : 1\nno\n#else\nok\n#endif\n",
            true,
            "\n\n\nok",
            "constFoldQuestionOp, cpp:1363",
        ),
        (
            "#if sizeof(int) == 4\nok\n#endif\n",
            true,
            "\nok",
            "simplifySizeof, cpp:2583",
        ),
        (
            "#if UNDEFINED_NAME\nno\n#endif\nok\n",
            true,
            "\n\n\nok",
            "simplifyName, cpp:2713",
        ),
        (
            "#if __cplusplus >= 201703L\nok\n#endif\n",
            true,
            "\nok",
            "-std=c++17, cpp:3415",
        ),
        (
            "#if __cplusplus\nno\n#endif\n#if __STDC_VERSION__ == 201112L\nok\n#endif\n",
            false,
            "\n\n\n\nok",
            "-std=c11",
        ),
        (
            "#ifdef __STRICT_ANSI__\nok\n#endif\n",
            true,
            "\nok",
            "__STRICT_ANSI__, cpp:3390",
        ),
        // Errors upstream catches: the output is cleared (cpp:3475-3800).
        ("#define A\n#error boom\nint x;\n", true, "", "#error"),
        ("#define A\n#endif\nint x;\n", true, "", "#endif without #if"),
        ("#if FOO(1)\nx\n#endif\n", true, "", "undefined function-like macro"),
        ("#if 1/0\nx\n#endif\n", true, "", "division by zero"),
        ("#define 1x\nint x;\n", true, "", "bad #define"),
        ("#define F(a) a\nF(1, 2);\n", true, "", "wrong number of parameters"),
        (
            "#define X 1\nint \u{e9};\n",
            true,
            "",
            "UNHANDLED_CHAR_ERROR clears the tokens, cpp:671",
        ),
        (
            "#define X 1\nchar c = 'a;\n",
            true,
            "",
            "readUntil without a pair, cpp:1438",
        ),
        (
            "#if 0\n#error not here\n#endif\nok\n",
            true,
            "\n\n\nok",
            "#error in a false branch",
        ),
    ];
    for &(src, cpp, want, why) in rows {
        let p = run(src, cpp, None, &[]);
        assert_eq!(text(&p), want, "{why}: {src:?}");
    }
}

#[test]
fn no_work_returns_none() {
    let opts = Options::default();
    assert!(preprocess_with_map(b"int x;\n#include <a.h>\n", "a.c", &opts).is_none());
    assert!(preprocess_with_map(b"", "a.c", &opts).is_none());
    assert!(preprocess_with_map(b"#if(X)\n#endif\n", "a.c", &opts).is_none());
}

#[test]
fn caller_define_wins_over_export_candidate() {
    let defs = vec!["DUMMY_API=__declspec(dllexport)".to_string()];
    let p = run("#pragma once\nclass DUMMY_API F {};\n", true, None, &defs);
    assert_eq!(text(&p), "\nclass __declspec ( dllexport ) F {};");
    let p = run("#define X\nint v = V;\n", true, None, &["V".to_string()]);
    assert_eq!(text(&p), "\nint v = 1 ;");
}

fn headers(files: &[(&str, &str)]) -> BTreeMap<String, Vec<u8>> {
    files
        .iter()
        .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
        .collect()
}

#[test]
fn include_from_the_header_map() {
    let h = headers(&[("a.h", "int h;\n")]);
    let p = run("#include \"a.h\"\n#define X\nint m;\n", true, Some(&h), &[]);
    assert_eq!(text(&p), "\n#line 1 \"a.h\"\nint h;\n#line 3 \"main.c\"\nint m;");
    assert_eq!(p.original_line_by_expanded_line, vec![0, 1, 0, 1, 0, 3]);
    assert_eq!(p.belongs_to_main_file, vec![false, true, false, false, false, true]);
    assert_eq!(p.expanded_line_count, 5);

    // Macros defined in a header apply to the includer.
    let h = headers(&[("inc/a.h", "#define V 7\n")]);
    let p = run("#include \"inc/a.h\"\n#define Z\nint v = V;\n", true, Some(&h), &[]);
    assert_eq!(text(&p), "\n\nint v = 7 ;");

    // <...> skips the includer's directory and searches the include paths.
    let h = headers(&[("sys/b.h", "#define B 2\n"), ("b.h", "#define B 1\n")]);
    let paths = vec!["sys".to_string()];
    let opts = Options {
        cpp_mode: true,
        headers: Some(&h),
        include_paths: &paths,
        ..Default::default()
    };
    let p = preprocess_with_map(b"#include <b.h>\n#define Z\nint b = B;\n", "main.c", &opts).unwrap();
    assert_eq!(text(&p), "\n\nint b = 2 ;");
    let p = preprocess_with_map(b"#include \"b.h\"\n#define Z\nint b = B;\n", "main.c", &opts).unwrap();
    assert_eq!(text(&p), "\n\nint b = 1 ;");

    // A missing header is skipped (MISSING_HEADER is only a report).
    let p = run("#include \"none.h\"\n#define X 1\nint x = X;\n", true, None, &[]);
    assert_eq!(text(&p), "\n\nint x = 1 ;");

    // #pragma once.
    let h = headers(&[("o.h", "#pragma once\nint o;\n")]);
    let p = run("#include \"o.h\"\n#include \"o.h\"\n#define X\n", true, Some(&h), &[]);
    assert_eq!(text(&p), "\n#line 2 \"o.h\"\nint o;");

    // __has_include.
    let h = headers(&[("a.h", "")]);
    let src = "#if __has_include(\"a.h\")\nyes\n#endif\n#if __has_include(<zz.h>)\nno\n#endif\n";
    assert_eq!(text(&run(src, true, Some(&h), &[])), "\nyes");
}

#[test]
fn source_line_directive_moves_the_map() {
    // `#line 40` renumbers the next line in the tokenizer (lineDirective,
    // cpp:638); a forward jump is written as newlines, never as `#line`.
    let p = run("#define X\nint a;\n#line 40\nint b;\n", true, None, &[]);
    let mut want = String::from("\nint a;");
    want.push_str(&"\n".repeat(38));
    want.push_str("int b;");
    assert_eq!(text(&p), want);
    assert_eq!(p.expanded_line_count, 40);
    assert!((1..=40).all(|l| p.original_line_by_expanded_line[l] == l as u32 && p.belongs_to_main_file[l]));
    // lineDirective ignores a backward jump of more than two lines and
    // applies a short one in place, so both tokens land on line 2.
    let p = run("#define X\nint a;\nint c;\nint d;\n#line 1\nint b;\n", true, None, &[]);
    assert_eq!(text(&p), "\nint a;\nint c;\nint d;\n\nint b;");
    let p = run("#define X\nint a;\n#line 2\nint b;\n", true, None, &[]);
    assert_eq!(text(&p), "\nint a; int b;");
    assert_eq!(p.original_line_by_expanded_line, vec![0, 1, 2]);
}
