//! The C, C++, and CUDA preprocessed second pass of `extract_file_ex_body`
//! (cbm.c:3981-4425, codebase-memory-mcp @ d4980ad7570b, MIT), on the Rust
//! port of simplecpp (`gg-simplecpp`).
//!
//! # Design note
//!
//! Owner: this module, a child of `c_family`. Seam: the row hook
//! `post_extract`, which runs after the raw definitions, imports, and unified
//! walk, as upstream does. Data flow:
//!
//! 1. `preprocess_with_map` expands the source. No file is read: the header
//!    map is empty and the defines are none (upstream test runs), and the file
//!    name is the repo-relative path.
//! 2. The unified walk runs on the expanded tree and appends its calls and
//!    usages (the macro-hidden calls). Their scopes are QNs, so no line map is
//!    needed for them.
//! 3. When the raw tree has an error or the source has export-macro
//!    candidates, the definitions pass runs on the expanded tree. Each
//!    expanded def is remapped to original lines and kept only under the
//!    #961 and #1989 rules (`rescue`).
//! 4. The Phase 2 line map goes to `ExtractCtx::pp_line_map` for the coverage
//!    signal (`coverage::parse_incomplete`).
//!
//! The C language-server pass on the expanded source (cbm.c:4074) and the
//! source-origin stamps are not ported (design D4: no LSP, no call sites).

use gg_simplecpp::{EXPORT_MACRO_MAX, Options, PreprocessedSource, export_macro_candidates, preprocess_with_map};

use super::{line_contains, span_contains_callable_def};
use crate::ExtractCtx;
use crate::coverage::{self, LINE_PP_PARSED};
use crate::facts::{Call, Def, Usage};

/// The second pass (cbm.c:3999), then the first-branch projection rescue
/// (cbm.c:4432).
pub(crate) fn post_extract(ctx: &mut ExtractCtx) {
    second_pass(ctx);
    super::rescue_from_projection(ctx);
}

fn second_pass(ctx: &mut ExtractCtx) {
    let cands = export_macro_candidates(ctx.src, EXPORT_MACRO_MAX);
    let opts = Options {
        cpp_mode: ctx.spec.name != "c",
        ..Options::default()
    };
    let Some(pp) = preprocess_with_map(ctx.src, ctx.path, &opts) else {
        return;
    };
    let Some(grammar) = ctx.spec.grammar else {
        return;
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&grammar()).is_err() {
        return;
    }
    // No virtual final newline (`CBMStringInput {.., false}`, cbm.c:4024).
    let Some(pp_tree) = parser.parse(&pp.source, None) else {
        return;
    };
    let pp_root = pp_tree.root_node();
    let raw_root = ctx.root;
    let mut pp_ctx = ExtractCtx::new(
        &pp.source,
        ctx.path,
        ctx.qn,
        ctx.spec,
        pp_root,
        std::mem::take(&mut ctx.facts),
    );
    crate::unified::extract_unified(&mut pp_ctx);

    if raw_root.has_error() || !cands.is_empty() {
        let raw_regs: Vec<(u32, u32)> = coverage::collect_error_regions(raw_root, ctx.src).ranges;
        if !raw_regs.is_empty() || !cands.is_empty() {
            // The raw defs upstream holds include the Macro defs.
            pp_ctx.facts.defs.append(&mut ctx.macros);
            let defs_before = pp_ctx.facts.defs.len();
            crate::defs::extract_definitions(&mut pp_ctx);
            let facts = &mut pp_ctx.facts;
            let mut defs = std::mem::take(&mut facts.defs);
            let kept_raw = rescue(
                ctx.src,
                &mut defs,
                defs_before,
                &pp,
                &raw_regs,
                &cands,
                &mut facts.calls,
                &mut facts.usages,
            );
            // Give the kept Macro defs back to the context, in order.
            for (i, d) in defs.into_iter().enumerate() {
                if i < kept_raw && d.label == "Macro" {
                    ctx.macros.push(d);
                } else {
                    facts.defs.push(d);
                }
            }
        }
    }

    if pp_root.kind() != "ERROR" {
        ctx.pp_line_map = Some(line_map(ctx.src, &pp, pp_root));
    }
    ctx.facts = pp_ctx.facts;
}

