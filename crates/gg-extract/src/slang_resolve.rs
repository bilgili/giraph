//! Slang resolver (`slang-first-class` D5).
//!
//! # Design note
//!
//! Owner: this module, for the proof of a Slang module import and of a call
//! through the imported modules. Seam: the shared driver `resolve::run`, with
//! the Slang `Lang::lexical` step; the resolver reads other files only
//! through the `ModuleView`, so every probe, present or absent, is a
//! dependency of the importing file.
//!
//! - [`module_file`] is the one owner of the probe order; `import_file` and
//!   `scope` both call it. Only an import whose index is in
//!   `FileFacts::slang_modules` is a module import, so an `#include` or a
//!   string import with the same text gives no probe. `a.b` is `a/b.slang`,
//!   then the same path with each `_` changed to `-`, in the directory of the
//!   importer, then in each parent directory up to the tree top; the first
//!   file with facts wins.
//! - Lookups are three-way per module: absent, one definition, more than one
//!   (overloads); `Open` is an unknown member source. Slang merges every
//!   scope into one overload set and selects by argument types
//!   (`slang-member-lookup` D1), so the resolver merges the lookups and
//!   proves a name only on exactly one definition. No scope wins.
//! - [`module_scope`] is the one owner of the module-scope rule for any file
//!   (D6): the file and the files of its module imports, merged; `Open` when
//!   the file has an open scope, an import with no file, or an imported
//!   module with open exports (`slang_scope_open`, `slang_exports_open`):
//!   those names come from files the resolver does not follow. `scope`, the
//!   namespace lookup, the base walk and the target check all call it.
//! - `lexical`: a call in a type or namespace body gets the merged candidate
//!   set of D5: the members of each facet in the file of that facet, the
//!   extension methods of the visible modules whose target type is a facet
//!   (D4), each enclosing namespace and the module scope of each visible
//!   module. The facets are the enclosing types and the closure over their
//!   bases and the bases of their visible extensions (D2); a base resolves
//!   through `resolve::value` in a context whose file names the base, and a
//!   visited set of `NodeKey` stops a cycle. A call in a top-level function
//!   falls to `scope`.
//!
//! Discarded: a probe of every directory for a unique basename. The view has
//! no listing, and a listing makes every file depend on every other file.
//! Not followed (non-goals): `__exported` re-exports, string imports, `-I`
//! search paths.

use std::sync::Arc;

use crate::resolve::{
    Lang, Lookup, Mod, ModuleView, Resolution, Resolved, Resolver, Site, Val, def_val, dir_of, join, run, top_qn,
    top_scope, value,
};
use crate::{FileFacts, Import, Kind, NodeKey, kind_for_label};

pub(crate) struct SlangResolver;

pub(crate) static SLANG_RESOLVER: SlangResolver = SlangResolver;

impl Resolver for SlangResolver {
    fn name(&self) -> &'static str {
        "slang"
    }
    fn version(&self) -> u32 {
        2
    }
    fn manifests(&self) -> &'static [&'static str] {
        &[]
    }
    /// `run`, then D8: a dotted callee whose head resolves to a type gives
    /// no proof. The core member step reads only the body of the type, not
    /// its extensions and bases; the head is the target QN without the
    /// segments after the head. Discarded: a core hook `Lang::member`.
    fn resolve(&self, file: &FileFacts, view: &mut dyn ModuleView) -> Resolution {
        let mut res = run(&mut Slang { view: &mut *view, file }, file);
        for (c, t) in file.calls.iter().zip(&mut res.calls) {
            let (Some(r), rest @ 1..) = (t.as_ref(), c.callee_name.matches('.').count()) else {
                continue;
            };
            let head = r.key.qn.rsplitn(rest + 1, '.').last().unwrap_or_default();
            let ty = |f: &FileFacts| {
                f.defs
                    .iter()
                    .any(|d| d.qn == head && kind_for_label(&d.label) == Some(Kind::Class))
            };
            if view.facts(&r.key.file).is_none_or(|f| ty(&f)) {
                *t = None;
            }
        }
        res
    }
}

