//! `arkts` (batch B3): upstream row `CBM_LANG_ARKTS` (lang_specs.c) and its
//! `case CBM_LANG_ARKTS` branches (codebase-memory-mcp @ d4980ad7570b, MIT).
//! Grammar: vendored `third_party/grammars/arkts` (ArkTS, the HarmonyOS
//! TypeScript superset with `struct` components).
//!
//! Upstream lists ArkTS beside TypeScript and TSX in every JS-family branch:
//! the ES imports (extract_imports.c:3787), the TypeScript heritage walker
//! (extract_defs.c:4610), the namespace scope (helpers.c:600,
//! extract_defs.c:12641), the JS variables (extract_defs.c:9788), the function
//! body descent (extract_defs.c:12619), the member-call receiver flag
//! (extract_calls.c:4483), the call-reference candidates
//! (extract_usages.c:1628), the nested definition QN (extract_defs.c:6954),
//! and the keyword table (helpers.c:288). Those hooks are the TypeScript ones
//! (`lang/typescript.rs`); ArkTS takes them from the TypeScript row. Upstream
//! gates the JSX component tag on TSX and JavaScript (extract_calls.c:4614),
//! so ArkTS has none.
//!
//! ArkTS-only: a `struct_declaration` (an ArkUI component) is a `Struct`
//! (extract_defs.c:8194), and the typed members of a class or struct are
//! `Field` defs with their decorators (`@State`, `@Prop`; extract_defs.c:11040,
//! row field kind `public_field_definition`).
//! Dropped with D4: docstrings (extract_defs.c:1442, 2297), parameter types
//! (extract_defs.c:5157, 5290), the entry-point flag (extract_defs.c:7106), the
//! default-export client marker (extract_defs.c:12833), the type-reference
//! pass (extract_type_refs.c:222), the channel pass (extract_channels.c:1061),
//! the config-object URL (extract_calls.c:2527), the spawn table
//! (spawn_patterns.c:327), the lexical scope (extract_usages.c:2319), and
//! `inside_import` (extract_usages.c:2132, extract_unified.c:2148; ordinary
//! usages only).

use crate::ExtractCtx;
use crate::lang::done::typescript::TYPESCRIPT;
use crate::spec::{LangHooks, LangSpec};
use tree_sitter::Node;

/// `emit_class_def`, ArkTS branch (extract_defs.c:8194): `struct_declaration`.
fn class_label(_ctx: &ExtractCtx, node: Node, label: &'static str) -> &'static str {
    if node.kind() == "struct_declaration" {
        "Struct"
    } else {
        label
    }
}

static HOOKS: LangHooks = LangHooks {
    // The TypeScript hooks minus the JSX tag (TypeScript has none).
    class_label: Some(class_label),
    // ArkTS fields are `Field` defs and `struct_declaration` is a class kind:
    // the TypeScript type names hook does not fit (`signature-type-edges` D3).
    type_refs: None,
    ..*TYPESCRIPT.hooks
};

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_arkts)),
    hooks: &HOOKS,
    // 2: batch B3 (D3); 3: declared implementations (`declared-implements-edges`); 4: member call
    // callees (`callee-name-chains`); 5: a `require` binding gives no `Variable` node (`javascript-resolver` D3);
    // 6: one definition for a function overload set (`node-key-collisions` D2).
    version: 6,
    ..crate::rows::ARKTS
};

crate::plugin::register_row!(PLUGIN, SPEC);
