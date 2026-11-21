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

/// W1, after the re-review (m2): an object-literal method gets a QN of the
/// module scope but no declaration, and a method binds no name of its own.
/// So `log` in it is the import: no self-edge, a proof to the logger.
#[cfg(feature = "lang-javascript")]
#[test]
fn definition_and_import_binding_prove_nothing() {
    let log = || Some("logger.js:logger.log".to_owned());
    let wrap = "const { log } = require('./logger');\nmodule.exports = {\n  log(msg) { log('[x] ' + msg); },\n};\n";
    assert_eq!(all_targets(&[("wrap.js", wrap), ("logger.js", LOGGER_JS)]), [log()]);
    let wrap2 = "const { log } = require('./logger');\nconst api = { log: (m) => log(m) };\nfunction other() { log('y'); }\nmodule.exports = api;\n";
    assert_eq!(
        all_targets(&[("wrap2.js", wrap2), ("logger.js", LOGGER_JS)]),
        [log(), log()]
    );
    let wrap3 = "import { log } from './logger';\nexport default { log(msg) { log(msg); } };\n";
    assert_eq!(all_targets(&[("wrap3.js", wrap3), ("logger.js", LOGGER_JS)]), [log()]);
    // W1 itself: a declaration that owns a definition and an import of one
    // name prove nothing.
    let clash = "import { log } from './logger';\nfunction log(m) {}\nfunction go() { log(1); }\n";
    assert_eq!(all_targets(&[("clash.js", clash), ("logger.js", LOGGER_JS)]), [None]);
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
            [Some("logger.ts:logger.log".to_owned())],
            "{wrap}"
        );
        // The method is no implicit export of `wrap.ts`.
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

// ---- branch review: a definition binds a module name only by a declaration (D8) ----

/// D8: an object-literal method gets the QN of a top-level name, but no
/// top-level statement declares it. A global of the same name stays
/// unproven, in the function and at the top level.
#[test]
fn object_method_is_no_module_binding() {
    let mut cases = Vec::new();
    if cfg!(feature = "lang-javascript") {
        cases.push((
            "a.js",
            "const handlers = { fetch(u) { return u; } };\nfunction go() { return fetch('x'); }\nfetch('y');\n",
        ));
    }
    if cfg!(feature = "lang-typescript") {
        cases.push((
            "a.ts",
            "const handlers = { fetch(u: string) { return u; } };\nfunction go() { return fetch('x'); }\nfetch('y');\n",
        ));
    }
    if cfg!(feature = "lang-tsx") {
        cases.push((
            "a.tsx",
            "const handlers = { fetch: (u: string) => u };\nfunction go() { return fetch('x'); }\nfetch('y');\n",
        ));
    }
    for (p, src) in cases {
        assert_eq!(all_targets(&[(p, src)]), [None, None], "{p}");
    }
}

/// D8: the implicit export of a file follows the same rule.
#[cfg(feature = "lang-typescript")]
#[test]
fn object_method_is_no_implicit_export() {
    let a = "export const handlers = { fetch(u: string) { return u; } };\n";
    let main =
        "import { fetch } from './a';\nimport * as ns from './a';\nfunction go() { fetch('x'); ns.fetch('y'); }\n";
    assert_eq!(all_targets(&[("main.ts", main), ("a.ts", a)]), [None, None]);
}

/// D8: a function nested in another function is no binding of the module
/// scope: `helper` of `a` is not in scope in `b`. D9: the body of `a`
/// declares it, so the call in `a` keeps its proof.
#[test]
fn nested_function_is_no_module_binding() {
    let src = "function a() { function helper() {} helper(); }\nfunction b() { helper(); }\nconst c = () => { const inner = () => 1; return inner(); };\n";
    let mut paths = Vec::new();
    if cfg!(feature = "lang-javascript") {
        paths.push(("n.js", "n"));
    }
    if cfg!(feature = "lang-typescript") {
        paths.push(("n.ts", "n"));
    }
    for (p, m) in paths {
        assert_eq!(
            all_targets(&[(p, src)]),
            [Some(format!("{p}:{m}.helper")), None, Some(format!("{p}:{m}.inner"))],
            "{p}"
        );
    }
}