/// The Phase 2 line map (cbm.c:4352): `LINE_NO_CODE` on the inert original
/// lines, `LINE_PP_PARSED` on each original line that an expanded line with
/// text, of the main file, and under no expanded ERROR stands for.
fn line_map(src: &[u8], pp: &PreprocessedSource, pp_root: tree_sitter::Node) -> Vec<u8> {
    let orig_lines = coverage::source_line_count(src);
    let mut map = vec![0u8; orig_lines as usize + 2];
    let exp_lines = pp.expanded_line_count;
    if exp_lines == 0 {
        return map;
    }
    coverage::mark_no_code_lines(src, &mut map, orig_lines);
    // cbm_mark_pp_error_rows (cbm.c:1757).
    let mut bad_rows = vec![false; exp_lines + 2];
    coverage::walk_error_nodes(pp_root, &pp.source, |c| {
        let (s, e) = (c.start_position().row + 1, c.end_position().row + 1);
        let hi = e.min(exp_lines);
        if s <= hi {
            bad_rows[s..=hi].fill(true);
        }
    });
    let mut eline = 1usize;
    let mut has_text = false;
    let expanded = &pp.source;
    for ci in 0..=expanded.len() {
        if ci < expanded.len() && expanded[ci] != b'\n' {
            if !matches!(expanded[ci], b' ' | b'\t' | b'\r') {
                has_text = true;
            }
            continue;
        }
        if has_text && eline <= exp_lines && !bad_rows[eline] && pp.belongs_to_main_file[eline] {
            let orig = pp.original_line_by_expanded_line[eline];
            if orig >= 1 && orig <= orig_lines {
                map[orig as usize] |= LINE_PP_PARSED;
            }
        }
        eline += 1;
        has_text = false;
    }
    map
}

/// `CBM_PP_DEF_UNMAPPED` / `CBM_PP_DEF_NO_TWIN` (cbm.c:2147).
const UNMAPPED: isize = -2;
const NO_TWIN: isize = -1;

/// `cbm_def_label_is_type` (cbm.c:2071).
fn label_is_type(label: &str) -> bool {
    matches!(label, "Class" | "Enum" | "Interface" | "Type" | "Struct" | "Union")
}

/// `cbm_def_label_is_callable` (cbm.c:2077).
fn label_is_callable(label: &str) -> bool {
    matches!(label, "Function" | "Method")
}

/// `cbm_remap_preprocessed_def` (cbm.c:2085): every line of the def must
/// belong to the main file and map to an original line.
fn remap(d: &mut Def, pp: &PreprocessedSource) -> bool {
    let (s, e) = (d.start_line as usize, d.end_line as usize);
    if s == 0 || e < s || e > pp.expanded_line_count {
        return false;
    }
    let (os, oe) = (
        pp.original_line_by_expanded_line[s],
        pp.original_line_by_expanded_line[e],
    );
    if os == 0 || oe == 0 || oe < os {
        return false;
    }
    if (s..=e).any(|l| !pp.belongs_to_main_file[l] || pp.original_line_by_expanded_line[l] == 0) {
        return false;
    }
    d.start_line = os;
    d.end_line = oe;
    true
}

