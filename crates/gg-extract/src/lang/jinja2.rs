//! `jinja2` (batch B7): upstream row `CBM_LANG_JINJA2` (codebase-memory-mcp @
//! d4980ad7570b, MIT). Grammar: vendored `third_party/grammars/jinja2`.
//!
//! The extractors have no Jinja2 branch (0 references), so the row is the
//! generic table path. The dbt pass that uses this grammar to read
//! `{{ ref() }}` in SQL models (extract_dbt.c:171) belongs to the SQL row and
//! feeds the dropped model fields (design D4).

use crate::spec::LangSpec;

pub static SPEC: LangSpec = LangSpec {
    grammar: Some(|| vendored!(tree_sitter_jinja2)),
    ..crate::rows::JINJA2
};

crate::plugin::register_row!(PLUGIN, SPEC);
