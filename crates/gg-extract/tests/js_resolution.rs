//! `javascript-resolver`: the TypeScript resolver serves the `javascript`
//! row (D1), a destructuring `require` binds its names (D2) and gives no
//! `Variable` node (D3), the CommonJS exports with the reset rule (D4), a
//! call of a module value (D5), and the candidate order (D6).

use std::collections::BTreeMap;
use std::sync::Arc;

use gg_extract::{FileFacts, ModuleView, QnCtx, Resolver, extract, linked_rows};

const QN: QnCtx = QnCtx { project: "" };

fn facts(path: &str, src: &str) -> FileFacts {
    let f = extract(path, src.as_bytes(), &QN).unwrap();
    assert!(!f.parse_incomplete, "{path} parses");
    f
}

/// Records each probe, like the engine view (read-set pattern).
struct View {
    tree: BTreeMap<String, Arc<FileFacts>>,
    probes: Vec<String>,
}

impl ModuleView for View {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.probes.push(path.to_owned());
        self.tree.get(path).cloned()
    }
    fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>> {
        self.probes.push(path.to_owned());
        None
    }
}

struct Out {
    /// `(callee, file:qn of the proven target)` of each call of `files[0]`.
    calls: Vec<(String, Option<String>)>,
    /// The file of the proven Module of each import of `files[0]`.
    imports: Vec<Option<String>>,
    probes: Vec<String>,
}

fn resolve(files: &[(&str, &str)]) -> Out {
    let tree: BTreeMap<String, Arc<FileFacts>> = files
        .iter()
        .map(|(p, s)| (p.to_string(), Arc::new(facts(p, s))))
        .collect();
    let f = tree[files[0].0].clone();
    let row = linked_rows()
        .into_iter()
        .find(|s| s.extensions.iter().any(|e| files[0].0.ends_with(&format!(".{e}"))))
        .unwrap();
    let resolver: &dyn Resolver = row.resolver.expect("the row has a resolver");
    let mut view = View {
        tree,
        probes: Vec::new(),
    };
    let res = resolver.resolve(&f, &mut view);
    Out {
        calls: f
            .calls
            .iter()
            .zip(res.calls)
            .map(|(c, r)| (c.callee_name.clone(), r.map(|r| format!("{}:{}", r.key.file, r.key.qn))))
            .collect(),
        imports: res.imports.into_iter().map(|r| r.map(|r| r.key.file)).collect(),
        probes: view.probes,
    }
}

/// The target of the call `callee` of `files[0]`.
fn target(files: &[(&str, &str)], callee: &str) -> Option<String> {
    let out = resolve(files);
    let mut hits = out.calls.iter().filter(|(c, _)| c == callee);
    let (Some((_, t)), None) = (hits.next(), hits.next()) else {
        panic!("one call {callee}: {:?}", out.calls);
    };
    t.clone()
}

fn variables(path: &str, src: &str) -> Vec<String> {
    facts(path, src)
        .defs
        .iter()
        .filter(|d| d.label == "Variable")
        .map(|d| d.name.clone())
        .collect()
}

const UTIL_JS: &str = "function helper(x) { return x; }\nclass Widget {}\nconst LIMIT = 3;\nmodule.exports = { helper, Widget, LIMIT };\n";

/// Spec "Named require".
#[cfg(feature = "lang-javascript")]
#[test]
fn named_require() {
    let main = "const { Widget, helper, LIMIT } = require(\"./util\");\nfunction run() { return helper(2); }\n";
    let files = [("js/main.js", main), ("js/util.js", UTIL_JS)];
    assert_eq!(target(&files, "helper").as_deref(), Some("js/util.js:js.util.helper"));
    assert_eq!(resolve(&files).imports, [Some("js/util.js".to_owned())]);
    assert!(variables("js/main.js", main).is_empty(), "D3");
}

#[cfg(feature = "lang-javascript")]
#[test]
fn renamed_require() {
    let main = "const { helper: h } = require('./util');\nfunction run() { h(2); helper(1); }\n";
    let files = [("main.js", main), ("util.js", UTIL_JS)];
    assert_eq!(target(&files, "h").as_deref(), Some("util.js:util.helper"));
    assert_eq!(target(&files, "helper"), None);
}