struct Slang<'v, 'f> {
    view: &'v mut dyn ModuleView,
    /// The importing file: `scope` is only asked for its module scope.
    file: &'f FileFacts,
}

/// A lookup of a name: no candidate, one definition, more than one (an
/// overload counts as two), or an unknown member source (D5).
enum Found {
    Absent,
    One(Val),
    Many,
    Open,
}

impl Found {
    /// The merged candidate set of two lookups (D1). One definition that two
    /// paths find (a diamond base, a facet member in a visible module) is
    /// one candidate.
    fn and(self, o: Found) -> Found {
        match (self, o) {
            (Found::Open, _) | (_, Found::Open) => Found::Open,
            (Found::Absent, x) | (x, Found::Absent) => x,
            (Found::One(Val::Def(a)), Found::One(Val::Def(b))) if a.key == b.key => Found::One(Val::Def(a)),
            _ => Found::Many,
        }
    }
}

/// Only a `Class` or `Interface` definition is a facet (D2).
fn is_facet(r: &Resolved) -> bool {
    matches!(r.label.as_str(), "Class" | "Interface")
}

fn facet(f: Found) -> Option<Resolved> {
    match f {
        Found::One(Val::Def(r)) if is_facet(&r) => Some(r),
        _ => None,
    }
}

/// The scope of a QN: all before its last `.`.
fn parent(qn: &str) -> &str {
    qn.rsplit_once('.').map_or("", |(s, _)| s)
}

/// The definition `qn` of a file, three-way. `def_val` gives `None` both for
/// no key and for two keys; a def of that QN tells them apart.
fn find(facts: &FileFacts, qn: &str) -> Found {
    match def_val(facts, qn) {
        Some(v) => Found::One(v),
        None if facts
            .defs
            .iter()
            .any(|d| d.qn == qn && kind_for_label(&d.label).is_some_and(|k| k != Kind::Module)) =>
        {
            Found::Many
        }
        None => Found::Absent,
    }
}

/// The file of the module `text` imported from the directory `dir`, or
/// `None`. The one owner of the probe order (see the design note).
fn module_file(view: &mut dyn ModuleView, dir: &str, text: &str) -> Option<String> {
    let r = format!("{}.slang", text.replace('.', "/"));
    let r2 = r.replace('_', "-");
    let spellings: &[&String] = if r2 == r { &[&r] } else { &[&r, &r2] };
    let mut dir = dir;
    loop {
        for rel in spellings {
            let p = join(dir, rel);
            if view.facts(&p).is_some() {
                return Some(p);
            }
        }
        if dir.is_empty() {
            return None;
        }
        dir = dir_of(dir);
    }
}

/// The files of the module imports of `facts`, each once, without `facts`
/// itself; `None` when a name can come from a file the resolver does not
/// follow (D5 step 1).
fn imports(view: &mut dyn ModuleView, facts: &FileFacts) -> Option<Vec<Arc<FileFacts>>> {
    if facts.slang_scope_open {
        return None;
    }
    let mut out: Vec<Arc<FileFacts>> = Vec::new();
    for &m in &facts.slang_modules {
        let f = module_file(view, dir_of(&facts.path), &facts.imports[m].module_path).and_then(|p| view.facts(&p))?;
        if f.slang_exports_open {
            return None;
        }
        if f.path != facts.path && !out.iter().any(|g| g.path == f.path) {
            out.push(f);
        }
    }
    Some(out)
}

/// `name` at the module scope of any file (D6, see the design note).
/// ponytail: the module files are probed again per lookup (the view caches
/// facts); a per-call cache of them if lookups get slow.
fn module_scope(view: &mut dyn ModuleView, facts: &FileFacts, name: &str) -> Found {
    let Some(mods) = imports(view, facts) else {
        return Found::Open;
    };
    mods.iter().fold(find(facts, &top_qn(facts, name)), |acc, f| {
        acc.and(find(f, &top_qn(f, name)))
    })
}

