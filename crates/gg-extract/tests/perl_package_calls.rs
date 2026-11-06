//! `perl-package-calls`: a package call and a qualified method name their
//! last segment (design D1), and so does a code reference (D2).
#![cfg(feature = "lang-perl")]

use gg_extract::{QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

#[test]
fn package_calls_name_the_sub() {
    let src = "sub run {\n\
               plain();\n\
               Util::helper(1);\n\
               Foo::Bar::baz 2;\n\
               Foo::Bar->make();\n\
               $self->SUPER::init(@_);\n\
               $self->SUPER::new(@_);\n\
               $obj->m();\n\
               $o->Pkg::m();\n\
               CORE::say(\"x\");\n\
               apply(\\&Util::cb, @xs);\n\
               apply(\\&cb2, @xs);\n}\n";
    let f = extract("a.pl", src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete);
    let calls: Vec<(&str, &str)> = f
        .calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect();
    let run = "a.run";
    // `SUPER::new` is `new`, a keyword of the generic table, so it records
    // nothing, as `Foo::Bar->new()` does.
    assert_eq!(
        calls,
        [
            ("plain", run),
            ("helper", run),
            ("baz", run),
            ("make", run),
            ("init", run),
            ("m", run),
            ("m", run),
            ("say", run),
            ("apply", run),
            ("apply", run),
        ]
    );
    let usages: Vec<(&str, &str)> = f
        .usages
        .iter()
        .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(usages, [("cb", run), ("cb2", run)]);
}