/// Spec "Namespace require".
#[cfg(feature = "lang-javascript")]
#[test]
fn namespace_require() {
    let main = "const u = require('./util');\nfunction run() { u.helper(3); }\n";
    let files = [("main.js", main), ("util.js", UTIL_JS)];
    assert_eq!(target(&files, "u.helper").as_deref(), Some("util.js:util.helper"));
    assert!(variables("main.js", main).is_empty());
}

/// D2: a rest element and a nested pattern bind nothing; D3 still drops
/// the whole declarator.
#[cfg(feature = "lang-javascript")]
#[test]
fn rest_and_nested_patterns_bind_nothing() {
    let main = "const { helper, ...rest } = require('./util');\nconst { Widget: { x } } = require('./util');\nfunction run() { rest(); x(); helper(); }\n";
    let files = [("main.js", main), ("util.js", UTIL_JS)];
    assert_eq!(target(&files, "rest"), None);
    assert_eq!(target(&files, "x"), None);
    assert_eq!(target(&files, "helper").as_deref(), Some("util.js:util.helper"));
    assert!(variables("main.js", main).is_empty());
}

/// Spec "Whole-module require" (D5).
#[cfg(feature = "lang-javascript")]
#[test]
fn whole_module_require() {
    let m = "function run() {}\nfunction other() {}\nmodule.exports = run;\n";
    let main = "const f = require('./m');\nfunction go() { f(); f.other(); }\n";
    let files = [("main.js", main), ("m.js", m)];
    assert_eq!(target(&files, "f").as_deref(), Some("m.js:m.run"));
    // A member step on a definition finds only nested definitions.
    assert_eq!(target(&files, "f.other"), None);
}

/// D5: an ES namespace object is not callable.
#[cfg(feature = "lang-javascript")]
#[test]
fn es_namespace_is_not_callable() {
    let m = "export default function run() {}\nexport function f() {}\n";
    let main = "const f = require('./m');\nimport * as ns from './m';\nfunction go() { f(); ns(); ns.f(); }\n";
    let files = [("main.js", main), ("m.js", m)];
    assert_eq!(target(&files, "f"), None);
    assert_eq!(target(&files, "ns"), None);
    assert_eq!(target(&files, "ns.f").as_deref(), Some("m.js:m.f"));
}

#[cfg(feature = "lang-javascript")]
#[test]
fn es_import_between_javascript_files() {
    let util = "export function helper() {}\n";
    let main = "import { helper } from './util.js';\nimport def from './util';\nfunction run() { helper(); def(); }\n";
    let files = [("main.js", main), ("util.js", util)];
    assert_eq!(target(&files, "helper").as_deref(), Some("util.js:util.helper"));
    assert_eq!(target(&files, "def"), None);
    assert_eq!(
        resolve(&files).imports,
        [Some("util.js".to_owned()), Some("util.js".to_owned())]
    );
}

/// The target of `name` through `const { name } = require('./m')`.
fn cjs(m: &str, name: &str) -> Option<String> {
    let main = format!("const {{ {name} }} = require('./m');\nfunction go() {{ {name}(); }}\n");
    target(&[("main.js", &main), ("m.js", m)], name)
}

