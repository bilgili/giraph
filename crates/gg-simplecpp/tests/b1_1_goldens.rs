//! Goldens for the 16 cases of parity bug B1-1 (`crates/gg-extract/tests/
//! parity_b1.rs`): the expanded text and line map that upstream's
//! `cbm_preprocess_with_map` hands the second parse. Expected texts are
//! derived by hand from simplecpp.cpp and preprocessor.cpp; no upstream
//! binary was run. Each row also names the gate that fires.

use gg_simplecpp::{EXPORT_MACRO_MAX, Options, export_macro_candidates, preprocess_with_map};

fn pp(name: &str, src: &str, cpp: bool) -> (String, Vec<u32>, Vec<bool>) {
    let opts = Options {
        cpp_mode: cpp,
        ..Default::default()
    };
    let p = preprocess_with_map(src.as_bytes(), name, &opts).expect("second pass runs");
    (
        String::from_utf8(p.source).unwrap(),
        p.original_line_by_expanded_line,
        p.belongs_to_main_file,
    )
}

/// Every expanded line maps to the same original line of the main file.
fn assert_identity_map(src: &str, map: &[u32], main: &[bool]) {
    let n = src.trim_end_matches('\n').split('\n').count();
    assert_eq!(map.len() - 1, n, "line count");
    assert!((1..=n).all(|l| map[l] == l as u32 && main[l]), "{map:?}");
}

#[test]
fn ext_225_macro_hidden_call() {
    let src = "void target(void) {}\n#define INVOKE() target()\nvoid caller(void) { INVOKE(); }\n";
    let (t, m, b) = pp("macro_call.c", src, false);
    assert_eq!(t, "void target(void) {}\n\nvoid caller(void) { target ( ) ; }");
    assert_identity_map(src, &m, &b);
}

