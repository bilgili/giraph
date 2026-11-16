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
//! at exactly one `NodeKey`. Bindings: the lexical function scopes of the
//! call site (`Lang::lexical`; default: definitions nested in an enclosing
//! Function, Method, or TS namespace), then the module scope (`Lang::scope`), then one member step
//! for each further dotted segment (module attribute, or a definition nested
//! in a class or namespace). No type inference: `self.x` and `obj.m` with an
//! unbound receiver stay unproven.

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
/// `FileFacts::imports[i]` (the Module node of the imported file), and
/// `bases[d][b]` to `FileFacts::defs[d].bases[b]`. A missing entry means
/// "not proven".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    pub calls: Vec<Option<Resolved>>,
    pub imports: Vec<Option<Resolved>>,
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
/// so a package may fall back to a submodule.
pub(crate) enum Lookup {
    Bound(Option<Val>),
    Unbound,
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
    /// `head` in the scopes that enclose a site, before the module scope
    /// (`slang-first-class` D5). `Unbound` falls back to `scope`. Default:
    /// the core step, the definitions nested in each enclosing Function,
    /// Method, or namespace.
    fn lexical(&mut self, file: &FileFacts, encl: &str, head: &str) -> Lookup {
        match lexical(file, encl, head) {
            Some(v) => Lookup::Bound(Some(v)),
            None => Lookup::Unbound,
        }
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

/// Definitions nested in each enclosing Function, Method, or namespace of a
/// site, innermost first. The module scope is `Lang::scope`.
fn lexical(facts: &FileFacts, encl: &str, head: &str) -> Option<Val> {
    let top = top_scope(facts);
    let mut scope = encl;
    while scope.len() > top.len() && scope.starts_with(top) {
        let is_scope = facts.defs.iter().any(|d| {
            d.qn == scope
                && matches!(
                    kind_for_label(&d.label),
                    Some(Kind::Function | Kind::Method | Kind::Module)
                )
        });
        if is_scope && let Some(v) = def_val(facts, &format!("{scope}.{head}")) {
            return Some(v);
        }
        scope = scope.rsplit_once('.')?.0;
    }
    None
}

fn member<L: Lang>(cx: &mut L, v: Val, seg: &str) -> Option<Val> {
    match v {
        Val::Module(m) => cx.attr(&m, seg, 0),
        Val::Def(d) => {
            let f = cx.view().facts(&d.key.file)?;
            def_val(&f, &format!("{}.{seg}", d.key.qn))
        }
    }
}

/// The definition a dotted name proves at a site enclosed by `encl`. The
/// Slang base walk resolves a base in another file with it
/// (`slang-member-lookup` D2 step 3).
pub(crate) fn value<L: Lang>(cx: &mut L, file: &FileFacts, encl: &str, dotted: &str) -> Option<Resolved> {
    let mut segs = dotted.split('.');
    let head = segs.next().filter(|h| !h.is_empty())?;
    let mut v = match cx.lexical(file, encl, head) {
        Lookup::Bound(v) => v?,
        Lookup::Unbound => match cx.scope(&file.path, head, 0) {
            Lookup::Bound(v) => v?,
            Lookup::Unbound => return None,
        },
    };
    for s in segs {
        v = member(cx, v, s)?;
    }
    match v {
        Val::Def(r) => Some(r),
        Val::Module(_) => None,
    }
}

fn kind_in(r: Option<Resolved>, kinds: &[Kind]) -> Option<Resolved> {
    r.filter(|r| kinds.contains(&r.key.kind))
}

/// Shared driver: a call proves a Function, Method, or Class (a constructor
/// call); an import proves the Module of the imported file; a base proves a
/// Class (Interface, Enum, and Type labels fold to Class, D2).
pub(crate) fn run<L: Lang>(cx: &mut L, file: &FileFacts) -> Resolution {
    let callable = [Kind::Function, Kind::Method, Kind::Class];
    let calls = file
        .calls
        .iter()
        .map(|c| {
            if c.callee_is_locally_bound {
                return None;
            }
            kind_in(value(cx, file, &c.enclosing_func_qn, &c.callee_name), &callable)
        })
        .collect();
    let imports = file
        .imports
        .iter()
        .map(|i| {
            let f = cx.import_file(file, i)?;
            cx.view().facts(&f).map(|f| module_of(&f))
        })
        .collect();
    let bases = file
        .defs
        .iter()
        .map(|d| {
            let encl = d.qn.rsplit_once('.').map_or("", |(s, _)| s);
            d.bases
                .iter()
                .map(|b| kind_in(value(cx, file, encl, b), &[Kind::Class]))
                .collect()
        })
        .collect();
    Resolution { calls, imports, bases }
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
