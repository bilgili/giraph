//! Port of the parse-coverage signal of upstream `internal/cbm/cbm.c`
//! (codebase-memory-mcp @ d4980ad7570b, MIT): `parse_incomplete` (#963) and
//! the error-region helpers it shares with the C-family rescues.
//!
//! # Design note
//!
//! Owner: this module. `extract_with` asks it once, after every pass (cbm.c:4518).
//! Inputs that only some rows have cross the seam as data on the context:
//! `ExtractCtx::macros` (the `Macro` defs of the C preprocessor rows, which v1
//! drops from the facts) and `ExtractCtx::pp_line_map` (the Phase 2 line map
//! of the C, C++, and CUDA second pass). A row without them gets the generic
//! steps only, as upstream does.

use tree_sitter::Node;

use crate::facts::Def;

/// `CBM_MAX_ERROR_REGIONS` (cbm.c:1467).
pub(crate) const MAX_ERROR_REGIONS: usize = 256;

/// `CBM_LINE_PP_PARSED` / `CBM_LINE_NO_CODE` (cbm.c:1667).
pub(crate) const LINE_PP_PARSED: u8 = 1;
pub(crate) const LINE_NO_CODE: u8 = 2;

/// `cbm_error_regions_t` (cbm.c:1468): 1-based line ranges and the count the
/// cap threw away.
#[derive(Default)]
pub(crate) struct Regions {
    pub(crate) ranges: Vec<(u32, u32)>,
    pub(crate) dropped: usize,
}

impl Regions {
    /// `cbm_error_regions_push` (cbm.c:1475): an exact repeat of the last
    /// range is dropped before the cap check.
    pub(crate) fn push_node(&mut self, n: Node) {
        let (s, e) = (n.start_position(), n.end_position());
        let start = s.row as u32 + 1;
        let mut end = e.row as u32 + 1;
        if e.column == 0 && e.row > s.row {
            end = e.row as u32;
        }
        if self.ranges.last() == Some(&(start, end)) {
            return;
        }
        self.push(start, end);
    }

    fn push(&mut self, start: u32, end: u32) {
        if self.ranges.len() >= MAX_ERROR_REGIONS {
            self.dropped += 1;
        } else {
            self.ranges.push((start, end));
        }
    }
}

/// `cbm_is_eof_terminator_miss` (cbm.c:1561).
fn is_eof_terminator_miss(n: Node, src: &[u8]) -> bool {
    if !n.is_missing() || n.start_byte() != n.end_byte() || n.end_byte() > src.len() {
        return false;
    }
    if n.end_byte() == src.len() {
        return true;
    }
    n.kind() == "\n"
        && src[n.end_byte()..]
            .iter()
            .all(|b| matches!(b, b' ' | b'\t' | 0x0b | 0x0c | b'\r'))
}

/// `cbm_walk_error_nodes` (cbm.c:1591): every top-most ERROR or MISSING node
/// below `root`, in source order, through a cursor (no recursion).
pub(crate) fn walk_error_nodes<'t>(root: Node<'t>, src: &[u8], mut f: impl FnMut(Node<'t>)) {
    let mut cursor = root.walk();
    if !cursor.goto_first_child() {
        return;
    }
    let mut depth = 0usize;
    loop {
        let c = cursor.node();
        let mut descend = false;
        if c.is_missing() || c.kind() == "ERROR" {
            if !is_eof_terminator_miss(c, src) {
                f(c);
            }
        } else if c.has_error() {
            descend = true;
        }
        if descend && cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if depth == 0 {
                return;
            }
            cursor.goto_parent();
            depth -= 1;
        }
    }
}

/// `cbm_collect_error_regions` (cbm.c:1634).
pub(crate) fn collect_error_regions(root: Node, src: &[u8]) -> Regions {
    let mut r = Regions::default();
    walk_error_nodes(root, src, |n| r.push_node(n));
    r
}

/// `cbm_source_line_count` (cbm.c:1774): a `\n` ends a line; an empty buffer
/// has one line.
pub(crate) fn source_line_count(src: &[u8]) -> u32 {
    1 + src
        .iter()
        .take(src.len().saturating_sub(1))
        .filter(|b| **b == b'\n')
        .count() as u32
}

/// `cbm_line_offsets` (cbm.c:1805): `offs[k]` is where line `k + 1` starts,
/// `offs[nlines]` is the end of the source.
fn line_offsets(src: &[u8]) -> Vec<usize> {
    let lines = source_line_count(src) as usize;
    let mut offs = vec![0usize];
    for (i, b) in src.iter().enumerate() {
        if offs.len() >= lines {
            break;
        }
        if *b == b'\n' {
            offs.push(i + 1);
        }
    }
    offs.push(src.len());
    offs
}