/// The type of a member whose parent QN is `p` in the module `m` (D4): the
/// `Class` or `Interface` definition `p` of `m` (a body member); for an
/// extension scope, the facet that the module-scope rule of `m` gives for
/// the last segment of `p`. `None` is an unknown member source: no type, a
/// generic parameter, an open lookup.
fn target(view: &mut dyn ModuleView, m: &FileFacts, p: &str) -> Option<Resolved> {
    if let Some(r) = facet(find(m, p)) {
        return Some(r);
    }
    // A parent that is neither a facet def nor an extension scope occurs
    // only after error recovery drops a type def: an unknown member source.
    if !m.slang_extensions.iter().any(|(q, _)| q == p) {
        return None;
    }
    facet(module_scope(view, m, p.rsplit('.').next().unwrap_or(p)))
}

impl Slang<'_, '_> {
    /// A base `name` of a type in `f` whose enclosing scope is `encl`,
    /// resolved as `resolve::run` resolves a base, in a context whose file
    /// is `f` (D2 step 3).
    fn base(&mut self, f: &FileFacts, encl: &str, name: &str) -> Option<Resolved> {
        value(
            &mut Slang {
                view: &mut *self.view,
                file: f,
            },
            f,
            Site::scope(encl),
            name,
        )
        .filter(is_facet)
    }

    /// The merged candidate set of `head` for a call in the types `types`
    /// and the namespace paths `spaces` of `file` (D5).
    fn candidates(&mut self, file: &FileFacts, types: Vec<Resolved>, spaces: &[&str], head: &str) -> Found {
        let Some(mods) = imports(&mut *self.view, file) else {
            return Found::Open;
        };
        let mut found = module_scope(&mut *self.view, file, head);
        for ns in spaces {
            found = found.and(module_scope(&mut *self.view, file, &format!("{ns}.{head}")));
        }
        if types.is_empty() {
            return found;
        }
        let visible: Vec<&FileFacts> = std::iter::once(file).chain(mods.iter().map(|m| &**m)).collect();
        // The extensions with bases in the visible modules: target, module,
        // enclosing scope, bases, a qualified base (D3, D4, D8).
        let mut exts = Vec::new();
        for &m in &visible {
            for (q, bases) in m.slang_extensions.iter().filter(|(_, b)| !b.is_empty()) {
                let Some(t) = target(&mut *self.view, m, q) else {
                    return Found::Open;
                };
                exts.push((t.key, m, parent(q), bases, m.slang_qualified_bases.contains(q)));
            }
        }
        // D2: the facet walk, with D5 steps 3 and 4 for each facet.
        let mut seen: Vec<NodeKey> = Vec::new();
        let mut todo = types;
        while let Some(t) = todo.pop() {
            if seen.contains(&t.key) {
                continue;
            }
            let held;
            let f: &FileFacts = if t.key.file == file.path {
                file
            } else {
                let Some(a) = self.view.facts(&t.key.file) else {
                    return Found::Open;
                };
                held = a;
                &held
            };
            if f.slang_scope_open || f.slang_members.iter().any(|(q, n)| *q == t.key.qn && n == head) {
                return Found::Open;
            }
            // D8: a qualified base text (`N::S`) of the facet, or of a
            // visible extension of it, is an unknown member source.
            if f.slang_qualified_bases.contains(&t.key.qn) || exts.iter().any(|e| e.0 == t.key && e.4) {
                return Found::Open;
            }
            found = found.and(find(f, &format!("{}.{head}", t.key.qn)));
            // The bases of the definition and of each `extension` of it in
            // its own file: those methods count as facet members above.
            let own = f
                .defs
                .iter()
                .filter(|d| d.qn == t.key.qn && matches!(d.label.as_str(), "Class" | "Interface"))
                .map(|d| &d.bases)
                .chain(
                    f.slang_extensions
                        .iter()
                        .filter(|(q, _)| *q == t.key.qn)
                        .map(|(_, b)| b),
                )
                .flat_map(|bases| bases.iter().map(|b| (f, parent(&t.key.qn), b)));
            let ext = exts
                .iter()
                .filter(|e| e.0 == t.key)
                .flat_map(|e| e.3.iter().map(|b| (e.1, e.2, b)));
            for (bf, encl, b) in own.chain(ext) {
                let Some(r) = self.base(bf, encl, b) else {
                    return Found::Open;
                };
                todo.push(r);
            }
            seen.push(t.key);
        }
        // D4: a Method, or a member without a def, named `head` in a visible
        // module counts by its target type.
        for &m in &visible {
            let methods = m
                .defs
                .iter()
                .filter(|d| d.label == "Method" && d.name == head)
                .map(|d| {
                    (
                        d.parent.as_deref().unwrap_or_else(|| parent(&d.qn)),
                        Some(d.qn.as_str()),
                    )
                });
            let bare = m
                .slang_members
                .iter()
                .filter(|(_, n)| n == head)
                .map(|(q, _)| (q.as_str(), None));
            for (p, qn) in methods.chain(bare) {
                match (target(&mut *self.view, m, p), qn) {
                    (Some(t), _) if !seen.contains(&t.key) => {}
                    (Some(_), Some(qn)) => found = found.and(find(m, qn)),
                    _ => return Found::Open,
                }
            }
        }
        found
    }
}