/// Each row of the table of D4.
#[cfg(feature = "lang-javascript")]
#[test]
fn commonjs_export_statements() {
    let defs = "function a() {}\nfunction b() {}\nfunction c() {}\nfunction x() {}\n";
    // `module.exports = { a, b: c }`.
    let m = format!("{defs}module.exports = {{ a, b: c }};\n");
    assert_eq!(cjs(&m, "a").as_deref(), Some("m.js:m.a"));
    assert_eq!(cjs(&m, "b").as_deref(), Some("m.js:m.c"));
    assert_eq!(cjs(&m, "c"), None, "c is no export name");
    // `module.exports.a = x`.
    let m = format!("{defs}module.exports.a = x;\n");
    assert_eq!(cjs(&m, "a").as_deref(), Some("m.js:m.x"));
    assert_eq!(cjs(&m, "b"), None, "a CommonJS module has no implicit export");
    // `exports.a = x` with no replacement.
    let m = format!("{defs}exports.a = x;\n");
    assert_eq!(cjs(&m, "a").as_deref(), Some("m.js:m.x"));
    // `module.exports.a = function () {}`: no fact.
    let m = format!("{defs}module.exports.a = function () {{}};\n");
    assert_eq!(cjs(&m, "a"), None);
    // `module.exports.b = x` after a replacement counts.
    let m = format!("{defs}module.exports = a;\nmodule.exports.b = x;\n");
    assert_eq!(cjs(&m, "b").as_deref(), Some("m.js:m.x"));
}

/// Spec "Exports alias after a replacement".
#[cfg(feature = "lang-javascript")]
#[test]
fn exports_alias_after_a_replacement() {
    for m in [
        "function a() {}\nfunction b() {}\nexports.b = b;\nmodule.exports = { a };\n",
        "function a() {}\nfunction b() {}\nmodule.exports = { a };\nexports.b = b;\n",
    ] {
        assert_eq!(cjs(m, "b"), None, "{m}");
        assert_eq!(cjs(m, "a").as_deref(), Some("m.js:m.a"), "{m}");
    }
}

/// D4: a second `module.exports =` removes the exports of the first.
#[cfg(feature = "lang-javascript")]
#[test]
fn two_replacements() {
    let m = "function a() {}\nfunction b() {}\nfunction run() {}\nmodule.exports = { a };\nmodule.exports.c = a;\nmodule.exports = { b };\n";
    assert_eq!(cjs(m, "a"), None);
    assert_eq!(cjs(m, "c"), None);
    assert_eq!(cjs(m, "b").as_deref(), Some("m.js:m.b"));
    let m = "function a() {}\nfunction run() {}\nmodule.exports = run;\nmodule.exports = { a };\n";
    let main = "const f = require('./m');\nfunction go() { f(); }\n";
    assert_eq!(target(&[("main.js", main), ("m.js", m)], "f"), None);
}

/// D4: CommonJS and ES facts of one file are both kept.
#[cfg(feature = "lang-javascript")]
#[test]
fn commonjs_and_es_exports_together() {
    let m = "function a() {}\nfunction b() {}\nexport { b };\nmodule.exports.a = a;\n";
    assert_eq!(cjs(m, "a").as_deref(), Some("m.js:m.a"));
    assert_eq!(cjs(m, "b").as_deref(), Some("m.js:m.b"));
}

/// D7 after `python-proof-coverage`: `this.bump()` in a JavaScript method.
#[cfg(feature = "lang-javascript")]
#[test]
fn this_call_in_a_javascript_class() {
    let src = "class W {\n  grow() { this.bump(); }\n  bump() {}\n}\n";
    assert_eq!(target(&[("a.js", src)], "this.bump").as_deref(), Some("a.js:a.W.bump"));
}

/// Spec "Named require in a TypeScript file".
#[cfg(feature = "lang-typescript")]
#[test]
fn named_require_in_typescript() {
    let main = "const { helper } = require('./util');\nfunction run() { helper(2); }\n";
    let util = "export function helper(x: number) { return x; }\n";
    let files = [("main.ts", main), ("util.ts", util)];
    assert_eq!(target(&files, "helper").as_deref(), Some("util.ts:util.helper"));
    assert!(variables("main.ts", main).is_empty(), "D3");
}

#[cfg(feature = "lang-tsx")]
#[test]
fn named_require_in_tsx() {
    let main = "const { helper } = require('./util');\nfunction run() { helper(2); }\n";
    let files = [("main.tsx", main), ("util.js", UTIL_JS)];
    assert_eq!(target(&files, "helper").as_deref(), Some("util.js:util.helper"));
    assert!(variables("main.tsx", main).is_empty(), "D3");
}

