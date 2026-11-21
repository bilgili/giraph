//! `python-proof-coverage` D2 for the JS family: `this.m()` names the class
//! of the nearest function that is not an arrow function, when that function
//! is a method of a class body, or when the call is in a field initializer.
//! A `function` and an object-literal method rebind `this`.

use std::collections::BTreeMap;
use std::sync::Arc;

use gg_extract::{FileFacts, ModuleView, QnCtx, Resolver, extract, linked_rows};

const QN: QnCtx = QnCtx { project: "" };

const SRC: &str = "\
class W {
  grow() { this.bump(); }
  arrow() { const f = () => { this.bump(); }; f(); }
  handler = () => { this.bump(); };
  field = this.bump();
  expr() { const f = function () { this.bump(); }; }
  decl() { function f() { this.bump(); } }
  literal() { const o = { run() { this.bump(); } }; }
  bump() {}
}
";

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

/// The `self_class_qn` of each `this.bump` call of `SRC`, in source order:
/// a method, an arrow function in a method, an arrow field, a field
/// initializer, then a `function` expression, a `function` declaration, and
/// an object-literal method.
fn check_facts(path: &str) {
    let f = facts(path, SRC);
    let got: Vec<Option<&str>> = f
        .calls
        .iter()
        .filter(|c| c.callee_name == "this.bump")
        .map(|c| c.self_class_qn.as_deref())
        .collect();
    let w = Some("a.W");
    assert_eq!(got, [w, w, w, w, None, None, None], "{:?}", f.calls);
}

struct View(BTreeMap<String, Arc<FileFacts>>);

impl ModuleView for View {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.0.get(path).cloned()
    }
    fn manifest(&mut self, _path: &str) -> Option<Arc<[u8]>> {
        None
    }
}

/// The proven target QN of each `this.*` call of `files[0]`.
fn this_targets(lang: &str, files: &[(&str, &str)]) -> Vec<Option<String>> {
    let tree: BTreeMap<String, Arc<FileFacts>> = files
        .iter()
        .map(|(p, s)| (p.to_string(), Arc::new(facts(p, s))))
        .collect();
    let f = tree[files[0].0].clone();
    let resolver: &dyn Resolver = linked_rows()
        .into_iter()
        .find(|s| s.name == lang)
        .and_then(|s| s.resolver)
        .unwrap();
    let res = resolver.resolve(&f, &mut View(tree));
    f.calls
        .iter()
        .zip(res.calls)
        .filter(|(c, _)| c.callee_name.starts_with("this."))
        .map(|(_, r)| r.map(|r| r.key.qn))
        .collect()
}

#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_this_calls() {
    check_facts("a.ts");
    let w = Some("a.W.bump".to_owned());
    assert_eq!(
        this_targets("typescript", &[("a.ts", SRC)]),
        [w.clone(), w.clone(), w.clone(), w, None, None, None]
    );
}

#[cfg(feature = "lang-tsx")]
#[test]
fn tsx_this_calls() {
    check_facts("a.tsx");
    let w = Some("a.W.bump".to_owned());
    assert_eq!(
        this_targets("tsx", &[("a.tsx", SRC)]),
        [w.clone(), w.clone(), w.clone(), w, None, None, None]
    );
}

/// JavaScript uses the TypeScript resolver (`javascript-resolver` D1).
#[cfg(feature = "lang-javascript")]
#[test]
fn javascript_this_calls() {
    check_facts("a.js");
    let w = Some("a.W.bump".to_owned());
    assert_eq!(
        this_targets("javascript", &[("a.js", SRC)]),
        [w.clone(), w.clone(), w.clone(), w, None, None, None]
    );
}

/// W4: a class field that is no method definition is a binding of the
/// class body; an arrow-function field is a method and stays provable.
#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_field_hides_a_base_method() {
    for field in ["m = 1;", "m = makeHandler();", "m: () => void;"] {
        let src = format!(
            "class Base {{\n  m() {{}}\n}}\nclass Shadow extends Base {{\n  {field}\n  run() {{ this.m(); }}\n}}\n"
        );
        assert_eq!(this_targets("typescript", &[("a.ts", &src)]), [None], "{field}");
    }
    let src =
        "class Base {\n  m() {}\n}\nclass K extends Base {\n  h = () => { this.m(); };\n  run() { this.h(); }\n}\n";
    assert_eq!(
        this_targets("typescript", &[("a.ts", src)]),
        [Some("a.Base.m".to_owned()), Some("a.K.h".to_owned())]
    );
}

/// W5: in a static member `this` is the constructor.
#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_static_members_give_no_class() {
    let src = "class W {\n  static s() { this.bump(); }\n  static f = this.bump();\n  static { this.bump(); }\n  static k() {}\n  run() { this.bump(); }\n  bump() {}\n}\n";
    let f = facts("a.ts", src);
    let got: Vec<Option<&str>> = f
        .calls
        .iter()
        .filter(|c| c.callee_name == "this.bump")
        .map(|c| c.self_class_qn.as_deref())
        .collect();
    assert_eq!(got, [None, None, None, Some("a.W")], "{:?}", f.calls);
    assert_eq!(
        this_targets("typescript", &[("a.ts", src)]),
        [None, None, None, Some("a.W.bump".to_owned())]
    );
}

/// M1: a base from an `implements` clause supplies no method at run time.
#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_implemented_interface_is_no_base() {
    let src = "import { OnInit } from \"@angular/core\";\nclass Base {\n  m() {}\n}\nclass C extends Base implements OnInit {\n  run() { this.m(); }\n}\n";
    assert_eq!(
        this_targets("typescript", &[("a.ts", src)]),
        [Some("a.Base.m".to_owned())]
    );
}

#[cfg(feature = "lang-typescript")]
#[test]
fn typescript_this_in_a_proven_base() {
    let files = [
        (
            "a.ts",
            "import { B } from \"./b\";\nclass D extends B {\n  run() { this.m(); this.n(); }\n}\n",
        ),
        ("b.ts", "export class B {\n  m() {}\n}\n"),
    ];
    assert_eq!(this_targets("typescript", &files), [Some("b.B.m".to_owned()), None]);
}
