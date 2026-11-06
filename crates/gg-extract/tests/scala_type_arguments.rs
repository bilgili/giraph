//! `callee-type-arguments` D2: a Scala `generic_function` call records the
//! callee of its function.
#![cfg(feature = "lang-scala")]

use gg_extract::{QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

#[test]
fn scala_callees_drop_type_arguments() {
    let src = "object R { def run(s: String) = {\n\
               plain()\n\
               foo[Int](3)\n\
               Mem.make[Int]()\n\
               pkg.util.go(s)\n\
               new Foo[Int]()\n} }\n";
    let f = extract("a.scala", src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete);
    let calls: Vec<&str> = f.calls.iter().map(|c| c.callee_name.as_str()).collect();
    assert_eq!(calls, ["plain", "foo", "Mem.make", "pkg.util.go", "Foo"]);
    assert!(
        f.calls.iter().all(|c| c.enclosing_func_qn == "a.R.run"),
        "{:?}",
        f.calls
    );
}