#[test]
fn ext_7711_split_brace() {
    let src = "static int a(void) { return 1; }\nstatic int b(void) { return 2; }\nint split_brace_fn(int x) {\n\
               #ifdef _WIN32\n    if (a() && b()) {\n#else\n    if (a() || b()) {\n#endif\n        x += 1;\n    }\n    \
               return x;\n}\nint after_fn(int x) { return x; }\n";
    let (t, m, b) = pp("split.c", src, false);
    assert_eq!(
        t,
        "static int a(void) { return 1; }\nstatic int b(void) { return 2; }\nint split_brace_fn(int x) {\n\n\n\n\
         if (a() || b()) {\n\nx += 1;\n}\nreturn x;\n}\nint after_fn(int x) { return x; }"
    );
    assert_identity_map(src, &m, &b);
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

#[test]
fn ext_7777_signature_gap() {
    let (t, m, b) = pp("SurfaceFlinger.cpp", CPP_PREPROC_SIGNATURE_GAP_SRC, true);
    assert_eq!(
        t,
        "struct Rect {};\nstruct IBinder {};\nstruct IRegionSamplingListener {};\ntypedef int status_t;\n\n\
         class SurfaceFlinger {\npublic:\nstatus_t addRegionSamplingListener(const Rect&, const IBinder&,\n\
         const IRegionSamplingListener&, bool);\nstatus_t addRegionSamplingListener(const Rect&, const IBinder&,\n\
         const IRegionSamplingListener&);\nvoid commit();\nvoid composite();\n};\n\n\n\n\n\n\n\n\
         status_t SurfaceFlinger::addRegionSamplingListener(const Rect& samplingArea,\nconst IBinder& stopLayerHandle,\n\
         const IRegionSamplingListener& listener) {\n\nreturn 0;\n}\n\nvoid SurfaceFlinger::commit() {}\n\n\
         void SurfaceFlinger::composite() {}"
    );
    assert_identity_map(CPP_PREPROC_SIGNATURE_GAP_SRC, &m, &b);
}

const MISNESTED_SRC: &str = "#define DO_MEMBERS(macro) macro(a) macro(b)\n#define long_member(x) unsigned long x;\n\
struct plain {\n\tDO_MEMBERS(long_member)\n};\n\n#define mixed_members \\\n\tint a __aligned(16); \\\n\t\
union {       \\\n\t\tchar c;   \\\n\t\tlong g;   \\\n\t};\n\nstruct mixed_untouched {\n\tmixed_members\n};\n\n\
struct mixed_shuffled {\n\tmixed_members\n} __randomize_layout;\n\nstruct contains_untouched {\n\tint before;\n\t\
struct nested_real {\n\t\tint deep;\n\t} real;\n\tstruct mixed_shuffled inner;\n\tint after;\n};\n\n\
static int helper(int x)\n{\n\treturn x + 1;\n}\n\nstatic int check_layout(struct contains_untouched *c)\n{\n\t\
return helper(c->before) + c->real.deep;\n}\n";

#[test]
fn ext_7983_misnested_members() {
    let (t, m, b) = pp("mixed.c", MISNESTED_SRC, false);
    let lines: Vec<&str> = t.split('\n').collect();
    assert_eq!(lines[3], "unsigned long a ; unsigned long b ;");
    assert_eq!(lines[14], "int a __aligned ( 16 ) ; union { char c ; long g ; } ;");
    assert_eq!(lines[17], "struct mixed_shuffled {");
    assert_eq!(lines[18], lines[14]);
    assert_eq!(lines[19], "} __randomize_layout;");
    assert_eq!(lines[35], "static int check_layout(struct contains_untouched *c)");
    assert_eq!(lines[37], "return helper(c->before) + c->real.deep;");
    // The spliced #define (lines 7-12) leaves six empty lines.
    assert!(lines[6..12].iter().all(|l| l.is_empty()));
    assert_identity_map(MISNESTED_SRC, &m, &b);
}

#[test]
fn ext_8119_false_branch_dropped() {
    let src = "class BaseWrapper : public BaseHolder<TYPE, BASE, DEFAULTVALUE, IS_NULL>\n{\n    \
               class AddressInitHolder\n    {\n        \
               FORCEINLINE AddressInitHolder(BaseWrapper<TYPE,BASE,DEFAULTVALUE,IS_NULL> &holder)\n        {\n            \
               unknown = static_cast<IUnknown*>(m_holder.m_value);\n        }\n\
               #if defined(FEATURE_COMINTEROP) && !defined(STRIKE)\n        FORCEINLINE operator IInspectable **()\n\
               #endif // FEATURE_COMINTEROP\n    {\n    }\n    }\n";
    let (t, m, b) = pp("holder.h", src, true);
    assert_eq!(
        t,
        "class BaseWrapper : public BaseHolder<TYPE, BASE, DEFAULTVALUE, IS_NULL>\n{\nclass AddressInitHolder\n{\n\
         FORCEINLINE AddressInitHolder(BaseWrapper<TYPE,BASE,DEFAULTVALUE,IS_NULL> &holder)\n{\n\
         unknown = static_cast<IUnknown*>(m_holder.m_value);\n}\n\n\n\n{\n}\n}"
    );
    assert_identity_map(src, &m, &b);
}

#[test]
fn ext_8163_8187_8206_8237_unreal_export_macro() {
    // Gate: no directive work, but DUMMY_API is a candidate (#1989).
    let rows = [
        (
            "#pragma once\nUCLASS()\nclass DUMMY_API UFoo : public UObject\n{\n    GENERATED_BODY()\npublic:\n    \
             int32 X = 0;\n};\n",
            "\nUCLASS()\nclass UFoo : public UObject\n{\nGENERATED_BODY()\npublic:\nint32 X = 0;\n};",
        ),
        (
            "#pragma once\nUSTRUCT()\nstruct DUMMY_API FBar\n{\n    int32 Y;\n};\n",
            "\nUSTRUCT()\nstruct FBar\n{\nint32 Y;\n};",
        ),
        (
            "#pragma once\nUENUM()\nenum class DUMMY_API EKind : uint8\n{\n    A,\n    B\n};\n",
            "\nUENUM()\nenum class EKind : uint8\n{\nA,\nB\n};",
        ),
        (
            "#pragma once\nclass DUMMY_API FCalc\n{\npublic:\n    int Add(int a, int b) { return a + b; }\n};\n",
            "\nclass FCalc\n{\npublic:\nint Add(int a, int b) { return a + b; }\n};",
        ),
    ];
    for (src, want) in rows {
        assert_eq!(export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX), ["DUMMY_API"]);
        let (t, m, b) = pp("ue.h", src, true);
        assert_eq!(t, want);
        assert_identity_map(src, &m, &b);
    }
}

#[test]
fn ext_9065_overlong_candidate_skipped() {
    let src = format!(
        "class MOD_API First {{ int v; }};\nclass {}_API Long {{ int w; }};\n",
        "A".repeat(100)
    );
    assert_eq!(export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX), ["MOD_API"]);
    let (t, _, _) = pp("overlong.h", &src, true);
    assert_eq!(
        t,
        format!(
            "class First {{ int v; }};\nclass {}_API Long {{ int w; }};",
            "A".repeat(100)
        )
    );
}

