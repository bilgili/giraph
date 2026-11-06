//! Rust port of the C preprocessor that codebase-memory-mcp runs before its
//! second C/C++/CUDA parse: the vendored simplecpp (0BSD) and the glue in
//! `internal/cbm/preprocessor.cpp` (`cbm_preprocess_with_map`,
//! `cbm_export_macro_candidates`). See `PORTING.md`.
//!
//! The port reads no file. `#include` resolves only from
//! [`Options::headers`], an in-memory map from a path to file bytes.

mod eval;
mod macros;
mod token;

use std::collections::BTreeMap;

use macros::{Dui, Headers};
pub use token::Exhausted;
use token::{Ctx, Loc, Stream, StreamKind, TL};

/// `CBM_EXPORT_MACRO_MAX` (preprocessor.h:13).
pub const EXPORT_MACRO_MAX: usize = 32;
/// `CBM_EXPORT_MACRO_NAME_MAX` (preprocessor.h:14): a name must be shorter.
pub const EXPORT_MACRO_NAME_MAX: usize = 96;

/// The settings `cbm_preprocess_with_map` takes besides the source.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    /// `extra_defines`: `NAME=VALUE` or `NAME` (which means `NAME=1`).
    pub extra_defines: &'a [String],
    /// `include_paths`: directories searched for `#include`.
    pub include_paths: &'a [String],
    /// `cpp_mode`: `-std=c++17` when true, else `-std=c11`.
    pub cpp_mode: bool,
    /// The only files `#include` and `__has_include` can see, by path.
    pub headers: Option<&'a BTreeMap<String, Vec<u8>>>,
}

/// `CBMPreprocessedSource` (preprocessor.h:20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreprocessedSource {
    /// The expanded text.
    pub source: Vec<u8>,
    /// 1-based by expanded line (index 0 is unused and 0). The original line
    /// of each expanded line; 0 for a `#line` directive line.
    pub original_line_by_expanded_line: Vec<u32>,
    /// 1-based like the line map. True only for lines of the input file.
    pub belongs_to_main_file: Vec<bool>,
    /// Number of lines in `source` (newlines + 1).
    pub expanded_line_count: usize,
}

/// `has_preprocessor_work` (preprocessor.cpp:17). The last byte is never
/// tested, and `#if` needs a following space.
fn has_preprocessor_work(src: &[u8]) -> bool {
    if src.is_empty() {
        return false;
    }
    for i in 0..src.len() - 1 {
        if src[i] != b'#' {
            continue;
        }
        let mut j = i + 1;
        while j < src.len() && (src[j] == b' ' || src[j] == b'\t') {
            j += 1;
        }
        let rest = &src[j..];
        if rest.starts_with(b"define")
            || rest.starts_with(b"ifdef")
            || rest.starts_with(b"ifndef")
            || rest.starts_with(b"if ")
        {
            return true;
        }
    }
    false
}

