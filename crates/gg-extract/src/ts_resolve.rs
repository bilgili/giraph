//! TypeScript / TSX / JavaScript resolver (design D5, task 5.3;
//! `javascript-resolver` D1). Module-specifier rules follow the TypeScript
//! compiler and upstream `src/pipeline/path_alias.c` and `doc_links_ts.c`
//! `tr_path_file` (codebase-memory-mcp @ d4980ad7570b, MIT):
//!
//! - Candidates of a path `p`, in this fixed order (`javascript-resolver`
//!   D6): `p` itself when it has a `.ts .tsx .mts .cts` extension; the stem
//!   (`p` without one of those or `.js .jsx .mjs .cjs`) with `.ts`, `.tsx`,
//!   `.d.ts`, `.mts`, `.cts`; `p` itself when it has a JavaScript extension;
//!   the stem with `.js`, `.jsx`, `.mjs`, `.cjs`; the stem with `/index.ts`,
//!   `/index.tsx`, `/index.d.ts`; the stem with `/index.js`, `/index.jsx`,
//!   `/index.mjs`, `/index.cjs`. The first indexable candidate wins.
//! - A relative specifier (`./`, `../`) joins the importer's directory.
//! - Otherwise the nearest `tsconfig.json` (importer directory upward) gives
//!   `compilerOptions.paths` (exact pattern first, then the wildcard with the
//!   longest prefix; every substitution in order) and then `baseUrl`. `paths`
//!   resolve against `baseUrl` when set, else against the directory of the
//!   config that declares them (TS rule; upstream uses the config directory
//!   always). `extends` (string or array, relative only) is followed through
//!   the view, so each config of the chain is a probe; the child overrides.
//!   tsconfig is JSONC; an invalid one is the empty config.
//! - Bindings: named imports bind `member`, default imports bind
//!   `default`, namespace imports bind the module. Exports of a module:
//!   `export { a as b }`, `export default a`, `export { x } from`, `export *
//!   as n from`, the module's own top-level definitions of a declared name
//!   (`javascript-resolver` D8), then `export * from` (never `default`). A
//!   `require` binds like an import: an
//!   identifier binds the module, an object pattern binds members. A
//!   CommonJS module (`FileFacts::commonjs`) exports only its export facts,
//!   and a call of the module gives its whole export (`module.exports = f`).
//! - JSX: an uppercase tag is a call fact; it gives CALLS when the tag name
//!   resolves to one definition, else USAGE (same rule as any call).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::resolve::{
    Lang, Lookup, MAX_DEPTH, Mod, ModuleView, Resolution, Resolver, Val, def_val, dir_of, join, run, top_qn,
};
use crate::{EsNsFact, FileFacts, Import};

pub(crate) struct TsResolver;

pub(crate) static TS_RESOLVER: TsResolver = TsResolver;

impl Resolver for TsResolver {
    fn name(&self) -> &'static str {
        "typescript"
    }
    // 2: the top-level scope is `def_scope` (def-scope-one-owner D3); 3: no proof for a
    // dropped receiver (`callee-name-chains` D4); 4: receiver rule for `this`, name guard, one
    // binding per nested scope (`python-proof-coverage`); 5: JavaScript files, the JavaScript
    // candidates, CommonJS exports, a call of a module (`javascript-resolver`).
    fn version(&self) -> u32 {
        5
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["tsconfig.json", "package.json"]
    }
    fn resolve(&self, file: &FileFacts, view: &mut dyn ModuleView) -> Resolution {
        run(
            &mut Ts {
                view,
                configs: BTreeMap::new(),
            },
            file,
        )
    }
}

/// `compilerOptions.paths`: pattern → substitutions, in file order.
type Paths = Vec<(String, Vec<String>)>;

/// Effective `compilerOptions` subset of one config chain.
#[derive(Clone, Debug, Default)]
struct TsConfig {
    base_url: Option<String>,
    /// Directory of the config that declares `paths`, and the patterns.
    paths: Option<(String, Paths)>,
}

struct Ts<'v> {
    view: &'v mut dyn ModuleView,
    /// Effective config per importer directory, for this call only.
    configs: BTreeMap<String, Arc<TsConfig>>,
}

/// JSONC → JSON: drop comments, then trailing commas, outside strings.
fn strip_jsonc(src: &str) -> String {
    strip_pass(&strip_pass(src, true), false)
}

