//! Batch B8 language modules. One line per language; see `lang/mod.rs`.

#[path = "b8_common.rs"]
#[allow(dead_code)] // each helper serves some of the B8 rows; a build with fewer features leaves some unused
mod b8_common;

#[cfg(feature = "lang-astro")]
#[path = "astro.rs"]
mod astro;
#[cfg(feature = "lang-bibtex")]
#[path = "bibtex.rs"]
mod bibtex;
#[cfg(feature = "lang-blade")]
#[path = "blade.rs"]
mod blade;
#[cfg(feature = "lang-css")]
#[path = "css.rs"]
mod css;
#[cfg(feature = "lang-html")]
#[path = "html.rs"]
mod html;
#[cfg(feature = "lang-jsdoc")]
#[path = "jsdoc.rs"]
mod jsdoc;
#[cfg(feature = "lang-liquid")]
#[path = "liquid.rs"]
mod liquid;
#[cfg(feature = "lang-markdown")]
#[path = "markdown.rs"]
mod markdown;
#[cfg(feature = "lang-mermaid")]
#[path = "mermaid.rs"]
mod mermaid;
#[cfg(feature = "lang-po")]
#[path = "po.rs"]
mod po;
#[cfg(feature = "lang-regex")]
#[path = "regex.rs"]
mod regex;
#[cfg(feature = "lang-rst")]
#[path = "rst.rs"]
mod rst;
#[cfg(feature = "lang-scss")]
#[path = "scss.rs"]
mod scss;
#[cfg(feature = "lang-svelte")]
#[path = "svelte.rs"]
mod svelte;
#[cfg(feature = "lang-typst")]
#[path = "typst.rs"]
mod typst;
#[cfg(feature = "lang-vimscript")]
#[path = "vimscript.rs"]
mod vimscript;
#[cfg(feature = "lang-vue")]
#[path = "vue.rs"]
mod vue;
#[cfg(feature = "lang-xml")]
#[path = "xml.rs"]
mod xml;
