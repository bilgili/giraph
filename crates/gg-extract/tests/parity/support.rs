//! Helpers that mirror the upstream test helpers (`has_def`, `has_call`, ...
//! of `tests/test_extraction.c`) over `FileFacts`, and the case table type.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gg_extract::{Def, FileFacts, Import, PyNsDefKind, PyNsKind, PyNsReason, PyNsSequence, QnCtx, extract};

/// `extract(src, lang, proj, path)` of upstream. The upstream tests pass the
/// project as `proj`; the port passes it through `QnCtx` (design D4).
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

pub fn count_calls_named(f: &FileFacts, callee: &str) -> usize {
    f.calls.iter().filter(|c| c.callee_name == callee).count()
}

/// Substring match on the module path, as upstream `has_import`.
pub fn has_import(f: &FileFacts, path_substr: &str) -> bool {
    f.imports.iter().any(|i| i.module_path.contains(path_substr))
}

pub fn import_by_local<'a>(f: &'a FileFacts, local: &str) -> Option<&'a Import> {
    f.imports.iter().find(|i| i.local_name == local)
}

/// The one def with this QN; `None` when there is none or more than one.
pub fn pyn_def<'a>(f: &'a FileFacts, qn: &str) -> Option<&'a Def> {
    let mut it = f.defs.iter().filter(|d| d.qn == qn);
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

pub fn pyn_def_count(f: &FileFacts, qn: &str) -> usize {
    f.defs.iter().filter(|d| d.qn == qn).count()
}

/// Calls of `callee` whose enclosing function is exactly `caller_qn`.
pub fn pyn_calls(f: &FileFacts, callee: &str, caller_qn: &str) -> usize {
    f.calls
        .iter()
        .filter(|c| c.callee_name == callee && c.enclosing_func_qn == caller_qn)
        .count()
}

pub fn pyn_defs_unique(f: &FileFacts) -> bool {
    f.defs.iter().all(|d| pyn_def_count(f, &d.qn) == 1)
}

fn qn_ends_with_func(qn: &str, func: &str) -> bool {
    qn.len() > func.len() && qn.ends_with(func) && qn.as_bytes()[qn.len() - func.len() - 1] == b'.'
}

/// Calls of exactly `callee` whose enclosing QN ends with `.<func>`.
pub fn count_calls_in_func(f: &FileFacts, callee: &str, func: &str) -> usize {
    f.calls
        .iter()
        .filter(|c| c.callee_name == callee && qn_ends_with_func(&c.enclosing_func_qn, func))
        .count()
}

pub fn find_def<'a>(f: &'a FileFacts, name: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.name == name)
}

pub fn find_def_labeled<'a>(f: &'a FileFacts, label: &str, name: &str) -> Option<&'a Def> {
    f.defs.iter().find(|d| d.label == label && d.name == name)
}

/// Grammar of the case (design D4, tasks 6.1). `Js` rows are listed in the
/// inventory as out of scope: no linked grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Py,
    Ts,
    Tsx,
}

pub enum Disp {
    /// Ported: the closure holds the upstream snippet and assertions.
    Port(Box<dyn Fn()>),
    /// Not applicable: reason letter `a`, `b`, or `c` (design D4) and the
    /// upstream assertion that justifies it.
    Na(char, &'static str),
    /// The port fails the case. The id names the bug in PARITY.md.
    #[allow(dead_code)] // no open parity bug; the FAIL process in PARITY.md uses it
    Bug(&'static str, Box<dyn Fn()>),
}

pub struct Case {
    /// Unique, stable: `<file stem>:<line>` of the TEST block, plus `#<row>` for table rows.
    pub id: String,
    pub name: &'static str,
    pub lang: Lang,
    pub disp: Disp,
}

pub fn port(id: &str, name: &'static str, lang: Lang, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Port(Box::new(f)),
    }
}

pub fn na(id: &str, name: &'static str, lang: Lang, letter: char, why: &'static str) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Na(letter, why),
    }
}