/// One string-aware pass: `comments` drops `//` and `/* */`, else trailing
/// commas.
fn strip_pass(src: &str, comments: bool) -> String {
    let mut out = String::with_capacity(src.len());
    let b: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
            out.push(c);
        } else if comments && c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        } else if comments && c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            out.push(' ');
            continue;
        } else if !comments && c == ',' {
            let next = b[i + 1..].iter().find(|c| !c.is_whitespace());
            if !matches!(next, Some('}' | ']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Parse a tsconfig; invalid JSONC is the empty object (deterministic).
fn parse_jsonc(bytes: &[u8]) -> Value {
    let text = String::from_utf8_lossy(bytes);
    serde_json::from_str(&strip_jsonc(&text)).unwrap_or(Value::Null)
}

/// Normalise `a/./b/../c`; `None` when `..` leaves the repository.
fn normalize(path: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            s => out.push(s),
        }
    }
    Some(out.join("/"))
}

const TS_EXT: [&str; 4] = [".ts", ".tsx", ".mts", ".cts"];
const JS_EXT: [&str; 4] = [".js", ".jsx", ".mjs", ".cjs"];

/// Candidate files of a module path, in the fixed order of the module doc
/// (`javascript-resolver` D6). Each TypeScript candidate of today keeps its
/// place before every new one; a file of the stem now comes before a
/// directory index (S1). A JavaScript importer (`js`) has no `.d.ts`
/// candidate (W4).
fn candidates(p: &str, js: bool) -> Vec<String> {
    let stem = TS_EXT
        .iter()
        .chain(&JS_EXT)
        .find_map(|e| p.strip_suffix(e))
        .unwrap_or(p);
    let with = |exts: &[&str]| {
        exts.iter()
            .filter(|e| !(js && e.ends_with(".d.ts")))
            .map(|e| format!("{stem}{e}"))
            .collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    if TS_EXT.iter().any(|e| p.ends_with(e)) {
        out.push(p.to_owned());
    }
    out.extend(with(&[".ts", ".tsx", ".d.ts", ".mts", ".cts"]));
    if JS_EXT.iter().any(|e| p.ends_with(e)) {
        out.push(p.to_owned());
    }
    out.extend(with(&JS_EXT));
    out.extend(with(&["/index.ts", "/index.tsx", "/index.d.ts"]));
    out.extend(with(&["/index.js", "/index.jsx", "/index.mjs", "/index.cjs"]));
    out
}

/// The import binding of `name` at the module scope of `f`: the last one.
fn import_binding<'f>(f: &'f FileFacts, name: &str) -> Option<(&'f String, &'f Option<String>)> {
    f.es_namespace.iter().rev().find_map(|n| match n {
        EsNsFact::Import { local, module, member } if local == name => Some((module, member)),
        _ => None,
    })
}

/// How a top-level statement declares `name` (`javascript-resolver` D8):
/// `None` when none does; `Some(true)` when each of them has its own
/// definition with the top-level QN; `Some(false)` when one lacks it (a
/// function expression, a destructuring, a `declare const`). An
/// object-literal method or a function nested in a function gets the
/// top-level QN with no declaration.
fn declared(f: &FileFacts, name: &str) -> Option<bool> {
    // N2: every declaration must own it; `var h = function () {}` with
    // `function h() {}` assigns another value at run time.
    f.es_namespace.iter().fold(None, |acc, n| match n {
        EsNsFact::Decl { name: d, own } if d == name => Some(acc.unwrap_or(true) && *own),
        _ => acc,
    })
}

/// The definition that `name` proves at the module scope of `f`: the one
/// key with its top-level QN, when a declaration owns a definition (D8).
fn own_def(f: &FileFacts, name: &str) -> Option<Val> {
    (declared(f, name) == Some(true))
        .then(|| def_val(f, &top_qn(f, name)))
        .flatten()
}

/// The single wildcard or exact match of `spec` in `paths` (TS rule).
fn match_paths(paths: &Paths, spec: &str) -> Vec<String> {
    if let Some((_, t)) = paths.iter().find(|(p, _)| p == spec) {
        return t.clone();
    }
    let mut best: Option<(usize, &str, &[String])> = None;
    for (p, t) in paths {
        let Some((pre, suf)) = p.split_once('*') else { continue };
        if spec.len() >= pre.len() + suf.len() && spec.starts_with(pre) && spec.ends_with(suf) {
            let cap = &spec[pre.len()..spec.len() - suf.len()];
            if best.is_none_or(|(l, _, _)| pre.len() > l) {
                best = Some((pre.len(), cap, t));
            }
        }
    }
    best.map_or_else(Vec::new, |(_, cap, t)| {
        t.iter().map(|x| x.replacen('*', cap, 1)).collect()
    })
}

impl Ts<'_> {
    /// One config file and its `extends` chain.
    fn load(&mut self, path: &str, depth: u32) -> TsConfig {
        let Some(bytes) = self.view.manifest(path).filter(|_| depth <= MAX_DEPTH) else {
            return TsConfig::default();
        };
        let v = parse_jsonc(&bytes);
        let dir = dir_of(path).to_owned();
        let mut cfg = TsConfig::default();
        let exts: Vec<&str> = match v.get("extends") {
            Some(Value::String(s)) => vec![s.as_str()],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        for e in exts.into_iter().filter(|e| e.starts_with('.')) {
            let e = if e.ends_with(".json") {
                e.to_owned()
            } else {
                format!("{e}.json")
            };
            if let Some(p) = normalize(&join(&dir, &e)) {
                let base = self.load(&p, depth + 1);
                cfg.base_url = base.base_url.or(cfg.base_url);
                cfg.paths = base.paths.or(cfg.paths);
            }
        }
        let opts = v.get("compilerOptions");
        if let Some(b) = opts.and_then(|o| o.get("baseUrl")).and_then(Value::as_str) {
            cfg.base_url = normalize(&join(&dir, b));
        }
        if let Some(Value::Object(p)) = opts.and_then(|o| o.get("paths")) {
            let pats = p
                .iter()
                .map(|(k, t)| {
                    let t = t.as_array().map_or_else(Vec::new, |a| {
                        a.iter().filter_map(Value::as_str).map(str::to_owned).collect()
                    });
                    (k.clone(), t)
                })
                .collect();
            cfg.paths = Some((dir, pats));
        }
        cfg
    }

    /// The nearest `tsconfig.json` from `dir` upward, every step a probe.
    fn config(&mut self, dir: &str) -> Arc<TsConfig> {
        if let Some(c) = self.configs.get(dir) {
            return c.clone();
        }
        let mut d = dir;
        let cfg = loop {
            let p = join(d, "tsconfig.json");
            if self.view.manifest(&p).is_some() {
                break self.load(&p, 0);
            }
            if d.is_empty() {
                break TsConfig::default();
            }
            d = dir_of(d);
        };
        let cfg = Arc::new(cfg);
        self.configs.insert(dir.to_owned(), cfg.clone());
        cfg
    }

    fn first_file(&mut self, base: &str, js: bool) -> Option<String> {
        candidates(base, js).into_iter().find(|c| self.view.facts(c).is_some())
    }

    /// The file a module specifier names from `importer`.
    fn module(&mut self, importer: &str, spec: &str) -> Option<String> {
        // W4: a JavaScript importer reads no declaration file.
        let js = JS_EXT.iter().any(|e| importer.ends_with(e));
        if spec.starts_with("./") || spec.starts_with("../") || spec == "." || spec == ".." {
            return self.first_file(&normalize(&join(dir_of(importer), spec))?, js);
        }
        let cfg = self.config(dir_of(importer));
        if let Some((pdir, pats)) = &cfg.paths {
            let base = cfg.base_url.clone().unwrap_or_else(|| pdir.clone());
            for t in match_paths(pats, spec) {
                if let Some(f) = normalize(&join(&base, &t)).and_then(|p| self.first_file(&p, js)) {
                    return Some(f);
                }
            }
        }
        let base = cfg.base_url.clone()?;
        self.first_file(&normalize(&join(&base, spec))?, js)
    }

    fn module_val(&mut self, importer: &str, spec: &str) -> Option<Mod> {
        self.module(importer, spec).map(|f| Mod {
            file: Some(f),
            dir: None,
        })
    }

    /// A name at the module scope of `file`: a top-level definition, else an
    /// import binding. A definition with the top-level QN proves nothing when
    /// the name also has an import binding (`javascript-resolver` W1) or no
    /// top-level statement declares it (D8): an object-literal method or a
    /// nested function also gets that QN, and may hide a global or the
    /// import.
    fn local(&mut self, file: &str, name: &str, depth: u32) -> Lookup {
        let Some(f) = self.view.facts(file).filter(|_| depth <= MAX_DEPTH) else {
            return Lookup::Bound(None);
        };
        let bound = import_binding(&f, name);
        let decl = declared(&f, name);
        // W1: a declaration that owns a definition and an import binding of
        // one name prove nothing.
        if decl == Some(true) {
            return Lookup::Bound(own_def(&f, name).filter(|_| bound.is_none()));
        }
        // m2: a definition with no own declaration (nested, an
        // object-literal member) does not hide the import.
        let Some((module, member)) = bound else {
            return match decl {
                Some(_) => Lookup::Bound(None),
                None => Lookup::Unbound,
            };
        };
        let v = self.module_val(file, module).and_then(|m| match member {
            None => Some(Val::Module(m)),
            Some(x) => self.export(m.file.as_deref()?, x, depth + 1),
        });
        Lookup::Bound(v)
    }

    /// Export `name` of the module file `file`.
    fn export(&mut self, file: &str, name: &str, depth: u32) -> Option<Val> {
        let f = self.view.facts(file).filter(|_| depth <= MAX_DEPTH)?;
        for n in f.es_namespace.iter().rev() {
            match n {
                EsNsFact::Export { name: e, local } if e == name => {
                    return match self.local(file, local, depth + 1) {
                        Lookup::Bound(v) => v,
                        Lookup::Unbound | Lookup::Later => None,
                    };
                }
                EsNsFact::ReExport {
                    name: e,
                    module,
                    member,
                } if e == name => {
                    let m = self.module_val(file, module)?;
                    return match member {
                        None => Some(Val::Module(m)),
                        Some(x) => self.export(m.file.as_deref()?, x, depth + 1),
                    };
                }
                _ => {}
            }
        }
        if name == "default" {
            return None;
        }
        // The implicit export of a top-level definition: not in a CommonJS
        // module, which exports only its facts (`javascript-resolver` D4,
        // W3), not for a name with an import binding (W1), and only for a
        // declared name (D8).
        if f.commonjs.is_none()
            && import_binding(&f, name).is_none()
            && let Some(v) = own_def(&f, name)
        {
            return Some(v);
        }
        for n in &f.es_namespace {
            if let EsNsFact::Star { module } = n
                && let Some(m) = self.module(file, module)
                && let Some(v) = self.export(&m, name, depth + 1)
            {
                return Some(v);
            }
        }
        None
    }
}

impl Lang for Ts<'_> {
    fn view(&mut self) -> &mut dyn ModuleView {
        &mut *self.view
    }

    fn scope(&mut self, file: &str, name: &str, depth: u32) -> Lookup {
        self.local(file, name, depth)
    }

    fn attr(&mut self, m: &Mod, name: &str, depth: u32) -> Option<Val> {
        self.export(m.file.as_deref()?, name, depth)
    }

    fn import_file(&mut self, file: &FileFacts, i: &Import) -> Option<String> {
        self.module(&file.path, &i.module_path)
    }

    /// The whole export of a CommonJS module (`module.exports = f`); an ES
    /// namespace object is not callable (`javascript-resolver` D5).
    fn call_module(&mut self, m: &Mod, depth: u32) -> Option<Val> {
        let file = m.file.as_deref()?;
        let f = self.view.facts(file).filter(|_| depth <= MAX_DEPTH)?;
        let whole = f.commonjs.as_ref()?.whole.clone()?;
        match self.local(file, &whole, depth + 1) {
            Lookup::Bound(Some(Val::Module(m))) => self.call_module(&m, depth + 1),
            Lookup::Bound(v) => v,
            Lookup::Unbound | Lookup::Later => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_comments_and_trailing_commas() {
        let v = parse_jsonc(b"{ // c\n \"a\": \"x//y\", /* b */ \"b\": [1, 2,], }");
        assert_eq!(v["a"], "x//y");
        assert_eq!(v["b"], serde_json::json!([1, 2]));
        assert_eq!(parse_jsonc(b"{ nope"), Value::Null);
    }

    #[test]
    fn candidate_order() {
        assert_eq!(
            candidates("src/b", false),
            [
                "src/b.ts",
                "src/b.tsx",
                "src/b.d.ts",
                "src/b.mts",
                "src/b.cts",
                "src/b.js",
                "src/b.jsx",
                "src/b.mjs",
                "src/b.cjs",
                "src/b/index.ts",
                "src/b/index.tsx",
                "src/b/index.d.ts",
                "src/b/index.js",
                "src/b/index.jsx",
                "src/b/index.mjs",
                "src/b/index.cjs",
            ]
        );
        // `javascript-resolver` D6: the TypeScript stem comes before `p` with a
        // JavaScript extension.
        assert_eq!(candidates("b.js", false)[..2], ["b.ts", "b.tsx"]);
        assert_eq!(candidates("b.js", false)[5], "b.js");
        assert_eq!(candidates("b.mts", false)[..2], ["b.mts", "b.ts"]);
        assert_eq!(candidates("b.tsx", false)[..2], ["b.tsx", "b.ts"]);
        // W4: a JavaScript importer has no declaration file.
        assert!(candidates("src/b", true).iter().all(|c| !c.ends_with(".d.ts")));
        assert_eq!(candidates("src/b", true).len(), candidates("src/b", false).len() - 2);
        assert_eq!(normalize("a/./b/../c"), Some("a/c".into()));
        assert_eq!(normalize("../x"), None);
    }

    #[test]
    fn paths_prefer_exact_then_longest_prefix() {
        let p = vec![
            ("@/*".to_string(), vec!["src/*".to_string()]),
            ("@/lib/*".to_string(), vec!["lib/*".to_string()]),
            ("@/x".to_string(), vec!["x/index".to_string()]),
        ];
        assert_eq!(match_paths(&p, "@/lib/a"), ["lib/a"]);
        assert_eq!(match_paths(&p, "@/b"), ["src/b"]);
        assert_eq!(match_paths(&p, "@/x"), ["x/index"]);
        assert!(match_paths(&p, "react").is_empty());
    }
}
