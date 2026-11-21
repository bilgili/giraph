//! Port of upstream `internal/cbm/lang_specs.c` / `lang_specs.h`
//! (codebase-memory-mcp @ d4980ad7570b, MIT): `CBMLangSpec` as Rust data
//! (design D4). `rows.rs` holds every upstream row as data; a linked language
//! module (`lang/<name>.rs`) builds its row from that data and adds the
//! grammar and the hooks.
//!
//! The upstream `switch (lang)` branches become [`LangHooks`] functions. A hook
//! receives the shared extraction context; `None` means "generic path only".
//!
//! # Extension rule (US-006)
//!
//! A language sets only the hooks it needs and ends its literal with
//! `..LangHooks::NONE`, so a new field never touches another language. Before a
//! port batch adds a field, it reuses one of the shared hooks below; one
//! upstream behaviour has one field and one call site in the core. A batch that
//! needs a new upstream branch adds one `Option` field (and its `None` in
//! [`LangHooks::NONE`]) inside its own `batch-bN` region, plus the call site in
//! the generic core. Option fields, not trait methods: a row stays plain
//! `static` data, and `None` tells the core that the language has no branch.
//!
//! # Shared hooks (wave 1 and wave 2 consolidation)
//!
//! | Field | Upstream | Core call site |
//! |---|---|---|
//! | `func_name` | `cbm_resolve_func_name` (replaces the generic name) | `defs::resolve_func_name` |
//! | `method_name` | `resolve_method_name` tail (after the generic name) | `defs::extract_class_methods` |
//! | `class_name` | class name fallbacks, per [`ClassNameSite`] | `defs::class_name_of` |
//! | `class_label` | `emit_class_def` label | `defs::extract_class_def` |
//! | `decorator_wrapper` | `find_jvm_modifiers` | `defs::extract_decorators` |
//! | `call_skip` | `call_node_is_definition_container`, with the walk ancestors | `calls::handle_calls` |
//! | `callee_first` | `extract_callee_name` language-first branch | `calls::extract_callee_name` |
//! | `callee` | `extract_callee_lang_specific` (late branch) | `calls::extract_callee_name` |
//! | `chain` | none (`callee-name-chains`): the grammar of a member call | `calls::handle_calls` |
//! | `implements` | none (`declared-implements-edges`): declared implementations | `defs::extract_class_def` |
//! | `type_refs` | none (`signature-type-edges`): the type names of a def | `defs::new_def` |
//! | `func_qn` / `class_qn` | `compute_func_qn` / `compute_class_qn` (`ControlFlow`) | `unified::compute_*_qn` |
//! | `module_is_dir` | `cbm_lang_module_is_dir` | `ExtractCtx::fqn` |
//! | `usage_site` | `call_reference_candidate_site`, with the walk ancestors | `usages::handle_usages` |
//! | `class_def` | head of `extract_class_def`: config and SQL DDL defs | `defs::extract_class_def` |
//! | `pre_node` | `push_pre_node_scope`, `handle_objectscript_type_map` | `unified::extract_unified` |
//!
//! Core defaults (upstream applies them to every language): an empty
//! `keywords` is `helpers::GENERIC_KEYWORDS`; `import: None` is
//! `imports::parse_spec_imports`; `vars: None` is `defs::default_vars`; every
//! parse adds the virtual final newline (`parse_source`); every class runs
//! `defs::extract_class_fields`, the field fence, the "already a Field" skip of
//! the class variables, and the `find_base_from_children` base fallback;
//! `calls::callee_from_fields` reads an R `extract_operator`; every file gets
//! the coverage signal (`coverage::parse_incomplete`). Reusable helpers:
//! `helpers::{find_child_by_kind, find_first_descendant_of,
//! find_descendant_by_kind, walk_all, walk_named, first_leaf_identifier}`, the
//! `imports` module (`push_path_import`, `push_string_descendant_import`),
//! `defs::{push_simple_class_def, qn_safe_segment}`, and
//! `usages::{is_direct_argument_value, paren_wrapped_direct_argument}` (read
//! parents from the ancestor slice, never `Node::parent` per node).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::Call;
use crate::resolve::Resolver;

