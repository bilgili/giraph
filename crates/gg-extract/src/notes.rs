//! The rationale scan (`add-rationale-and-section-nodes` D3, D5): the
//! comments of a file that hold `NOTE:`, `WHY:`, `SAFETY:`, `HACK:`, or an
//! `ADR-<digits>` reference, and the definition each one annotates.
//!
//! # Design note
//!
//! Owner of the marker rule and the target rule. Seam in: the parsed tree
//! and the final defs of `extract_with`. Seam out: `FileFacts::notes` (name,
//! QN, ordinal, span of the comment group, hash, target def index);
//! `graph::build` owns the Note node key, `DEFINES`, and `ANNOTATES`. The
//! rule is grammar-neutral: a comment is an extra node whose kind contains
//! `comment`. Every rule is a function of the tree and the source bytes.

use std::collections::HashMap;

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::{line, lines_hash};
use crate::facts::Note;
use crate::kind_for_label;
use crate::sections::ordinal;

/// The version of the pass (an engine fingerprint input, D7).
pub const VERSION: u32 = 2;

/// The line markers (D3 step 5). `TODO:` is not a rationale (D4).
const MARKERS: [&str; 4] = ["NOTE", "WHY", "SAFETY", "HACK"];

/// The kinds that the lead rule skips before and inside the next statement (D5).
const SKIPPED: [&str; 6] = [
    "attribute_item",
    "inner_attribute_item",
    "attribute_list",
    "decorator",
    "annotation",
    "marker_annotation",
];

/// The comment openers that a marker line drops (D3 step 4).
const OPENERS: &[char] = &['/', '*', '!', '#', ';', '-', '%', '"', '\'', '<', '(', '{'];

fn is_comment(n: Node) -> bool {
    n.is_extra() && n.kind().contains("comment")
}

fn is_skipped(n: Node) -> bool {
    is_comment(n) || SKIPPED.contains(&n.kind())
}

/// The last line of `n`, 1-based. A node that ends at column 0 of a later
/// row (a line comment with its line end) ends on the row before.
fn end_line(n: Node) -> u32 {
    let (s, e) = (n.start_position(), n.end_position());
    if e.column == 0 && e.row > s.row {
        line(e.row - 1)
    } else {
        line(e.row)
    }
}

/// Only spaces and tabs come before `n` on its line.
fn starts_line(n: Node, src: &[u8]) -> bool {
    let at = n.start_byte();
    let from = src[..at].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    src[from..at].iter().all(|b| matches!(b, b' ' | b'\t'))
}

/// The marker names of the text of one comment group, in order of their
/// first hit, each once (D3 steps 4 to 7).
fn markers(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut hit = |name: String| {
        if !out.contains(&name) {
            out.push(name);
        }
    };
    for l in text.lines() {
        let l = l
            .trim_start_matches([' ', '\t'])
            .trim_start_matches(OPENERS)
            .trim_start_matches([' ', '\t']);
        for m in MARKERS {
            if l.strip_prefix(m).is_some_and(|r| r.starts_with(':')) {
                hit(m.to_owned());
            }
        }
    }
    let b = text.as_bytes();
    for (i, _) in text.match_indices("ADR-") {
        let digits = b[i + 4..].iter().take_while(|c| c.is_ascii_digit()).count();
        let before = i.checked_sub(1).map(|j| b[j]);
        let after = b.get(i + 4 + digits);
        if digits > 0
            && !before.is_some_and(|c| c.is_ascii_alphanumeric())
            && !after.is_some_and(|c| c.is_ascii_alphanumeric())
        {
            hit(text[i..i + 4 + digits].to_owned());
        }
    }
    out
}

/// The comment groups of the tree in document order (D3 steps 2 and 3): runs
/// of comment siblings on adjacent lines, each at the start of its line; a
/// comment that does not start its line is a group of its own. The walk does
/// not descend into a comment.
fn groups<'t>(root: Node<'t>, src: &[u8]) -> Vec<Vec<Node<'t>>> {
    let mut out: Vec<Vec<Node<'t>>> = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        let kids: Vec<Node<'t>> = n.children(&mut c).collect();
        let mut run: Vec<Node<'t>> = Vec::new();
        for k in &kids {
            if !is_comment(*k) {
                if !run.is_empty() {
                    out.push(std::mem::take(&mut run));
                }
                continue;
            }
            let joins = starts_line(*k, src)
                && run
                    .last()
                    .is_some_and(|p| starts_line(run[0], src) && end_line(*p) + 1 == line(k.start_position().row));
            if !joins && !run.is_empty() {
                out.push(std::mem::take(&mut run));
            }
            run.push(*k);
            if !starts_line(*k, src) {
                out.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
        stack.extend(kids.into_iter().rev().filter(|k| !is_comment(*k)));
    }
    out.sort_by_key(|g| g[0].start_byte());
    out
}

