//! Batch B6 language modules. One line per language; see `lang/mod.rs`.

#[cfg(feature = "lang-ada")]
#[path = "ada.rs"]
mod ada;
#[cfg(feature = "lang-cairo")]
#[path = "cairo.rs"]
mod cairo;
#[cfg(feature = "lang-cobol")]
#[path = "cobol.rs"]
mod cobol;
#[cfg(feature = "lang-form")]
#[path = "form.rs"]
mod form;
#[cfg(feature = "lang-fortran")]
#[path = "fortran.rs"]
mod fortran;
#[cfg(feature = "lang-func")]
#[path = "func.rs"]
mod func;
#[cfg(feature = "lang-julia")]
#[path = "julia.rs"]
mod julia;
#[cfg(feature = "lang-magma")]
#[path = "magma.rs"]
mod magma;
#[cfg(feature = "lang-matlab")]
#[path = "matlab.rs"]
mod matlab;
#[cfg(feature = "lang-mojo")]
#[path = "mojo.rs"]
mod mojo;
#[cfg(feature = "lang-move")]
#[path = "move.rs"]
mod r#move;
#[cfg(feature = "lang-pascal")]
#[path = "pascal.rs"]
mod pascal;
#[cfg(feature = "lang-plsql")]
#[path = "plsql.rs"]
mod plsql;
#[cfg(feature = "lang-r")]
#[path = "r.rs"]
mod r;
#[cfg(feature = "lang-solidity")]
#[path = "solidity.rs"]
mod solidity;
#[cfg(feature = "lang-sql")]
#[path = "sql.rs"]
mod sql;
#[cfg(feature = "lang-sql")]
#[path = "sql_values.rs"]
mod sql_values;
#[cfg(feature = "lang-sway")]
#[path = "sway.rs"]
mod sway;
#[cfg(feature = "lang-wolfram")]
#[path = "wolfram.rs"]
mod wolfram;
