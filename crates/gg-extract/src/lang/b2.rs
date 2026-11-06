//! Batch B2 language modules. One line per language; see `lang/mod.rs`.

#[cfg(feature = "lang-apex")]
#[path = "apex.rs"]
mod apex;
#[path = "b2_common.rs"]
mod common;
#[cfg(feature = "lang-csharp")]
#[path = "csharp.rs"]
mod csharp;
#[cfg(feature = "lang-dart")]
#[path = "dart.rs"]
mod dart;
#[cfg(feature = "lang-fsharp")]
#[path = "fsharp.rs"]
mod fsharp;
#[cfg(feature = "lang-groovy")]
#[path = "groovy.rs"]
mod groovy;
#[cfg(feature = "lang-java")]
#[path = "java.rs"]
mod java;
#[cfg(feature = "lang-kotlin")]
#[path = "kotlin.rs"]
mod kotlin;
#[cfg(feature = "lang-scala")]
#[path = "scala.rs"]
mod scala;
#[cfg(feature = "lang-smali")]
#[path = "smali.rs"]
mod smali;
#[cfg(feature = "lang-soql")]
#[path = "soql.rs"]
mod soql;
#[cfg(feature = "lang-sosl")]
#[path = "sosl.rs"]
mod sosl;
#[cfg(feature = "lang-swift")]
#[path = "swift.rs"]
mod swift;
