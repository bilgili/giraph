//! Python resolver (design D5, task 5.2). Semantics follow CPython import
//! rules and upstream `py_lsp.c` import binding (codebase-memory-mcp @
//! d4980ad7570b, MIT) without its type inference:
//!
//! - Module search: package `m/__init__.py` before module `m.py`; neither
//!   gives a namespace package `m/`. Absolute imports search the roots: the
//!   repository root, then the roots that `pyproject.toml` declares
//!   (`[tool.setuptools.packages.find] where`, `package-dir = {"" = ...}`,
//!   poetry `from = ...`). The first root where the module is a file wins.
//! - Relative imports: one dot is the importer's package (its directory).
//! - Module scope (namespace facts, last binding wins): a `def`/`class`, an
//!   import (`from m import x` follows `x` in `m`: binding first, then the
//!   submodule `m.x`), a shadowing assignment (unproven). With no binding: a
//!   definition of that QN (a def inside a compound statement), then the star
//!   imports, last first, each limited by `__all__` when the target sets it,
//!   else by the public-name rule.
//! - Bindings come from `FileFacts::py_namespace`. An UNKNOWN fact binds no
//!   name, so a binding before it stays valid (upstream withholds proof).
//! - Re-exports through `__init__.py` are bindings of the package module, so
//!   `from pkg import f` with `from .impl import f` in `pkg/__init__.py`
//!   proves `pkg/impl.py`'s `f`.
//! - `python-proof-coverage`: a class and a decorated `def`/`class` bind
//!   their name (D1; the namespace facts keep their `Shadow` facts). The
//!   function and class scopes come from `FileFacts::py_scope_bindings`
//!   (D3). In a call-site chain a package attribute that no binding gives is
//!   a submodule only when an import statement of the file under resolution,
//!   or of the package's `__init__.py`, names it (D5 rule 3). `from . import
//!   sub` in `pkg/__init__.py` takes the submodule step (D5 rule 4).
//! - `proven-variable-reads` D2: a module-level assignment of one name binds
//!   its Variable node; a Variable with no binding fact proves nothing.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::resolve::{
    At, Lang, Lookup, MAX_DEPTH, Mod, ModuleView, Resolution, Resolver, Val, def_val, dir_of, join, run, top_qn,
};
use crate::{FileFacts, Import, Kind, PyBindingKind, PyNsFact, PyNsKind, PyNsReason};

pub(crate) struct PyResolver;

pub(crate) static PY_RESOLVER: PyResolver = PyResolver;

impl Resolver for PyResolver {
    fn name(&self) -> &'static str {
        "python"
    }
    // 2: the top-level scope is `def_scope` (def-scope-one-owner D3); 3: no proof for a
    // dropped receiver (`callee-name-chains` D4); 4: class and decorated bindings, scope
    // bindings, receiver rule, import-named submodules (`python-proof-coverage`); 5: a
    // module-level assignment proves its Variable, the read rule (`proven-variable-reads`).
    fn version(&self) -> u32 {
        5
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["pyproject.toml"]
    }
    fn resolve(&self, file: &FileFacts, view: &mut dyn ModuleView) -> Resolution {
        let named = file
            .imports
            .iter()
            .chain(&file.scoped_imports)
            .map(|i| i.module_path.clone())
            .collect();
        run(
            &mut Py {
                view,
                roots: None,
                importer: file.path.clone(),
                named,
                scopes: BTreeMap::new(),
            },
            file,
        )
    }
}

struct Py<'v> {
    view: &'v mut dyn ModuleView,
    /// Package roots, read once per call from `pyproject.toml`.
    roots: Option<Vec<String>>,
    /// The file under resolution and the module paths of all its import
    /// statements (D5 rule 3).
    importer: String,
    named: Vec<String>,
    /// Per file: `(scope, name)` to the scope nodes that bind it, for this
    /// call only.
    scopes: BTreeMap<String, Arc<ScopeIndex>>,
}

