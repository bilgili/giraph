//! `rst` (batch B8): upstream row `CBM_LANG_RST` on the generic
//! table path. Grammar: crate `tree-sitter-rst` 0.2.0.
//! Special cases: none ported from upstream (upstream refs: 0; see
//! `docs/port-status.md`). New (`add-rationale-and-section-nodes` D2): the
//! `defs_done` hook gives each `section` title to `sections::outline`. The
//! level of an adornment style (overline or not, and the adornment
//! character) is the order of its first appearance in the file, the
//! docutils rule.

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::defs::line;
use crate::helpers::node_text;
use crate::sections::{Heading, outline};
use crate::spec::{LangHooks, LangSpec};

/// `defs_done` hook: the sections of the file in document order (the
/// grammar keeps them flat under `document`), then the outline rule.
fn sections(ctx: &mut ExtractCtx, _: usize) {
    let mut styles: Vec<(bool, char)> = Vec::new();
    let mut headings = Vec::new();
    let mut stack = vec![ctx.root];
    while let Some(n) = stack.pop() {
        if n.kind() == "section" {
            let mut c = n.walk();
            let kids: Vec<Node> = n.children(&mut c).collect();
            let Some(title) = kids.iter().find(|k| k.kind() == "title") else {
                continue;
            };
            let overline = kids.first().is_some_and(|k| k.kind() == "adornment");
            let ch = kids
                .iter()
                .find(|k| k.kind() == "adornment")
                .and_then(|k| node_text(*k, ctx.src).chars().next())
                .unwrap_or(' ');
            let style = (overline, ch);
            let level = match styles.iter().position(|s| *s == style) {
                Some(i) => i,
                None => {
                    styles.push(style);
                    styles.len() - 1
                }
            };
            headings.push(Heading {
                level: u32::try_from(level).unwrap_or(u32::MAX).saturating_add(1),
                name: node_text(*title, ctx.src).trim().to_owned(),
                line: line(n.start_position().row),
            });
            continue;
        }
        let mut c = n.walk();
        let kids: Vec<Node> = n.children(&mut c).collect();
        stack.extend(kids.into_iter().rev());
    }
    outline(ctx, &headings);
}

static HOOKS: LangHooks = LangHooks {
    defs_done: Some(sections),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_rst::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::RST
};

crate::plugin::register_row!(PLUGIN, SPEC);