/// `cbm_line_is_inert` (cbm.c:1825).
fn line_is_inert(src: &[u8], offs: &[usize], line: u32) -> bool {
    let nlines = offs.len() as u32 - 1;
    if line == 0 || line > nlines {
        return true;
    }
    let (mut p, end) = (offs[line as usize - 1], offs[line as usize]);
    while p < end && matches!(src[p], b' ' | b'\t' | b'\r') {
        p += 1;
    }
    if p >= end || src[p] == b'\n' {
        return true;
    }
    if src[p] == b'/' && p + 1 < end && matches!(src[p + 1], b'/' | b'*') {
        return true;
    }
    matches!(src[p], b'*' | b'#')
}

/// `cbm_regions_emit_gap` (cbm.c:1846).
fn emit_gap(out: &mut Regions, gs: u32, ge: u32, src: &[u8], offs: &[usize]) {
    if (gs..=ge).any(|l| !line_is_inert(src, offs, l)) {
        out.push(gs, ge);
    }
}

/// `cbm_region_uncovered_gaps` (cbm.c:1864): `[rs, re]` minus the lines that a
/// multi-line definition starting inside it covers.
fn uncovered_gaps<'d>(
    rs: u32,
    re: u32,
    defs: impl Iterator<Item = &'d Def>,
    src: &[u8],
    offs: &[usize],
    out: &mut Regions,
) {
    const MAX_COVER_DEFS: usize = 1024;
    let mut spans: Vec<(u32, u32)> = defs
        .filter(|d| d.label != "Module" && d.label != "Package")
        .filter(|d| d.start_line >= rs && d.start_line <= re && d.end_line > d.start_line)
        .map(|d| (d.start_line, d.end_line))
        .take(MAX_COVER_DEFS)
        .collect();
    if spans.is_empty() {
        emit_gap(out, rs, re, src, offs);
        return;
    }
    spans.sort_by_key(|s| s.0); // stable, as the upstream insertion sort
    let mut cursor = rs;
    for (s, e) in spans {
        if s > cursor {
            emit_gap(out, cursor, s - 1, src, offs);
        }
        cursor = cursor.max(e + 1);
    }
    if cursor <= re {
        emit_gap(out, cursor, re, src, offs);
    }
}

/// `cbm_identifier_char`.
fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `cbm_byte_span_is_macro_invocation` (cbm.c:2559): the span holds `NAME(`
/// for a function-like `Macro` def of the file.
fn byte_span_is_macro_invocation<'d>(
    src: &[u8],
    start: usize,
    end: usize,
    defs: impl Iterator<Item = &'d Def>,
) -> bool {
    if src.is_empty() || end > src.len() || start >= end {
        return false;
    }
    for d in defs {
        if d.label != "Macro" || d.signature.is_empty() || d.name.is_empty() {
            continue;
        }
        let n = d.name.as_bytes();
        let mut pos = start;
        while pos + n.len() <= end {
            if &src[pos..pos + n.len()] == n
                && !(pos > 0 && is_ident(src[pos - 1]))
                && !(pos + n.len() < src.len() && is_ident(src[pos + n.len()]))
            {
                let mut open = pos + n.len();
                while open < end && src[open].is_ascii_whitespace() {
                    open += 1;
                }
                if open < end && src[open] == b'(' {
                    return true;
                }
            }
            pos += 1;
        }
    }
    false
}

/// `cbm_region_inside_callable` (cbm.c:2660).
fn region_inside_callable<'d>(rs: u32, re: u32, mut defs: impl Iterator<Item = &'d Def>) -> bool {
    defs.any(|d| {
        matches!(d.label.as_str(), "Function" | "Method" | "Constructor" | "Destructor")
            && d.start_line <= rs
            && d.end_line >= re
            && d.end_line > d.start_line
    })
}

/// `cbm_build_line_offsets` (cbm.c:2600): entry `L` is where line `L` starts;
/// `line_count + 2` entries.
fn build_line_offsets(src: &[u8], line_count: u32) -> Vec<usize> {
    let mut offs = vec![src.len(); line_count as usize + 2];
    offs[0] = 0;
    offs[1] = 0;
    let mut line = 1usize;
    for (i, b) in src.iter().enumerate() {
        if *b != b'\n' {
            continue;
        }
        line += 1;
        if line > line_count as usize + 1 {
            break;
        }
        offs[line] = i + 1;
    }
    offs
}

/// `cbm_push_trimmed_run` (cbm.c:2720).
fn push_trimmed_run(out: &mut Regions, mut start: u32, mut end: u32, map: &[u8], line_count: u32) {
    while start <= end && start <= line_count && map[start as usize] & LINE_NO_CODE != 0 {
        start += 1;
    }
    while end >= start && end <= line_count && map[end as usize] & LINE_NO_CODE != 0 {
        end -= 1;
    }
    if start > end {
        return;
    }
    out.push(start, end);
}

