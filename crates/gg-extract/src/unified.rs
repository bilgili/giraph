//! Port of upstream `internal/cbm/extract_unified.c` (codebase-memory-mcp @
//! d4980ad7570b, MIT): the single cursor walk that carries the scope stack and
//! calls the call and usage handlers per node.
//!
//! Kept: the scope stack (function, class, lexical frames), the enclosing
//! function QN, Python parameter binding. Dropped: the node budget
//! (`CBM_WALK_MAX_NODES`, `CBM_TEST_WALK_BUDGET_NODES`; G12), and the handlers
//! that feed only dropped fields (string constants, URL builders, throws,
//! read/writes, type refs, env accesses, type assigns, string refs, YAML and
//! infra bindings), and the lexical-binding table that only feeds the dropped
//! semantic pass (`cbm_finalize_lexical_usages`).

use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::rc::Rc;

use tree_sitter::Node;

use crate::helpers::node_text;
use crate::spec::{ClassNameSite, kind_in};
use crate::{ExtractCtx, calls, usages};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    Func,
    Class,
    Lexical,
}

/// `CBMWalkScope`: one frame with the tuple it displaced.
struct Scope {
    kind: ScopeKind,
    depth: u32,
    qn: Option<String>,
    prev_func: String,
    prev_class: Option<String>,
    prev_bindings: usize,
}

/// `OS_TYPE_MAP_CAP` (extract_unified.h:26).
const OS_TYPE_MAP_CAP: usize = 64;

/// ObjectScript variable-to-class map (`os_type_map_t`, extract_unified.h:36).
/// A variable name is stored as written and found without case. The first
/// `class_base` entries (class properties) survive a method-scope reset.
#[derive(Default)]
pub struct TypeMap {
    entries: Vec<(String, String)>,
    class_base: usize,
}

impl TypeMap {
    /// `os_type_map_add` (extract_unified.c:691): insert or update; silent on overflow.
    pub fn add(&mut self, var: &str, class: &str) {
        if self.entries.len() >= OS_TYPE_MAP_CAP {
            return;
        }
        match self.entries.iter_mut().find(|e| e.0 == var) {
            Some(e) => e.1 = class.to_owned(),
            None => self.entries.push((var.to_owned(), class.to_owned())),
        }
    }

    /// The class of a variable, compared without case (`strcasecmp`).
    pub fn get(&self, var: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.0.eq_ignore_ascii_case(var))
            .map(|e| e.1.as_str())
    }

    /// `class_base_count = count`: the entries so far are class-level.
    pub fn set_class_base(&mut self) {
        self.class_base = self.entries.len();
    }

    /// Entering a method: drop the local entries, keep the class-level ones.
    pub fn reset_to_class_base(&mut self) {
        self.entries.truncate(self.class_base);
    }

    /// Entering a class: drop every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.class_base = 0;
    }
}

/// `WalkState` subset.
pub struct Walk {
    scopes: Vec<Scope>,
    pub enclosing_func_qn: String,
    pub enclosing_class_qn: Option<String>,
    /// The names of the open bindings of the function and block frames, in
    /// push order: a frame pops back to its mark.
    bindings: Vec<String>,
    /// The open bindings per name, innermost last (`javascript-resolver`
    /// D9): one lookup per call site, whatever the number of open bindings.
    by_name: HashMap<String, Vec<Binding>>,
    /// The open parameter bindings per name (no block declaration).
    param_counts: BTreeMap<String, u32>,
    /// ObjectScript variable types (`WalkState.os_type_map`); empty for every other row.
    pub type_map: TypeMap,
    /// Python scope bindings (`python-proof-coverage` D3): the `boundary`
    /// hook adds them, `extract_unified` moves them into the facts.
    pub py_scope_bindings: Vec<crate::facts::PyScopeBinding>,
    /// The range of `py_scope_bindings` that each scope node (by
    /// `Node::id`) added: two defs with one QN keep apart.
    pub py_scope_ranges: BTreeMap<usize, std::ops::Range<usize>>,
    /// Python read sites as `(name, reader QN, reader line, scope QN, scope
    /// line, class first)` (`proven-variable-reads` D3): the `pre_node` hook
    /// adds them, the set keeps one of each.
    pub py_reads: std::collections::BTreeSet<PyRead>,
    /// The Python site contexts, innermost last: the `boundary` hook pushes
    /// one for a node whose children evaluate in another context,
    /// `pop_expired` pops it with its node. The read and call hooks read the
    /// top only, so a site costs O(1) (branch review M3).
    pub py_sites: Vec<PySite>,
    /// The comprehension targets of the open `py_sites`; each site sees the
    /// prefix `..PySite::visible`.
    pub py_targets: Vec<String>,
    /// The header sites of the Python classes (re-check B1).
    pub class_sites: Vec<crate::facts::ClassSite>,
}