/// What the generic code does after a hook ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// The hook did not handle the node; run the generic path.
    Generic,
    /// The hook handled the node; skip the generic path.
    Handled,
}

/// Which upstream function asks for a class name: the three spell their
/// language fallbacks differently (`extract_class_def`, extract_defs.c:7863;
/// `compute_class_qn`, extract_defs.c:11885; `compute_class_qn`,
/// extract_unified.c:1137).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassNameSite {
    /// `extract_class_def`: names the class def.
    Def,
    /// `compute_class_qn` of the definitions walk: names the enclosing scope.
    DefScope,
    /// `compute_class_qn` of the unified walk: names the call scope.
    WalkScope,
}

/// Extra call implied by a primary call (string dispatch).
pub type DispatchHook = fn(&ExtractCtx, Node, &Call) -> Option<Call>;

/// `LangHooks::func_qn` / `LangHooks::class_qn`: `Break(qn)` replaces the
/// generic scope QN of the unified walk (`None`: no scope); `Continue` runs it.
pub type ScopeQnHook = fn(&ExtractCtx, &crate::unified::Walk, Node) -> std::ops::ControlFlow<Option<String>>;

/// `LangHooks::source_views` (batch B5): the further parse views of a source.
pub type SourceViewsHook = fn(&[u8]) -> Vec<Vec<u8>>;

/// `LangHooks::parse_ranges` (batch B6): the included ranges of a parse.
pub type ParseRangesHook = fn(&[u8]) -> Option<Vec<tree_sitter::Range>>;
/// `LangHooks::call_skip`: the node and its ancestors (nearest last).
pub type CallSkipHook = for<'t> fn(&ExtractCtx, Node<'t>, &[Node<'t>]) -> bool;

/// `LangHooks::pre_node`: the walk, the node, its ancestors (nearest last),
/// and its depth.
pub type PreNodeHook = for<'t> fn(&ExtractCtx<'t>, &mut crate::unified::Walk, Node<'t>, &[Node<'t>], u32);

/// `LangHooks::callee_resolve` (batch B10).
pub type CalleeResolveHook = fn(&ExtractCtx, &crate::unified::Walk, Node, Option<String>) -> Option<String>;

