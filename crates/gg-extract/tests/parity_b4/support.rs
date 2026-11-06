//! Helpers that mirror the upstream test helpers (`has_def`, `has_call`, ... of
//! `tests/test_extraction.c`) over `FileFacts`, and the case table type for
//! batch B4. Copied in minimal form from `tests/parity/support.rs`, whose `Lang`
//! enum names only Python and TypeScript.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{Def, FileFacts, QnCtx, extract};

/// `extract(src, lang, proj, path)` of upstream. The language comes from the
/// path (the port selects the grammar by extension).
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

pub enum Disp {
    /// Ported: the closure holds the upstream snippet and assertions.
    Port(Box<dyn Fn()>),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the
    /// upstream assertion that justifies it.
    Na(char, &'static str),
}

pub struct Case {
    /// Unique, stable: `<prefix>:<line>` of the upstream TEST block, plus `#<row>` for table rows.
    pub id: String,
    pub name: &'static str,
    /// The language row of the case.
    pub lang: &'static str,
    pub disp: Disp,
}

pub fn port(id: &str, name: &'static str, lang: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Port(Box::new(f)),
    }
}

pub fn na(id: &str, name: &'static str, lang: &'static str, letter: char, why: &'static str) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Na(letter, why),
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
