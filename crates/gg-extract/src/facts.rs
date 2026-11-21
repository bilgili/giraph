//! Extractor output (design D4 table): the retained subset of upstream
//! `CBMFileResult` (`internal/cbm/cbm.h`). Dropped fields (complexity,
//! fingerprints, routes, HTTP, test roles, variants, args) have no slot here.

/// `CBMDefinition` subset. `label` keeps the upstream label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Def {
    pub label: String,
    pub name: String,
    pub qn: String,
    /// 1-based, inclusive.
    pub start_line: u32,
    pub end_line: u32,
    /// Raw parameter text; the key uses `normalize_sig` of it.
    pub signature: String,
    /// `parent_class`: QN of the owning class for a Method.
    pub parent: Option<String>,
    pub bases: Vec<String>,
    pub decorators: Vec<String>,
    pub return_type: Option<String>,
    /// The type names that the type positions of the def name, in source
    /// order, each once (`signature-type-edges` D2). Not an upstream field.
    pub type_refs: Vec<String>,
    /// The referenced table names of a SQL `Table` def, in source order,
    /// each once (`add-schema-and-package-nodes` D3). Empty for other defs.
    /// Not an upstream field.
    pub references: Vec<String>,
    pub exported: bool,
    /// blake3 of the definition node text, first 16 bytes (D4 "body hash").
    pub body_hash: [u8; 16],
}

/// `CBMCall` subset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub callee_name: String,
    pub enclosing_func_qn: String,
    pub is_method: bool,
    pub callee_is_locally_bound: bool,
    pub receiver_is_self_attribute: bool,
    /// The callee is the method name of a member call whose receiver is no
    /// name chain (`f().g()` is `g`): no resolver proves a target for it
    /// (`callee-name-chains` D4). Not an upstream field.
    pub receiver_is_expression: bool,
    /// QN of the class whose instance or class object the direct receiver
    /// names: `self.m()` / `cls.m()` in a Python method, `this.m()` in a
    /// JS-family class method or field initializer (`python-proof-coverage`
    /// D2). Not an upstream field.
    pub self_class_qn: Option<String>,
    /// The scope where the callee head is evaluated, with the first line of
    /// the definition that opens it and the class-first flag: one rule for
    /// a call and a read (`Read::scope_qn`). `enclosing_func_qn` stays the
    /// source of the edge. The default is `enclosing_func_qn`, line 0, no
    /// class first. `site_line` is the line of the call when `class_first`
    /// is true, else 0: a class binding counts only when it runs before the
    /// site (re-check m1). Not an upstream field.
    pub scope_qn: String,
    pub scope_line: u32,
    pub class_first: bool,
    pub site_line: u32,
    /// The head of the callee is a name that an enclosing function body or
    /// block declares, and this is the QN of its definition: the resolver
    /// proves the call from that definition, not from the module scope
    /// (`javascript-resolver` D9). Not an upstream field.
    pub local_def_qn: Option<String>,
}

/// `CBMImport` subset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub local_name: String,
    pub module_path: String,
    pub member: Option<String>,
    pub is_default: bool,
    pub type_checking_only: bool,
}

/// `CBMUsage` candidate call reference: a name passed as a value
/// (see PORTING.md, "Usages").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub ref_name: String,
    pub enclosing_func_qn: String,
}

/// A read of a name, or of a dotted chain of names, inside a function, a
/// method, or a class (`proven-variable-reads` D3). `reader_qn` is the QN of
/// the nearest function or class around the read, the source of the edge;
/// `reader_line` is the first line of that definition, which tells two
/// definitions of one QN apart (a property getter and setter). `scope_qn` is
/// the scope where Python evaluates the read: the reader, or for a header
/// read (a parameter default, a decorator, a class base or keyword) the frame
/// around the definition (the module QN at the top level). `scope_line` is
/// the first line of the definition that opens `scope_qn` (0 at the module).
/// `class_first`: the site is directly in the class body `scope_qn`, so the
/// class scope comes first; a lambda or a comprehension (not its first
/// iterable) clears it. `site_line` is the line of the read when
/// `class_first` is true, else 0. A call carries the same four fields. One
/// fact for one read site of a name in a reader and a scope. Not an upstream
/// record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub name: String,
    pub reader_qn: String,
    pub reader_line: u32,
    pub scope_qn: String,
    pub scope_line: u32,
    pub class_first: bool,
    pub site_line: u32,
}

