//! Batch B1 language modules. One line per language; see `lang/mod.rs`.
//! `c_family` holds the C-family hooks the six rows share.

#[cfg(any(
    feature = "lang-c",
    feature = "lang-cpp",
    feature = "lang-cuda",
    feature = "lang-dlang",
    feature = "lang-ispc",
    feature = "lang-objc",
    // batch B10: the C-family shader rows share these hooks.
    feature = "lang-glsl",
    feature = "lang-hlsl",
    feature = "lang-slang"
))]
#[path = "c_family.rs"]
pub(super) mod c_family;

#[cfg(feature = "lang-c")]
#[path = "c.rs"]
mod c;
#[cfg(feature = "lang-cpp")]
#[path = "cpp.rs"]
mod cpp;
#[cfg(feature = "lang-cuda")]
#[path = "cuda.rs"]
mod cuda;
#[cfg(feature = "lang-dlang")]
#[path = "dlang.rs"]
mod dlang;
#[cfg(feature = "lang-ispc")]
#[path = "ispc.rs"]
mod ispc;
#[cfg(feature = "lang-objc")]
#[path = "objc.rs"]
mod objc;