/// One scope node that binds a name: its span, whether it is a class, the
/// line of its first binding of the name, whether a binding of the name is
/// conditional, and the index of its one binding, or `None` for two or more
/// (P2 of the review).
struct ScopeNode {
    span: [u32; 2],
    class: bool,
    first: u32,
    conditional: bool,
    hit: Option<usize>,
}

type ScopeIndex = BTreeMap<(String, String), Vec<ScopeNode>>;

/// Two scope nodes of one QN (a property getter and setter, or a class and
/// a function) are two scopes (branch review m1, re-check m3): the span and
/// the kind of the node keep their bindings apart.
fn scope_index(f: &FileFacts) -> ScopeIndex {
    let mut idx = ScopeIndex::new();
    for (i, b) in f.py_scope_bindings.iter().enumerate() {
        let nodes = idx.entry((b.scope_qn.clone(), b.name.clone())).or_default();
        match nodes.iter_mut().find(|n| n.span == b.span && n.class == b.class) {
            Some(n) => {
                n.hit = None;
                n.first = n.first.min(b.line);
                n.conditional |= b.conditional;
            }
            None => nodes.push(ScopeNode {
                span: b.span,
                class: b.class,
                first: b.line,
                conditional: b.conditional,
                hit: Some(i),
            }),
        }
    }
    idx
}

/// The first quoted string after `key` on a `key = ...` line.
fn quoted_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.trim_start().strip_prefix(key)?.trim_start().strip_prefix('=')?;
    let i = rest.find(['"', '\''])?;
    let q = &rest[i..i + 1];
    let s = &rest[i + 1..];
    Some(&s[..s.find(q)?])
}

/// Package roots `pyproject.toml` declares, by a line scan (no TOML parser
/// in the tree; invalid TOML gives no roots, deterministically).
/// ponytail: line scan, not TOML; inline tables spanning lines are missed.
fn pyproject_roots(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let root = quoted_after(l, "where")
            .or_else(|| {
                quoted_after(l, "package-dir").and_then(|_| l.split_once("\"\"").and_then(|(_, r)| quoted_after(r, "")))
            })
            .or_else(|| l.find("from").and_then(|i| quoted_after(&l[i..], "from")));
        if let Some(r) = root.map(|r| r.trim_matches('/')).filter(|r| !r.is_empty() && *r != ".")
            && !out.iter().any(|o| o == r)
        {
            out.push(r.to_owned());
        }
    }
    out
}

/// The package directory that `level` leading dots name from `importer`.
fn rel_base(importer: &str, level: usize) -> Option<&str> {
    let mut base = dir_of(importer);
    for _ in 1..level {
        base = match base.rsplit_once('/') {
            Some((d, _)) => d,
            None if !base.is_empty() => "",
            None => return None,
        };
    }
    Some(base)
}

/// `__all__` of a module after its namespace facts: `None` when never set
/// or deleted, `Some(None)` when set to a value the facts cannot read.
fn all_of(f: &FileFacts) -> Option<Option<Vec<String>>> {
    let mut all: Option<Option<Vec<String>>> = None;
    for n in &f.py_namespace.facts {
        match n.kind {
            PyNsKind::AllSet => all = Some(Some(n.names.clone())),
            PyNsKind::AllAppend => {
                if let Some(Some(a)) = &mut all {
                    a.extend(n.names.iter().cloned());
                } else {
                    all = Some(None);
                }
            }
            PyNsKind::AllUnknown => all = Some(None),
            PyNsKind::AllDelete => all = None,
            _ => {}
        }
    }
    all
}

/// The module string of an import fact, relative dots included.
fn import_module(n: &PyNsFact) -> String {
    let dots = ".".repeat(n.relative_level as usize);
    let m = if n.binds_root {
        n.local_name.as_deref()
    } else {
        n.module_name.as_deref()
    };
    format!("{dots}{}", m.unwrap_or_default())
}