impl Lang for Slang<'_, '_> {
    fn view(&mut self) -> &mut dyn ModuleView {
        &mut *self.view
    }

    /// The QN prefixes of the call scope, innermost first: a generic
    /// parameter named `head` gives no proof (D8); a Function or Method
    /// continues outward; a definition or an extension scope is a
    /// type (D2 step 1, D5 step 2), any other prefix a namespace. A call in a
    /// type or namespace gets the merged candidate set (D5); a call in a
    /// top-level function is `Unbound` and falls to `scope`.
    fn lexical(&mut self, file: &FileFacts, site: Site, head: &str) -> Lookup {
        let top = top_scope(file);
        let (mut types, mut spaces) = (Vec::new(), Vec::new());
        let mut scope = site.scope;
        while scope.len() > top.len() && scope.starts_with(top) {
            // D8: a generic parameter of any enclosing declaration shadows
            // the outer names.
            if file
                .slang_generics
                .iter()
                .any(|(q, ps)| q == scope && ps.iter().any(|p| p == head))
            {
                return Lookup::Bound(None);
            }
            let func = file
                .defs
                .iter()
                .any(|d| d.qn == scope && matches!(kind_for_label(&d.label), Some(Kind::Function | Kind::Method)));
            if !func {
                if matches!(find(file, scope), Found::Absent) && !file.slang_extensions.iter().any(|(q, _)| q == scope)
                {
                    spaces.push(scope[top.len()..].trim_start_matches('.'));
                } else {
                    let Some(t) = target(&mut *self.view, file, scope) else {
                        return Lookup::Bound(None);
                    };
                    types.push(t);
                }
            }
            let Some((outer, _)) = scope.rsplit_once('.') else {
                break;
            };
            scope = outer;
        }
        if types.is_empty() && spaces.is_empty() {
            return Lookup::Unbound;
        }
        match self.candidates(file, types, &spaces, head) {
            Found::One(v) => Lookup::Bound(Some(v)),
            _ => Lookup::Bound(None),
        }
    }

    /// `name` at the module scope of the importing file (D5 steps 1, 6, 7).
    fn scope(&mut self, _file: &str, name: &str, _depth: u32) -> Lookup {
        match module_scope(&mut *self.view, self.file, name) {
            Found::Absent => Lookup::Unbound,
            Found::One(v) => Lookup::Bound(Some(v)),
            Found::Many | Found::Open => Lookup::Bound(None),
        }
    }

    /// Not reached: `scope` never returns a module value.
    fn attr(&mut self, _m: &Mod, _name: &str, _depth: u32) -> Option<Val> {
        None
    }

