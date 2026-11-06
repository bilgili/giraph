//! `php-namespaced-calls`: a namespaced function call names its last name
//! (design D1); static calls and the `Route::` facade keep their rule.
#![cfg(feature = "lang-php")]

use gg_extract::{QnCtx, extract};

const QN: QnCtx = QnCtx { project: "" };

#[test]
fn namespaced_calls_name_the_function() {
    let src = "<?php\nfunction run($s, $o) {\n\
               helper($s);\n\
               \\App\\Util\\helper($s);\n\
               App\\Util\\helper($s);\n\
               namespace\\foo();\n\
               \\count($s);\n\
               Mem::make();\n\
               \\App\\Mem::make();\n\
               self::make();\n\
               $o->m();\n\
               Route::get('/');\n}\n";
    let f = extract("a.php", src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete);
    let calls: Vec<(&str, &str)> = f
        .calls
        .iter()
        .map(|c| (c.callee_name.as_str(), c.enclosing_func_qn.as_str()))
        .collect();
    let run = "a.run";
    assert_eq!(
        calls,
        [
            ("helper", run),
            ("helper", run),
            ("helper", run),
            ("foo", run),
            ("count", run),
            ("make", run),
            ("make", run),
            ("make", run),
            ("$o.m", run),
            ("Route::get", run),
        ]
    );
}
