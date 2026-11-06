//! Helpers that mirror the upstream test helpers (`has_def`, `has_call`, ... of
//! `tests/test_extraction.c`) over `FileFacts`, and the case table type for the batch B2 suite.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{Def, FileFacts, QnCtx, extract};

/// `extract(src, lang, proj, path)` of upstream. The language comes from the file extension.
pub fn x(proj: &str, path: &str, src: &str) -> FileFacts {
    extract(path, src.as_bytes(), &QnCtx { project: proj }).unwrap_or_else(|e| panic!("{path}: extract failed: {e}"))
}

pub fn has_def(f: &FileFacts, label: &str, name: &str) -> bool {
    f.defs.iter().any(|d| d.label == label && d.name == name)
}

pub fn has_def_any(f: &FileFacts, name: &str) -> bool {
    f.defs.iter().any(|d| d.name == name)
}

pub fn count_defs_with_label(f: &FileFacts, label: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label).count()
}

pub fn count_defs_named(f: &FileFacts, label: &str, name: &str) -> usize {
    f.defs.iter().filter(|d| d.label == label && d.name == name).count()
}

/// Substring match, as upstream `has_call`.
pub fn has_call(f: &FileFacts, callee: &str) -> bool {
    f.calls.iter().any(|c| c.callee_name.contains(callee))
}

/// Substring match on the module path, as upstream `has_import`.
pub fn has_import(f: &FileFacts, path_substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(path_substr))
}

pub fn find_def<'a>(f: &'a FileFacts, name: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.name == name)
}

pub fn find_def_labeled<'a>(f: &'a FileFacts, label: &str, name: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.label == label && d.name == name)
}

pub enum Disp {
    /// Ported: the closure holds the upstream snippet and assertions.
    Port(Box<dyn Fn()>),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the upstream assertion that
    /// justifies it.
    Na(char, &'static str),
    /// The port fails the case. The id names the bug in PORTING.md.
    #[allow(dead_code)]
    Bug(&'static str, Box<dyn Fn()>),
}

pub struct Case {
    /// Unique, stable: `<file prefix>:<line>` of the TEST block, plus the row line for table rows.
    pub id: String,
    pub name: &'static str,
    /// The batch B2 language of the case (the registry name of its row).
    pub lang: &'static str,
    pub disp: Disp,
    /// What a partial port omits (reason letter in parentheses). Empty for a full port.
    pub note: &'static str,
}

impl Case {
    pub fn note(mut self, note: &'static str) -> Case {
        self.note = note;
        self
    }
}

pub fn port(id: &str, name: &'static str, lang: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Port(Box::new(f)),
        note: "",
    }
}

pub fn na(id: &str, name: &'static str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Na(letter, why),
        note: "",
    }
}

#[allow(dead_code)]
pub fn bug(id: &str, name: &'static str, lang: &'static str, bug_id: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Bug(bug_id, Box::new(f)),
        note: "",
    }
}

/// Run one case body; `Err` carries the panic text.
pub fn run(f: &dyn Fn()) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "panic".to_owned())
    })
}
