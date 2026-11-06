//! Batch B10 language modules. One line per language; see `lang/mod.rs`.

#[cfg(any(feature = "lang-verilog", feature = "lang-systemverilog", feature = "lang-llvm_ir"))]
#[path = "hdl.rs"]
// A build with only `lang-llvm_ir` uses `first_leaf_identifier` alone.
#[cfg_attr(not(any(feature = "lang-verilog", feature = "lang-systemverilog")), allow(dead_code))]
mod hdl;

#[cfg(feature = "lang-beancount")]
#[path = "beancount.rs"]
mod beancount;
#[cfg(feature = "lang-cfml")]
#[path = "cfml.rs"]
mod cfml;
#[cfg(feature = "lang-cfscript")]
#[path = "cfscript.rs"]
mod cfscript;
#[cfg(feature = "lang-devicetree")]
#[path = "devicetree.rs"]
mod devicetree;
#[cfg(feature = "lang-glsl")]
#[path = "glsl.rs"]
mod glsl;
#[cfg(feature = "lang-hlsl")]
#[path = "hlsl.rs"]
mod hlsl;
#[cfg(feature = "lang-linkerscript")]
#[path = "linkerscript.rs"]
mod linkerscript;
#[cfg(feature = "lang-llvm_ir")]
#[path = "llvm_ir.rs"]
mod llvm_ir;
#[cfg(any(feature = "lang-objectscript_routine", feature = "lang-objectscript_udl"))]
#[path = "objectscript.rs"]
mod objectscript;
#[cfg(feature = "lang-objectscript_routine")]
#[path = "objectscript_routine.rs"]
mod objectscript_routine;
#[cfg(feature = "lang-objectscript_udl")]
#[path = "objectscript_udl.rs"]
mod objectscript_udl;
#[cfg(feature = "lang-pine")]
#[path = "pine.rs"]
mod pine;
#[cfg(feature = "lang-qml")]
#[path = "qml.rs"]
mod qml;
#[cfg(feature = "lang-slang")]
#[path = "slang.rs"]
mod slang;
#[cfg(feature = "lang-systemverilog")]
#[path = "systemverilog.rs"]
mod systemverilog;
#[cfg(feature = "lang-tablegen")]
#[path = "tablegen.rs"]
mod tablegen;
#[cfg(feature = "lang-tlaplus")]
#[path = "tlaplus.rs"]
mod tlaplus;
#[cfg(feature = "lang-verilog")]
#[path = "verilog.rs"]
mod verilog;
#[cfg(feature = "lang-vhdl")]
#[path = "vhdl.rs"]
mod vhdl;
#[cfg(feature = "lang-wgsl")]
#[path = "wgsl.rs"]
mod wgsl;