/// The site of the bases and keywords of a Python class: the context of its
/// header (re-check B1). `line` is the first line of the class; the scope
/// fields are those of `Read`. Sorted by class QN and line. Not an upstream
/// record.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClassSite {
    pub class_qn: String,
    pub line: u32,
    pub scope_qn: String,
    pub scope_line: u32,
    pub class_first: bool,
}

/// A declared implementation: Rust `impl Trait for Type`
/// (`rust-qualified-calls-and-impls` D3), and the `implements` hook of the
/// other rows (`declared-implements-edges` D1). The QN of the implementing
/// type (the QN its Method defs use) and the implemented name, reduced as
/// the row reduces its bases (no generic arguments; a dotted path stays where
/// the row keeps one). Not an upstream record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Impl {
    pub type_qn: String,
    pub trait_name: String,
}

/// `CBMPyNamespaceStatus` (cbm.h:419). `NotCaptured` for a non-Python file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PyNsStatus {
    #[default]
    NotCaptured,
    NotApplicable,
    Complete,
    Incomplete,
}

/// `CBMPyNamespaceFactKind` (cbm.h:430).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PyNsKind {
    OwnDef,
    ImportModule,
    ImportName,
    ImportStar,
    Shadow,
    Delete,
    Unknown,
    AllSet,
    AllAppend,
    AllUnknown,
    AllDelete,
}

/// `CBMPyNamespaceDefKind` (cbm.h:443).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PyNsDefKind {
    #[default]
    None,
    Function,
    Class,
}

/// `CBMPyNamespaceSequenceKind` (cbm.h:448).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PyNsSequence {
    #[default]
    None,
    List,
    Tuple,
}

/// `CBMPyNamespaceUnknownReason` (cbm.h:453).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PyNsReason {
    #[default]
    None,
    Value,
    Decorated,
    UnprovenClass,
    Compound,
    Effect,
    Unsupported,
    Parse,
}

/// `CBMPyNamespaceFact` (cbm.h:465). `binds_root` is the
/// `CBM_PY_NS_IMPORT_BINDS_ROOT` flag (`import a.b` binds `a`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PyNsFact {
    pub kind: PyNsKind,
    pub def_kind: PyNsDefKind,
    pub sequence: PyNsSequence,
    pub reason: PyNsReason,
    pub binds_root: bool,
    pub relative_level: u32,
    pub local_name: Option<String>,
    pub module_name: Option<String>,
    pub member_name: Option<String>,
    pub names: Vec<String>,
}

impl PyNsFact {
    pub fn new(kind: PyNsKind) -> PyNsFact {
        PyNsFact {
            kind,
            def_kind: PyNsDefKind::None,
            sequence: PyNsSequence::None,
            reason: PyNsReason::None,
            binds_root: false,
            relative_level: 0,
            local_name: None,
            module_name: None,
            member_name: None,
            names: Vec::new(),
        }
    }
}

/// `CBMPyNamespaceFacts` (cbm.h:479): ordered module-scope namespace facts
/// of a Python file (`cbm_extract_python_namespace_facts`,
/// extract_imports.c:1025). Content only; no resolved targets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PyNamespace {
    pub status: PyNsStatus,
    pub facts: Vec<PyNsFact>,
}

/// The kind of a Python scope binding (`python-proof-coverage` D3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PyBindingKind {
    /// A nested `def` or `class`.
    Def,
    /// A name of an import statement of the scope (the namespace fact that
    /// `py_ns_import` gives for it).
    Import(PyNsFact),
    /// A parameter, an assignment, loop, `with`, `except`, walrus, `match`,
    /// or `del` target, a type parameter, or an import the facts cannot read.
    Other,
}