/// `cbm_span_contains_type_def` (cbm.c:2032): `name` followed by `:`, `{`,
/// or `<` in the span.
fn span_contains_type_def(src: &[u8], start_line: u32, end_line: u32, name: &str) -> bool {
    let n = name.as_bytes();
    if src.is_empty() || n.is_empty() || start_line == 0 || end_line < start_line {
        return false;
    }
    let (mut span_start, mut line) = (0usize, 1u32);
    while span_start < src.len() && line < start_line {
        if src[span_start] == b'\n' {
            line += 1;
        }
        span_start += 1;
    }
    if line != start_line {
        return false;
    }
    let mut span_end = span_start;
    while span_end < src.len() && line <= end_line {
        if src[span_end] == b'\n' {
            line += 1;
        }
        span_end += 1;
    }
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut pos = span_start;
    while pos + n.len() <= span_end {
        if &src[pos..pos + n.len()] == n
            && !(pos > 0 && ident(src[pos - 1]))
            && !(pos + n.len() < src.len() && ident(src[pos + n.len()]))
        {
            let mut open = pos + n.len();
            while open < span_end && src[open].is_ascii_whitespace() {
                open += 1;
            }
            if open < span_end && matches!(src[open], b':' | b'{' | b'<') {
                return true;
            }
        }
        pos += 1;
    }
    false
}

/// `cbm_raw_def_same_site` (cbm.c:2181).
fn same_site(r: &Def, d: &Def) -> bool {
    !r.name.is_empty() && r.start_line == d.start_line && r.name == d.name && r.label == d.label
}

/// `cbm_raw_qn_held_by_other_label` (cbm.c:2192).
fn raw_qn_held_by_other_label(defs: &[Def], raw_count: usize, j: usize) -> bool {
    let r = &defs[j];
    !r.qn.is_empty() && (0..raw_count).any(|k| k != j && defs[k].qn == r.qn && defs[k].label != r.label)
}

/// `cbm_regions_overlap` (cbm.c:2208).
fn regions_overlap(regs: &[(u32, u32)], lo: u32, hi: u32) -> bool {
    regs.iter().any(|&(s, e)| s <= hi && e >= lo)
}

/// `cbm_qn_scope_len` (cbm.c:2216): the length of `<scope>` in
/// `<scope>.<name>`, or 0.
fn qn_scope_len(qn: &str, name: &str) -> usize {
    let (len, nl) = (qn.len(), name.len());
    if len <= nl + 1 || qn.as_bytes()[len - nl - 1] != b'.' || &qn[len - nl..] != name {
        return 0;
    }
    len - nl - 1
}

/// `cbm_skip_directive` (cbm.c:2252).
fn skip_directive(src: &[u8], mut i: usize, line: &mut u32) -> usize {
    while i < src.len() {
        if src[i] != b'\n' {
            i += 1;
            continue;
        }
        let mut b = i as isize - 1;
        if b >= 0 && src[b as usize] == b'\r' {
            b -= 1;
        }
        *line += 1;
        i += 1;
        if b < 0 || src[b as usize] != b'\\' {
            break;
        }
    }
    i
}

/// `cbm_skip_comment_or_literal` (cbm.c:2272).
fn skip_comment_or_literal(src: &[u8], mut i: usize, line: &mut u32) -> usize {
    let len = src.len();
    if src[i] == b'/' && i + 1 < len && src[i + 1] == b'/' {
        while i < len && src[i] != b'\n' {
            i += 1;
        }
        return i;
    }
    if src[i] == b'/' && i + 1 < len && src[i + 1] == b'*' {
        i += 2;
        while i < len && !(src[i] == b'*' && i + 1 < len && src[i + 1] == b'/') {
            *line += u32::from(src[i] == b'\n');
            i += 1;
        }
        return i + 2;
    }
    if src[i] == b'"' || src[i] == b'\'' {
        let quote = src[i];
        i += 1;
        while i < len && src[i] != quote && src[i] != b'\n' {
            i += usize::from(src[i] == b'\\');
            i += 1;
        }
        return i + 1;
    }
    i
}