/// Per-language branches of the generic core (one field per upstream
/// `case CBM_LANG_*` group that the port keeps).
pub struct LangHooks {
    /// `walk_defs` per-node branch (extract_defs.c:12480). Pushes onto the walk.
    pub def: Option<for<'t> fn(&mut ExtractCtx<'t>, &mut crate::defs::DefWalk<'t>, Node<'t>) -> Flow>,
    /// `walk_defs` class branch tail (extract_defs.c:12657), after the generic
    /// class path pushed its nested classes.
    pub class_body: Option<for<'t> fn(&mut ExtractCtx<'t>, &mut crate::defs::DefWalk<'t>, Node<'t>, &str)>,
    /// `extract_var_names` language branch (extract_defs.c:10269). `None`: the
    /// default fallback every language without a branch takes
    /// (`defs::default_vars`, extract_defs.c:10379).
    pub vars: Option<fn(&mut ExtractCtx, Node)>,
    /// `cbm_extract_imports` language branch (extract_imports.c:3766). `None`:
    /// the `default` case `imports::parse_spec_imports` (extract_imports.c:3995).
    pub import: Option<fn(&mut ExtractCtx)>,
    /// Language callee spelling before the generic fallback
    /// (`extract_callee_lang_specific`, extract_calls.c:1497).
    pub callee: Option<fn(&ExtractCtx, Node) -> Option<String>>,
    /// `handle_calls` language flags and callee rewrites (extract_calls.c:4421).
    pub call: Option<fn(&ExtractCtx, &crate::unified::Walk, Node, &mut Call)>,
    /// Extra calls a primary call implies (`cbm_string_dispatch_suffixes`).
    pub call_dispatch: Option<DispatchHook>,
    /// Scope QN prefix for a function or class scope (`compute_func_qn` /
    /// `compute_class_qn`, extract_unified.c:935/1137). `None` hook: the
    /// enclosing class QN.
    pub qn_outer: Option<fn(&crate::unified::Walk) -> Option<String>>,
    /// Parameter binding on scope entry (`py_bind_scope_parameters`,
    /// extract_unified.c:291).
    pub params: Option<fn(&ExtractCtx, &mut crate::unified::Walk, Node)>,
    /// Call-reference candidate site (`call_reference_candidate_site`,
    /// extract_usages.c:1610), given the ancestors of the node in the unified
    /// walk, nearest last. Read a parent from the slice, not `Node::parent`:
    /// that call descends from the root, so a per-identifier climb makes a deep
    /// file quadratic (parity bug B4-1). `None`: the language stamps no
    /// candidates. Call site: `usages::handle_usages`.
    pub usage_site: Option<for<'t> fn(Node<'t>, &[Node<'t>]) -> bool>,
    /// `cbm_is_exported` branch (helpers.c:342). `None`: always exported.
    pub exported: Option<fn(&str) -> bool>,
    /// `cbm_is_keyword` table (helpers.c:272) and the resolvable builtins. An
    /// empty table means `helpers::GENERIC_KEYWORDS`, as upstream does for a
    /// language without its own (read it through [`LangHooks::keyword_table`]).
    pub keywords: &'static [&'static str],
    pub resolvable_builtins: &'static [&'static str],
    /// `extract_base_classes` language walker (extract_defs.c:4575). An empty
    /// result falls through to the generic field path.
    pub bases: Option<fn(&ExtractCtx, Node) -> Vec<String>>,
    /// The names a class-like def declares as implemented
    /// (`declared-implements-edges` D1), each reduced the same way the
    /// language's `bases` are, so each name equals a base of the def (a Ruby
    /// `include` is the one exception: it is no base). The generic def path
    /// pushes one `Impl` per name.
    pub implements: Option<fn(&ExtractCtx, Node) -> Vec<String>>,
    /// The type names that the type positions of a def node name
    /// (`signature-type-edges` D2, D3): empty for a node kind the hook does
    /// not read. `new_def` sets `Def::type_refs` from it.
    pub type_refs: Option<fn(&ExtractCtx, Node) -> Vec<String>>,
    /// `cbm_is_namespace_scope_kind` (helpers.c:600): kinds that extend the
    /// enclosing scope without being a class. Read by the definitions walk
    /// and the unified walk.
    pub namespace_kinds: &'static [&'static str],
    /// `extract_typescript_namespace_def` (extract_defs.c:11917): the def a
    /// namespace node emits, given the enclosing scope QN.
    pub namespace_def: Option<for<'t> fn(&mut ExtractCtx<'t>, Node<'t>, &Option<String>)>,
    /// `walk_defs` descends into a function body after extracting the function
    /// (`descend_into_func`, extract_defs.c:12614), so nested named defs are found.
    pub descend_func: bool,
    /// Calls implied by a node that is not a call node (`extract_jsx_component_ref`,
    /// extract_calls.c:3169), run for every node of the walk.
    pub node_calls: Option<fn(&mut ExtractCtx, &crate::unified::Walk, Node)>,
    // --- shared hooks (wave 1 consolidation; reuse before adding a field) ---
    /// `cbm_resolve_func_name` (extract_defs.c:737): the name node of a
    /// function node. Replaces the generic name (`defs::func_name_node`), so a
    /// row whose branch runs after the generic name calls it first; a branch
    /// before it (Haskell `signature`, extract_defs.c:742) can veto. `None`:
    /// the generic name. Call site: `defs::resolve_func_name` (definitions and
    /// the unified call scope).
    pub func_name: Option<for<'t> fn(Node<'t>) -> Option<Node<'t>>>,
    /// `resolve_method_name` (extract_defs.c:8613) language tail: the name node
    /// of a class member function when the generic name is absent. Call site:
    /// `defs::extract_class_methods`.
    pub method_name: Option<for<'t> fn(Node<'t>) -> Option<Node<'t>>>,
    /// Class name node when the `name` field is absent. `site` tells which
    /// upstream function asks (`extract_class_def` extract_defs.c:7863,
    /// `compute_class_qn` extract_defs.c:11885 and extract_unified.c:1137).
    /// Call site: `defs::class_name_of`.
    pub class_name: Option<for<'t> fn(Node<'t>, ClassNameSite) -> Option<Node<'t>>>,
    /// Label of `emit_class_def` (extract_defs.c:8189), given the label that
    /// `class_label_for_kind` chose. Call site: `defs::extract_class_def`.
    pub class_label: Option<fn(&ExtractCtx, Node, &'static str) -> &'static str>,
    /// Wrapper kind that holds the decorators of a definition
    /// (`find_jvm_modifiers`, extract_defs.c:3955: `modifiers`,
    /// `attribute_list`). Empty: none. Call site: `defs::extract_decorators`.
    pub decorator_wrapper: &'static str,
    /// The call node is no call (`call_node_is_definition_container`,
    /// extract_calls.c:743; Lean type position, extract_calls.c:2217), given
    /// the ancestors of the node in the unified walk, nearest last (Julia
    /// `julia_call_is_definition_head`, extract_calls.c:665). Read a parent
    /// from the slice, not `Node::parent`. Call site: `calls::handle_calls`,
    /// before the callee.
    pub call_skip: Option<CallSkipHook>,
    /// Callee spelling before the constructor and field paths
    /// (`extract_callee_name`, extract_calls.c:2234). `callee` is the later
    /// branch (extract_calls.c:1497). Call site: `calls::extract_callee_name`.
    pub callee_first: Option<fn(&ExtractCtx, Node) -> Option<String>>,
    /// The grammar of a member call (`callee-name-chains` D1): the shared
    /// rule `calls::chain_callee` spells the callee of a member call before
    /// `callee_first` runs. `None`: the row keeps the generic path.
    pub chain: Option<&'static crate::calls::ChainSpec>,
    /// `compute_func_qn` language branches (extract_unified.c:935). Call site:
    /// `unified::compute_func_qn`.
    pub func_qn: Option<ScopeQnHook>,
    /// `compute_class_qn` language branches (extract_unified.c:1137). Call
    /// site: `unified::compute_class_qn`.
    pub class_qn: Option<ScopeQnHook>,
    /// `cbm_lang_module_is_dir` (helpers.c:1841): the module QN is the
    /// containing directory, and a symbol QN is `<dir module>.<name>`
    /// (helpers.c:1857). Call site: `ExtractCtx::fqn` and the module QN.
    pub module_is_dir: bool,
    /// The language branches at the head of `extract_class_def`
    /// (extract_defs.c:7857-7862): `extract_config_class_def` (TOML, INI,
    /// XML, Markdown, HCL, extract_defs.c:7544) and `extract_sql_ddl_class_def`
    /// (SQL, extract_defs.c:7604). The hook pushes its own def (usually with
    /// `defs::push_simple_class_def`). `Handled`: `extract_class_def` returns,
    /// and the walk then names the scope and descends as for every class
    /// node. Call site: the head of `defs::extract_class_def`.
    pub class_def: Option<for<'t> fn(&mut ExtractCtx<'t>, Node<'t>) -> Flow>,
    /// Per-node work of the unified walk after the expired scopes were popped
    /// and before the call and usage handlers (extract_unified.c:2700-2703),
    /// given the node, its ancestors (nearest last), and its depth:
    /// `push_pre_node_scope` (extract_unified.c:2289; the NASM label scope and
    /// the flat ObjectScript routine tag scope, so the call of the node already
    /// belongs to it) and `handle_objectscript_type_map`. Read a parent from
    /// the slice, not `Node::parent`. Call site: `unified::extract_unified`.
    pub pre_node: Option<PreNodeHook>,
    // --- batch-b1 hooks ---
    /// Pass after the definitions walk, given the index of the first walk def
    /// (`drop_c_typedefs_shadowed_by_tags`, extract_defs.c:8432).
    pub defs_done: Option<fn(&mut ExtractCtx, usize)>,
    /// The passes after the raw extraction of `extract_file_ex_body`
    /// (cbm.c:3981-4432, C, C++, and CUDA): the preprocessed second pass and
    /// the first-branch projection rescue. Call site: `extract_with`, after
    /// `source_views` and before the coverage signal.
    pub post_extract: Option<fn(&mut ExtractCtx)>,
    // --- batch-b2 hooks ---
    /// `find_function_params` fallbacks (extract_defs.c:5491).
    pub func_params: Option<for<'t> fn(Node<'t>) -> Option<Node<'t>>>,
    /// `find_class_member_body` (extract_defs.c:8545): the node that holds the
    /// members, when it differs from `find_class_body`.
    pub member_body: Option<for<'t> fn(Node<'t>) -> Option<Node<'t>>>,
    /// `cbm_conditional_block_types` (helpers.c): preprocessor blocks that the
    /// member walk and the nested-class walk look through.
    pub conditional_blocks: &'static [&'static str],
    /// Members of a class (`extract_class_methods`, `extract_class_fields`,
    /// `extract_class_variables`, `emit_class_def` extras; extract_defs.c:8157).
    /// `Handled`: the generic member path is skipped.
    pub members: Option<for<'t> fn(&mut ExtractCtx<'t>, Node<'t>, &str) -> Flow>,
    /// Scope pushed at a boundary the generic scope rules miss
    /// (`push_boundary_scopes`, extract_unified.c:2543). Gets the node depth.
    pub boundary: Option<fn(&ExtractCtx, &mut crate::unified::Walk, Node, u32)>,
    // --- batch-b3 hooks ---
    /// Class body node when the generic search finds none (`find_class_body`,
    /// extract_defs.c:8489 Squirrel).
    pub class_body_node: Option<fn(Node) -> Option<Node>>,
    /// Member node a class body entry stands for (`extract_class_methods`,
    /// extract_defs.c:8902 Squirrel `member_declaration`).
    pub member: Option<fn(Node) -> Node>,
    /// Explicit callable-reference syntax (`is_callable_reference_value`,
    /// extract_calls.c:3920 PHP `f(...)`). `true`: the node is such a
    /// reference, the hook recorded its usage, and no primary call is made.
    pub call_reference: Option<fn(&mut ExtractCtx, &crate::unified::Walk, Node) -> bool>,
    /// Source the parser must not see (`cbm_source_nesting_exceeds`, cbm.c:3740
    /// Perl). `true`: the file yields no facts.
    pub skip_source: Option<fn(&[u8]) -> bool>,
    // --- batch-b4 hooks ---
    /// Edits the Function def that `extract_func_def` built, before it is pushed
    /// (receiver and class-member promotion, extract_defs.c:7000, 7049).
    pub func_def: Option<for<'t> fn(&ExtractCtx<'t>, Node<'t>, &mut crate::facts::Def)>,
    /// `cbm_is_module_level_p(root, lang)` is false (helpers.c:1651): the language
    /// has no module-parent table (helpers.c:1556), so `extract_variables`
    /// (extract_defs.c:10635) mints no module variable. Class variables stay.
    pub no_module_variables: bool,
    // --- batch-b5 hooks ---
    /// Only the outermost function node pushes a scope (OCaml,
    /// extract_unified.c:2439).
    pub outer_func_only: bool,
    /// Further parse views of the source (`cbm_cpp_branch_view`,
    /// cpp_branch_views.c:162): each view is extracted into the same facts
    /// (`extract_cpp_branch_views`, cbm.c:3392).
    pub source_views: Option<SourceViewsHook>,
    // --- batch-b6 hooks ---
    /// Included ranges of the parse (`cbm_sql_values_kept_ranges`,
    /// cbm.c:3793): the byte ranges the parser reads. `None`: the whole
    /// source. Call site: `extract_with`, before the parse.
    pub parse_ranges: Option<ParseRangesHook>,
    // --- batch-b7 hooks ---
    /// `extract_variables` language branch (extract_defs.c:10664 HCL, 10691
    /// Nix): replaces the generic loop over the root's children. Call site:
    /// `defs::extract_variables`.
    pub module_vars: Option<fn(&mut ExtractCtx)>,
    // --- batch-b8 hooks ---
    // --- batch-b9 hooks ---
    // --- batch-b10 hooks ---
    /// Rewrite of the callee after `extract_callee_name`, given the unified
    /// walk (`resolve_objectscript_callee`, extract_calls.c:3821): the callee
    /// found so far (`None`: none) in, the callee out. Call site:
    /// `calls::handle_calls`.
    pub callee_resolve: Option<CalleeResolveHook>,
}