/// Spec "TypeScript imports JavaScript".
#[cfg(all(feature = "lang-typescript", feature = "lang-javascript"))]
#[test]
fn typescript_imports_javascript() {
    let a = "import { helper } from './util';\nfunction run() { helper(1); }\n";
    let files = [("a.ts", a), ("util.js", UTIL_JS)];
    assert_eq!(target(&files, "helper").as_deref(), Some("util.js:util.helper"));
}

/// Spec "TypeScript candidate wins" and "JavaScript extension in a
/// TypeScript import" (D6).
#[cfg(all(feature = "lang-typescript", feature = "lang-javascript"))]
#[test]
fn typescript_candidate_wins() {
    let util_ts = "export function helper() {}\n";
    for spec in ["./util", "./util.js"] {
        let a = format!("import {{ helper }} from '{spec}';\nfunction run() {{ helper(); }}\n");
        let files = [("a.ts", a.as_str()), ("util.ts", util_ts), ("util.js", UTIL_JS)];
        let out = resolve(&files);
        assert_eq!(out.imports, [Some("util.ts".to_owned())], "{spec}");
        assert_eq!(
            target(&files, "helper").as_deref(),
            Some("util.ts:util.helper"),
            "{spec}"
        );
    }
}

/// D6: the JavaScript candidates come after the TypeScript ones, and each
/// probe is recorded.
#[cfg(feature = "lang-javascript")]
#[test]
fn candidate_probes_in_order() {
    let main = "const u = require('./lib');\n";
    let out = resolve(&[("main.js", main), ("lib/index.js", "exports.a = a;\n")]);
    assert_eq!(out.imports, [Some("lib/index.js".to_owned())]);
    // The first probe of the hit ends the candidate list; the driver then
    // reads the facts of the hit again.
    let probes: Vec<&str> = out
        .probes
        .iter()
        .map(String::as_str)
        .filter(|p| p.starts_with("lib"))
        .collect();
    let end = probes.iter().position(|p| *p == "lib/index.js").unwrap() + 1;
    assert_eq!(
        probes[..end],
        [
            "lib.ts",
            "lib.tsx",
            "lib.d.ts",
            "lib.mts",
            "lib.cts",
            "lib.js",
            "lib.jsx",
            "lib.mjs",
            "lib.cjs",
            "lib/index.ts",
            "lib/index.tsx",
            "lib/index.d.ts",
            "lib/index.js",
        ]
    );
}

/// D3 changes the output of the rows that share the hooks or embed a
/// JavaScript or TypeScript script: none of them keeps a `Variable` node for
/// a `require` binding. A plain destructuring keeps its nodes.
#[test]
fn require_bindings_give_no_variable_in_each_row() {
    let script = "const { a, b: c } = require('./x');\nconst y = require('./y');\nconst { p } = src;\n";
    let mut cases: Vec<(&str, String)> = Vec::new();
    if cfg!(feature = "lang-javascript") {
        cases.push(("a.js", script.to_owned()));
    }
    if cfg!(feature = "lang-typescript") {
        cases.push(("a.ts", script.to_owned()));
    }
    if cfg!(feature = "lang-tsx") {
        cases.push(("a.tsx", script.to_owned()));
    }
    if cfg!(feature = "lang-arkts") {
        cases.push(("a.ets", script.to_owned()));
    }
    if cfg!(feature = "lang-html") {
        cases.push((
            "a.html",
            format!("<html><body><script>\n{script}</script></body></html>\n"),
        ));
    }
    if cfg!(feature = "lang-vue") {
        cases.push((
            "a.vue",
            format!("<template><div/></template>\n<script>\n{script}</script>\n"),
        ));
    }
    if cfg!(feature = "lang-svelte") {
        cases.push(("a.svelte", format!("<script>\n{script}</script>\n<p>x</p>\n")));
    }
    if cfg!(feature = "lang-astro") {
        cases.push(("a.astro", format!("---\n{script}---\n<p>x</p>\n")));
    }
    assert!(!cases.is_empty());
    for (path, src) in cases {
        assert_eq!(variables(path, &src), ["p"], "{path}");
    }
}