/// `cbm_source_braces_close_on` (cbm.c:2300): the original text from the start
/// of `start_line` opens a brace and closes it again on `end_line`.
fn source_braces_close_on(src: &[u8], start_line: u32, end_line: u32) -> bool {
    let len = src.len();
    let (mut line, mut i) = (1u32, 0usize);
    while i < len && line < start_line {
        line += u32::from(src[i] == b'\n');
        i += 1;
    }
    let mut depth = 0i32;
    let mut line_start = true;
    while i < len && line <= end_line {
        if line_start {
            let mut k = i;
            while k < len && matches!(src[k], b' ' | b'\t') {
                k += 1;
            }
            if k < len && src[k] == b'#' {
                i = skip_directive(src, k, &mut line);
                continue;
            }
            line_start = false;
        }
        let next = skip_comment_or_literal(src, i, &mut line);
        if next != i {
            i = next;
            continue;
        }
        match src[i] {
            b'\n' => {
                line += 1;
                line_start = true;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth <= 0 {
                    return depth == 0 && line == end_line;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// `cbm_twin_ctx_t` (cbm.c:2150).
struct Twins<'a> {
    defs: &'a [Def],
    raw_count: usize,
    pp_state: &'a [isize],
    raw_regs: &'a [(u32, u32)],
    source: &'a [u8],
}

impl Twins<'_> {
    /// `cbm_misnested_raw_parent` (cbm.c:2227).
    fn raw_parent(&self, r: usize, scope_len: usize) -> Option<usize> {
        let rd = &self.defs[r];
        (0..self.raw_count).find(|&k| {
            let p = &self.defs[k];
            k != r
                && !p.qn.is_empty()
                && !p.name.is_empty()
                && label_is_type(&p.label)
                && p.start_line <= rd.start_line
                && p.end_line >= rd.end_line
                && p.qn.as_bytes() == &rd.qn.as_bytes()[..scope_len]
        })
    }

    /// `cbm_raw_parent_is_error_artifact` (cbm.c:2342).
    fn parent_is_error_artifact(&self, rp: usize, di: usize) -> bool {
        let (rp, d) = (&self.defs[rp], &self.defs[di]);
        if !regions_overlap(self.raw_regs, rp.start_line, d.start_line) {
            return false;
        }
        (self.raw_count..self.defs.len()).any(|e| {
            let ep = &self.defs[e];
            self.pp_state[e - self.raw_count] != UNMAPPED
                && ep.start_line == rp.start_line
                && ep.end_line < d.start_line
                && ep.name == rp.name
                && ep.label == rp.label
                && source_braces_close_on(self.source, ep.start_line, ep.end_line)
        })
    }

    /// `cbm_misnested_raw_twin` (cbm.c:2363).
    fn twin(&self, di: usize) -> isize {
        let d = &self.defs[di];
        if d.name.is_empty() || d.qn.is_empty() || !regions_overlap(self.raw_regs, d.start_line, d.end_line) {
            return NO_TWIN;
        }
        let d_scope = qn_scope_len(&d.qn, &d.name);
        if d_scope == 0 {
            return NO_TWIN;
        }
        for j in 0..self.raw_count {
            let r = &self.defs[j];
            if !same_site(r, d) || r.qn.is_empty() {
                continue;
            }
            let r_scope = qn_scope_len(&r.qn, &d.name);
            if r_scope <= d_scope + 1
                || r.qn.as_bytes()[d_scope] != b'.'
                || r.qn.as_bytes()[..d_scope] != d.qn.as_bytes()[..d_scope]
            {
                continue;
            }
            if let Some(rp) = self.raw_parent(j, r_scope)
                && self.parent_is_error_artifact(rp, di)
            {
                return j as isize;
            }
        }
        NO_TWIN
    }
}

/// `cbm_requalify_rule_t` (cbm.c:2168).
struct Rule {
    from: Option<String>,
    to: String,
    raw_wins: bool,
}

/// `cbm_requalify_push` (cbm.c:2166).
fn requalify_push(rules: &mut Vec<Rule>, cap: usize, from: &str, to: &str, raw_wins: bool) {
    if from.is_empty() || to.is_empty() || from == to || rules.len() >= cap {
        return;
    }
    rules.push(Rule {
        from: Some(from.to_owned()),
        to: to.to_owned(),
        raw_wins,
    });
}

/// `cbm_requalify_qn` (cbm.c:2410): the longest rule prefix replaced.
fn requalify_qn(qn: &str, rules: &[Rule], replacements_only: bool) -> String {
    let mut best: Option<(usize, usize)> = None;
    for (i, r) in rules.iter().enumerate() {
        let Some(from) = &r.from else { continue };
        if replacements_only && r.raw_wins {
            continue;
        }
        let len = from.len();
        if len > best.map_or(0, |b| b.1)
            && qn.starts_with(from.as_str())
            && matches!(qn.as_bytes().get(len), None | Some(b'.'))
        {
            best = Some((i, len));
        }
    }
    match best {
        Some((i, len)) => format!("{}{}", rules[i].to, &qn[len..]),
        None => qn.to_owned(),
    }
}

/// `cbm_requalify_result` (cbm.c:2438).
fn requalify_result(defs: &mut [Def], calls: &mut [Call], usages: &mut [Usage], rules: &mut [Rule]) {
    for r in rules.iter_mut() {
        if r.raw_wins && r.from.as_ref().is_some_and(|f| defs.iter().any(|d| &d.qn == f)) {
            r.from = None;
        }
    }
    for i in 0..rules.len() {
        if rules[i].from.is_some() && rules[i].raw_wins {
            rules[i].to = requalify_qn(&rules[i].to, rules, true);
        }
    }
    for d in defs.iter_mut() {
        d.qn = requalify_qn(&d.qn, rules, false);
        if let Some(p) = &d.parent {
            d.parent = Some(requalify_qn(p, rules, false));
        }
    }
    for c in calls.iter_mut() {
        c.enclosing_func_qn = requalify_qn(&c.enclosing_func_qn, rules, false);
    }
    for u in usages.iter_mut() {
        u.enclosing_func_qn = requalify_qn(&u.enclosing_func_qn, rules, false);
    }
}

/// `CBM_RESCUED_SPANS` (the `rescued_spans[64]` array, cbm.c:4157).
const RESCUED_SPANS: usize = 64;

/// The #961 / #1989 adoption loop (cbm.c:4095-4325) over the raw defs
/// `[0, defs_before)` and the expanded defs after them. On return `defs`
/// holds the kept raw defs, then the adopted expanded defs. Returns the count
/// of kept raw defs.
#[allow(clippy::too_many_arguments)]
fn rescue(
    source: &[u8],
    defs: &mut Vec<Def>,
    defs_before: usize,
    pp: &PreprocessedSource,
    raw_regs: &[(u32, u32)],
    cands: &[String],
    calls: &mut [Call],
    usages: &mut [Usage],
) -> usize {
    let mut superseded: Option<Vec<bool>> = (!cands.is_empty() && defs_before > 0).then(|| vec![false; defs_before]);
    let pp_count = defs.len() - defs_before;
    // cbm_prepare_preprocessed_defs (cbm.c:2398).
    let mut pp_state: Vec<isize> = (defs_before..defs.len())
        .map(|i| if remap(&mut defs[i], pp) { NO_TWIN } else { UNMAPPED })
        .collect();
    let mut twin_count = 0;
    for i in defs_before..defs.len() {
        if pp_state[i - defs_before] == UNMAPPED {
            continue;
        }
        let t = Twins {
            defs,
            raw_count: defs_before,
            pp_state: &pp_state,
            raw_regs,
            source,
        }
        .twin(i);
        if t >= 0 {
            pp_state[i - defs_before] = t;
            twin_count += 1;
        }
    }
    let mut misnested: Option<Vec<bool>> = (twin_count > 0).then(|| vec![false; defs_before]);
    let mut rules: Vec<Rule> = Vec::new();
    let mut rescued: Vec<(u32, u32)> = Vec::new();
    let mut adopted: Vec<Def> = Vec::new();

    for i in defs_before..defs.len() {
        let d = &defs[i];
        let mut adopt = false;
        let mut supersede_j: Option<usize> = None;
        let pp_twin = pp_state[i - defs_before];
        if pp_twin != UNMAPPED {
            adopt = regions_overlap(raw_regs, d.start_line, d.end_line);
            if !adopt && !cands.is_empty() && !d.name.is_empty() {
                'cands: for cand in cands {
                    for (j, r) in defs[..defs_before].iter().enumerate() {
                        if &r.name != cand {
                            continue;
                        }
                        if r.start_line <= d.end_line
                            && d.start_line <= r.end_line
                            && span_contains_type_def(source, d.start_line, d.end_line, &d.name)
                        {
                            adopt = true;
                            supersede_j = Some(j);
                            break 'cands;
                        }
                    }
                }
                if !adopt && label_is_type(&d.label) {
                    for (j, r) in defs[..defs_before].iter().enumerate() {
                        if r.name.is_empty() || r.name != d.name || label_is_type(&r.label) {
                            continue;
                        }
                        if r.start_line <= d.end_line && d.start_line <= r.end_line {
                            adopt = true;
                            supersede_j = Some(j);
                            break;
                        }
                    }
                }
                if !adopt && rescued.iter().any(|&(s, e)| d.start_line >= s && d.end_line <= e) {
                    adopt = true;
                }
            }
        }
        if adopt
            && (d.name.is_empty()
                || !line_contains(source, d.start_line as usize, &d.name)
                || (!span_contains_callable_def(source, d.start_line as usize, d.end_line as usize, &d.name)
                    && !span_contains_type_def(source, d.start_line, d.end_line, &d.name)))
        {
            adopt = false;
        }
        let mut j = 0;
        while j < defs_before && adopt {
            if Some(j) == supersede_j || superseded.as_ref().is_some_and(|s| s[j]) {
                j += 1;
                continue;
            }
            let r = &defs[j];
            if !r.qn.is_empty() && r.qn == d.qn {
                if label_is_type(&d.label)
                    && !r.name.is_empty()
                    && r.name == d.name
                    && !label_is_type(&r.label)
                    && r.start_line == d.start_line
                    && r.end_line == d.end_line
                    && let Some(s) = superseded.as_mut()
                {
                    s[j] = true;
                    j += 1;
                    continue;
                }
                adopt = false;
            }
            if adopt && j as isize != pp_twin && same_site(r, d) && !raw_qn_held_by_other_label(defs, defs_before, j) {
                adopt = false;
                requalify_push(&mut rules, pp_count, &d.qn, &r.qn, true);
            }
            j += 1;
        }
        if !adopt {
            continue;
        }
        if let (Some(sj), Some(s)) = (supersede_j, superseded.as_mut()) {
            s[sj] = true;
        }
        if pp_twin >= 0
            && let Some(m) = misnested.as_mut()
            && !m[pp_twin as usize]
        {
            let moves = rules.len();
            requalify_push(&mut rules, pp_count, &defs[pp_twin as usize].qn, &d.qn, false);
            m[pp_twin as usize] = rules.len() > moves;
        }
        if label_is_type(&d.label)
            && !d.bases.is_empty()
            && let Some(s) = superseded.as_mut()
        {
            for j in 0..defs_before {
                let r = &defs[j];
                if label_is_callable(&r.label)
                    && !r.name.is_empty()
                    && r.start_line == d.start_line
                    && r.end_line == d.end_line
                    && d.bases.contains(&r.name)
                {
                    s[j] = true;
                }
            }
        }
        if rescued.len() < RESCUED_SPANS {
            rescued.push((d.start_line, d.end_line));
        }
        adopted.push(d.clone());
    }

    defs.truncate(defs_before);
    let mut j = 0;
    defs.retain(|_| {
        let drop = superseded.as_ref().is_some_and(|s| s[j]) || misnested.as_ref().is_some_and(|m| m[j]);
        j += 1;
        !drop
    });
    let kept_raw = defs.len();
    defs.extend(adopted);
    if !rules.is_empty() {
        requalify_result(defs, calls, usages, &mut rules);
    }
    kept_raw
}
