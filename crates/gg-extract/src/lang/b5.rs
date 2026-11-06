//! Batch B5 language modules. One line per language; see `lang/mod.rs`.
//! `common` holds the helpers that several B5 languages share.

#[path = "b5_common.rs"]
#[allow(dead_code)] // a build with few `lang-*` features uses a part of it
mod common;

#[cfg(feature = "lang-agda")]
#[path = "agda.rs"]
mod agda;
#[cfg(feature = "lang-chialisp")]
#[path = "chialisp.rs"]
mod chialisp;
#[cfg(feature = "lang-clojure")]
#[path = "clojure.rs"]
mod clojure;
#[cfg(feature = "lang-commonlisp")]
#[path = "commonlisp.rs"]
mod commonlisp;
#[cfg(feature = "lang-elm")]
#[path = "elm.rs"]
mod elm;
#[cfg(feature = "lang-emacslisp")]
#[path = "emacslisp.rs"]
mod emacslisp;
#[cfg(feature = "lang-fennel")]
#[path = "fennel.rs"]
mod fennel;
#[cfg(feature = "lang-haskell")]
#[path = "haskell.rs"]
mod haskell;
#[cfg(feature = "lang-janet")]
#[path = "janet.rs"]
mod janet;
#[cfg(feature = "lang-lean")]
#[path = "lean.rs"]
mod lean;
#[cfg(feature = "lang-ocaml")]
#[path = "ocaml.rs"]
mod ocaml;
#[cfg(feature = "lang-purescript")]
#[path = "purescript.rs"]
mod purescript;
#[cfg(feature = "lang-racket")]
#[path = "racket.rs"]
mod racket;
#[cfg(feature = "lang-rescript")]
#[path = "rescript.rs"]
mod rescript;
#[cfg(feature = "lang-scheme")]
#[path = "scheme.rs"]
mod scheme;