impl Py<'_> {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
        self.view.facts(path)
    }

    fn roots(&mut self) -> Vec<String> {
        if self.roots.is_none() {
            let text = self.view.manifest("pyproject.toml");
            let mut roots = vec![String::new()];
            roots.extend(text.map_or_else(Vec::new, |t| pyproject_roots(&String::from_utf8_lossy(&t))));
            self.roots = Some(roots);
        }
        self.roots.clone().unwrap_or_default()
    }

    /// Submodule `name` of the package directory `dir`.
    fn submodule(&mut self, dir: &str, name: &str) -> Mod {
        let pkg = join(dir, name);
        let init = join(&pkg, "__init__.py");
        if self.facts(&init).is_some() {
            return Mod {
                file: Some(init),
                dir: Some(pkg),
            };
        }
        let module = format!("{pkg}.py");
        if self.facts(&module).is_some() {
            return Mod {
                file: Some(module),
                dir: None,
            };
        }
        Mod {
            file: None,
            dir: Some(pkg),
        }
    }

    /// Dotted module path below the directory `dir`.
    fn find(&mut self, dir: &str, dotted: &str) -> Option<Mod> {
        let mut m = Mod {
            file: None,
            dir: Some(dir.to_owned()),
        };
        for seg in dotted.split('.') {
            let d = m.dir?;
            m = self.submodule(&d, seg);
        }
        Some(m)
    }

    /// The module `module` (leading dots: relative) names from `importer`.
    fn module(&mut self, importer: &str, module: &str) -> Option<Mod> {
        let rest = module.trim_start_matches('.');
        let level = module.len() - rest.len();
        if level > 0 {
            let base = rel_base(importer, level)?;
            if rest.is_empty() {
                let init = join(base, "__init__.py");
                let file = self.facts(&init).map(|_| init);
                return Some(Mod {
                    file,
                    dir: Some(base.to_owned()),
                });
            }
            return self.find(base, rest);
        }
        if rest.is_empty() {
            return None;
        }
        let roots = self.roots();
        let mut first = None;
        for r in &roots {
            let Some(m) = self.find(r, rest) else { continue };
            if m.file.is_some() {
                return Some(m);
            }
            first.get_or_insert(m);
        }
        first
    }

    /// The value an import fact of `file` binds. D5 rule 4: a from-import
    /// of the file itself (`from . import sub` in `pkg/__init__.py`) is the
    /// submodule, not its own binding again.
    fn import_val(&mut self, file: &str, n: &PyNsFact, depth: u32) -> Option<Val> {
        let m = self.module(file, &import_module(n))?;
        if n.kind == PyNsKind::ImportModule {
            return Some(Val::Module(m));
        }
        let member = n.member_name.clone().unwrap_or_default();
        if m.file.as_deref() == Some(file) {
            return Some(Val::Module(self.submodule(m.dir.as_deref()?, &member)));
        }
        self.attr(&m, &member, depth + 1)
    }

    /// The locations (`dir/sub` paths, no extension) that the import module
    /// path `path` of `importer` names, one per package root.
    fn locations(&mut self, importer: &str, path: &str) -> Vec<String> {
        let rest = path.trim_start_matches('.');
        let level = path.len() - rest.len();
        let segs = rest.replace('.', "/");
        if level > 0 {
            return rel_base(importer, level)
                .map(|b| if segs.is_empty() { b.to_owned() } else { join(b, &segs) })
                .into_iter()
                .collect();
        }
        self.roots().iter().map(|r| join(r, &segs)).collect()
    }

    /// D5 rule 3: an import statement on the binding chain names the
    /// submodule at `target` (or a module below it): one of the file under
    /// resolution, or one of the `__init__.py` of the package `m`.
    fn names_submodule(&mut self, m: &Mod, target: &str) -> bool {
        let mut named: Vec<(String, String)> = self.named.iter().map(|p| (self.importer.clone(), p.clone())).collect();
        if let Some(init) = m.file.as_deref().filter(|f| f.ends_with("__init__.py"))
            && let Some(f) = self.facts(init)
        {
            named.extend(f.imports.iter().map(|i| (init.to_owned(), i.module_path.clone())));
        }
        let below = format!("{target}/");
        named.into_iter().any(|(importer, p)| {
            self.locations(&importer, &p)
                .iter()
                .any(|l| l == target || l.starts_with(&below))
        })
    }

    /// The module scope of `file`: bindings (last wins), then a definition of
    /// that QN, then the star imports.
    fn lookup(&mut self, file: &str, name: &str, depth: u32) -> Lookup {
        if depth > MAX_DEPTH {
            return Lookup::Bound(None);
        }
        let Some(f) = self.facts(file) else {
            return Lookup::Unbound;
        };
        let qn = top_qn(&f, name);
        // Last binding fact of `name` wins. UNKNOWN barriers bind no name:
        // ponytail: an UNKNOWN (effect, compound) could rebind it; upstream
        // withholds proof there, v1 accepts the binding before it.
        let bound = f.py_namespace.facts.iter().rev().find(|n| {
            matches!(
                n.kind,
                PyNsKind::OwnDef | PyNsKind::ImportModule | PyNsKind::ImportName | PyNsKind::Shadow | PyNsKind::Delete
            ) && n.local_name.as_deref() == Some(name)
        });
        if let Some(n) = bound {
            let v = match n.kind {
                PyNsKind::OwnDef => def_val(&f, &qn),
                // D1: a class with a base or a body, and a decorated
                // statement, still bind one name to one definition.
                PyNsKind::Shadow if matches!(n.reason, PyNsReason::UnprovenClass | PyNsReason::Decorated) => {
                    def_val(&f, &qn)
                }
                // `proven-variable-reads` D2: `ns_assignment` records this
                // reason for an assignment of one identifier; it binds the
                // Variable node of that name. A call keeps only callable kinds.
                PyNsKind::Shadow if n.reason == PyNsReason::Value => {
                    def_val(&f, &qn).filter(|v| matches!(v, Val::Def(r) if r.key.kind == Kind::Variable))
                }
                PyNsKind::ImportModule | PyNsKind::ImportName => self.import_val(file, n, depth),
                _ => None,
            };
            return Lookup::Bound(v);
        }
        if let Some(v) = def_val(&f, &qn) {
            // A Variable with no binding fact (a class attribute keeps the
            // module QN, an annotation alone, a tuple target) is bound, but
            // no module-level assignment of one name proves it (D2).
            if matches!(&v, Val::Def(r) if r.key.kind == Kind::Variable) {
                return Lookup::Bound(None);
            }
            return Lookup::Bound(Some(v));
        }
        for n in f
            .py_namespace
            .facts
            .iter()
            .rev()
            .filter(|n| n.kind == PyNsKind::ImportStar)
        {
            let Some(m) = self.module(file, &import_module(n)) else {
                continue;
            };
            let Some(t) = m.file.as_deref().and_then(|p| self.facts(p)) else {
                continue;
            };
            let exported = match all_of(&t) {
                None => !name.starts_with('_'),
                Some(Some(a)) => a.iter().any(|x| x == name),
                Some(None) => false,
            };
            if exported && let Some(v) = self.attr(&m, name, depth + 1) {
                return Lookup::Bound(Some(v));
            }
        }
        Lookup::Unbound
    }
}

