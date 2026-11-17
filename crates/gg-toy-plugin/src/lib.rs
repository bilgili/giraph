//! Dev-only `.toy` language plugin (AC-3).
//!
//! # Design note
//!
//! Owner: this crate. Seam: it registers one entry in `gg_extract::PLUGINS`
//! and names no engine type. The engine reads the slice only, so linking this
//! crate adds the language with no engine change. A line `fn <name>` of a
//! `.toy` file defines one Function.

use gg_extract::facts::Def;
use gg_extract::{ExtractError, FileFacts, LanguagePlugin, PLUGINS, QnCtx, fqn_compute, fqn_module};
use linkme::distributed_slice;

/// The plugin. `version` is a field so a test can build two versions.
pub struct Toy {
    pub version: u32,
}

impl LanguagePlugin for Toy {
    fn name(&self) -> &'static str {
        "toy"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["toy"]
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn extract(&self, path: &str, src: &[u8], qn: &QnCtx) -> Result<FileFacts, ExtractError> {
        let text = std::str::from_utf8(src).map_err(|_| ExtractError::Parse)?;
        let def = |label: &str, name: &str, line: u32, qn: String| Def {
            label: label.to_owned(),
            name: name.to_owned(),
            qn,
            start_line: line,
            end_line: line,
            signature: String::new(),
            parent: None,
            bases: Vec::new(),
            decorators: Vec::new(),
            return_type: None,
            type_refs: Vec::new(),
            references: Vec::new(),
            exported: true,
            body_hash: [0; 16],
        };
        let mut facts = FileFacts {
            path: path.to_owned(),
            module_qn: fqn_module(qn, path),
            ..FileFacts::default()
        };
        facts.defs.push(def("Module", path, 1, facts.module_qn.clone()));
        for (i, line) in text.lines().enumerate() {
            if let Some(name) = line.strip_prefix("fn ").map(str::trim).filter(|n| !n.is_empty()) {
                let line_no = u32::try_from(i + 1).expect("line number");
                facts
                    .defs
                    .push(def("Function", name, line_no, fqn_compute(qn, path, Some(name))));
            }
        }
        Ok(facts)
    }
}

#[distributed_slice(PLUGINS)]
static TOY: &dyn LanguagePlugin = &Toy { version: 1 };
