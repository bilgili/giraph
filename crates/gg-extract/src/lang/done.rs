//! Languages ported before US-006. One line per language; see `lang/mod.rs`.

#[cfg(feature = "lang-python")]
#[path = "python.rs"]
mod python;
#[cfg(feature = "lang-tsx")]
#[path = "tsx.rs"]
mod tsx;
// The TypeScript module also holds the hooks that `tsx` and `javascript` share.
#[cfg(any(feature = "lang-typescript", feature = "lang-tsx", feature = "lang-javascript"))]
#[path = "typescript.rs"]
pub(super) mod typescript;