impl LangHooks {
    /// The `cbm_is_keyword` table of the row (helpers.c:272): its own table,
    /// else `generic_keywords`.
    pub(crate) fn keyword_table(&self) -> &'static [&'static str] {
        if self.keywords.is_empty() {
            crate::helpers::GENERIC_KEYWORDS
        } else {
            self.keywords
        }
    }

    /// A row with no language branches: the generic paths only.
    pub const NONE: LangHooks = LangHooks {
        def: None,
        class_body: None,
        vars: None,
        import: None,
        callee: None,
        call: None,
        call_dispatch: None,
        qn_outer: None,
        params: None,
        usage_site: None,
        exported: None,
        keywords: &[],
        resolvable_builtins: &[],
        bases: None,
        implements: None,
        type_refs: None,
        namespace_kinds: &[],
        namespace_def: None,
        descend_func: false,
        node_calls: None,
        // --- shared hooks ---
        func_name: None,
        method_name: None,
        class_name: None,
        class_label: None,
        decorator_wrapper: "",
        call_skip: None,
        callee_first: None,
        chain: None,
        func_qn: None,
        class_qn: None,
        module_is_dir: false,
        class_def: None,
        pre_node: None,
        // --- batch-b1 hooks ---
        defs_done: None,
        post_extract: None,
        // --- batch-b2 hooks ---
        func_params: None,
        member_body: None,
        conditional_blocks: &[],
        members: None,
        boundary: None,
        // --- batch-b3 hooks ---
        class_body_node: None,
        member: None,
        call_reference: None,
        skip_source: None,
        // --- batch-b4 hooks ---
        func_def: None,
        no_module_variables: false,
        // --- batch-b5 hooks ---
        outer_func_only: false,
        source_views: None,
        // --- batch-b6 hooks ---
        parse_ranges: None,
        // --- batch-b7 hooks ---
        module_vars: None,
        // --- batch-b8 hooks ---
        // --- batch-b9 hooks ---
        // --- batch-b10 hooks ---
        callee_resolve: None,
    };
}