#[allow(dead_code)] // no open parity bug; the FAIL process in PARITY.md uses it
pub fn bug(id: &str, name: &'static str, lang: Lang, bug_id: &'static str, f: impl Fn() + 'static) -> Case {
    Case {
        id: id.to_owned(),
        name,
        lang,
        disp: Disp::Bug(bug_id, Box::new(f)),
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

/// One expected `CBMPyNamespaceFact` of upstream: kind, local name, module name, member name, and
/// a detail string (`def=`, `flags=`, `rel=`, `reason=`, `seq=`, `names=` joined by `;`). `"*"`
/// marks a field the upstream test does not assert.
pub type NsFact = (&'static str, &'static str, &'static str, &'static str, &'static str);

/// An `NsFact` rendered from the extractor output.
pub type RenderedNsFact = (String, String, String, String, String);

/// Render `f.py_namespace` in the `NsFact` shape. The detail string lists every set field as
/// `key=value` joined by `;` (`def=`, `flags=` and `rel=` on imports, `reason=`, `seq=`, `names=`
/// joined by `|`).
pub fn py_namespace(f: &FileFacts) -> Option<Vec<RenderedNsFact>> {
    let kind = |k: PyNsKind| match k {
        PyNsKind::OwnDef => "OWN_DEF",
        PyNsKind::ImportModule => "IMPORT_MODULE",
        PyNsKind::ImportName => "IMPORT_NAME",
        PyNsKind::ImportStar => "IMPORT_STAR",
        PyNsKind::Shadow => "SHADOW",
        PyNsKind::Delete => "DELETE",
        PyNsKind::Unknown => "UNKNOWN",
        PyNsKind::AllSet => "ALL_SET",
        PyNsKind::AllAppend => "ALL_APPEND",
        PyNsKind::AllUnknown => "ALL_UNKNOWN",
        PyNsKind::AllDelete => "ALL_DELETE",
    };
    let reason = |r: PyNsReason| match r {
        PyNsReason::None => None,
        PyNsReason::Value => Some("value"),
        PyNsReason::Decorated => Some("decorated"),
        PyNsReason::UnprovenClass => Some("unproven_class"),
        PyNsReason::Compound => Some("compound"),
        PyNsReason::Effect => Some("effect"),
        PyNsReason::Unsupported => Some("unsupported"),
        PyNsReason::Parse => Some("parse"),
    };
    let facts = f
        .py_namespace
        .facts
        .iter()
        .map(|n| {
            let mut d: Vec<String> = Vec::new();
            match n.def_kind {
                PyNsDefKind::None => {}
                PyNsDefKind::Function => d.push("def=function".into()),
                PyNsDefKind::Class => d.push("def=class".into()),
            }
            if matches!(
                n.kind,
                PyNsKind::ImportModule | PyNsKind::ImportName | PyNsKind::ImportStar
            ) {
                d.push(format!("flags={}", if n.binds_root { "binds_root" } else { "0" }));
                if n.relative_level > 0 {
                    d.push(format!("rel={}", n.relative_level));
                }
            }
            if let Some(r) = reason(n.reason) {
                d.push(format!("reason={r}"));
            }
            match n.sequence {
                PyNsSequence::None => {}
                PyNsSequence::List => d.push("seq=list".into()),
                PyNsSequence::Tuple => d.push("seq=tuple".into()),
            }
            if matches!(n.kind, PyNsKind::AllSet | PyNsKind::AllAppend | PyNsKind::AllDelete) {
                d.push(format!("names={}", n.names.join("|")));
            }
            let s = |o: &Option<String>| o.clone().unwrap_or_default();
            (
                kind(n.kind).to_owned(),
                s(&n.local_name),
                s(&n.module_name),
                s(&n.member_name),
                d.join(";"),
            )
        })
        .collect();
    Some(facts)
}

/// Assert the namespace facts of `f` equal `want`, with `"*"` as a wildcard. The detail field
/// compares by components: every `;`-separated component of `want` must appear in the rendered
/// detail, because upstream asserts only some fields of a fact.
pub fn expect_ns(f: &FileFacts, want: &[NsFact]) {
    let got = py_namespace(f).expect("py_namespace renders every Python file");
    assert_eq!(got.len(), want.len(), "fact count");
    let eq = |g: &str, w: &str| w == "*" || g == w;
    let detail = |g: &str, w: &str| w == "*" || w.split(';').all(|c| g.split(';').any(|x| x == c));
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(
            eq(&g.0, w.0) && eq(&g.1, w.1) && eq(&g.2, w.2) && eq(&g.3, w.3) && detail(&g.4, w.4),
            "fact {i}: got {g:?}, want {w:?}"
        );
    }
}

/// Notes for the cases that port only part of the upstream assertions. The omitted part is out of
/// scope (no grammar), dropped (design D4), or C memory internals. Empty for a full port.
pub fn note(id: &str) -> &'static str {
    match id {
        "ext:204" => "arena byte budget omitted (c)",
        "ext:1470" => "`field_types` assertions omitted (a)",
        "ext:3450" => "`docstring` assertion omitted (a)",
        "ext:4286" => "Svelte, HTML, Astro hosts omitted (no grammar)",
        "ext:4984" => "`route_path`, `route_method` assertions omitted (a)",
        "ext:5051" => "`is_recursive` assertion omitted (a)",
        "ext:9019" => "`variants` assertion omitted (a), JSON row omitted (no grammar)",
        "ext:9612" => "`is_test` assertions omitted (a)",
        "ext:12039" => "`error_ranges`, `error_region_count` omitted (a); fork isolation omitted (c)",
        "ext:12126" => "usage site bytes omitted (a); fork isolation omitted (c)",
        "ext:12390" => "hand-built C context omitted (c); JavaScript half omitted (no grammar)",
        "imp:1274" => "compaction and arena address checks omitted (c)",
        _ => "",
    }
}
