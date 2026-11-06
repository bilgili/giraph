//! Batch B4 language modules. One line per language; see `lang/mod.rs`.

#[path = "b4_common.rs"]
#[allow(dead_code)] // each helper serves some of the B4 rows; a build with fewer features leaves some unused
mod b4_common;
#[cfg(feature = "lang-crystal")]
#[path = "crystal.rs"]
mod crystal;
#[cfg(feature = "lang-elixir")]
#[path = "elixir.rs"]
mod elixir;
#[cfg(feature = "lang-erlang")]
#[path = "erlang.rs"]
mod erlang;
#[cfg(feature = "lang-gleam")]
#[path = "gleam.rs"]
mod gleam;
#[cfg(feature = "lang-go")]
#[path = "go.rs"]
mod go;
#[cfg(feature = "lang-gomod")]
#[path = "gomod.rs"]
mod gomod;
#[cfg(feature = "lang-gotemplate")]
#[path = "gotemplate.rs"]
mod gotemplate;
#[cfg(feature = "lang-hare")]
#[path = "hare.rs"]
mod hare;
#[cfg(feature = "lang-odin")]
#[path = "odin.rs"]
mod odin;
#[cfg(feature = "lang-pony")]
#[path = "pony.rs"]
mod pony;
#[cfg(feature = "lang-rust")]
#[path = "rust.rs"]
mod rust;
#[cfg(feature = "lang-rustai")]
#[path = "rustai.rs"]
mod rustai;
#[cfg(feature = "lang-templ")]
#[path = "templ.rs"]
mod templ;
#[cfg(feature = "lang-zig")]
#[path = "zig.rs"]
mod zig;
