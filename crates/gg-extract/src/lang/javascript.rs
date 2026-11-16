//! JavaScript `LangSpec` row (upstream `internal/cbm/lang_specs.c:216-254`,
//! codebase-memory-mcp @ d4980ad7570b, MIT). Batch B3.
//!
//! Grammar: vendored `third_party/grammars/javascript`, the upstream
//! self-maintained fork of tree-sitter-javascript (lone `&` in JSX). No crate
//! ships that fork. The hooks are the TypeScript hooks minus the
//! TypeScript-only branches (heritage walker, namespaces), as upstream gates
//! them; they live in `lang/typescript.rs`. The row uses the TypeScript
//! resolver (`javascript-resolver` D1) and records CommonJS exports (D4).
//!
//! Deliberate deviation (PORTING.md, Batch B3): JavaScript classes use the
//! TypeScript heritage walker (`ts_bases` in `lang/typescript.rs`), so
//! `class A extends B` has the base `B`. Upstream gates `extract_ts_bases` on
//! TypeScript, TSX, and ArkTS (extract_defs.c:4610) and gives JavaScript the
//! `class_heritage` text of `find_base_from_children` (extract_defs.c:4191),
//! keyword included (`extends B`), which no resolver can bind.

use crate::lang::done::typescript::JS_HOOKS;
use crate::spec::LangSpec;

pub static JAVASCRIPT: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_javascript)),
    hooks: &JS_HOOKS,
    resolver: Some(&crate::ts_resolve::TS_RESOLVER),
    // batch B3 changed the output; wave 1 consolidation: heritage bases (D3); 4: member call callees
    // (`callee-name-chains`); 5: the class of `this` (`python-proof-coverage`); 6: the TypeScript
    // resolver, `require` bindings, CommonJS exports (`javascript-resolver`).
    version: 6,
    ..crate::rows::JAVASCRIPT
};

crate::plugin::register_row!(P_JAVASCRIPT, JAVASCRIPT);

#[cfg(test)]
mod tests {
    use crate::{QnCtx, extract};

    /// Deliberate deviation from upstream (extract_defs.c:4610, 4191): the TypeScript heritage
    /// walker names the superclass expression, without the `extends` keyword.
    #[test]
    fn class_heritage_gives_the_superclass_expression() {
        let src = "class A extends B {}\nclass C {}\nexport default class D extends mix(E) {}\n";
        let f = extract("c.js", src.as_bytes(), &QnCtx { project: "t" }).unwrap();
        let bases: Vec<(&str, &[String])> = f
            .defs
            .iter()
            .filter(|d| d.label == "Class")
            .map(|d| (d.name.as_str(), d.bases.as_slice()))
            .collect();
        assert_eq!(
            bases,
            [
                ("A", &["B".to_owned()][..]),
                ("C", &[][..]),
                ("D", &["mix(E)".to_owned()][..])
            ]
        );
    }
}