pub type PyRead = (String, String, u32, String, u32, bool, u32);

/// An open binding of a frame: a parameter, or a name that a block
/// declares, with the QN of its definition when the declaration gives one
/// (`javascript-resolver` D9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    Param,
    Decl(Option<String>),
}

/// A QN and the first line of the definition that has it.
pub type QnLine = (Rc<str>, u32);

/// The method context of a Python site (`python-proof-coverage` D2): the
/// direct receiver `param` names the instance or class object of `class`.
#[derive(Clone, Debug)]
pub struct PyRecv {
    pub class: Rc<str>,
    pub param: Rc<str>,
}

/// The context in which Python evaluates a site (`python-proof-coverage`
/// D3, `proven-variable-reads` D3 and D4): one owner for a call and a read.
/// The default is the module level.
#[derive(Clone, Debug, Default)]
pub struct PySite {
    /// Depth of the node that pushed the entry; it covers the descendants.
    pub depth: u32,
    /// The scope of the site; `None`: the module.
    pub scope: Option<QnLine>,
    /// The site is directly in the class body `scope`.
    pub class_first: bool,
    /// The definition that holds the site (the source of a READS edge);
    /// `None`: a module-level site, which gives no read.
    pub reader: Option<QnLine>,
    /// The parameters of the `def` whose header holds the site: they do not
    /// bind a name of the header (a default runs outside the `def`).
    pub own_params: Rc<[String]>,
    /// The end of the visible prefix of `Walk::py_targets`.
    pub visible: usize,
    /// The length of `Walk::py_targets` before this entry; its pop truncates
    /// to it.
    pub targets_mark: usize,
    /// No read in the subtree: an annotation, an import, a `match` pattern.
    pub no_read: bool,
    /// The node is a `del` target: its chain of tuples, lists, and
    /// parentheses ends at a `delete_statement`.
    pub del_target: bool,
    /// The receiver context of a method body.
    pub recv: Option<Rc<PyRecv>>,
    /// The class whose body this is (a `def` here is a method of it).
    pub class_body: Option<Rc<str>>,
    /// A `decorated_definition` with a `staticmethod` decorator.
    pub static_method: bool,
    /// The body node of the `def` or `class` whose header this is, and the
    /// entry that the body opens.
    pub body: Option<(usize, Rc<PySite>)>,
    /// The first `for_in_clause` of a comprehension: its iterable runs in
    /// the enclosing context.
    pub first_clause: Option<usize>,
}

impl Walk {
    /// `push_scope` (extract_unified.c:309).
    pub(crate) fn push(&mut self, kind: ScopeKind, depth: u32, qn: Option<String>) {
        self.scopes.push(Scope {
            kind,
            depth,
            qn: qn.clone(),
            prev_func: self.enclosing_func_qn.clone(),
            prev_class: self.enclosing_class_qn.clone(),
            prev_bindings: self.bindings.len(),
        });
        match kind {
            ScopeKind::Func => self.enclosing_func_qn = qn.unwrap_or_default(),
            ScopeKind::Class => self.enclosing_class_qn = qn,
            ScopeKind::Lexical => {}
        }
    }

    /// `pop_expired_scopes` (extract_unified.c:440).
    fn pop_expired(&mut self, depth: u32) {
        while self.scopes.last().is_some_and(|s| s.depth >= depth) {
            let f = self.scopes.pop().expect("checked non-empty");
            self.enclosing_func_qn = f.prev_func;
            self.enclosing_class_qn = f.prev_class;
            while self.bindings.len() > f.prev_bindings {
                let name = self.bindings.pop().expect("checked length");
                let b = self.by_name.get_mut(&name).and_then(Vec::pop);
                if b == Some(Binding::Param)
                    && let Some(c) = self.param_counts.get_mut(&name)
                {
                    *c = c.saturating_sub(1);
                }
            }
        }
        while self.py_sites.last().is_some_and(|s| s.depth >= depth) {
            let s = self.py_sites.pop().expect("checked non-empty");
            self.py_targets.truncate(s.targets_mark);
        }
    }

