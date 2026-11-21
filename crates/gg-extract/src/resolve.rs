//! Resolver contract (design D5, D6) and the name-resolution core shared by
//! the Python and TypeScript resolvers (slice 5) and the Slang resolver
//! (`slang-first-class`, which overrides the `Lang::lexical` step).
//!
//! # Design note
//!
//! Owner: `gg-extract`. Seam: `graph::build` calls [`Resolver::resolve`] with
//! the facts of one file and a [`ModuleView`] over the tree at the same
//! commit. The resolver reads other files only through the view; the view
//! records every probe, present or absent, so the dependency set of a file
//! cannot be incomplete (the read-set pattern). The resolver is stateless
//! across calls; per-call caches (tsconfig, package roots) die with the call.
//!
//! Output: [`Resolution`], one optional proven target per call, import, and
//! base of the input facts (parallel vectors, input order). `graph::build`
//! owns edge construction (enclosing node, edge kind, hashing a key into an
//! id); the resolver owns only the proof of a target. A `None` keeps the
//! name-targeted edge (D6: USAGE for a call, INHERITS for a base, a module
//! specifier for an import). Discarded: the resolver returning whole edges,
//! which would repeat the enclosing-node rule of `build` in a second owner.
//!
//! Proof rule (D6): a name gives a target only when its binding chain ends
//! at exactly one `NodeKey`. Bindings: the lexical scopes of the call site
//! (`Lang::lexical`; default: the enclosing function scopes, innermost
//! first, through `Lang::scope_binding`: a nested definition or an import
//! gives its target; any other binding, or two, stops the walk with no
//! proof; Slang overrides the whole step), then the module scope
//! (`Lang::scope`), then one member
//! step for each further dotted segment (`Lang::member_module` for a module,
//! or a definition nested in a class or namespace). A chain that ends at a
//! module gives the value of a call of that module (`Lang::call_module`,
//! `javascript-resolver` D5), else no proof. A callee segment that
//! no name can hold gives no proof and no probe (`python-proof-coverage` D5).
//!
//! Receiver rule (`python-proof-coverage` D2): a call with `self_class_qn`
//! `C` (`self.m()`, `cls.m()`, `this.m()`) proves the method `m` that the
//! body of `C` binds exactly once as a definition; with no binding of `m`
//! in `C`, the rule recurses into the bases of `C`, and proves only when
//! every base is proven and the bases give one distinct key. No type
//! inference: `self.x.m()` and `obj.m()` with an unbound receiver stay
//! unproven.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::{FileFacts, Import, Kind, NodeKey, kind_for_label};

/// Read access to other files at the same commit. Each call records its
/// argument as a dependency of the file being resolved, whether the path
/// exists or not. `facts` is `None` for a path that is not an indexable file
/// at the commit (absent, no plugin, or over the size cap).
pub trait ModuleView {
    fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>>;
    fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>>;
}

/// A proven target: the key of a node and the upstream label of its
/// definition (base-edge typing, `cbm_semantic_base_edge_type`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub key: NodeKey,
    pub label: String,
}

/// What a resolver proves for one file. Each vector is parallel to its
/// input: `calls[i]` to `FileFacts::calls[i]`, `imports[i]` to
/// `FileFacts::imports[i]` (the Module node of the imported file),
/// `scoped_imports[i]` to `FileFacts::scoped_imports[i]`, `reads[i]` to
/// `FileFacts::reads[i]` (a `Variable` node), and `bases[d][b]` to
/// `FileFacts::defs[d].bases[b]`. A missing entry means "not proven".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    pub calls: Vec<Option<Resolved>>,
    pub imports: Vec<Option<Resolved>>,
    pub scoped_imports: Vec<Option<Resolved>>,
    pub reads: Vec<Option<Resolved>>,
    pub bases: Vec<Vec<Option<Resolved>>>,
}

pub trait Resolver: Sync {
    fn name(&self) -> &'static str;
    /// Bump when the output of this resolver changes (D3).
    fn version(&self) -> u32;
    /// Basenames of the manifests that change the resolution of every file of
    /// the language (D7 step 5).
    fn manifests(&self) -> &'static [&'static str];
    fn resolve(&self, file: &FileFacts, view: &mut dyn ModuleView) -> Resolution;
}

