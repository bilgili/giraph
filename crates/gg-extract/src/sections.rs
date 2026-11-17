//! The outline rule of a document (`add-rationale-and-section-nodes` D2):
//! one `Section` def per named heading, with the heading path as its QN.
//!
//! # Design note
//!
//! Owner of the outline. Seam in: the headings of a file in document order,
//! each `(level, name, line)`; each row owns its heading syntax and its
//! level rule (`markdown`, `rst`). Seam out: `Section` defs in
//! `FileFacts::defs` with a span, a parent QN, and an ordinal signature;
//! `graph::build` owns the node keys and the `CONTAINS` / `DEFINES` edges.

use std::collections::HashMap;

use crate::ExtractCtx;
use crate::defs::{last_line, lines_hash, qn_safe_segment};
use crate::facts::Def;

/// One heading as a row reads it. An empty `name` gives no def.
pub(crate) struct Heading {
    pub level: u32,
    pub name: String,
    /// 1-based line of the heading.
    pub line: u32,
}

/// The signature of the `n`-th def (1-based) with one QN: `""`, then `#2`, `#3`, ...
pub(crate) fn ordinal(n: usize) -> String {
    if n <= 1 { String::new() } else { format!("#{n}") }
}

/// Pushes one `Section` def per named heading (D2). A heading with an empty
/// name is no heading here: it ends no span and parents no sub-heading.
pub(crate) fn outline(ctx: &mut ExtractCtx, headings: &[Heading]) {
    let named: Vec<&Heading> = headings.iter().filter(|h| !h.name.is_empty()).collect();
    let last = last_line(ctx.src);
    // Named ancestors: (level, path inside the file, QN).
    let mut stack: Vec<(u32, String, String)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (i, h) in named.iter().enumerate() {
        let end = named[i + 1..]
            .iter()
            .find(|n| n.level <= h.level)
            .map_or(last, |n| n.line - 1)
            .max(h.line);
        while stack.last().is_some_and(|(l, _, _)| *l >= h.level) {
            stack.pop();
        }
        let seg = qn_safe_segment(&h.name);
        let (path, parent) = match stack.last() {
            Some((_, p, q)) => (format!("{p}.{seg}"), Some(q.clone())),
            None => (seg, None),
        };
        let qn = ctx.fqn(Some(&path));
        let n = seen.entry(qn.clone()).or_default();
        *n += 1;
        ctx.facts.defs.push(Def {
            label: "Section".into(),
            name: h.name.clone(),
            qn: qn.clone(),
            start_line: h.line,
            end_line: end,
            signature: ordinal(*n),
            parent,
            bases: Vec::new(),
            decorators: Vec::new(),
            return_type: None,
            type_refs: Vec::new(),
            references: Vec::new(),
            exported: true,
            body_hash: lines_hash(ctx.src, h.line, end),
        });
        stack.push((h.level, path, qn));
    }
}
