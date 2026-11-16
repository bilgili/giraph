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

/// Module-scope ES namespace fact of a TypeScript / TSX file (resolver
/// input, design D5), in source order. Not an upstream record: upstream
/// binds ES imports in its LSP pass, which v1 does not port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EsNsFact {
    /// `import { member as local } from 'module'`; a default import has
    /// member `default`; `import * as local` and `const local =
    /// require('module')` have no member.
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
    /// `export { local as name }`, `export default local`.
    Export { name: String, local: String },
}

/// Everything one file yields. Order is source/walk order, as upstream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileFacts {
    pub path: String,
    pub module_qn: String,
    pub defs: Vec<Def>,
    pub calls: Vec<Call>,
    pub imports: Vec<Import>,
    pub usages: Vec<Usage>,
    /// Declared implementations (`rust-qualified-calls-and-impls`,
    /// `declared-implements-edges`).
    pub impls: Vec<Impl>,
    /// Python namespace facts (`CBMFileResult.py_namespace`).
    pub py_namespace: PyNamespace,
    /// ES import and export bindings (TypeScript / TSX).
    pub es_namespace: Vec<EsNsFact>,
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
    /// `root.has_error()`; upstream `error_ranges` is dropped.
    pub parse_incomplete: bool,
}