/// A name that a Python function or class scope binds (`python-proof-coverage`
/// D3). `scope_qn` is the QN the unified walk gives the scope; `span` is the
/// first and last line of the scope node, so two scopes of one QN (a
/// property getter and setter) keep apart. `class` marks a class scope, so
/// a class and a function of one QN keep apart too. `line` is the line of
/// the binding: the last line of its statement, where it takes effect.
/// `conditional`: the binding is under an `if`, a loop, a `match`, or a
/// `with` of the scope body. A name of a `global` or `nonlocal` statement of
/// the scope is no binding of it. Not an upstream record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PyScopeBinding {
    pub scope_qn: String,
    pub span: [u32; 2],
    pub class: bool,
    pub line: u32,
    pub conditional: bool,
    pub name: String,
    pub kind: PyBindingKind,
}

/// Module-scope ES namespace fact of a TypeScript / TSX / JavaScript file (resolver
/// input, design D5), in source order. Not an upstream record: upstream
/// binds ES imports in its LSP pass, which v1 does not port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EsNsFact {
    /// `import { member as local } from 'module'` and `const { member: local }
    /// = require('module')`; a default import has member `default`; `import *
    /// as local` and `const local = require('module')` have no member.
    Import {
        local: String,
        module: String,
        member: Option<String>,
    },
    /// `export * from 'module'`.
    Star { module: String },
    /// `export { member as name } from 'module'`; `export * as name from
    /// 'module'` has no member.
    ReExport {
        name: String,
        module: String,
        member: Option<String>,
    },
    /// `export { local as name }`, `export default local`; in a `javascript`
    /// file also a CommonJS export that the reset rule keeps
    /// (`module.exports = { name: local }`, `module.exports.name = local`,
    /// `exports.name = local`; `javascript-resolver` D4).
    Export { name: String, local: String },
    /// A name that a top-level statement declares: a function, class, enum,
    /// interface, type alias, or namespace, and each name of a `const`,
    /// `let`, or `var` pattern, also through `export`, `export default`, and
    /// `declare` (`javascript-resolver` D8). An object-literal method and a
    /// function nested in a function also get the QN of a top-level name,
    /// but no such fact.
    /// `own`: the declaring node has its own Function or Class definition
    /// with the QN of the top-level name (a function or class declaration, a
    /// declarator whose value has one). Only such a fact proves; every fact
    /// hides the name.
    Decl { name: String, own: bool },
}

/// The CommonJS mark of a `javascript` file (`javascript-resolver` D4): the
/// file writes `module.exports`, `module.exports.x`, `module.exports[..]`, or
/// `exports.x` at any depth, or passes one of them to `Object.assign`. Its
/// exports are exactly its export facts: no top-level definition is an
/// implicit export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommonJs {
    /// The local that the last top-level `module.exports = local` assigns.
    pub whole: Option<String>,
}