    /// `py_nearest_scope_qn` (extract_unified.c:924): the nearest function or
    /// class frame QN.
    pub fn nearest_func_or_class_qn(&self) -> Option<String> {
        self.scopes
            .iter()
            .rev()
            .find(|f| matches!(f.kind, ScopeKind::Func | ScopeKind::Class) && f.qn.is_some())
            .and_then(|f| f.qn.clone())
    }

    /// `py_param_bind` (extract_unified.c:215), onto the top frame.
    pub fn bind_param(&mut self, name: String) {
        if self.scopes.is_empty() || name.is_empty() {
            return;
        }
        *self.param_counts.entry(name.clone()).or_default() += 1;
        self.push_binding(name, Binding::Param);
    }

    fn push_binding(&mut self, name: String, b: Binding) {
        self.by_name.entry(name.clone()).or_default().push(b);
        self.bindings.push(name);
    }

    /// A name that the top frame declares (`javascript-resolver` D9), with
    /// the QN of its definition when it has one. It is no parameter:
    /// `param_is_bound` does not see it.
    pub fn bind_decl(&mut self, name: String, qn: Option<String>) {
        if !self.scopes.is_empty() && !name.is_empty() {
            self.push_binding(name, Binding::Decl(qn));
        }
    }

    /// The innermost open binding of `name`.
    pub fn binding(&self, name: &str) -> Option<&Binding> {
        self.by_name.get(name).and_then(|v| v.last())
    }

    /// Whether a function frame is open (OCaml `outer_func_only`).
    pub fn has_func_scope(&self) -> bool {
        self.scopes.iter().any(|s| s.kind == ScopeKind::Func)
    }

    /// QN of the open `kind` frame that the node at `depth` opened: the
    /// frame of exactly that node, not of an outer or inner one.
    pub fn frame_qn(&self, kind: ScopeKind, depth: u32) -> Option<&str> {
        self.scopes
            .iter()
            .rev()
            .find(|f| f.kind == kind && f.depth == depth)
            .and_then(|f| f.qn.as_deref())
    }

    pub fn has_scope(&self) -> bool {
        !self.scopes.is_empty()
    }

    /// `cbm_walk_python_param_is_bound` (extract_unified.c:257).
    pub fn param_is_bound(&self, name: &str) -> bool {
        self.param_count(name) > 0
    }

    /// How many open parameter bindings have `name`.
    pub fn param_count(&self, name: &str) -> u32 {
        self.param_counts.get(name).copied().unwrap_or(0)
    }
}

/// `compute_func_qn` (extract_unified.c:935): the language branch of the
/// row (`LangHooks::func_qn`), else the generic tail.
pub(crate) fn compute_func_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> Option<String> {
    if let Some(h) = ctx.spec.hooks.func_qn
        && let ControlFlow::Break(qn) = h(ctx, walk, node)
    {
        return qn;
    }
    scope_qn(
        ctx,
        walk,
        &node_text(crate::defs::resolve_func_name(ctx.spec, node)?, ctx.src),
    )
}

/// `compute_class_qn` (extract_unified.c:1137): the language branch of the
/// row (`LangHooks::class_qn`), else the generic tail.
fn compute_class_qn(ctx: &ExtractCtx, walk: &Walk, node: Node) -> Option<String> {
    if let Some(h) = ctx.spec.hooks.class_qn
        && let ControlFlow::Break(qn) = h(ctx, walk, node)
    {
        return qn;
    }
    let name = crate::defs::class_name_of(ctx.spec, node, ClassNameSite::WalkScope)?;
    scope_qn(ctx, walk, &node_text(name, ctx.src))
}

/// The generic tail of `compute_func_qn` / `compute_class_qn`: `name` inside
/// the outer scope, else in the module. An empty name has no scope.
pub(crate) fn scope_qn(ctx: &ExtractCtx, walk: &Walk, name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    Some(match outer_qn(ctx, walk) {
        Some(o) => format!("{o}.{name}"),
        None => ctx.fqn(Some(name)),
    })
}

fn outer_qn(ctx: &ExtractCtx, walk: &Walk) -> Option<String> {
    match ctx.spec.hooks.qn_outer {
        Some(h) => h(walk),
        None => walk.enclosing_class_qn.clone(),
    }
}