/// D9: a block binds the names its statements declare, innermost first. A
/// declaration with a definition proves it (a sibling, a recursion, an
/// outer function body, a class, a JSX tag); any other declaration hides
/// the module name and proves nothing; a block declaration is not seen
/// outside its block; a parameter of an inner function hides an outer
/// declaration.
#[test]
fn block_declarations_bind_in_their_block() {
    let src = "function f() {}\nfunction g() {}\nfunction outer() {\n  const f = make();\n  const draw = () => { sib(); f(); g(); };\n  const sib = () => draw();\n  function rec() { rec(); }\n  class K {}\n  new K();\n  if (x) { const g = make(); g(); }\n  g();\n  const h = (draw) => draw();\n  const { p, q: [r] } = o;\n  p(); r();\n}\n";
    let mut paths = Vec::new();
    if cfg!(feature = "lang-javascript") {
        paths.push(("b.js", "b"));
    }
    if cfg!(feature = "lang-typescript") {
        paths.push(("b.ts", "b"));
    }
    if cfg!(feature = "lang-tsx") {
        paths.push(("b.tsx", "b"));
    }
    for (p, m) in paths {
        let t = |n: &str| Some(format!("{p}:{m}.{n}"));
        let calls: Vec<(String, Option<String>)> = resolve(&[(p, src)]).calls;
        let got: Vec<Option<String>> = calls.into_iter().filter(|(c, _)| c != "make").map(|(_, t)| t).collect();
        assert_eq!(
            got,
            [
                t("sib"),
                None,
                t("g"),
                t("draw"),
                t("rec"),
                t("K"),
                None,
                t("g"),
                None,
                None,
                None
            ],
            "{p}"
        );
    }
}

/// D9: a nested JSX component. The row gives a function nested in a class
/// method no definition, so its call fails closed.
#[cfg(feature = "lang-tsx")]
#[test]
fn block_declarations_in_methods_and_components() {
    let src = "class C { h() {} k = () => 0; m() { function h() {} h(); const k = () => 1; k(); } }\nfunction App() {\n  const Row = () => <div />;\n  function Cell() { return null; }\n  return <Row><Cell /></Row>;\n}\nfunction Other() { return <Row />; }\n";
    let calls = resolve(&[("c.tsx", src)]).calls;
    let got: Vec<(&str, Option<&str>)> = calls.iter().map(|(c, t)| (c.as_str(), t.as_deref())).collect();
    assert_eq!(
        got,
        [
            ("h", None),
            ("k", None),
            ("Row", Some("c.tsx:c.Row")),
            ("Cell", Some("c.tsx:c.Cell")),
            ("Row", None)
        ]
    );
}

/// D8: an object-literal method that calls its own name gives no self-edge.
#[cfg(feature = "lang-javascript")]
#[test]
fn object_method_calling_its_name_gives_no_self_edge() {
    let src = "const api = { load(x) { return load(x); } };\nmodule.exports = api;\n";
    assert_eq!(all_targets(&[("n.js", src)]), [None]);
    let src = "export default { load(x) { return load(x); } };\n";
    assert_eq!(all_targets(&[("e.js", src)]), [None]);
}

