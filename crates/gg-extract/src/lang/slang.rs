//! `slang` (batch B10): upstream row `CBM_LANG_SLANG` with its special
//! cases as `LangHooks`. Grammar: crate `tree-sitter-slang` 0.3.1`.
//! The C declarator rules live in `lang/c_family.rs`; this row reuses them
//! (extract_defs.c:724, 5579 and helpers.c:1156; see `docs/port-status.md`).
//!
//! First-party divergence (`slang-first-class`): the data row is the patched
//! row `rows_first_party::SLANG` (D2); a namespace and an `extension` open a
//! scope (D1, D3); `slang_imports` records the module imports (D4) that the
//! resolver `slang_resolve` reads (D5).

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::helpers::node_text;
use crate::imports::{generic_import, push_import};
use crate::lang::b1::c_family;
use crate::spec::{LangHooks, LangSpec};

static HOOKS: LangHooks = LangHooks {
    def: Some(c_family::def_hook),
    defs_done: Some(c_family::defs_done),
    import: Some(slang_imports),
    namespace_kinds: &["namespace_definition", "extension_specifier"],
    func_qn: Some(c_family::func_scope_qn),
    class_qn: Some(c_family::class_scope_qn),
    ..LangHooks::NONE
};

/// Where a node sits: a direct child of the root, inside a top-level
/// preprocessor conditional block, or deeper.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Top,
    Cond,
    Nested,
}

/// Slang imports (D4), in source order after `#include`
/// (`c_family::c_imports`):
/// - a top-level `import a.b;` / `__exported import a.b;`, also in a
///   top-level conditional block, is a module import with the text `a.b`;
///   its index goes to `FileFacts::slang_modules`;
/// - a top-level string import (`import_declaration`) keeps the generic import;
/// - `slang_scope_open`: an `#include`, an `__include`, a string import, or
///   any other import, an `implementing`, a `using` (`slang-member-lookup`
///   D3); `slang_exports_open`: an `__exported import`, an `#include`, an
///   `__include`.
///
/// The grammar has no rule for an import in a conditional block or for
/// `__include`: they parse as a `declaration` or `expression_statement`
/// whose first token is the keyword, so the walk reads that token and the
/// node text.
fn slang_imports(ctx: &mut ExtractCtx) {
    c_family::c_imports(ctx);
    let (mut scope, mut exports) = (false, false);
    let root = ctx.root;
    let mut c = root.walk();
    let mut stack: Vec<(Node, At)> = root.children(&mut c).map(|k| (k, At::Top)).collect();
    stack.reverse();
    while let Some((n, at)) = stack.pop() {
        let mut inner = At::Nested;
        // A node read as an import is not walked further, so a keyword leaf
        // below reaches the last arm only when no import node holds it.
        let mut descend = false;
        match n.kind() {
            "preproc_if" | "preproc_ifdef" | "preproc_elif" | "preproc_elifdef" | "preproc_else"
                if at != At::Nested =>
            {
                inner = At::Cond;
                descend = true;
            }
            "preproc_include" => (scope, exports) = (true, true),
            "import_declaration" => {
                scope = true;
                if at == At::Top {
                    generic_import(ctx, n);
                }
            }
            "import_statement" => {
                let mut c = n.walk();
                exports |= n.children(&mut c).any(|k| k.kind() == "__exported");
                if at == At::Nested {
                    scope = true;
                } else {
                    let mut c = n.walk();
                    let text = n
                        .named_children(&mut c)
                        .filter(|k| k.kind() == "identifier")
                        .map(|k| node_text(k, ctx.src))
                        .collect::<Vec<_>>()
                        .join(".");
                    push_module(ctx, text);
                }
            }
            "declaration" | "expression_statement" => {
                let mut leaf = n;
                while let Some(k) = leaf.child(0) {
                    leaf = k;
                }
                match &*node_text(leaf, ctx.src) {
                    kw @ ("import" | "__exported") => {
                        exports |= kw == "__exported";
                        match module_text(&node_text(n, ctx.src)) {
                            Some(text) if at == At::Cond => push_module(ctx, text),
                            _ => scope = true,
                        }
                    }
                    "__include" => (scope, exports) = (true, true),
                    _ => descend = true,
                }
            }
            // A keyword that no import node holds (error recovery): an
            // import the resolver cannot see.
            _ if n.child_count() == 0 => match &*node_text(n, ctx.src) {
                "import" => {
                    scope = true;
                    if at == At::Top {
                        generic_import(ctx, n);
                    }
                }
                "__exported" | "__include" => (scope, exports) = (true, true),
                // `implementing m;` joins the module `m`, `using` splices
                // the names of a namespace (`slang-member-lookup` D3).
                "implementing" | "using" => scope = true,
                _ => {}
            },
            _ => descend = true,
        }
        if !descend {
            continue;
        }
        let mut c = n.walk();
        let from = stack.len();
        stack.extend(n.children(&mut c).map(|k| (k, inner)));
        stack[from..].reverse();
    }
    ctx.facts.slang_scope_open = scope;
    ctx.facts.slang_exports_open = exports;
}

/// A module import with the text `text`.
fn push_module(ctx: &mut ExtractCtx, text: String) {
    if !text.is_empty() {
        ctx.facts.slang_modules.push(ctx.facts.imports.len());
        push_import(ctx, text);
    }
}

/// The module text `a.b` of `[__exported] import a.b;` when the rest is a
/// dotted identifier.
fn module_text(text: &str) -> Option<String> {
    let t = text.trim().strip_suffix(';')?.trim_end();
    let t = match t.strip_prefix("__exported") {
        Some(r) if r.starts_with(char::is_whitespace) => r.trim_start(),
        _ => t,
    };
    let t = t
        .strip_prefix("import")
        .filter(|r| r.starts_with(char::is_whitespace))?
        .trim();
    let ident = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    t.split('.').all(ident).then(|| t.to_owned())
}

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| tree_sitter_slang::LANGUAGE_SLANG.into()),
    hooks: &HOOKS,
    resolver: Some(&crate::slang_resolve::SLANG_RESOLVER),
    // The hooks change the output of the generic table path (D3); 3:
    // qualified bases (`cpp-qualified-calls-and-bases` D3); 4: the
    // first-party rules of `slang-first-class`; 5: the resolver facts of
    // `slang-member-lookup` D3.
    version: 5,
    ..crate::rows_first_party::SLANG
};

crate::plugin::register_row!(PLUGIN, SPEC);