/// Bound on binding-chain steps, so a re-export cycle terminates.
pub(crate) const MAX_DEPTH: u32 = 16;

/// A module: its file (`None` for a Python namespace package) and, for a
/// package, its directory (where its submodules live).
#[derive(Clone, Debug)]
pub(crate) struct Mod {
    pub file: Option<String>,
    pub dir: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum Val {
    Module(Mod),
    Def(Resolved),
}

/// A module-scope lookup: the name has a binding (proven or not), or none,
/// so a package may fall back to a submodule. `Later`: a class body binds
/// the name only after the site, so Python reads the module scope
/// (`LOAD_NAME`, re-check m1); only `scope_binding` gives it.
pub(crate) enum Lookup {
    Bound(Option<Val>),
    Unbound,
    Later,
}

/// Where a scope lookup stands: a line inside the scope node of the site
/// (`None`: every scope node of the QN), whether a class scope node counts,
/// and the line of a class-first site (a class binding counts only when it
/// runs before it).
#[derive(Clone, Copy)]
pub(crate) struct At {
    pub line: Option<u32>,
    pub class_ok: bool,
    pub before: Option<u32>,
}

/// Language half of the core: module-scope bindings and module attributes.
pub(crate) trait Lang {
    fn view(&mut self) -> &mut dyn ModuleView;
    /// `name` at the module scope of `file`.
    fn scope(&mut self, file: &str, name: &str, depth: u32) -> Lookup;
    /// Attribute `name` of module `m`.
    fn attr(&mut self, m: &Mod, name: &str, depth: u32) -> Option<Val>;
    /// File of the module that import fact `i` of `file` names.
    fn import_file(&mut self, file: &FileFacts, i: &Import) -> Option<String>;
    /// `head` in the scopes that enclose `site`, before the module scope
    /// (`slang-first-class` D5). `Unbound` falls back to `scope`. Default:
    /// the enclosing function scopes, through `scope_binding`.
    fn lexical(&mut self, file: &FileFacts, site: Site, head: &str) -> Lookup
    where
        Self: Sized,
    {
        enclosing(self, file, site, head)
    }
    /// `name` in the function or class scope `scope` of `file`: `Unbound`
    /// when the scope does not bind it, else its value (`None` when the
    /// binding proves nothing). `at` selects the scope node of the site, so
    /// two scope nodes of one QN keep apart. The default reads the
    /// definitions: a definition `scope.name` binds it (`lexical` of
    /// `add-giraph-v1`); a class field that is no definition binds it with no
    /// proof.
    fn scope_binding(&mut self, file: &FileFacts, scope: &str, name: &str, _at: At) -> Lookup {
        if file.class_fields.iter().any(|(c, n)| c == scope && n == name) {
            return Lookup::Bound(None);
        }
        let qn = format!("{scope}.{name}");
        match def_val(file, &qn) {
            Some(v) => Lookup::Bound(Some(v)),
            None if file
                .defs
                .iter()
                .any(|d| d.qn == qn && kind_for_label(&d.label).is_some_and(|k| k != Kind::Module)) =>
            {
                Lookup::Bound(None)
            }
            None => Lookup::Unbound,
        }
    }
    /// Attribute `name` of module `m` in a call-site chain. The default is
    /// `attr`; a language may refuse a step that only `attr` takes for an
    /// import statement (`python-proof-coverage` D5 rule 3).
    fn member_module(&mut self, m: &Mod, name: &str, depth: u32) -> Option<Val> {
        self.attr(m, name, depth)
    }
    /// The value of a call of the module `m` itself (`const f =
    /// require("./m"); f()`, `javascript-resolver` D5). The default: a module
    /// is not callable.
    fn call_module(&mut self, _m: &Mod, _depth: u32) -> Option<Val> {
        None
    }
}

/// The definition with `qn` in `facts` when exactly one key has it (D6 "one
/// target"). Module defs are scopes, not targets. The label is that of the
/// lowest start line, the payload `graph::build` keeps on a key collision.
pub(crate) fn def_val(facts: &FileFacts, qn: &str) -> Option<Val> {
    let mut found: Option<(NodeKey, u32, &str)> = None;
    for d in facts.defs.iter().filter(|d| d.qn == qn) {
        let Some(kind) = kind_for_label(&d.label).filter(|k| *k != Kind::Module) else {
            continue;
        };
        let key = NodeKey::new(kind, &facts.path, &d.qn, &d.signature);
        match &mut found {
            None => found = Some((key, d.start_line, &d.label)),
            Some((k, _, _)) if *k != key => return None,
            Some((_, line, label)) => {
                if d.start_line < *line {
                    (*line, *label) = (d.start_line, &d.label);
                }
            }
        }
    }
    found.map(|(key, _, label)| {
        Val::Def(Resolved {
            key,
            label: label.to_owned(),
        })
    })
}

/// The Module node of a file (D2: IMPORTS goes to a Module).
pub(crate) fn module_of(facts: &FileFacts) -> Resolved {
    Resolved {
        key: NodeKey::new(Kind::Module, &facts.path, &facts.module_qn, ""),
        label: "Module".into(),
    }
}

/// QN of a top-level definition `name` of a file: its definition scope
/// (`def_scope`), a `.`, and `name`. `pkg/__init__.py` defines `pkg.f` in
/// module `pkg.__init__`.
pub(crate) fn top_qn(facts: &FileFacts, name: &str) -> String {
    let scope = top_scope(facts);
    if scope.is_empty() {
        name.to_owned()
    } else {
        format!("{scope}.{name}")
    }
}

pub(crate) fn top_scope(facts: &FileFacts) -> &str {
    crate::plugin::def_scope(&facts.path, &facts.module_qn)
}

/// Directory of a path, `""` at the root.
pub(crate) fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// `dir/name`, with the root spelled `""`.
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// `head` in the enclosing function scopes of a site, innermost first
/// (`python-proof-coverage` D3). A class scope is no scope of the code
/// nested in it; with `class_first`, a site directly in the class body
/// `encl` sees that class scope first (`proven-variable-reads` D4). `line`
/// lies inside the scope node of `encl` and of each scope around it. A
/// class binding after the site gives the module scope (re-check m1).
/// `Unbound`: the module scope decides.
fn enclosing<L: Lang>(cx: &mut L, facts: &FileFacts, site: Site, head: &str) -> Lookup {
    let top = top_scope(facts);
    let mut scope = site.scope;
    let mut first = site.class_first;
    while scope.len() > top.len() && scope.starts_with(top) {
        let is_scope = facts.defs.iter().any(|d| {
            d.qn == scope
                && match kind_for_label(&d.label) {
                    Some(Kind::Function | Kind::Method | Kind::Module) => true,
                    Some(Kind::Class) => first,
                    _ => false,
                }
        });
        let at = At {
            line: site.line,
            class_ok: first,
            before: if first { site.pos } else { None },
        };
        first = false;
        if is_scope {
            match cx.scope_binding(facts, scope, head, at) {
                Lookup::Bound(v) => return Lookup::Bound(v),
                Lookup::Later => return Lookup::Unbound,
                Lookup::Unbound => {}
            }
        }
        let Some((outer, _)) = scope.rsplit_once('.') else {
            break;
        };
        scope = outer;
    }
    Lookup::Unbound
}

fn member<L: Lang>(cx: &mut L, v: Val, seg: &str) -> Option<Val> {
    match v {
        Val::Module(m) => cx.member_module(&m, seg, 0),
        Val::Def(d) => {
            let f = cx.view().facts(&d.key.file)?;
            def_val(&f, &format!("{}.{seg}", d.key.qn))
        }
    }
}

/// The scope of a site: where the head of a name is evaluated, a line
/// inside its scope node (`None`: any), and the class-first flag. One rule
/// for a call, a read, and a base (branch review M1).
#[derive(Clone, Copy)]
pub(crate) struct Site<'a> {
    pub scope: &'a str,
    line: Option<u32>,
    class_first: bool,
    /// The line of a class-first site.
    pos: Option<u32>,
}