/// D8 positive controls: each top-level declaration form keeps its proof.
#[test]
fn top_level_declarations_stay_proven() {
    let src = "function f() {}\nconst g = () => {};\nclass C {}\nexport function h() {}\nexport const e = () => {};\nexport default function d() {}\nexport class K {}\nconst { x } = obj;\nfunction go() { f(); g(); new C(); h(); e(); d(); new K(); x(); }\n";
    let mut paths = Vec::new();
    if cfg!(feature = "lang-javascript") {
        paths.push(("t.js", "t"));
    }
    if cfg!(feature = "lang-typescript") {
        paths.push(("t.ts", "t"));
    }
    if cfg!(feature = "lang-tsx") {
        paths.push(("t.tsx", "t"));
    }
    for (p, m) in paths {
        let want: Vec<Option<String>> = ["f", "g", "C", "h", "e", "d", "K"]
            .iter()
            .map(|n| Some(format!("{p}:{m}.{n}")))
            .chain([None])
            .collect();
        assert_eq!(all_targets(&[(p, src)]), want, "{p}");
    }
}

/// D8: the declaration facts of each row that runs the shared import hook,
/// the hosts of an embedded script included.
#[test]
fn declaration_facts_in_each_row() {
    let js = "function f() {}\nfunction* gen() {}\nclass C {}\nconst g = () => {}, { a, b: [c, ...r] } = o;\nlet l;\nvar v = 1;\nexport function h() {}\nexport default function d() {}\nexport const e = 1;\nconst handlers = { fetch() {} };\nfunction outer() { function inner() {} }\n";
    // `+`: the declaring node owns its definition (re-review M1).
    let want_js = [
        "f+", "gen+", "C+", "g+", "a", "c", "r", "l", "v", "h+", "d+", "e", "handlers", "outer+",
    ];
    let ts = format!(
        "{js}enum E {{}}\ninterface I {{}}\ntype T = 1;\nnamespace N {{ export function nf() {{}} }}\ndeclare function amb(): void;\nexport abstract class A {{}}\n"
    );
    let mut want_ts = want_js.to_vec();
    want_ts.extend(["E+", "I+", "T+", "N", "amb+", "A+"]);
    let mut cases: Vec<(&str, String, &[&str])> = Vec::new();
    if cfg!(feature = "lang-javascript") {
        cases.push(("a.js", js.to_owned(), &want_js));
    }
    if cfg!(feature = "lang-typescript") {
        cases.push(("a.ts", ts.clone(), &want_ts));
    }
    if cfg!(feature = "lang-tsx") {
        cases.push(("a.tsx", ts.clone(), &want_ts));
    }
    if cfg!(feature = "lang-html") {
        cases.push((
            "a.html",
            format!("<html><body><script>\n{js}</script></body></html>\n"),
            &want_js,
        ));
    }
    if cfg!(feature = "lang-vue") {
        cases.push((
            "a.vue",
            format!("<template><div/></template>\n<script lang=\"ts\">\n{ts}</script>\n"),
            &want_ts,
        ));
    }
    if cfg!(feature = "lang-svelte") {
        cases.push(("a.svelte", format!("<script>\n{js}</script>\n<p>x</p>\n"), &want_js));
    }
    if cfg!(feature = "lang-astro") {
        cases.push(("a.astro", format!("---\n{ts}---\n<p>x</p>\n"), &want_ts));
    }
    assert!(!cases.is_empty());
    for (path, src, want) in cases {
        let decls: Vec<String> = facts(path, &src)
            .es_namespace
            .into_iter()
            .filter_map(|n| match n {
                gg_extract::EsNsFact::Decl { name, own } => Some(if own { format!("{name}+") } else { name }),
                _ => None,
            })
            .collect();
        assert_eq!(decls, want, "{path}");
    }
}

/// D8 positive controls across files: an export declaration, a default
/// export declaration, an ambient declaration, and a function overload set
/// through an import.
#[cfg(feature = "lang-typescript")]
#[test]
fn exported_declarations_stay_proven() {
    let m = "export function h() {}\nexport default function d() {}\nexport function o(a: string): void;\nexport function o(a: number): void;\nexport function o(a: any) {}\ndeclare function amb(): void;\nexport { amb };\n";
    let main = "import d, { h, o, amb } from './m';\nfunction go() { h(); d(); o(1); amb(); }\n";
    assert_eq!(
        all_targets(&[("main.ts", main), ("m.ts", m)]),
        [
            Some("m.ts:m.h".to_owned()),
            Some("m.ts:m.d".to_owned()),
            Some("m.ts:m.o".to_owned()),
            Some("m.ts:m.amb".to_owned())
        ]
    );
}