/// `lexical_boundary_kind` (extract_unified.c:2345): frames that bound the
/// lifetime of parameter bindings.
fn is_lexical_boundary(kind: &str) -> bool {
    matches!(
        kind,
        "mod_item"
            | "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression"
            | "comprehension_expression"
            | "lambda"
            | "lambda_expression"
            | "anonymous_function"
            | "anonymous_function_creation_expression"
            | "anonymous_method_expression"
            | "arrow_function"
            | "closure_expression"
            | "func_literal"
            | "function_expression"
            | "function_literal"
            | "block"
            | "statement_block"
            | "compound_statement"
            | "switch_body"
            | "catch_clause"
            | "except_clause"
            | "finally_clause"
            | "for_statement"
            | "for_in_statement"
            | "for_of_statement"
            | "enhanced_for_statement"
            | "foreach_statement"
            | "foreach_clause"
            | "loop_expression"
            | "match_block"
            | "case_block"
            | "script_block"
            | "do_block"
    )
}

/// `push_boundary_scopes` (extract_unified.c:2423), generic function and
/// class branches, the lexical boundary, and the parameter hook.
fn push_boundary_scopes(ctx: &ExtractCtx, walk: &mut Walk, node: Node, depth: u32) {
    let spec = ctx.spec;
    if kind_in(node, spec.function_node_types) {
        // Only the outermost function node opens a scope (extract_unified.c:2439).
        let nested = spec.hooks.outer_func_only && walk.has_func_scope();
        if !nested && let Some(qn) = compute_func_qn(ctx, walk, node) {
            walk.push(ScopeKind::Func, depth, Some(qn));
        }
    } else if spec.hooks.namespace_kinds.contains(&node.kind()) {
        // SCOPE_NAMESPACE (extract_unified.c:2506) sets the enclosing class QN
        // as a class scope does.
        if let Some(qn) = compute_class_qn(ctx, walk, node) {
            walk.push(ScopeKind::Class, depth, Some(qn));
        }
    } else if kind_in(node, spec.class_node_types)
        && let Some(qn) = compute_class_qn(ctx, walk, node)
    {
        walk.push(ScopeKind::Class, depth, Some(qn));
    }
    // ponytail: no `node_already_has_lexical_scope` dedupe; a duplicate frame
    // only nests the same parameter lifetime once more.
    if is_lexical_boundary(node.kind()) {
        walk.push(ScopeKind::Lexical, depth, None);
    }
    if let Some(h) = spec.hooks.boundary {
        h(ctx, walk, node, depth);
    }
    if let Some(h) = spec.hooks.params {
        h(ctx, walk, node);
    }
}

/// `cbm_extract_unified` (extract_unified.c:2619).
pub(crate) fn extract_unified(ctx: &mut ExtractCtx) {
    let mut walk = Walk {
        scopes: Vec::new(),
        enclosing_func_qn: ctx.facts.module_qn.clone(),
        enclosing_class_qn: None,
        bindings: Vec::new(),
        by_name: HashMap::new(),
        param_counts: BTreeMap::new(),
        type_map: TypeMap::default(),
        py_scope_bindings: Vec::new(),
        py_scope_ranges: BTreeMap::new(),
        py_reads: Default::default(),
        py_sites: Vec::new(),
        py_targets: Vec::new(),
        class_sites: Vec::new(),
    };
    let mut cursor = ctx.root.walk();
    let mut depth: u32 = 0;
    // The ancestors of the current node, nearest last (see `LangHooks::usage_site_in`).
    let mut ancestors: Vec<Node> = Vec::new();
    loop {
        let node = cursor.node();
        let trivia = node.is_extra(); // is_unified_trivia_node (extract_unified.c:2088)
        if !trivia {
            walk.pop_expired(depth);
            if let Some(h) = ctx.spec.hooks.pre_node {
                h(ctx, &mut walk, node, &ancestors, depth);
            }
            calls::handle_calls(ctx, &walk, node, &ancestors);
            usages::handle_usages(ctx, &walk, node, &ancestors);
            push_boundary_scopes(ctx, &mut walk, node, depth);
        }
        if cursor.goto_first_child() {
            ancestors.push(node);
            depth += 1;
            continue;
        }
        if cursor.goto_next_sibling() {
            continue;
        }
        let mut found = false;
        while cursor.goto_parent() {
            depth -= 1;
            ancestors.pop();
            if cursor.goto_next_sibling() {
                found = true;
                break;
            }
        }
        if !found {
            break;
        }
    }
    ctx.facts.py_scope_bindings.append(&mut walk.py_scope_bindings);
    walk.class_sites.sort();
    ctx.facts.class_sites.append(&mut walk.class_sites);
    ctx.facts.reads.extend(walk.py_reads.into_iter().map(
        |(name, reader_qn, reader_line, scope_qn, scope_line, class_first, site_line)| crate::facts::Read {
            name,
            reader_qn,
            reader_line,
            scope_qn,
            scope_line,
            class_first,
            site_line,
        },
    ));
}
