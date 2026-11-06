//! Batch B3 language modules. One line per language; see `lang/mod.rs`.

#[cfg(feature = "lang-arkts")]
#[path = "arkts.rs"]
mod arkts;
#[cfg(feature = "lang-gdscript")]
#[path = "gdscript.rs"]
mod gdscript;
#[cfg(feature = "lang-javascript")]
#[path = "javascript.rs"]
mod javascript;
#[cfg(feature = "lang-lua")]
#[path = "lua.rs"]
mod lua;
#[cfg(feature = "lang-luau")]
#[path = "luau.rs"]
mod luau;
#[cfg(feature = "lang-perl")]
#[path = "perl.rs"]
mod perl;
#[cfg(feature = "lang-php")]
#[path = "php.rs"]
mod php;
#[cfg(feature = "lang-ruby")]
#[path = "ruby.rs"]
mod ruby;
#[cfg(feature = "lang-squirrel")]
#[path = "squirrel.rs"]
mod squirrel;
#[cfg(feature = "lang-teal")]
#[path = "teal.rs"]
mod teal;
