//! Batch B7 language modules. One line per language; see `lang/mod.rs`.
//! `b7_common` holds the helpers that several B7 languages share.

#[path = "b7_common.rs"]
#[allow(dead_code)] // a build with few `lang-*` features uses a part of it
mod b7_common;

#[cfg(feature = "lang-assembly")]
#[path = "assembly.rs"]
mod assembly;
#[cfg(feature = "lang-awk")]
#[path = "awk.rs"]
mod awk;
#[cfg(feature = "lang-bash")]
#[path = "bash.rs"]
mod bash;
#[cfg(feature = "lang-bicep")]
#[path = "bicep.rs"]
mod bicep;
#[cfg(feature = "lang-bitbake")]
#[path = "bitbake.rs"]
mod bitbake;
#[cfg(feature = "lang-cmake")]
#[path = "cmake.rs"]
mod cmake;
#[cfg(feature = "lang-dockerfile")]
#[path = "dockerfile.rs"]
mod dockerfile;
#[cfg(feature = "lang-fish")]
#[path = "fish.rs"]
mod fish;
#[cfg(feature = "lang-gn")]
#[path = "gn.rs"]
mod gn;
#[cfg(feature = "lang-hcl")]
#[path = "hcl.rs"]
mod hcl;
#[cfg(feature = "lang-jinja2")]
#[path = "jinja2.rs"]
mod jinja2;
#[cfg(feature = "lang-just")]
#[path = "just.rs"]
mod just;
#[cfg(feature = "lang-kconfig")]
#[path = "kconfig.rs"]
mod kconfig;
#[cfg(feature = "lang-makefile")]
#[path = "makefile.rs"]
mod makefile;
#[cfg(feature = "lang-meson")]
#[path = "meson.rs"]
mod meson;
#[cfg(feature = "lang-nasm")]
#[path = "nasm.rs"]
mod nasm;
#[cfg(feature = "lang-nickel")]
#[path = "nickel.rs"]
mod nickel;
#[cfg(feature = "lang-nix")]
#[path = "nix.rs"]
mod nix;
#[cfg(feature = "lang-powershell")]
#[path = "powershell.rs"]
mod powershell;
#[cfg(feature = "lang-puppet")]
#[path = "puppet.rs"]
mod puppet;
#[cfg(feature = "lang-starlark")]
#[path = "starlark.rs"]
mod starlark;
#[cfg(feature = "lang-tcl")]
#[path = "tcl.rs"]
mod tcl;
#[cfg(feature = "lang-zsh")]
#[path = "zsh.rs"]
mod zsh;