    /// `run` passes an element of `file.imports`, so its address gives its
    /// index; only an index in `slang_modules` is a module import.
    fn import_file(&mut self, file: &FileFacts, i: &Import) -> Option<String> {
        let idx = file.imports.iter().position(|x| std::ptr::eq(x, i))?;
        if !file.slang_modules.contains(&idx) {
            return None;
        }
        module_file(&mut *self.view, dir_of(&file.path), &i.module_path)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::Def;

    fn def(label: &str, qn: &str, sig: &str) -> Def {
        Def {
            label: label.into(),
            name: qn.rsplit('.').next().unwrap_or(qn).into(),
            qn: qn.into(),
            start_line: 1,
            end_line: 1,
            signature: sig.into(),
            parent: None,
            bases: Vec::new(),
            decorators: Vec::new(),
            return_type: None,
            type_refs: Vec::new(),
            references: Vec::new(),
            exported: true,
            body_hash: [0; 16],
        }
    }

    /// Facts of `path`: its Module def, `defs` as `(qn, signature)` Functions,
    /// and the module imports `modules`.
    fn file(path: &str, defs: &[(&str, &str)], modules: &[&str]) -> FileFacts {
        let module_qn = path.trim_end_matches(".slang").replace('/', ".");
        let mut f = FileFacts {
            path: path.into(),
            module_qn: module_qn.clone(),
            ..FileFacts::default()
        };
        for m in modules {
            f.slang_modules.push(f.imports.len());
            f.imports.push(Import {
                local_name: (*m).into(),
                module_path: (*m).into(),
                member: None,
                is_default: false,
                type_checking_only: false,
            });
        }
        f.defs.push(def("Module", &module_qn, ""));
        f.defs.extend(defs.iter().map(|(q, s)| def("Function", q, s)));
        f
    }

    #[derive(Default)]
    struct View {
        files: BTreeMap<String, Arc<FileFacts>>,
        probes: Vec<String>,
    }

    impl View {
        fn of(files: &[FileFacts]) -> View {
            View {
                files: files.iter().map(|f| (f.path.clone(), Arc::new(f.clone()))).collect(),
                probes: Vec::new(),
            }
        }
    }

    impl ModuleView for View {
        fn facts(&mut self, path: &str) -> Option<Arc<FileFacts>> {
            self.probes.push(path.into());
            self.files.get(path).cloned()
        }
        fn manifest(&mut self, path: &str) -> Option<Arc<[u8]>> {
            self.probes.push(path.into());
            None
        }
    }

    /// `import_file` of the import with text `text` of `p`.
    fn module(v: &mut View, p: &FileFacts, text: &str) -> Option<String> {
        let i = p.imports.iter().find(|i| i.module_path == text).expect("import");
        Slang { view: v, file: p }.import_file(p, i)
    }

    #[test]
    fn module_file_probe_order() {
        let p = file("s/cam/p.slang", &[], &["common", "sib", "cam_utils", "far"]);
        let mut v = View::of(&[
            file("s/cam/sib.slang", &[], &[]),
            file("s/common.slang", &[], &[]),
            file("s/cam/cam-utils.slang", &[], &[]),
            file("far.slang", &[], &[]),
        ]);
        // sibling
        assert_eq!(module(&mut v, &p, "sib").as_deref(), Some("s/cam/sib.slang"));
        assert_eq!(v.probes, ["s/cam/sib.slang"], "no `-` variant without `_`");
        // ancestor; each absent probe is recorded
        v.probes.clear();
        assert_eq!(module(&mut v, &p, "common").as_deref(), Some("s/common.slang"));
        assert_eq!(v.probes, ["s/cam/common.slang", "s/common.slang"]);
        // `_` to `-`, after the exact spelling in the same directory
        v.probes.clear();
        assert_eq!(
            module(&mut v, &p, "cam_utils").as_deref(),
            Some("s/cam/cam-utils.slang")
        );
        assert_eq!(v.probes, ["s/cam/cam_utils.slang", "s/cam/cam-utils.slang"]);
        // the tree top
        assert_eq!(module(&mut v, &p, "far").as_deref(), Some("far.slang"));
        // absent: every directory up to the top, both spellings
        let q = file("s/cam/q.slang", &[], &["no_such"]);
        v.probes.clear();
        assert_eq!(module(&mut v, &q, "no_such"), None);
        assert_eq!(
            v.probes,
            [
                "s/cam/no_such.slang",
                "s/cam/no-such.slang",
                "s/no_such.slang",
                "s/no-such.slang",
                "no_such.slang",
                "no-such.slang"
            ]
        );
        // an import that is not a module import (an include): no probe
        let mut inc = file("s/cam/i.slang", &[], &["common"]);
        inc.slang_modules.clear();
        v.probes.clear();
        assert_eq!(module(&mut v, &inc, "common"), None);
        assert!(v.probes.is_empty());
    }

    #[test]
    fn module_file_nearer_wins() {
        let p = file("s/cam/p.slang", &[], &["common"]);
        let mut v = View::of(&[file("s/cam/common.slang", &[], &[]), file("s/common.slang", &[], &[])]);
        assert_eq!(module(&mut v, &p, "common").as_deref(), Some("s/cam/common.slang"));
    }

    /// The proven QN of `name` at the module scope of `p`; `Err(())` for
    /// `Bound(None)`, `Ok(None)` for `Unbound`.
    fn scope(v: &mut View, p: &FileFacts, name: &str) -> Result<Option<String>, ()> {
        let mut cx = Slang { view: v, file: p };
        match cx.scope(&p.path, name, 0) {
            Lookup::Bound(Some(Val::Def(r))) => Ok(Some(format!("{}:{}", r.key.file, r.key.qn))),
            Lookup::Bound(_) => Err(()),
            Lookup::Unbound | Lookup::Later => Ok(None),
        }
    }

    #[test]
    fn scope_three_way() {
        let b = file(
            "b.slang",
            &[("b.f", "(float x)"), ("b.o", "(float x)"), ("b.o", "(int x)")],
            &[],
        );
        let c = file("c.slang", &[("c.f", "()"), ("c.g", "()")], &[]);
        let mut e = file("e.slang", &[], &[]);
        e.slang_exports_open = true;
        let mut v = View::of(&[b, c, e]);
        // own definition, own overload; scenario "Own file and import of one
        // name" (`slang-member-lookup` D1): the own file does not win
        let own = file(
            "a.slang",
            &[("a.f", "()"), ("a.g", "()"), ("a.h", "(int)"), ("a.h", "(float)")],
            &["b"],
        );
        assert_eq!(scope(&mut v, &own, "g"), Ok(Some("a.slang:a.g".into())));
        assert_eq!(scope(&mut v, &own, "f"), Err(()), "a.f and b.f");
        assert_eq!(scope(&mut v, &own, "h"), Err(()));
        // one imported definition; none
        let one = file("a.slang", &[], &["c"]);
        assert_eq!(scope(&mut v, &one, "g"), Ok(Some("c.slang:c.g".into())));
        assert_eq!(scope(&mut v, &one, "dot"), Ok(None));
        // two modules define it
        let two = file("a.slang", &[], &["b", "c"]);
        assert_eq!(scope(&mut v, &two, "f"), Err(()));
        assert_eq!(scope(&mut v, &two, "g"), Ok(Some("c.slang:c.g".into())));
        // an imported overload is no proof, even with one more module
        assert_eq!(scope(&mut v, &two, "o"), Err(()));
        // an unresolved import leaves every name unproven, an own one too
        // (`slang-member-lookup` D5 step 1: the missing module can define it)
        let missing = file("a.slang", &[("a.k", "()")], &["c", "missing"]);
        assert_eq!(scope(&mut v, &missing, "g"), Err(()));
        assert_eq!(scope(&mut v, &missing, "k"), Err(()));
        // an open scope, or an imported module with open exports: no proof
        let mut open = file("a.slang", &[("a.k", "()")], &["c"]);
        open.slang_scope_open = true;
        assert_eq!(scope(&mut v, &open, "g"), Err(()));
        assert_eq!(scope(&mut v, &open, "k"), Err(()));
        let exports = file("a.slang", &[], &["c", "e"]);
        assert_eq!(scope(&mut v, &exports, "g"), Err(()));
    }
}
