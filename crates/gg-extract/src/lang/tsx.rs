//! TSX `LangSpec` row (upstream `internal/cbm/lang_specs.c:1741-1748`,
//! codebase-memory-mcp @ d4980ad7570b, MIT). The hooks live in
//! `lang/typescript.rs`, because upstream gates them on
//! `CBM_LANG_TYPESCRIPT || CBM_LANG_TSX`.

use super::typescript::{JS_ASSIGN, JS_BRANCH, JS_IMPORT, JS_VAR, TS_CLASS, TS_FUNC, TSX_HOOKS};
use crate::spec::LangSpec;

pub static TSX: LangSpec = LangSpec {
    name: "tsx",
    extensions: &["tsx"], // src/discover/language.c:287
    grammar: Some(|| tree_sitter_typescript::LANGUAGE_TSX.into()),
    function_node_types: TS_FUNC,
    class_node_types: TS_CLASS,
    field_node_types: &[],
    module_node_types: &["program"],
    call_node_types: &["call_expression", "new_expression"],
    import_node_types: JS_IMPORT,
    import_from_types: JS_IMPORT,
    branching_node_types: JS_BRANCH,
    variable_node_types: JS_VAR,
    assignment_node_types: JS_ASSIGN,
    throw_node_types: &["throw_statement"],
    throws_clause_field: None,
    decorator_node_types: &["decorator"],
    embedded: &[],
    hooks: &TSX_HOOKS,
    resolver: Some(&crate::ts_resolve::TS_RESOLVER),
    // 3: declared implementations (`declared-implements-edges`); 4: type names (`signature-type-edges`);
    // 5: member call callees (`callee-name-chains`); 6: the class of `this` (`python-proof-coverage`);
    // 7: `require` bindings, no `Variable` node for them (`javascript-resolver`);
    // 8: one definition for a function overload set (`node-key-collisions`).
    version: 8,
};

crate::plugin::register_row!(P_TSX, TSX);