/// D8 positive control: a function of a TypeScript namespace keeps its
/// proof inside the namespace (the enclosing scope, not the module scope).
/// The row gives `module M` no scope (a known limit), so `k` gets the QN of
/// a top-level name; the body of `M` declares it, so the call proves that
/// node (D9).
#[cfg(feature = "lang-typescript")]
#[test]
fn namespace_function_stays_proven() {
    let src = "namespace N {\n  function f() {}\n  export function g() { f(); function inner() {} inner(); }\n}\nmodule M { export function k() {} function j() { k(); } }\n";
    assert_eq!(
        all_targets(&[("n.ts", src)]),
        [
            Some("n.ts:n.N.f".to_owned()),
            Some("n.ts:n.N.inner".to_owned()),
            Some("n.ts:n.k".to_owned())
        ]
    );
}

// ---- re-review: the definitions pass owns "this node has a definition" ----

/// M1: a declaration proves only its own definition. A top-level statement
/// that declares the name but gives no definition (a function expression,
/// a `declare const`, a destructuring, `let`) hides the name; an
/// object-literal method of that name is no target.
#[test]
fn declaration_without_its_own_definition_proves_nothing() {
    let mut cases: Vec<(&str, &str)> = Vec::new();
    if cfg!(feature = "lang-javascript") {
        cases.extend([
            (
                "a.js",
                "const h = function () {};\nconst o = { h(a) {} };\nfunction go() { h(); }\n",
            ),
            (
                "a.js",
                "const { h } = obj;\nconst o = { h(u) {} };\nfunction go() { h(); }\n",
            ),
            ("a.js", "let h;\nconst o = { h(u) {} };\nfunction go() { h(); }\n"),
            (
                "a.js",
                "var [h] = arr;\nconst o = { h(u) {} };\nfunction go() { h(); }\n",
            ),
            (
                "a.js",
                "const h = make();\nconst o = { h() {} };\nfunction go() { h(); }\n",
            ),
            (
                "a.js",
                "const { h } = obj;\nfunction f() { function h() {} }\nfunction go() { h(); }\n",
            ),
        ]);
    }
    if cfg!(feature = "lang-typescript") {
        cases.extend([
            (
                "a.ts",
                "declare const h: any;\nconst o = { h(u: string) {} };\nfunction go() { h(); }\n",
            ),
            (
                "a.ts",
                "type h = number;\nconst o = { h() {} };\nfunction go() { h(); }\n",
            ),
        ]);
    }
    for (p, src) in cases {
        let calls = resolve(&[(p, src)]).calls;
        let go: Vec<&Option<String>> = calls.iter().filter(|(c, _)| c == "h").map(|(_, t)| t).collect();
        assert_eq!(go, [&None], "{src}");
    }
}

/// M1 for the implicit export: `export const h = function () {}` exports
/// no definition, so an object-literal method `h` is no export.
#[cfg(feature = "lang-javascript")]
#[test]
fn implicit_export_needs_its_own_definition() {
    let main = "import { h } from './a';\nfunction go() { h(); }\n";
    for a in [
        "export const h = function () {};\nconst o = { h(a) {} };\n",
        "export let h;\nfunction f() { function h() {} }\n",
        "export const { h } = obj;\nconst o = { h(u) {} };\n",
    ] {
        assert_eq!(target(&[("m.js", main), ("a.js", a)], "h"), None, "{a}");
    }
}

