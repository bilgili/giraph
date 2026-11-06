//! Linked languages (US-006, design D4).
//!
//! # Design note
//!
//! Owner: `gg-extract`. Each linked language is one file `lang/<name>.rs`. It
//! holds the language's `LangSpec` row (built from the data row in `rows.rs`
//! with struct update syntax), its hooks, and its own `register_row!`. The
//! Cargo feature `lang-<name>` gates the file, so a language that is off is not
//! compiled and not linked.
//!
//! The batch list files (`b1.rs` .. `b10.rs`, `done.rs`) declare the modules,
//! one `#[cfg]` line per language. A port batch owns its list file, its
//! language files, and its section of `Cargo.toml`, so two batches never edit
//! one shared line.
//!
//! Grammar source: a crate (an optional dependency that the feature turns on)
//! or a vendored C grammar. `build.rs` compiles `third_party/grammars/<name>`
//! when the feature `lang-<name>` is on and that directory exists; the module
//! links it with [`vendored!`].

/// The `tree_sitter::Language` of a vendored grammar: `$sym` is the C entry
/// function that `build.rs` compiles from `third_party/grammars/<name>`.
macro_rules! vendored {
    ($sym:ident) => {{
        unsafe extern "C" {
            fn $sym() -> *const ();
        }
        // SAFETY: `$sym` is the entry function of a tree-sitter grammar that
        // `build.rs` compiled and linked. It returns a static `TSLanguage`.
        tree_sitter::Language::from(unsafe { tree_sitter_language::LanguageFn::from_raw($sym) })
    }};
}

mod b1;
mod b10;
mod b2;
mod b3;
mod b4;
mod b5;
mod b6;
mod b7;
mod b8;
mod b9;
mod done;