impl<'a> Site<'a> {
    fn new(scope: &'a str, line: u32, class_first: bool, site_line: u32) -> Site<'a> {
        Site {
            scope,
            line: Some(line),
            class_first,
            pos: class_first.then_some(site_line),
        }
    }

    /// A site in `scope` with no line: every scope node of the QN counts.
    /// The Slang base walk uses it (`slang-member-lookup` D2 step 3).
    pub(crate) fn scope(scope: &'a str) -> Site<'a> {
        Site {
            scope,
            line: None,
            class_first: false,
            pos: None,
        }
    }
}

/// The definition a dotted name proves at a site. The Slang base walk
/// resolves a base in another file with it (`slang-member-lookup` D2 step 3).
pub(crate) fn value<L: Lang>(cx: &mut L, file: &FileFacts, site: Site, dotted: &str) -> Option<Resolved> {
    // D5 rule 1: call text is no name; no lookup, no probe.
    if dotted.contains(|c: char| c.is_whitespace() || "()[]{}<>,=\"'`".contains(c)) {
        return None;
    }
    let mut segs = dotted.split('.');
    let head = segs.next().filter(|h| !h.is_empty())?;
    let bound = match cx.lexical(file, site, head) {
        Lookup::Unbound => cx.scope(&file.path, head, 0),
        b => b,
    };
    match bound {
        Lookup::Bound(v) => steps(cx, v?, segs),
        Lookup::Unbound | Lookup::Later => None,
    }
}

/// The member steps `segs` from the value of a head, then a call of a
/// module value.
fn steps<L: Lang>(cx: &mut L, mut v: Val, segs: std::str::Split<'_, char>) -> Option<Resolved> {
    for s in segs {
        v = member(cx, v, s)?;
    }
    if let Val::Module(m) = v {
        v = cx.call_module(&m, 0)?;
    }
    match v {
        Val::Def(r) => Some(r),
        Val::Module(_) => None,
    }
}

fn kind_in(r: Option<Resolved>, kinds: &[Kind]) -> Option<Resolved> {
    r.filter(|r| kinds.contains(&r.key.kind))
}

/// The site of the bases of the class `d` of `file`: the header site that
/// the extractor records (`FileFacts::class_sites`, re-check B1), else the
/// scope around the class (a row with no such record).
fn base_site<'a>(file: &'a FileFacts, d: &'a crate::Def) -> Site<'a> {
    match file
        .class_sites
        .binary_search_by(|s| (s.class_qn.as_str(), s.line).cmp(&(d.qn.as_str(), d.start_line)))
    {
        Ok(i) => {
            let s = &file.class_sites[i];
            Site::new(&s.scope_qn, s.scope_line, s.class_first, d.start_line)
        }
        Err(_) => Site::new(d.qn.rsplit_once('.').map_or("", |(s, _)| s), d.start_line, false, 0),
    }
}

/// One class of the receiver rule: it binds `m` as a definition, binds it
/// in another way or cannot be read, or passes the rule to its bases.
enum Step {
    Key(Resolved),
    Unknown,
    Bases(Vec<Resolved>),
}

fn class_step<L: Lang>(cx: &mut L, file: &FileFacts, class_qn: &str, m: &str) -> Step {
    let at = At {
        line: None,
        class_ok: true,
        before: None,
    };
    match cx.scope_binding(file, class_qn, m, at) {
        Lookup::Bound(Some(Val::Def(r))) if matches!(r.key.kind, Kind::Function | Kind::Method) => {
            return Step::Key(r);
        }
        Lookup::Bound(_) | Lookup::Later => return Step::Unknown,
        Lookup::Unbound => {}
    }
    let mut class = file
        .defs
        .iter()
        .filter(|d| d.qn == class_qn && kind_for_label(&d.label) == Some(Kind::Class));
    let (Some(d), None) = (class.next(), class.next()) else {
        return Step::Unknown;
    };
    let site = base_site(file, d);
    let mut bases = Vec::new();
    for b in &d.bases {
        // A declared implementation (`implements I`) supplies no method.
        if file.impls.iter().any(|i| i.type_qn == class_qn && i.trait_name == *b) {
            continue;
        }
        match kind_in(value(cx, file, site, b), &[Kind::Class]) {
            Some(base) => bases.push(base),
            None => return Step::Unknown,
        }
    }
    Step::Bases(bases)
}

/// The receiver rule (`python-proof-coverage` D2) for `m` in the class
/// `class_qn` of `file`: a breadth-first walk over distinct classes, so a
/// lattice of bases costs one step per class. `MAX_DEPTH` bounds the
/// distance from `class_qn`. Every class the walk reaches must be read and
/// must not bind `m` in another way; the classes that bind it must give one
/// key.
fn receiver<L: Lang>(cx: &mut L, file: &FileFacts, class_qn: &str, m: &str) -> Option<Resolved> {
    let mut seen: BTreeSet<(String, String)> = BTreeSet::from([(file.path.clone(), class_qn.to_owned())]);
    let mut level = match class_step(cx, file, class_qn, m) {
        Step::Key(r) => return Some(r),
        Step::Unknown => return None,
        Step::Bases(b) => b,
    };
    let mut found: Option<Resolved> = None;
    let mut dist = 1;
    while !level.is_empty() {
        if dist > MAX_DEPTH {
            return None;
        }
        let mut next = Vec::new();
        for base in level {
            if !seen.insert((base.key.file.clone(), base.key.qn.clone())) {
                continue;
            }
            let f = cx.view().facts(&base.key.file)?;
            match class_step(cx, &f, &base.key.qn, m) {
                Step::Unknown => return None,
                Step::Key(k) if found.as_ref().is_some_and(|o| o.key != k.key) => return None,
                Step::Key(k) => found = Some(k),
                Step::Bases(b) => next.extend(b),
            }
        }
        level = next;
        dist += 1;
    }
    found
}

/// Shared driver: a call proves a Function, Method, or Class (a constructor
/// call); an import proves the Module of the imported file; a base proves a
/// Class (Interface, Enum, and Type labels fold to Class, D2); a read proves
/// a Variable. A call and a read resolve from the scope of their site, with
/// the class scope first for a site directly in a class body
/// (`proven-variable-reads` D4, branch review M1).
pub(crate) fn run<L: Lang>(cx: &mut L, file: &FileFacts) -> Resolution {
    let callable = [Kind::Function, Kind::Method, Kind::Class];
    let calls = file
        .calls
        .iter()
        .map(|c| {
            // A dropped receiver proves nothing: `f().strip` is no module
            // `strip` (`callee-name-chains` D4).
            if c.callee_is_locally_bound || c.receiver_is_expression {
                return None;
            }
            // The head is a declaration of an enclosing block: its own
            // definition, never the module scope (`javascript-resolver` D9).
            if let Some(qn) = &c.local_def_qn {
                let mut segs = c.callee_name.split('.');
                segs.next();
                return kind_in(steps(cx, def_val(file, qn)?, segs), &callable);
            }
            if let Some(class) = &c.self_class_qn {
                let (_, m) = c.callee_name.split_once('.')?;
                return receiver(cx, file, class, m);
            }
            let site = Site::new(&c.scope_qn, c.scope_line, c.class_first, c.site_line);
            kind_in(value(cx, file, site, &c.callee_name), &callable)
        })
        .collect();
    let mut import = |i: &Import| {
        let f = cx.import_file(file, i)?;
        cx.view().facts(&f).map(|f| module_of(&f))
    };
    let imports = file.imports.iter().map(&mut import).collect();
    let scoped_imports = file.scoped_imports.iter().map(&mut import).collect();
    let reads = file
        .reads
        .iter()
        .map(|r| {
            let site = Site::new(&r.scope_qn, r.scope_line, r.class_first, r.site_line);
            kind_in(value(cx, file, site, &r.name), &[Kind::Variable])
        })
        .collect();
    let bases = file
        .defs
        .iter()
        .map(|d| {
            d.bases
                .iter()
                .map(|b| kind_in(value(cx, file, base_site(file, d), b), &[Kind::Class]))
                .collect()
        })
        .collect();
    Resolution {
        calls,
        imports,
        scoped_imports,
        reads,
        bases,
    }
}

#[cfg(test)]
mod def_scope_tests {
    use super::*;

    /// def-scope-one-owner D3: the old first-dot cut gave `t.index.f` here.
    #[test]
    fn top_qn_follows_def_scope() {
        let f = |path: &str, module_qn: &str| FileFacts {
            path: path.into(),
            module_qn: module_qn.into(),
            ..FileFacts::default()
        };
        assert_eq!(top_qn(&f("index.index.ts", "t.index.index"), "f"), "t.index.index.f");
        assert_eq!(top_qn(&f("src/index.ts", "t.src.index"), "f"), "t.src.f");
        assert_eq!(top_qn(&f("index.ts", "index"), "f"), "f");
    }
}