/// m2: a nested definition with no declaration at the top level does not
/// hide an import of the same name outside its scope.
#[cfg(feature = "lang-javascript")]
#[test]
fn nested_definition_does_not_hide_an_import() {
    let a = "import { h } from './d';\nfunction f() { function h() {} }\nfunction g() { h(); }\n";
    let files = [("a.js", a), ("d.js", "export function h() {}\n")];
    assert_eq!(target(&files, "h").as_deref(), Some("d.js:d.h"));
}

/// M2: a block in a class body has no definition, also in an anonymous
/// class expression and in a class merged with a namespace; a definition
/// on the same line is no target.
#[test]
fn class_body_blocks_never_carry_a_definition() {
    let mut cases: Vec<(&str, &str)> = Vec::new();
    if cfg!(feature = "lang-javascript") {
        cases.extend([
            (
                "a.js",
                "const X = class { m(){ function h(){} h(); } }; const o = {h(){}};\n",
            ),
            (
                "a.js",
                "foo(class { m(){ const h = () => 1; h(); } }); const o = {h: () => 2};\n",
            ),
            (
                "a.js",
                "const o = { k: class { m(){ function h(){} h(); } }, h(){} };\n",
            ),
            (
                "a.js",
                "class A { o = { m(){ function h(){} h(); } }; }\nfunction h(){}\n",
            ),
        ]);
    }
    if cfg!(feature = "lang-typescript") {
        cases.push((
            "a.ts",
            "class C { m(){ function h(){} h(); } } namespace C { export function h(){} }\n",
        ));
    }
    for (p, src) in cases {
        let calls = resolve(&[(p, src)]).calls;
        let hs: Vec<&Option<String>> = calls.iter().filter(|(c, _)| c == "h").map(|(_, t)| t).collect();
        assert_eq!(hs, [&None], "{src}");
    }
}

/// m1: an exported declaration of a namespace body binds in that body.
#[cfg(feature = "lang-typescript")]
#[test]
fn namespace_export_binds_in_the_namespace() {
    for src in [
        "function h(a: number){}\nnamespace N { export function h(){} h(); }\n",
        "function h(a: number){}\nnamespace N { export const h = () => 1; h(); }\n",
    ] {
        assert_eq!(target(&[("a.ts", src)], "h").as_deref(), Some("a.ts:a.N.h"), "{src}");
    }
}

/// m1: a `catch` parameter, a `for` loop variable, and the own name of a
/// function or class expression bind in their scope.
#[cfg(feature = "lang-javascript")]
#[test]
fn catch_loop_and_expression_names_bind() {
    for src in [
        "function fetch(u){}\nfunction f(){ try {} catch (fetch) { fetch(); } }\n",
        "function fetch(u){}\nfunction f(xs){ for (const fetch of xs) fetch(); }\n",
        "function fetch(u){}\nfunction f(xs){ for (const fetch of xs) { fetch(); } }\n",
        "function fetch(u){}\nfunction f(xs){ for (let fetch in xs) fetch(); }\n",
        "function fetch(u){}\nfunction f(){ for (let fetch = 0; ; ) fetch(); }\n",
        "function fetch(u){}\nconst x = function fetch(a, b){ fetch(); };\n",
        "function fetch(u){}\nconst x = class fetch { m(){ fetch(); } };\n",
    ] {
        assert_eq!(target(&[("a.js", src)], "fetch"), None, "{src}");
    }
    // The own name of a function expression proves its own definition.
    let src = "const x = function h(){ h(); };\n";
    assert_eq!(target(&[("a.js", src)], "h").as_deref(), Some("a.js:a.h"));
}