/// `is_export_macro_shape` (preprocessor.cpp:59).
fn is_export_macro_shape(id: &[u8]) -> bool {
    if !id[0].is_ascii_uppercase() {
        return false;
    }
    if !id
        .iter()
        .all(|&c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
    {
        return false;
    }
    [&b"_API"[..], b"_EXPORT", b"_IMPORT", b"_DLLEXPORT", b"_DEPRECATED"]
        .iter()
        .any(|s| id.len() >= s.len() + 2 && id.ends_with(s))
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_char(c: u8) -> bool {
    is_ident_start(c) || c.is_ascii_digit()
}

/// `skip_raw_string` (preprocessor.cpp:95): the index past the closing quote,
/// or `None` when the form is not recognized.
fn skip_raw_string(s: &[u8], quote: usize) -> Option<usize> {
    let ds = quote + 1;
    let mut j = ds;
    while j < s.len() {
        let c = s[j];
        if c == b'(' {
            break;
        }
        if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b')' | b'\\') || j - ds >= 16 {
            return None;
        }
        j += 1;
    }
    if j >= s.len() || s[j] != b'(' {
        return None;
    }
    let delim = &s[ds..j];
    j += 1;
    while j < s.len() {
        if s[j] == b')' {
            let k = j + 1;
            let m = delim
                .iter()
                .zip(&s[k.min(s.len())..])
                .take_while(|(a, b)| a == b)
                .count();
            if m == delim.len() && k + m < s.len() && s[k + m] == b'"' {
                return Some(k + m + 1);
            }
        }
        j += 1;
    }
    None
}

/// `raw_string_after_prefix` (preprocessor.cpp:140): `Ok(None)` for an
/// ordinary identifier, `Err` for an unrecognized raw form.
fn raw_string_after_prefix(s: &[u8], start: usize, end: usize) -> Result<Option<usize>, ()> {
    let prefix = matches!(&s[start..end], b"R" | b"LR" | b"uR" | b"UR" | b"u8R");
    if !prefix || end >= s.len() || s[end] != b'"' {
        return Ok(None);
    }
    skip_raw_string(s, end).map(Some).ok_or(())
}

/// `skip_non_code` (preprocessor.cpp:162).
fn skip_non_code(s: &[u8], mut i: usize) -> usize {
    while i < s.len() {
        let c = s[i];
        if c == b'/' && s.get(i + 1) == Some(&b'/') {
            i += 2;
            loop {
                while i < s.len() && s[i] != b'\n' {
                    i += 1;
                }
                if i >= s.len() {
                    break;
                }
                let mut back = i as isize - 1;
                if back >= 0 && s[back as usize] == b'\r' {
                    back -= 1;
                }
                i += 1;
                if !(back >= 0 && s[back as usize] == b'\\') {
                    break;
                }
            }
        } else if c == b'/' && s.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < s.len() && !(s[i] == b'*' && s[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < s.len() { i + 2 } else { s.len() };
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < s.len() {
                if s[i] == b'\\' {
                    i += 2;
                    continue;
                }
                i += 1;
                if s[i - 1] == c {
                    break;
                }
            }
        } else {
            return i;
        }
    }
    i
}

/// Scan identifiers outside comments and literals. `f` sees each one and
/// returns false to stop. Returns false when an unrecognized raw string
/// stopped the scan.
fn scan_identifiers(s: &[u8], mut f: impl FnMut(&[u8]) -> bool) -> bool {
    let mut i = 0;
    while i < s.len() {
        i = skip_non_code(s, i);
        if i >= s.len() {
            break;
        }
        if !is_ident_start(s[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < s.len() && is_ident_char(s[i]) {
            i += 1;
        }
        match raw_string_after_prefix(s, start, i) {
            Err(()) => return false,
            Ok(Some(r)) => {
                i = r;
                continue;
            }
            Ok(None) => {}
        }
        if !f(&s[start..i]) {
            break;
        }
    }
    true
}

/// `has_export_macro_candidates` (preprocessor.cpp:219). No length gate.
fn has_export_macro_candidates(s: &[u8]) -> bool {
    let mut found = false;
    let ok = scan_identifiers(s, |id| {
        found = is_export_macro_shape(id);
        !found
    });
    ok && found
}

/// `cbm_export_macro_candidates` (preprocessor.cpp:255, 317): up to `max_out`
/// unique export-macro-shaped identifiers (ALL_CAPS ending in `_API`,
/// `_EXPORT`, `_IMPORT`, `_DLLEXPORT` or `_DEPRECATED`), in source order.
pub fn export_macro_candidates(source: &[u8], max_out: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if max_out == 0 {
        return out;
    }
    scan_identifiers(source, |id| {
        if id.len() >= EXPORT_MACRO_NAME_MAX || !is_export_macro_shape(id) {
            return true;
        }
        // The shape check makes the name ASCII.
        let name = String::from_utf8_lossy(id).into_owned();
        if out.contains(&name) {
            return true;
        }
        if out.len() >= max_out {
            return false;
        }
        out.push(name);
        true
    });
    out
}

/// `tokens_source_adjacent` (preprocessor.cpp:388).
fn tokens_source_adjacent(cx: &Ctx, prev: usize, tok: usize) -> bool {
    let (p, t) = (&cx.t[prev], &cx.t[tok]);
    if !p.mac.is_empty() || !t.mac.is_empty() || !p.loc.sameline(&t.loc) {
        return false;
    }
    if p.s.iter().any(|&c| c == b'\r' || c == b'\n') {
        return false;
    }
    p.loc.col.wrapping_add(p.s.len() as u32) == t.loc.col
}

/// `stringify_source_spacing` (preprocessor.cpp:410): `TokenList::stringify`
/// with source-adjacent tokens kept touching.
fn stringify_source_spacing(cx: &Ctx, l: &TL) -> Vec<u8> {
    let mut ret = Vec::new();
    let mut loc = Loc {
        file: 0,
        line: 1,
        col: 0,
    };
    for tok in cx.ids(l) {
        let tl = cx.t[tok].loc;
        if tl.line < loc.line || tl.file != loc.file {
            ret.extend_from_slice(format!("\n#line {} \"", tl.line).as_bytes());
            ret.extend(cx.file(tl));
            ret.extend_from_slice(b"\"\n");
            loc = tl;
        }
        while tl.line > loc.line {
            ret.push(b'\n');
            loc.line += 1;
        }
        if let Some(prev) = cx.t[tok].prev
            && cx.t[prev].loc.sameline(&tl)
            && !tokens_source_adjacent(cx, prev, tok)
        {
            ret.push(b' ');
        }
        ret.extend_from_slice(cx.s(tok));
        loc.adjust(cx.s(tok));
    }
    ret
}

/// `parse_line_directive` (preprocessor.cpp:332).
fn parse_line_directive(line: &[u8]) -> Option<(u32, &[u8])> {
    let blank = |c: &u8| *c == b' ' || *c == b'\t';
    let mut i = line.iter().take_while(|c| blank(c)).count();
    if line.get(i) != Some(&b'#') {
        return None;
    }
    i += 1;
    i += line[i..].iter().take_while(|c| blank(c)).count();
    if !line[i..].starts_with(b"line") {
        return None;
    }
    i += 4;
    if !line.get(i).is_some_and(blank) {
        return None;
    }
    i += line[i..].iter().take_while(|c| blank(c)).count();
    if !line.get(i).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut n: u64 = 0;
    while let Some(&c) = line.get(i)
        && c.is_ascii_digit()
    {
        n = n * 10 + (c - b'0') as u64;
        if n > u32::MAX as u64 {
            return None;
        }
        i += 1;
    }
    i += line[i..].iter().take_while(|c| blank(c)).count();
    if line.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let len = line[i..].iter().position(|&c| c == b'"')?;
    Some((n as u32, &line[i..i + len]))
}

/// `build_line_map` (preprocessor.cpp:434).
fn build_line_map(expanded: &[u8], main_file: &[u8]) -> (Vec<u32>, Vec<bool>) {
    let mut orig = vec![0u32];
    let mut main = vec![false];
    let mut cur_file: &[u8] = main_file;
    let mut cur_line: u32 = 1;
    for line in expanded.split(|&c| c == b'\n') {
        if let Some((n, f)) = parse_line_directive(line) {
            cur_file = f;
            cur_line = n;
            orig.push(0);
            main.push(false);
        } else {
            orig.push(cur_line);
            main.push(cur_file == main_file);
            cur_line = cur_line.saturating_add(1);
        }
    }
    (orig, main)
}

/// `cbm_preprocess_with_map` (preprocessor.cpp:473). `None` when the source
/// needs no second pass (no `#define`/`#ifdef`/`#ifndef`/`#if ` and no
/// export-macro candidate) or when simplecpp throws past `preprocess`.
/// Every error simplecpp reports itself yields an empty `source`.
///
/// A resource budget stop (see [`Exhausted`]) also yields `None`, like an
/// escaped upstream exception; use [`preprocess_checked`] to tell them apart.
pub fn preprocess_with_map(source: &[u8], filename: &str, opts: &Options) -> Option<PreprocessedSource> {
    preprocess_checked(source, filename, opts).ok().flatten()
}

/// [`preprocess_with_map`] with the budget stop as a typed `Err`.
pub fn preprocess_checked(
    source: &[u8],
    filename: &str,
    opts: &Options,
) -> Result<Option<PreprocessedSource>, Exhausted> {
    if !has_preprocessor_work(source) && !has_export_macro_candidates(source) {
        return Ok(None);
    }
    let mut defines: Vec<Vec<u8>> = opts.extra_defines.iter().map(|d| d.as_bytes().to_vec()).collect();
    // Export-macro candidates are predefined empty; a caller define wins.
    for cand in export_macro_candidates(source, EXPORT_MACRO_MAX) {
        let provided = opts
            .extra_defines
            .iter()
            .any(|d| d.split('=').next() == Some(&cand[..]));
        if !provided {
            defines.push(format!("{cand}=").into_bytes());
        }
    }
    let dui = Dui {
        defines,
        std: if opts.cpp_mode { "c++17" } else { "c11" },
        // isCpp17OrLater: getCppStdString("c11") is "", which counts as true.
        headers: Headers {
            include_paths: opts.include_paths,
            vfs: opts.headers,
            has_include: true,
        },
    };

    let mut cx = Ctx::default();
    let fname = filename.as_bytes();
    cx.files.push(fname.to_vec());
    let mut raw = TL::default();
    cx.readfile(&mut raw, &mut Stream::new(source, StreamKind::IStream), 0);
    let mut output = TL::default();
    let done = macros::preprocess(&mut cx, &mut output, raw, &dui);
    // A budget stop can be swallowed by an upstream `catch` site, so the
    // sticky flag decides, not the result.
    if let Some(e) = cx.budget.exhausted {
        return Err(e);
    }
    if done.is_err() {
        return Ok(None);
    }
    let text = stringify_source_spacing(&cx, &output);
    let (orig, main) = build_line_map(&text, fname);
    Ok(Some(PreprocessedSource {
        expanded_line_count: orig.len() - 1,
        source: text,
        original_line_by_expanded_line: orig,
        belongs_to_main_file: main,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate() {
        assert!(has_preprocessor_work(b"#define X 1\n"));
        assert!(has_preprocessor_work(b"# ifdef X\n"));
        assert!(has_preprocessor_work(b"#if X\n"));
        assert!(!has_preprocessor_work(b"#if(X)\n"));
        assert!(!has_preprocessor_work(b"#include <a.h>\nint x;\n"));
        assert!(!has_preprocessor_work(b"#"));
    }

    #[test]
    fn line_directive_parse() {
        assert_eq!(parse_line_directive(b"#line 12 \"a.c\""), Some((12, &b"a.c"[..])));
        assert_eq!(parse_line_directive(b"  # line 3 \"x\" junk"), Some((3, &b"x"[..])));
        assert_eq!(parse_line_directive(b"#line12 \"a\""), None);
        assert_eq!(parse_line_directive(b"#line 99999999999 \"a\""), None);
    }

    #[test]
    fn simplify_paths() {
        use macros::simplify_path;
        assert_eq!(simplify_path(b"a/./b/../c.h"), b"a/c.h");
        assert_eq!(simplify_path(b"a//b"), b"a/b");
        assert_eq!(simplify_path(b"../x.h"), b"../x.h");
        assert_eq!(simplify_path(b"a\\b.h"), b"a/b.h");
    }
}
