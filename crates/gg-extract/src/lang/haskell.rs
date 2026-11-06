//! `haskell` (batch B5): upstream row `CBM_LANG_HASKELL` and its branches
//! (codebase-memory-mcp @ d4980ad7570b, MIT). Grammar: crate
//! `tree-sitter-haskell` 0.24.1.
//!
//! - Definitions: `signature` makes no function; a `function` without a `name`
//!   field is named by its first `variable` or `name` child
//!   (`cbm_resolve_func_name` extract_defs.c:742, 509,
//!   `resolve_haskell_func_name` extract_defs.c:420).
//! - Calls: `extract_fp_callee` (extract_calls.c:1604, 368).
//! - Imports: `parse_haskell_imports` (extract_imports.c:3840, 1826).
//! - Conditional compilation: the scanner parses the first branch of an
//!   `#if` group only, so every further branch is extracted as a view
//!   (`cbm_lang_needs_cpp_branch_views` cpp_branch_views.c:13,
//!   `extract_cpp_branch_views` cbm.c:3392, `cpp_view_drop_seen` cbm.c:3340).
//! - Not ported: the value usages (`is_reference_node` extract_usages.c:124,
//!   `haskell_binding_nodes` extract_usages.c:485; design D4), the enclosing
//!   function kinds and module parents (helpers.c:908, 1590: they gate test
//!   definitions and module variables, and the root is not a module parent),
//!   and the process-spawn table (spawn_patterns.c:357; no spawn edges in v1).

use tree_sitter::Node;

use super::common::{children, fp_callee};
use crate::ExtractCtx;
use crate::imports::generic_import;
use crate::spec::{LangHooks, LangSpec};

/// `cbm_resolve_func_name` for Haskell (extract_defs.c:742, 509).
fn func_name(node: Node) -> Option<Node> {
    if node.kind() == "signature" {
        return None;
    }
    if let Some(n) = node.child_by_field_name("name") {
        return Some(n);
    }
    if node.kind() != "function" {
        return None;
    }
    // `resolve_haskell_func_name` (extract_defs.c:420).
    let head = node.named_child(0)?;
    if matches!(head.kind(), "variable" | "name") {
        return Some(head);
    }
    let v = head.named_child(0)?;
    matches!(v.kind(), "variable" | "name").then_some(v)
}

/// `parse_haskell_imports` (extract_imports.c:1826): `import` nodes under the
/// root or under its `imports` container.
fn parse_imports(ctx: &mut ExtractCtx) {
    for node in children(ctx.root) {
        match node.kind() {
            "import" => generic_import(ctx, node),
            "imports" => {
                for child in children(node) {
                    if child.kind() == "import" {
                        generic_import(ctx, child);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `CBM_CPP_BRANCH_VIEWS_MAX` (cpp_branch_views.h:21).
const VIEWS_MAX: usize = 3;
/// `CPP_NEST_MAX` (cpp_branch_views.c:11).
const NEST_MAX: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Code,
    Start,
    Else,
    End,
}

/// `cpp_line_kind` (cpp_branch_views.c:23): a conditional directive is a `#`
/// in column 0, optional blanks, then the directive word.
fn line_kind(line: &[u8]) -> LineKind {
    if line.first() != Some(&b'#') {
        return LineKind::Code;
    }
    let mut p = 1;
    while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
        p += 1;
    }
    let mut w = p;
    while w < line.len() && (line[w].is_ascii_alphanumeric() || line[w] == b'_') {
        w += 1;
    }
    match &line[p..w] {
        b"if" | b"ifdef" | b"ifndef" => LineKind::Start,
        b"else" | b"elif" | b"elifdef" | b"elifndef" => LineKind::Else,
        b"endif" => LineKind::End,
        _ => LineKind::Code,
    }
}

/// The lines of the source: `(start, end)` without the newline
/// (`cpp_line_end`, cpp_branch_views.c:48).
fn lines(src: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let end = src[pos..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(src.len(), |i| pos + i);
        out.push((pos, end));
        pos = end + 1;
    }
    out
}

#[derive(Clone, Copy)]
struct Frame {
    group: usize,
    branch: usize,
    outer: bool,
}

#[derive(Default)]
struct Nest {
    frames: Vec<Frame>,
    overflow: usize,
    next: usize,
}

impl Nest {
    /// `cpp_nest_step` (cpp_branch_views.c:72): track one line. Returns the
    /// innermost tracked group when the line is one of its `#else` lines.
    fn step(&mut self, kind: LineKind, active: bool) -> Option<Frame> {
        match kind {
            LineKind::Start => {
                if self.frames.len() < NEST_MAX && self.overflow == 0 {
                    self.frames.push(Frame {
                        group: self.next,
                        branch: 0,
                        outer: active,
                    });
                } else {
                    self.overflow += 1;
                }
                self.next += 1;
                None
            }
            LineKind::Else => {
                if self.overflow > 0 {
                    return None;
                }
                let top = self.frames.last_mut()?;
                top.branch += 1;
                Some(*top)
            }
            LineKind::End => {
                if self.overflow > 0 {
                    self.overflow -= 1;
                } else {
                    self.frames.pop();
                }
                None
            }
            LineKind::Code => None,
        }
    }
}

/// `cpp_group_branches` (cpp_branch_views.c:98): the branch count per group.
fn group_branches(src: &[u8], lines: &[(usize, usize)]) -> Vec<usize> {
    let groups = lines
        .iter()
        .filter(|(s, e)| line_kind(&src[*s..*e]) == LineKind::Start)
        .count();
    let mut branches = vec![1; groups];
    let mut nest = Nest::default();
    for (s, e) in lines {
        if let Some(f) = nest.step(line_kind(&src[*s..*e]), true) {
            branches[f.group] = f.branch + 1;
        }
    }
    branches
}

/// `cbm_cpp_branch_view_count` (cpp_branch_views.c:130) and
/// `cbm_cpp_branch_view` (cpp_branch_views.c:157): the views of the source.
/// A view keeps the bytes and lines. The branch it selects in every group
/// stays; the other branches and all conditional lines become spaces. View
/// `v` selects branch `min(v, branches - 1)` of a group with two or more
/// branches.
fn source_views(src: &[u8]) -> Vec<Vec<u8>> {
    let lines = lines(src);
    let branches = group_branches(src, &lines);
    let most = branches.iter().copied().max().unwrap_or(1).max(1);
    let views = (most - 1).min(VIEWS_MAX);
    (1..=views)
        .map(|view| {
            let mut buf = src.to_vec();
            let mut nest = Nest::default();
            for (s, e) in &lines {
                // `cpp_view_keeps` (cpp_branch_views.c:145).
                let kept = match nest.frames.last() {
                    None => true,
                    Some(top) => {
                        let nb = branches[top.group];
                        let kept_branch = if nb >= 2 { view.min(nb - 1) } else { 0 };
                        top.outer && top.branch == kept_branch
                    }
                };
                let kind = line_kind(&src[*s..*e]);
                nest.step(kind, kept);
                if kind != LineKind::Code || !kept {
                    for b in &mut buf[*s..*e] {
                        if *b != b'\r' {
                            *b = b' ';
                        }
                    }
                }
            }
            buf
        })
        .collect()
}

static HOOKS: LangHooks = LangHooks {
    import: Some(parse_imports),
    callee: Some(fp_callee),
    func_name: Some(func_name),
    source_views: Some(source_views),
    ..LangHooks::NONE
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_haskell::LANGUAGE.into()),
    hooks: &HOOKS,
    version: 2,
    ..crate::rows::HASKELL
};

crate::plugin::register_row!(PLUGIN, SPEC);