#[test]
fn ext_9084_comments_and_strings_spend_no_budget() {
    let mut src: String = (0..31).map(|n| format!("// see DOC{n:02}_API notes\n")).collect();
    src.push_str("static const char *kRef = \"STRING_DOC_API\";\nclass REALMOD_API Real { int v; };\n");
    assert_eq!(
        export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX),
        ["REALMOD_API"]
    );
    let (t, _, _) = pp("budget.h", &src, true);
    let lines: Vec<&str> = t.split('\n').collect();
    assert_eq!(lines.len(), 33);
    assert!(lines[..31].iter().all(|l| l.is_empty()));
    assert_eq!(lines[31], "static const char *kRef = \"STRING_DOC_API\";");
    assert_eq!(lines[32], "class Real { int v; };");
}

#[test]
fn ext_9108_candidate_cap() {
    let src: String = (0..33)
        .map(|n| format!("class CAP{n:02}_API K{n:02} {{}};\n"))
        .collect();
    let c = export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX);
    assert_eq!(c.len(), 32);
    assert_eq!(c[31], "CAP31_API");
    let (t, _, _) = pp("cap.h", &src, true);
    let lines: Vec<&str> = t.split('\n').collect();
    assert_eq!(lines[0], "class K00 {};");
    assert_eq!(lines[31], "class K31 {};");
    assert_eq!(lines[32], "class CAP32_API K32 {};");
}

#[test]
fn ext_9144_spliced_comments() {
    let mut src: String = (0..31).map(|n| format!("// fake \\\nFAKE{n:02}_API notes\n")).collect();
    src.push_str("// last \\\r\nSPLICEFAKE_API notes\nclass REALMOD_API Real { int v; };\n");
    assert_eq!(
        export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX),
        ["REALMOD_API"]
    );
    let (t, m, _) = pp("spliced.h", &src, true);
    let lines: Vec<&str> = t.split('\n').collect();
    assert_eq!(lines.len(), 65);
    assert!(lines[..64].iter().all(|l| l.is_empty()));
    assert_eq!(lines[64], "class Real { int v; };");
    assert_eq!(m[65], 65);
}

#[test]
fn ext_9172_9184_raw_strings() {
    let src = "const char *s = R\"(foo \" BAR_API)\";\nclass REALMOD_API Real { int v; };\n";
    assert_eq!(
        export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX),
        ["REALMOD_API"]
    );
    // The raw literal is re-escaped onto the prefix token (readfile, cpp:845);
    // its spelling changed length, so `;` is no longer source-adjacent.
    assert_eq!(
        pp("raw.h", src, true).0,
        "const char *s = \"foo \\\" BAR_API\" ;\nclass Real { int v; };"
    );

    let src = "auto log = R\"log(FOO_API \"quote\")log\";\nclass DELIMMOD_API Delim { int v; };\n";
    assert_eq!(
        export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX),
        ["DELIMMOD_API"]
    );
    assert_eq!(
        pp("raw_delim.h", src, true).0,
        "auto log = \"FOO_API \\\"quote\\\"\" ;\nclass Delim { int v; };"
    );
}

#[test]
fn ext_9198_all_suffixes() {
    let src = "class LIB_EXPORT A1 { int v; };\nclass LIB_IMPORT B2 { int v; };\n\
               class LIB_DLLEXPORT C3 { int v; };\nclass LIB_DEPRECATED D4 { int v; };\n";
    assert_eq!(
        export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX),
        ["LIB_EXPORT", "LIB_IMPORT", "LIB_DLLEXPORT", "LIB_DEPRECATED"]
    );
    assert_eq!(
        pp("suffix.h", src, true).0,
        "class A1 { int v; };\nclass B2 { int v; };\nclass C3 { int v; };\nclass D4 { int v; };"
    );
}

/// The `cbm_export_macro_candidates` contract tests (test_extraction.c:9245-9290).
#[test]
fn collector_contract_issue1989() {
    let rows: [(&str, &[&str]); 5] = [
        (
            "const char *s = R\"(foo \" BAR_API)\";\nclass REALMOD_API Real { int v; };\n",
            &["REALMOD_API"],
        ),
        (
            "auto log = R\"log(FOO_API \"q\")log\";\nclass DELIMMOD_API Delim { int v; };\n",
            &["DELIMMOD_API"],
        ),
        (
            "const char *s = R\"\"\"(FOO_API)\"\"\";\nclass QUOTEMOD_API Quoted { int v; };\n",
            &["QUOTEMOD_API"],
        ),
        (
            "const char *s = R\"(never closed BAR_API\nclass REALMOD_API Real { int v; };\n",
            &[],
        ),
        ("X_API AB_API int foo_API; MOD_API MOD_API", &["AB_API", "MOD_API"]),
    ];
    for (src, want) in rows {
        assert_eq!(
            export_macro_candidates(src.as_bytes(), EXPORT_MACRO_MAX),
            want,
            "{src:?}"
        );
    }
    assert!(export_macro_candidates(b"MOD_API", 0).is_empty());
}
