//! `callee-type-arguments` D1: a C# callee with type arguments records the
//! callee the same call without them records.
#![cfg(feature = "lang-csharp")]

use gg_extract::{QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

#[test]
fn csharp_callees_drop_type_arguments() {
    let src = "class R { void Go(string s, object obj) {\n\
               Plain();\n\
               Helper<int>(3);\n\
               Enumerable.Empty<string>();\n\
               A.B<int>.C();\n\
               obj.M();\n\
               this.M<int>();\n\
               new Foo<int>();\n} }\n";
    let f = extract("a.cs", src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete);
    let calls: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    // `A.B<int>.C` keeps its text: its last `.`-segment is `C`, which the
    // query layer matches.
    // `this.M<int>` equals `this.M`; a constructor keeps its own rule.
    assert_eq!(
        calls,
        [
            "Plain",
            "Helper",
            "Enumerable.Empty",
            "A.B<int>.C",
            "obj.M",
            "this.M",
            "Foo"
        ]
    );
    assert!(f.calls.iter().all(|c| c.enclosing_func_qn == "a.R.Go"), "{:?}", f.calls);
}
