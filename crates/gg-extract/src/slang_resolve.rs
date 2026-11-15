//! Slang resolver (`slang-first-class` D5).
//!
//! # Design note
//!
//! Owner: this module, for the proof of a Slang module import and of a call
//! through the imported modules. Seam: the shared driver `resolve::run`; the
//! resolver reads other files only through the `ModuleView`, so every probe,
//! present or absent, is a dependency of the importing file.
//!
//! - [`module_file`] is the one owner of the probe order; `import_file` and
//!   `scope` both call it. A module text that is not in
//!   `FileFacts::slang_modules` (an `#include`, a string import) gives no
//!   probe. `a.b` is `a/b.slang`, then the same path with each `_` changed
//!   to `-`, in the directory of the importer, then in each parent directory
//!   up to the tree top; the first file with facts wins.
//! - Lookups are three-way per module: absent, one definition, more than one
//!   (overloads). The file itself first, then the imported modules: one
//!   module with one definition proves the name; an import with no file makes
//!   every name not in the file unproven, as that module can define it.
//!
//! Discarded: a probe of every directory for a unique basename. The view has
//! no listing, and a listing makes every file depend on every other file.
//! Not followed (non-goals): `__exported` re-exports, string imports, `-I`
//! search paths.

use crate::resolve::{Lang, Lookup, Mod, ModuleView, Resolution, Resolver, Val, def_val, dir_of, join, run, top_qn};
use crate::{FileFacts, Import, Kind, kind_for_label};

pub(crate) struct SlangResolver;

pub(crate) static SLANG_RESOLVER: SlangResolver = SlangResolver;

impl Resolver for SlangResolver {
    fn name(&self) -> &'static str {
        "slang"
    }
    fn version(&self) -> u32 {
        1
    }
    fn manifests(&self) -> &'static [&'static str] {
        &[]
    }
    fn resolve(&self, file: &FileFacts, view: &mut dyn ModuleView) -> Resolution {
        run(&mut Slang { view, file }, file)
    }
}

struct Slang<'v, 'f> {
    view: &'v mut dyn ModuleView,
    /// The importing file: `scope` is only asked for its module scope.
    file: &'f FileFacts,
}

/// A per-module lookup of a top-level name.
enum Found {
    Absent,
    One(Val),
    Many,
}

/// The top-level definition `name` of a file, three-way. `def_val` gives
/// `None` both for no key and for two keys; a def of that QN tells them apart.
fn find(facts: &FileFacts, name: &str) -> Found {
    let qn = top_qn(facts, name);
    match def_val(facts, &qn) {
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

/// The file of the module `text` that `file` imports, or `None`. The one
/// owner of the probe order (see the design note).
fn module_file(view: &mut dyn ModuleView, file: &FileFacts, text: &str) -> Option<String> {
    if !file.slang_modules.iter().any(|m| m == text) {
        return None;
    }
    let r = format!("{}.slang", text.replace('.', "/"));
    let r2 = r.replace('_', "-");
    let spellings: &[&String] = if r2 == r { &[&r] } else { &[&r, &r2] };
    let mut dir = dir_of(&file.path);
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

impl Lang for Slang<'_, '_> {
    fn view(&mut self) -> &mut dyn ModuleView {
        &mut *self.view
    }

    /// `name` at the module scope of the importing file (D5 steps 1-3).
    /// ponytail: the module files are probed again per lookup (the view
    /// caches facts); a per-call cache of them if lookups get slow.
    fn scope(&mut self, _file: &str, name: &str, _depth: u32) -> Lookup {
        let file = self.file;
        match find(file, name) {
            Found::One(v) => return Lookup::Bound(Some(v)),
            Found::Many => return Lookup::Bound(None),
            Found::Absent => {}
        }
        let mut files: Vec<String> = Vec::new();
        for m in &file.slang_modules {
            match module_file(&mut *self.view, file, m) {
                Some(p) if !files.contains(&p) => files.push(p),
                Some(_) => {}
                None => return Lookup::Bound(None),
            }
        }
        let (mut hits, mut hit) = (0, None);
        for p in files {
            let Some(f) = self.view.facts(&p) else { continue };
            match find(&f, name) {
                Found::Absent => {}
                Found::One(v) => (hits, hit) = (hits + 1, Some(v)),
                Found::Many => hits += 2,
            }
        }
        match hits {
            0 => Lookup::Unbound,
            1 => Lookup::Bound(hit),
            _ => Lookup::Bound(None),
        }
    }

    /// The top-level definition `name` of module `m`, by the same three-way rule.
    fn attr(&mut self, m: &Mod, name: &str, _depth: u32) -> Option<Val> {
        let f = self.view.facts(m.file.as_deref()?)?;
        match find(&f, name) {
            Found::One(v) => Some(v),
            Found::Absent | Found::Many => None,
        }
    }

    fn import_file(&mut self, file: &FileFacts, i: &Import) -> Option<String> {
        module_file(&mut *self.view, file, &i.module_path)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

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
            slang_modules: modules.iter().map(|m| m.to_string()).collect(),
            ..FileFacts::default()
        };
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

    fn module(v: &mut View, importer: &FileFacts, text: &str) -> Option<String> {
        module_file(v, importer, text)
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
        // an include text is not a module import: no probe
        v.probes.clear();
        assert_eq!(module(&mut v, &p, "common.slang"), None);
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
            Lookup::Unbound => Ok(None),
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
        let mut v = View::of(&[b, c]);
        // own definition, own overload
        let own = file(
            "a.slang",
            &[("a.f", "()"), ("a.h", "(int)"), ("a.h", "(float)")],
            &["b"],
        );
        assert_eq!(scope(&mut v, &own, "f"), Ok(Some("a.slang:a.f".into())));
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
        let over = file("a.slang", &[], &["b", "c"]);
        assert_eq!(scope(&mut v, &over, "o"), Err(()));
        // an unresolved import leaves every imported name unproven
        let missing = file("a.slang", &[("a.k", "()")], &["c", "missing"]);
        assert_eq!(scope(&mut v, &missing, "g"), Err(()));
        assert_eq!(scope(&mut v, &missing, "k"), Ok(Some("a.slang:a.k".into())));
    }
}
