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

/// The targets of every call of `files[0]`, in source order: `None` is no
/// proof.
fn all_targets(files: &[(&str, &str)]) -> Vec<Option<String>> {
    resolve(files).calls.into_iter().map(|(_, t)| t).collect()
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
/// probe is recorded. A JavaScript importer has no `.d.ts` candidate (W4).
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
            "lib.mts",
            "lib.cts",
            "lib.js",
            "lib.jsx",
            "lib.mjs",
            "lib.cjs",
            "lib/index.ts",
            "lib/index.tsx",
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

// ---- review round (W1-W4, S1, P1, minor) ----

const LOGGER_JS: &str = "function log(m) {}\nmodule.exports = { log };\n";

/// W1: an object-literal method gets a QN of the module scope. A name with
/// a definition and an import binding of the module scope proves nothing.
#[cfg(feature = "lang-javascript")]
#[test]
fn definition_and_import_binding_prove_nothing() {
    let wrap = "const { log } = require('./logger');\nmodule.exports = {\n  log(msg) { log('[x] ' + msg); },\n};\n";
    assert_eq!(all_targets(&[("wrap.js", wrap), ("logger.js", LOGGER_JS)]), [None]);
    let wrap2 = "const { log } = require('./logger');\nconst api = { log: (m) => log(m) };\nfunction other() { log('y'); }\nmodule.exports = api;\n";
    assert_eq!(
        all_targets(&[("wrap2.js", wrap2), ("logger.js", LOGGER_JS)]),
        [None, None]
    );
    let wrap3 = "import { log } from './logger';\nexport default { log(msg) { log(msg); } };\n";
    assert_eq!(all_targets(&[("wrap3.js", wrap3), ("logger.js", LOGGER_JS)]), [None]);
}

#[cfg(feature = "lang-typescript")]
#[test]
fn definition_and_import_binding_prove_nothing_in_typescript() {
    let logger = "export function log(m: string) {}\n";
    let req = "const { log } = require('./logger');\nconst api = {\n  log(msg: string) { log('[x] ' + msg); },\n};\nexport default api;\n";
    let es = "import { log } from './logger';\nexport default {\n  log(msg: string) { log('[x] ' + msg); },\n};\n";
    for wrap in [req, es] {
        assert_eq!(
            all_targets(&[("wrap.ts", wrap), ("logger.ts", logger)]),
            [None],
            "{wrap}"
        );
        // The implicit export of `wrap.ts` has the same rule.
        let user = "const w = require('./wrap');\nfunction go() { w.log('a'); }\n";
        assert_eq!(
            all_targets(&[("user.ts", user), ("wrap.ts", wrap), ("logger.ts", logger)]),
            [None],
            "{wrap}"
        );
    }
}

/// W2: a `require` below the top level binds nothing at the module scope;
/// a call of its names stays unproven. Its import fact stays.
#[cfg(feature = "lang-javascript")]
#[test]
fn nested_require_binds_nothing() {
    let a = "function f() {}\nfunction g() { const { f } = require('./b'); f(); }\nfunction h() { const { k } = require('./c'); k(); }\nfunction i() { const { k } = require('./b'); k(); }\nfunction j() { k(); }\nif (x) { const { f } = require('./b'); f(); }\n";
    let b = "function f() {}\nfunction k() {}\nmodule.exports = { f, k };\n";
    let c = "function k() {}\nmodule.exports = { k };\n";
    let files = [("a.js", a), ("b.js", b), ("c.js", c)];
    assert_eq!(all_targets(&files), [None, None, None, None, None]);
    let imports = resolve(&files).imports;
    assert_eq!(imports.iter().filter(|i| i.is_some()).count(), 4, "{imports:?}");
}

#[cfg(feature = "lang-typescript")]
#[test]
fn nested_require_binds_nothing_in_typescript() {
    let a = "function f() {}\nfunction g() { const { f } = require('./b'); f(); }\nfunction h() { const { k } = require('./c'); k(); }\nfunction j() { k(); }\nfunction n1() { const u = require('./c'); u.k(); }\nfunction n2() { const u = require('./b'); u.k(); }\nfunction n3() { u.k(); }\n";
    let b = "export function f() {}\nexport function k() {}\n";
    let c = "export function k() {}\n";
    assert_eq!(
        all_targets(&[("a.ts", a), ("b.ts", b), ("c.ts", c)]),
        [None, None, None, None, None, None]
    );
}

/// W3: a write to the CommonJS exports at any depth makes the file a
/// CommonJS module (no implicit export); the export facts stay top-level.
#[cfg(feature = "lang-javascript")]
#[test]
fn commonjs_mark_at_any_depth() {
    let defs = "function nat() {}\nfunction natJs() {}\nfunction natC() {}\n";
    for m in [
        format!("{defs}if (X) {{ module.exports = {{ nat: natC }}; }} else {{ module.exports = {{ nat: natJs }}; }}\n"),
        format!("{defs}function setup() {{ module.exports = {{}}; }}\n"),
        format!("{defs}function setup() {{ module.exports.other = natC; }}\n"),
        format!("{defs}function setup() {{ module.exports['x'] = natC; }}\n"),
        format!("{defs}function setup() {{ exports.other = natC; }}\n"),
        format!("{defs}Object.assign(module.exports, {{ nat: natC }});\n"),
        format!("{defs}Object.assign(exports, {{ nat: natC }});\n"),
    ] {
        assert_eq!(cjs(&m, "nat"), None, "{m}");
    }
    // A read is no write.
    let m = format!("{defs}console.log(module.exports.nat);\n");
    assert_eq!(cjs(&m, "nat").as_deref(), Some("m.js:m.nat"));
}

/// W3: in a CommonJS module an ES export declaration stays an export.
#[cfg(feature = "lang-javascript")]
#[test]
fn es_declarations_in_a_commonjs_module() {
    let mixed = "export function h() {}\nexport class C {}\nexport const x = () => 1;\nfunction hidden() {}\nmodule.exports.z = h;\n";
    let main = "import { h, C, x, hidden } from './mixed';\nfunction go() { h(); new C(); x(); hidden(); }\n";
    assert_eq!(
        all_targets(&[("main.js", main), ("mixed.js", mixed)]),
        [
            Some("mixed.js:mixed.h".to_owned()),
            Some("mixed.js:mixed.C".to_owned()),
            Some("mixed.js:mixed.x".to_owned()),
            None
        ]
    );
    assert_eq!(cjs(mixed, "z").as_deref(), Some("m.js:m.h"));
}

/// S1: a file of the stem comes before a directory index (TypeScript with
/// `allowJs`); a specifier that resolved to a file keeps it.
#[cfg(all(feature = "lang-typescript", feature = "lang-javascript"))]
#[test]
fn file_before_directory_index() {
    let a = "import { p } from './one';\nimport { q } from './two';\nimport { r } from './three';\n";
    let out = resolve(&[
        ("a.ts", a),
        ("one.js", "export function p() {}\n"),
        ("one/index.ts", "export function p() {}\n"),
        ("two.mts", "export function q() {}\n"),
        ("two/index.ts", "export function q() {}\n"),
        ("three.tsx", "export function r() {}\n"),
        ("three.js", "export function r() {}\n"),
    ]);
    assert_eq!(
        out.imports,
        [
            Some("one.js".to_owned()),
            Some("two.mts".to_owned()),
            Some("three.tsx".to_owned())
        ]
    );
}

/// W4: a JavaScript importer has no `.d.ts` candidate; a TypeScript
/// importer keeps it.
#[cfg(all(feature = "lang-typescript", feature = "lang-javascript"))]
#[test]
fn declaration_file_only_for_typescript_importers() {
    let typed_js = "function s() {}\nmodule.exports = { s };\n";
    let typed_dts = "export declare function s(): void;\n";
    let js = "const { s } = require('./typed');\nfunction go() { s(); }\n";
    let files = [("b.js", js), ("typed.js", typed_js), ("typed.d.ts", typed_dts)];
    assert_eq!(resolve(&files).imports, [Some("typed.js".to_owned())]);
    assert_eq!(all_targets(&files), [Some("typed.js:typed.s".to_owned())]);
    let ts = "import { s } from './typed';\nfunction go() { s(); }\n";
    let files = [("b.ts", ts), ("typed.js", typed_js), ("typed.d.ts", typed_dts)];
    assert_eq!(resolve(&files).imports, [Some("typed.d.ts".to_owned())]);
}

/// P1: a parameter of an enclosing function (arrow functions and methods
/// included) binds its name.
#[test]
fn parameter_calls_are_locally_bound() {
    let src = "function f() {}\nfunction h(f) { f(); }\nconst g = (f) => f();\nconst k = f => { f(); };\nclass C { m({ f }) { f.x(); } }\nfunction l(...f) { f(); }\nfunction n(f = 1) { f(); }\nfunction o() { f(); }\n";
    let mut paths = Vec::new();
    if cfg!(feature = "lang-javascript") {
        paths.push(("a.js", "a"));
    }
    if cfg!(feature = "lang-typescript") {
        paths.push(("a.ts", "a"));
    }
    if cfg!(feature = "lang-tsx") {
        paths.push(("a.tsx", "a"));
    }
    let want: Vec<(String, bool)> = [
        ("f", true),
        ("f", true),
        ("f", true),
        ("f.x", true),
        ("f", true),
        ("f", true),
        ("f", false),
    ]
    .iter()
    .map(|(c, b)| (c.to_string(), *b))
    .collect();
    for (p, module) in paths {
        let flags: Vec<(String, bool)> = facts(p, src)
            .calls
            .iter()
            .map(|c| (c.callee_name.clone(), c.callee_is_locally_bound))
            .collect();
        assert_eq!(flags, want, "{p}");
        let last = all_targets(&[(p, src)]).pop().unwrap();
        assert_eq!(last, Some(format!("{p}:{module}.f")), "{p}");
    }
}

/// P1 activates `callee-name-chains` D5: a parameter passed on as an
/// argument records no usage.
#[cfg(feature = "lang-javascript")]
#[test]
fn parameter_argument_records_no_usage() {
    let f = facts("a.js", "function h(cb) { run(cb); }\nfunction g() { run(cb); }\n");
    let usages: Vec<(&str, &str)> = f
        .usages
        .iter()
        .map(|u| (u.ref_name.as_str(), u.enclosing_func_qn.as_str()))
        .collect();
    assert_eq!(usages, [("cb", "a.g")]);
}

/// A `require` binds only with exactly one string argument.
#[cfg(feature = "lang-javascript")]
#[test]
fn require_takes_one_string_argument() {
    let m = "function a() {}\nmodule.exports = { a };\n";
    for main in [
        "const { a } = require('./m', 'x');\nfunction go() { a(); }\n",
        "const { a } = require(p, './m');\nfunction go() { a(); }\n",
    ] {
        assert_eq!(target(&[("main.js", main), ("m.js", m)], "a"), None, "{main}");
    }
}