impl Lang for Py<'_> {
    fn view(&mut self) -> &mut dyn ModuleView {
        &mut *self.view
    }

    fn scope(&mut self, file: &str, name: &str, depth: u32) -> Lookup {
        self.lookup(file, name, depth)
    }

    /// D3: one binding of `name` in the scope node that holds `at.line` gives
    /// a nested definition or the target of an import; any other binding, or
    /// two, proves nothing. With no line, two scope nodes that bind the name
    /// prove nothing. A class node counts only with `at.class_ok`. For a
    /// class-first site, a conditional class binding proves nothing, since
    /// the class body falls back to the module (re-check N2). A class
    /// binding that takes effect on the line of the site proves nothing, and
    /// one after it gives `Later` (re-check m1).
    fn scope_binding(&mut self, file: &FileFacts, scope: &str, name: &str, at: At) -> Lookup {
        let idx = self
            .scopes
            .entry(file.path.clone())
            .or_insert_with(|| Arc::new(scope_index(file)))
            .clone();
        let Some(nodes) = idx.get(&(scope.to_owned(), name.to_owned())) else {
            return Lookup::Unbound;
        };
        let mut hits = nodes
            .iter()
            .filter(|n| (at.class_ok || !n.class) && at.line.is_none_or(|l| n.span[0] <= l && l <= n.span[1]));
        let hit = match (hits.next(), hits.next()) {
            (None, _) => return Lookup::Unbound,
            (Some(n), None) => {
                if n.class && n.conditional && at.before.is_some() {
                    return Lookup::Bound(None);
                }
                match at.before.filter(|_| n.class).map(|s| n.first.cmp(&s)) {
                    Some(std::cmp::Ordering::Greater) => return Lookup::Later,
                    Some(std::cmp::Ordering::Equal) => return Lookup::Bound(None),
                    _ => {}
                }
                n.hit
            }
            (Some(_), Some(_)) => None,
        };
        let Some(b) = hit.map(|i| &file.py_scope_bindings[i]) else {
            return Lookup::Bound(None);
        };
        Lookup::Bound(match &b.kind {
            PyBindingKind::Def => def_val(file, &format!("{scope}.{name}")),
            PyBindingKind::Import(n) => self.import_val(&file.path, n, 0),
            PyBindingKind::Other => None,
        })
    }

    /// D5 rule 3: the binding of the module, else the submodule when an
    /// import statement names it.
    fn member_module(&mut self, m: &Mod, name: &str, depth: u32) -> Option<Val> {
        if let Some(f) = &m.file
            && let Lookup::Bound(v) = self.lookup(f, name, depth)
        {
            return v;
        }
        let dir = m.dir.clone()?;
        if !self.names_submodule(m, &join(&dir, name)) {
            return None;
        }
        Some(Val::Module(self.submodule(&dir, name)))
    }

    /// A module attribute: a binding of the module, else (package) the
    /// submodule of that name (`from pkg import mod`).
    fn attr(&mut self, m: &Mod, name: &str, depth: u32) -> Option<Val> {
        if let Some(f) = &m.file
            && let Lookup::Bound(v) = self.lookup(f, name, depth)
        {
            return v;
        }
        let dir = m.dir.clone()?;
        Some(Val::Module(self.submodule(&dir, name)))
    }

    /// `import a.b` / `from a.b import c` record the joined path `a.b[.c]`;
    /// the longest prefix that is a module file is the imported module.
    fn import_file(&mut self, file: &FileFacts, i: &Import) -> Option<String> {
        let p = i.module_path.as_str();
        let rest = p.trim_start_matches('.');
        let dots = &p[..p.len() - rest.len()];
        let segs: Vec<&str> = if rest.is_empty() {
            Vec::new()
        } else {
            rest.split('.').collect()
        };
        let min = usize::from(dots.is_empty());
        for k in (min..=segs.len()).rev() {
            let module = format!("{dots}{}", segs[..k].join("."));
            if let Some(f) = self.module(&file.path, &module).and_then(|m| m.file) {
                return Some(f);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::pyproject_roots;

    #[test]
    fn pyproject_roots_by_line_scan() {
        let t = "[tool.setuptools.packages.find]\nwhere = [\"src\"]\n[tool.setuptools]\npackage-dir = {\"\" = \"lib\"}\n[tool.poetry]\npackages = [{ include = \"x\", from = \"py\" }]\n";
        assert_eq!(pyproject_roots(t), ["src", "lib", "py"]);
        assert!(pyproject_roots("not toml {{").is_empty());
    }
}