/// M3: the block bindings of a one-line bundle cost a fixed time per
/// definition. ponytail: a ratio of two sizes, not a wall-clock bound
/// (calibrated in debug: the quadratic walk of `e338f91` gave 8.4x for 4x
/// the size, so about 30x for 8x; the linear one gives about 8x).
#[cfg(feature = "lang-javascript")]
#[test]
fn one_line_bundle_extracts_in_linear_time() {
    let bundle = |n: usize| {
        let parts: String = (0..n)
            .map(|i| {
                format!(
                    "function f{i}(a){{var o={{m{i}_0(){{return 0}},m{i}_1(){{return 1}}}};if(a){{let t=a+1;g{}(t)}}f{}(a);fetch(a);return o}}",
                    i % 97,
                    (i * 7 + 1) % n
                )
            })
            .collect();
        format!("(function(){{{parts}}})();\n")
    };
    let time = |n: usize| {
        let src = bundle(n);
        let t = std::time::Instant::now();
        let f = extract("bundle.js", src.as_bytes(), &QN).unwrap();
        assert!(f.defs.len() > 3 * n);
        t.elapsed().as_secs_f64()
    };
    time(500);
    let (small, large) = (time(2000), time(16000));
    assert!(large < 16.0 * small, "2000: {small:.3}s, 16000: {large:.3}s");
}

// ---- second re-check: N1 (the value of a declarator), N2 (redeclaration) ----

/// N1: only a function or class value is the definition of a declarator. A
/// call, a member, or a `bind` whose left end is a named function or class
/// expression starts at the same byte, but its value is something else.
#[cfg(feature = "lang-javascript")]
#[test]
fn declarator_value_must_be_the_definition() {
    for (value, extra) in [
        ("function f() { return 1; }()", ""),
        ("class K { static s() {} }.s", ""),
        ("function f() {}.bind(this)", ""),
    ] {
        let block = format!("function w() {{ const h = {value}; h(); }}\n{extra}");
        assert_eq!(target(&[("a.js", &block)], "h"), None, "{block}");
        let top = format!("const h = {value};\nfunction w() {{ h(); }}\n{extra}");
        assert_eq!(target(&[("a.js", &top)], "h"), None, "{top}");
    }
}

/// N1: the definitions pass gives a value in parentheses or a cast no
/// definition (its declarator is a `Variable`), so the call stays unproven,
/// as before the change.
#[cfg(feature = "lang-typescript")]
#[test]
fn wrapped_declarator_value_has_no_definition() {
    for value in ["(() => 1)", "(() => 1) as F", "(() => 1) satisfies F"] {
        let block = format!("function w() {{ const h = {value}; h(); }}\n");
        assert_eq!(target(&[("a.ts", &block)], "h"), None, "{block}");
        let top = format!("const h = {value};\nfunction w() {{ h(); }}\n");
        assert_eq!(target(&[("a.ts", &top)], "h"), None, "{top}");
    }
}

/// N2: a name with two declarations proves only when each one owns the
/// definition; `var h = function () {}` with `function h() {}` assigns at
/// run time, so the call is unproven. The same in a block and through the
/// implicit export. An overload set keeps its proof.
#[test]
fn redeclared_name_needs_every_declaration_to_own_it() {
    if cfg!(feature = "lang-javascript") {
        let top = "var h = function () {};\nfunction h() {}\nfunction g() { h(); }\n";
        assert_eq!(target(&[("a.js", top)], "h"), None);
        let block = "function g() { var h = function () {}; function h() {} h(); }\n";
        assert_eq!(target(&[("a.js", block)], "h"), None);
        let m = "var h = function () {};\nexport function h() {}\n";
        let main = "import { h } from './m';\nfunction go() { h(); }\n";
        assert_eq!(target(&[("main.js", main), ("m.js", m)], "h"), None);
    }
    if cfg!(feature = "lang-typescript") {
        let a = "declare function f(a: string): void;\ndeclare function f(a: number): void;\nfunction g() { f(1); }\n";
        assert_eq!(target(&[("a.ts", a)], "f").as_deref(), Some("a.ts:a.f"));
        let block = "function g() { function f(a: number): void; function f(a: any) {} f(1); }\n";
        assert_eq!(target(&[("b.ts", block)], "f").as_deref(), Some("b.ts:b.f"));
    }
}