/// A Rust inner doc comment (`//!`, `/*!`): it documents the enclosing item,
/// so it takes the holder rule only (D5). The grammar marks it with a child;
/// a text rule would also catch the Doxygen `//!` of C++, which documents the
/// next member.
fn is_inner_doc(n: Node) -> bool {
    let mut c = n.walk();
    n.children(&mut c).any(|k| k.kind() == "inner_doc_comment_marker")
}

/// The lead target of a group that starts its line (D5 rule 1): the def that
/// begins the next statement after the group. A blank line between the group
/// and the next sibling breaks the lead, so a file or module header note
/// annotates no definition.
fn lead(last: Node, cands: &[(usize, u32, u32)]) -> Option<usize> {
    let next = last.next_named_sibling()?;
    if line(next.start_position().row) != end_line(last) + 1 {
        return None;
    }
    let mut s = Some(next);
    while let Some(n) = s
        && is_skipped(n)
    {
        s = n.next_named_sibling();
    }
    let s = s?;
    let (s0, s1) = (line(s.start_position().row), end_line(s));
    let mut c = s.walk();
    let b = s
        .named_children(&mut c)
        .find(|k| !is_skipped(*k))
        .map_or(s0, |k| line(k.start_position().row));
    cands
        .iter()
        .filter(|(_, a, _)| s0 <= *a && *a <= s1 && *a <= b)
        .min_by_key(|(i, a, e)| (*a, std::cmp::Reverse(e - a), *i))
        .map(|(i, _, _)| *i)
}

/// The holder target (D5 rule 2): the innermost def whose span holds `at`.
fn holder(at: u32, cands: &[(usize, u32, u32)]) -> Option<usize> {
    cands
        .iter()
        .filter(|(_, a, e)| *a <= at && at <= *e)
        .min_by_key(|(i, a, e)| (e - a, std::cmp::Reverse(*a), *i))
        .map(|(i, _, _)| *i)
}

/// Fills `ctx.facts.notes` (D3, D5). Runs last in `extract_with`.
pub(crate) fn scan(ctx: &mut ExtractCtx) {
    let src = ctx.src;
    let prefilter = ["NOTE:", "WHY:", "SAFETY:", "HACK:", "ADR-"];
    if !prefilter
        .iter()
        .any(|m| src.windows(m.len()).any(|w| w == m.as_bytes()))
    {
        return;
    }
    // Candidate defs: every def with a kind other than Module, as (index, start, end).
    let cands: Vec<(usize, u32, u32)> = ctx
        .facts
        .defs
        .iter()
        .enumerate()
        .filter(|(_, d)| kind_for_label(&d.label).is_some_and(|k| k != crate::Kind::Module))
        .map(|(i, d)| (i, d.start_line, d.end_line.max(d.start_line)))
        .collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut notes = Vec::new();
    for g in groups(ctx.root, src) {
        let text: Vec<String> = g
            .iter()
            .map(|n| String::from_utf8_lossy(&src[n.start_byte()..n.end_byte()]).into_owned())
            .collect();
        let names = markers(&text.join("\n"));
        if names.is_empty() {
            continue;
        }
        let (first, last) = (g[0], g[g.len() - 1]);
        let (start, end) = (line(first.start_position().row), end_line(last));
        let target = (starts_line(first, src) && !g.iter().any(|n| is_inner_doc(*n)))
            .then(|| lead(last, &cands))
            .flatten()
            .or_else(|| holder(start, &cands));
        let owner = target.map_or(&ctx.facts.module_qn, |i| &ctx.facts.defs[i].qn);
        let hash = lines_hash(src, start, end);
        for name in names {
            let qn = format!("{owner}.{name}");
            let n = seen.entry(qn.clone()).or_default();
            *n += 1;
            notes.push(Note {
                name,
                qn,
                sig: ordinal(*n),
                start_line: start,
                end_line: end,
                body_hash: hash,
                target,
            });
        }
    }
    ctx.facts.notes = notes;
}

#[cfg(test)]
mod tests {
    use super::markers;

    #[test]
    fn marker_lines_and_adr_references() {
        assert_eq!(markers("// SAFETY: x\n// NOTE: y"), ["SAFETY", "NOTE"]);
        assert_eq!(markers("/// WHY: a\n/// WHY: b"), ["WHY"]);
        assert_eq!(markers("<!-- HACK: z -->"), ["HACK"]);
        assert_eq!(markers("# see ADR-0007, and (ADR-12)."), ["ADR-0007", "ADR-12"]);
        assert!(markers("// XADR-1 ADR-1x ADR- TODO: a FIXME: b").is_empty());
        assert!(markers("// a NOTE: in a sentence").is_empty());
        assert!(markers("// note: lower case").is_empty());
    }
}