/// `cbm_refine_regions_with_pp_lines` (cbm.c:2777): each region keeps the runs
/// of lines that the preprocessed parse did not vouch for (or that are a
/// top-level macro call, #949).
fn refine_with_pp_lines(regs: Regions, map: &[u8], src: &[u8], defs: &[&Def]) -> Regions {
    let line_count = map.len() as u32 - 2;
    let mut out = Regions {
        ranges: Vec::new(),
        dropped: regs.dropped,
    };
    let offs = build_line_offsets(src, line_count);
    let toplevel_macro_call = |line: u32| {
        byte_span_is_macro_invocation(src, offs[line as usize], offs[line as usize + 1], defs.iter().copied())
            && !region_inside_callable(line, line, defs.iter().copied())
    };
    for (rs, re) in regs.ranges {
        let (mut run_start, mut run_end) = (0u32, 0u32);
        for line in rs..=re.min(line_count) {
            if map[line as usize] & LINE_PP_PARSED != 0 && !toplevel_macro_call(line) {
                if run_start != 0 {
                    push_trimmed_run(&mut out, run_start, run_end, map, line_count);
                    run_start = 0;
                }
            } else {
                if run_start == 0 {
                    run_start = line;
                }
                run_end = line;
            }
        }
        if run_start != 0 {
            push_trimmed_run(&mut out, run_start, run_end, map, line_count);
        }
    }
    out
}

/// The parse-coverage block of `extract_file_ex_body` (cbm.c:4518): a file is
/// incomplete when an ERROR or MISSING region is left after the recovered
/// lines (#963), the lines the preprocessed parse explains (Phase 2, given
/// `pp_line_map`), and the in-body calls of a file macro (#1071) are taken
/// out, or when the region cap dropped a range.
pub(crate) fn parse_incomplete(
    root: Node,
    src: &[u8],
    defs: &[Def],
    macros: &[Def],
    pp_line_map: Option<&[u8]>,
) -> bool {
    if !root.has_error() {
        return false;
    }
    let mut regs = if root.kind() == "ERROR" {
        let mut r = Regions::default();
        r.push_node(root);
        r
    } else {
        collect_error_regions(root, src)
    };
    let all: Vec<&Def> = defs.iter().chain(macros).collect();
    // cbm_subtract_recovered_regions (cbm.c:2486).
    if !regs.ranges.is_empty() {
        let offs = line_offsets(src);
        let mut out = Regions {
            ranges: Vec::new(),
            dropped: regs.dropped,
        };
        for &(rs, re) in &regs.ranges {
            uncovered_gaps(rs, re, all.iter().copied(), src, &offs, &mut out);
        }
        regs = out;
    }
    if let Some(map) = pp_line_map {
        regs = refine_with_pp_lines(regs, map, src, &all);
    }
    // cbm_subtract_macro_invocation_regions (cbm.c:2697).
    let offs = line_offsets(src);
    let nlines = offs.len() as u32 - 1;
    regs.ranges.retain(|&(rs, re)| {
        let benign = region_inside_callable(rs, re, all.iter().copied())
            && rs != 0
            && re >= rs
            && rs <= nlines
            && byte_span_is_macro_invocation(
                src,
                offs[rs as usize - 1],
                offs[re.min(nlines) as usize],
                all.iter().copied(),
            );
        !benign
    });
    !regs.ranges.is_empty() || regs.dropped > 0
}

/// `cbm_mark_no_code_lines` (cbm.c:1688): `LINE_NO_CODE` on every blank,
/// comment-only, or directive line (with its continuation lines).
pub(crate) fn mark_no_code_lines(src: &[u8], map: &mut [u8], line_count: u32) {
    let (mut in_block, mut in_directive) = (false, false);
    let mut line = 1u32;
    let mut i = 0usize;
    while i <= src.len() && line <= line_count {
        let mut end = i;
        while end < src.len() && src[end] != b'\n' {
            end += 1;
        }
        let mut has_code = false;
        let starts_in_block = in_block;
        let mut j = i;
        while j < end {
            if in_block {
                if src[j] == b'*' && j + 1 < end && src[j + 1] == b'/' {
                    in_block = false;
                    j += 1;
                }
            } else if src[j] == b'/' && j + 1 < end && src[j + 1] == b'*' {
                in_block = true;
                j += 1;
            } else if src[j] == b'/' && j + 1 < end && src[j + 1] == b'/' {
                break;
            } else if !matches!(src[j], b' ' | b'\t' | b'\r') {
                has_code = true;
            }
            j += 1;
        }
        let text = &src[i..end];
        let first = text.iter().position(|b| !matches!(b, b' ' | b'\t'));
        let is_directive_line = first.is_some_and(|k| text[k] == b'#');
        let directive = !starts_in_block && (in_directive || is_directive_line);
        if !has_code || directive {
            map[line as usize] |= LINE_NO_CODE;
        }
        let trimmed = text
            .iter()
            .rposition(|b| !matches!(b, b' ' | b'\t' | b'\r'))
            .map(|k| text[k]);
        in_directive = directive && trimmed == Some(b'\\');
        line += 1;
        i = end + 1;
    }
}