/// A sub-language inside a host grammar (`CBMEmbeddedLangSpec`, lang_specs.h:11):
/// the content node of each `script_node_type` is parsed again with the
/// grammar of `language`, the `name` of a row.
#[derive(Debug)]
pub struct EmbeddedLangSpec {
    pub script_node_type: &'static str,
    pub content_node_type: &'static str,
    pub language: &'static str,
}

/// `CBMLangSpec` (lang_specs.h:19). `env_access_*` is not ported (design D4).
/// `extensions` holds extensions without the dot and whole file names, as
/// `EXT_TABLE` and `FILENAME_TABLE` of `src/discover/language.c` list them.
pub struct LangSpec {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub grammar: Option<fn() -> tree_sitter::Language>,
    pub function_node_types: &'static [&'static str],
    pub class_node_types: &'static [&'static str],
    pub field_node_types: &'static [&'static str],
    pub module_node_types: &'static [&'static str],
    pub call_node_types: &'static [&'static str],
    pub import_node_types: &'static [&'static str],
    pub import_from_types: &'static [&'static str],
    pub branching_node_types: &'static [&'static str],
    pub variable_node_types: &'static [&'static str],
    pub assignment_node_types: &'static [&'static str],
    pub throw_node_types: &'static [&'static str],
    pub throws_clause_field: Option<&'static str>,
    pub decorator_node_types: &'static [&'static str],
    pub embedded: &'static [EmbeddedLangSpec],
    pub hooks: &'static LangHooks,
    /// Slice 5 fills this for Python and TypeScript.
    pub resolver: Option<&'static dyn Resolver>,
    /// Plugin version: bump when the output of this row changes (D3).
    pub version: u32,
}

/// `cbm_kind_in_set` (helpers.c:578).
pub(crate) fn kind_in(node: Node, set: &[&str]) -> bool {
    set.contains(&node.kind())
}

/// The hooks of a row with no language branches.
pub static NO_HOOKS: LangHooks = LangHooks::NONE;