/// Everything one file yields. Order is source/walk order, as upstream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileFacts {
    pub path: String,
    pub module_qn: String,
    pub defs: Vec<Def>,
    pub calls: Vec<Call>,
    pub imports: Vec<Import>,
    /// Python import statements below the top level (in a function, a class,
    /// or a compound statement), in source order (`python-proof-coverage`
    /// D4). `imports` keeps the upstream top-level set. Not an upstream field.
    pub scoped_imports: Vec<Import>,
    pub usages: Vec<Usage>,
    /// Python read sites, sorted and unique (`proven-variable-reads` D3).
    pub reads: Vec<Read>,
    /// Declared implementations (`rust-qualified-calls-and-impls`,
    /// `declared-implements-edges`).
    pub impls: Vec<Impl>,
    /// Python namespace facts (`CBMFileResult.py_namespace`).
    pub py_namespace: PyNamespace,
    /// Bindings of the Python function and class scopes (`python-proof-coverage` D3).
    pub py_scope_bindings: Vec<PyScopeBinding>,
    /// The header sites of the Python classes (re-check B1).
    pub class_sites: Vec<ClassSite>,
    /// JS-family class fields that are no Method definition, as `(class
    /// QN, field name)`: bindings of the class body for the receiver rule
    /// (`python-proof-coverage` D2). Not an upstream field.
    pub class_fields: Vec<(String, String)>,
    /// ES import and export bindings (TypeScript / TSX / JavaScript).
    pub es_namespace: Vec<EsNsFact>,
    /// The CommonJS mark of a `javascript` file (`javascript-resolver` D4).
    /// Not an upstream field.
    pub commonjs: Option<CommonJs>,
    /// Indices into `imports` of the top-level Slang `import a.b;`
    /// statements, also those in a top-level conditional block, in source
    /// order (`slang-first-class` D4, resolver input). An `#include` and a
    /// string import are not module imports.
    pub slang_modules: Vec<usize>,
    /// The Slang type members that give no def, as (type QN, name): a
    /// bodiless function declaration, a `property`, an `associatedtype`, a
    /// `typealias`, a field (D8), in a type or `extension` body
    /// (`slang-member-lookup` D3, resolver input).
    pub slang_members: Vec<(String, String)>,
    /// The QN of each generic Slang type, function or method and its
    /// parameter names (`slang-member-lookup` D8, resolver input).
    pub slang_generics: Vec<(String, Vec<String>)>,
    /// The QN of each Slang type or `extension` with a qualified base text
    /// such as `N::S` (`slang-member-lookup` D8, resolver input).
    pub slang_qualified_bases: Vec<String>,
    /// Each Slang `extension`: the QN that scopes its methods and its base
    /// names, reduced as `Def::bases` (`slang-member-lookup` D3, resolver
    /// input).
    pub slang_extensions: Vec<(String, Vec<String>)>,
    /// The Slang file brings in names the resolver does not follow: an
    /// `#include`, an `__include`, a string import, any other import (D4),
    /// an `implementing`, a `using` (`slang-member-lookup` D3).
    pub slang_scope_open: bool,
    /// The Slang file exports names of other files: an `__exported import`,
    /// an `#include`, an `__include` (D4).
    pub slang_exports_open: bool,
    /// The package of a manifest file (`add-schema-and-package-nodes` D4):
    /// `None` for any other file and for a manifest without a package name.
    pub package: Option<PackageFact>,
    /// The rationale notes of the comments, in source order
    /// (`add-rationale-and-section-nodes` D5). Not an upstream field.
    pub notes: Vec<Note>,
    /// `root.has_error()`; upstream `error_ranges` is dropped.
    pub parse_incomplete: bool,
}

/// The package that a manifest file names (`add-schema-and-package-nodes`
/// D4). Not an upstream fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageFact {
    /// `cargo`, `go`, `maven`, `npm`, or `python` ([`crate::manifest::ecosystem`]).
    pub ecosystem: &'static str,
    /// The package name as written.
    pub name: String,
    /// The dependency names as written, sorted by
    /// [`crate::manifest::package_key`], each key once: the first spelling
    /// in source order survives.
    pub deps: Vec<String>,
}

/// A rationale note: one marker of one comment group
/// (`add-rationale-and-section-nodes` D5). Not an upstream fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// `NOTE`, `WHY`, `SAFETY`, `HACK`, or `ADR-<digits>`.
    pub name: String,
    /// `<owner qn>.<name>`: the owner is the target def, else the module.
    pub qn: String,
    /// `""` for the first note of the QN in source order, then `#2`, `#3`, ...
    pub sig: String,
    /// The span of the comment group, 1-based, inclusive.
    pub start_line: u32,
    pub end_line: u32,
    /// blake3 of the lines of the comment group, first 16 bytes.
    pub body_hash: [u8; 16],
    /// The annotated def: an index into `FileFacts::defs`.
    pub target: Option<usize>,
}
