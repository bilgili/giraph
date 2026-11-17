//! Language plugin contract and registry (design D4, "Extension contract").
//!
//! # Design note
//!
//! Owner: `gg-extract`. Seam: the engine reads [`PLUGINS`] only. A language
//! is a `linkme` entry; the engine never names a language, so a new language
//! needs no engine change (AC-3).
//!
//! - [`TablePlugin`] adapts a linked [`LangSpec`] row, so every linked row is
//!   one plugin. A row without a grammar is data and is not a plugin.
//! - [`Registry`] indexes plugins by extension and refuses two plugins that
//!   claim one extension or one name. The check runs when [`registry`] first
//!   builds, so a wrong link set fails at the first use, not at a later file.
//! - [`fingerprint_inputs_of`] lists what the engine fingerprint covers beyond
//!   the engine version (D3): grammar crate versions, and per plugin its
//!   name, extensions, version, and resolver name and version.
//!
//! Order rule: `linkme` link order is not stable, so every consumer sorts by
//! plugin name first.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use crate::resolve::Resolver;
use crate::spec::LangSpec;
use crate::{ExtractError, FileFacts, QnCtx};

pub trait LanguagePlugin: Sync {
    fn name(&self) -> &'static str;
    /// Extensions without the dot (`"py"`), or whole file names (`"justfile"`).
    fn extensions(&self) -> &'static [&'static str];
    /// Bump when the output of this plugin changes (D3).
    fn version(&self) -> u32;
    fn extract(&self, path: &str, src: &[u8], qn: &QnCtx) -> Result<FileFacts, ExtractError>;
    fn resolver(&self) -> Option<&'static dyn Resolver> {
        None
    }
    /// `cbm_lang_module_is_dir` (helpers.c:1841). Contract: the plugin builds
    /// its QNs as `fqn_compute_lang` does with this flag, so [`def_scope`]
    /// gives the prefix of its top-level definitions.
    fn module_is_dir(&self) -> bool {
        false
    }
    /// Whether this row holds data, not code (query-answer-economy D7): its
    /// name is in [`DATA_ROWS`]. Not an engine fingerprint input.
    fn is_data(&self) -> bool {
        DATA_ROWS.contains(&self.name())
    }
    /// The language family of this row (unproven-match-scope D1): its entry
    /// in [`FAMILIES`], else its own name. Not an engine fingerprint input.
    fn family(&self) -> &'static str {
        FAMILIES
            .iter()
            .find(|(row, _)| *row == self.name())
            .map_or(self.name(), |(_, f)| f)
    }
}

/// Row name → language family (unproven-match-scope D1). A row that is not
/// here is its own family.
pub const FAMILIES: &[(&str, &str)] = &[
    ("c", "c"),
    ("cpp", "c"),
    ("cuda", "c"),
    ("javascript", "ecmascript"),
    ("typescript", "ecmascript"),
    ("tsx", "ecmascript"),
    ("arkts", "ecmascript"),
    ("vue", "ecmascript"),
    ("svelte", "ecmascript"),
    ("astro", "ecmascript"),
    ("html", "ecmascript"),
    ("qml", "ecmascript"),
    ("java", "jvm"),
    ("kotlin", "jvm"),
    ("scala", "jvm"),
    ("groovy", "jvm"),
    ("csharp", "dotnet"),
    ("fsharp", "dotnet"),
    ("glsl", "shader"),
    ("hlsl", "shader"),
    ("slang", "shader"),
    ("wgsl", "shader"),
    ("rust", "rust"),
    ("rustai", "rust"),
    ("go", "go"),
    ("templ", "go"),
    ("php", "php"),
    ("blade", "php"),
    ("lua", "lua"),
    ("luau", "lua"),
    ("teal", "lua"),
    ("fennel", "lua"),
    ("erlang", "beam"),
    ("elixir", "beam"),
    ("gleam", "beam"),
    ("cfml", "cfml"),
    ("cfscript", "cfml"),
    ("objectscript_routine", "objectscript"),
    ("objectscript_udl", "objectscript"),
    ("verilog", "verilog"),
    ("systemverilog", "verilog"),
];

/// The family of the row of `path`; `""` for a path with no plugin.
pub fn family_of_path(path: &str) -> &'static str {
    registry().for_path(path).map_or("", |p| p.family())
}

/// The row names of `family`: its [`FAMILIES`] rows, else the family name
/// itself (a row that is its own family, or `""`).
pub fn family_rows(family: &str) -> Vec<String> {
    let rows: Vec<String> = FAMILIES
        .iter()
        .filter(|(_, f)| *f == family)
        .map(|(r, _)| (*r).to_owned())
        .collect();
    match rows.is_empty() {
        true => vec![family.to_owned()],
        false => rows,
    }
}

/// The data rows (query-answer-economy D7), keyed by row name. A node of a
/// file of one of these rows is configuration or text, not code.
pub const DATA_ROWS: &[&str] = &[
    "json",
    "json5",
    "yaml",
    "toml",
    "ini",
    "csv",
    "xml",
    "properties",
    "dotenv",
    "markdown",
    "rst",
    "po",
    "kdl",
    "ron",
    "requirements",
    "gitignore",
    "gitattributes",
    "sshconfig",
    "diff",
    "bibtex",
    "hyprlang",
    "kconfig",
];

#[linkme::distributed_slice]
pub static PLUGINS: [&'static dyn LanguagePlugin];

/// The `LangSpec` rows that `register_row!` linked, so tests can check every
/// linked row against its upstream data row.
#[linkme::distributed_slice]
pub static LINKED_ROWS: [&'static LangSpec];

/// Plugin for one linked `LangSpec` row.
pub struct TablePlugin(pub &'static LangSpec);

impl LanguagePlugin for TablePlugin {
    fn name(&self) -> &'static str {
        self.0.name
    }
    fn extensions(&self) -> &'static [&'static str] {
        self.0.extensions
    }
    fn version(&self) -> u32 {
        self.0.version
    }
    fn extract(&self, path: &str, src: &[u8], qn: &QnCtx) -> Result<FileFacts, ExtractError> {
        crate::extract_with(self.0, path, src, qn)
    }
    fn resolver(&self) -> Option<&'static dyn Resolver> {
        self.0.resolver
    }
    fn module_is_dir(&self) -> bool {
        self.0.hooks.module_is_dir
    }
}

/// Register a linked row as a plugin. Use once per language module.
macro_rules! register_row {
    ($id:ident, $row:path) => {
        #[linkme::distributed_slice($crate::plugin::PLUGINS)]
        static $id: &dyn $crate::plugin::LanguagePlugin = &$crate::plugin::TablePlugin(&$row);
        const _: () = {
            #[linkme::distributed_slice($crate::plugin::LINKED_ROWS)]
            static ROW: &$crate::spec::LangSpec = &$row;
        };
    };
}
pub(crate) use register_row;

#[derive(Debug, PartialEq, Eq)]
pub enum RegistryError {
    DuplicateName(String),
    DuplicateExtension {
        extension: String,
        first: String,
        second: String,
    },
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::DuplicateName(n) => write!(f, "two plugins are named `{n}`"),
            RegistryError::DuplicateExtension {
                extension,
                first,
                second,
            } => write!(
                f,
                "plugins `{first}` and `{second}` both claim the extension `{extension}`"
            ),
        }
    }
}

impl std::error::Error for RegistryError {}

/// Plugins sorted by name, indexed by extension.
pub struct Registry {
    plugins: Vec<&'static dyn LanguagePlugin>,
    by_key: BTreeMap<&'static str, usize>,
    /// The keys of `by_key` that hold a `/`, in key order (def-scope-one-owner
    /// D4), so `for_path` does not walk every key.
    slash_keys: Vec<(&'static str, usize)>,
}

impl Registry {
    pub fn build(plugins: &[&'static dyn LanguagePlugin]) -> Result<Registry, RegistryError> {
        let mut sorted = plugins.to_vec();
        sorted.sort_by_key(|p| p.name());
        let mut by_key: BTreeMap<&'static str, usize> = BTreeMap::new();
        for (i, p) in sorted.iter().enumerate() {
            if i > 0 && sorted[i - 1].name() == p.name() {
                return Err(RegistryError::DuplicateName(p.name().to_owned()));
            }
            for ext in p.extensions() {
                if let Some(first) = by_key.insert(ext, i) {
                    return Err(RegistryError::DuplicateExtension {
                        extension: (*ext).to_owned(),
                        first: sorted[first].name().to_owned(),
                        second: p.name().to_owned(),
                    });
                }
            }
        }
        let slash_keys = by_key
            .iter()
            .filter(|(k, _)| k.contains('/'))
            .map(|(k, i)| (*k, *i))
            .collect();
        Ok(Registry {
            plugins: sorted,
            by_key,
            slash_keys,
        })
    }

    /// Plugins sorted by name.
    pub fn plugins(&self) -> &[&'static dyn LanguagePlugin] {
        &self.plugins
    }

    /// The plugin of `path` by name and path only (`lang_for_filename`,
    /// language.c:1006; the content probes stay out, design D4). The most
    /// specific rule wins, in this order:
    ///
    /// 1. A key with a `/` that ends the path (`.ssh/config`, language.c:756).
    /// 2. A key equal to the file name (`FILENAME_TABLE`, language.c:726).
    /// 3. `.env.<anything>` is DotEnv (language.c:1022).
    /// 4. A Dockerfile or Containerfile name variant (`Dockerfile.dev`,
    ///    `Containerfile-arm64`; `lang_dockerfile_variant`, language.c:981).
    /// 5. A compound extension, first dot to last (`.blade.php`,
    ///    `COMPOUND_EXT_TABLE`, language.c:1046).
    /// 6. The last extension.
    ///
    /// Rules 3-5 name a row; a row that is not linked gives no plugin, as an
    /// upstream language with no parser does.
    pub fn for_path(&self, path: &str) -> Option<&'static dyn LanguagePlugin> {
        let base = path.rsplit('/').next().unwrap_or(path);
        let suffix = self
            .slash_keys
            .iter()
            .find(|(k, _)| path == *k || path.strip_suffix(*k).is_some_and(|p| p.ends_with('/')))
            .map(|(_, i)| i);
        if let Some(i) = suffix.or_else(|| self.by_key.get(base)) {
            return Some(self.plugins[*i]);
        }
        if base.starts_with(".env.") {
            return self.named("dotenv");
        }
        if self.dockerfile_variant(base) {
            return self.named("dockerfile");
        }
        let last_dot = base.rfind('.')?;
        let mut dot = base.find('.');
        while let Some(i) = dot.filter(|i| *i < last_dot) {
            if let Some((_, row)) = COMPOUND_EXTENSIONS.iter().find(|(e, _)| base[i..] == **e) {
                return self.named(row);
            }
            dot = base[i + 1..].find('.').map(|j| i + 1 + j);
        }
        self.by_key.get(&base[last_dot + 1..]).map(|i| self.plugins[*i])
    }

    /// The linked plugin of a row name.
    fn named(&self, name: &str) -> Option<&'static dyn LanguagePlugin> {
        self.plugins
            .binary_search_by_key(&name, |p| p.name())
            .ok()
            .map(|i| self.plugins[i])
    }

    /// `lang_dockerfile_variant` (language.c:981): `Dockerfile` or
    /// `Containerfile`, a `.`, `-`, or `_`, and at least one more character;
    /// not a `.dockerignore` file, and not a name whose last extension is a
    /// known extension (`Dockerfile.j2` is Jinja2).
    fn dockerfile_variant(&self, base: &str) -> bool {
        for stem in ["Dockerfile", "Containerfile"] {
            let Some(rest) = base.strip_prefix(stem) else { continue };
            if rest.len() < 2 || !matches!(rest.as_bytes()[0], b'.' | b'-' | b'_') {
                continue;
            }
            if base.ends_with(".dockerignore") {
                return false;
            }
            return match base.rfind('.') {
                Some(i) if i >= stem.len() => !self.known_extension(&base[i + 1..]),
                _ => true,
            };
        }
        false
    }

    /// `lang_for_extension` is not `CBM_LANG_COUNT`: a key of a linked plugin or
    /// of any data row (`rows_first_party::data_rows`), linked or not.
    fn known_extension(&self, ext: &str) -> bool {
        self.by_key.contains_key(ext) || crate::rows_first_party::data_rows().any(|r| r.extensions.contains(&ext))
    }
}

/// `COMPOUND_EXT_TABLE` (language.c:1046): compound extension → row name.
const COMPOUND_EXTENSIONS: &[(&str, &str)] = &[
    (".blade.php", "blade"),
    (".drawio.svg", "diagram"),
    (".excalidraw.svg", "diagram"),
    (".excalidraw.json", "diagram"),
];

/// The registry of the linked plugins. Panics when two plugins claim one
/// extension or one name.
pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| Registry::build(&PLUGINS).unwrap_or_else(|e| panic!("plugin registry: {e}")))
}

/// Definition scope of a file (def-scope-one-owner D1): the QN prefix of its
/// top-level definitions, a slice of `module_qn`. The plugin of `path` gives
/// `module_is_dir`; a path with no plugin counts as `false`.
pub fn def_scope<'a>(path: &str, module_qn: &'a str) -> &'a str {
    let dir = registry().for_path(path).is_some_and(|p| p.module_is_dir());
    crate::helpers::def_scope_lang(path, module_qn, dir)
}

/// The linked rows, sorted by name.
pub fn linked_rows() -> Vec<&'static LangSpec> {
    let mut rows = LINKED_ROWS.to_vec();
    rows.sort_by_key(|r| r.name);
    rows
}

/// The registry check as a value, for a caller that wants to report the error.
pub fn check_registry() -> Result<(), RegistryError> {
    Registry::build(&PLUGINS).map(|_| ())
}

/// The linked grammars (`build.rs`): `<crate> <version>` of each enabled
/// tree-sitter crate (from `Cargo.lock`) and `vendored/<name> blake3:<hash>`
/// of each compiled vendored grammar directory, sorted.
const GRAMMAR_VERSIONS: &str = env!("GG_GRAMMAR_VERSIONS");
/// The enabled `lang-*` Cargo features, sorted and joined by `,` (`build.rs`).
const LANG_FEATURES: &str = env!("GG_LANG_FEATURES");

/// Engine fingerprint inputs of a plugin set (design D3), in canonical order:
/// linked grammars (crate versions, vendored directory hashes), the enabled
/// language features, then plugins sorted by name.
pub fn fingerprint_inputs_of(plugins: &[&dyn LanguagePlugin]) -> Vec<String> {
    let mut out: Vec<String> = GRAMMAR_VERSIONS
        .split(';')
        .filter(|g| !g.is_empty())
        .map(|g| format!("grammar {g}"))
        .collect();
    out.push(format!("features {LANG_FEATURES}"));
    let mut sorted = plugins.to_vec();
    sorted.sort_by_key(|p| p.name());
    for p in sorted {
        let mut exts = p.extensions().to_vec();
        exts.sort_unstable();
        let (rname, rversion) = p.resolver().map_or(("", 0), |r| (r.name(), r.version()));
        out.push(format!(
            "plugin {} [{}] v{} resolver {} v{}",
            p.name(),
            exts.join(","),
            p.version(),
            rname,
            rversion
        ));
    }
    out
}

/// The paths of the routing probe: one path for each rule of
/// [`Registry::for_path`] that no extension table holds.
fn routing_paths() -> Vec<String> {
    let mut paths: Vec<String> = COMPOUND_EXTENSIONS.iter().map(|(e, _)| format!("a{e}")).collect();
    paths.extend(
        [
            ".env.x",
            "Dockerfile.dev",
            "Dockerfile_x",
            "Dockerfile.j2",
            "Dockerfile.dockerignore",
            // `cob` is the key of the opt-in `cobol` row: a known extension
            // also when the row is not linked.
            "Dockerfile.cob",
            "Containerfile-arm64",
            ".ssh/config",
            "Makefile",
            "a.blade.php",
        ]
        .map(str::to_owned),
    );
    paths
}

/// The row that [`Registry::for_path`] gives each path of a fixed probe list,
/// as `path=row` (`path=-` for no plugin). A change of a path rule (the
/// `.env.*` rule, the Dockerfile variants, the known extensions, the
/// compound extensions) changes this list.
pub fn routing_probe() -> Vec<String> {
    routing_paths()
        .into_iter()
        .map(|p| format!("{p}={}", registry().for_path(&p).map_or("-", |pl| pl.name())))
        .collect()
}

/// Fingerprint inputs of the linked plugins, the routing probe, then the
/// engine-wide lines: kinds, labels, and passes (`add-schema-and-package-nodes` D8).
pub fn fingerprint_inputs() -> Vec<String> {
    let mut out = fingerprint_inputs_of(registry().plugins());
    out.extend(routing_probe().into_iter().map(|l| format!("route {l}")));
    out.extend(crate::engine_inputs(
        &crate::Kind::ALL,
        crate::LABEL_KINDS,
        crate::PASSES,
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static str, &'static [&'static str], u32);

    #[test]
    fn module_is_dir_follows_the_row() {
        let dir = |p| registry().for_path(p).map(|pl| pl.module_is_dir());
        assert_eq!(dir("a.go"), Some(true));
        assert_eq!(dir("A.java"), Some(true));
        assert_eq!(dir("a.py"), Some(false));
        assert_eq!(dir("a.ts"), Some(false));
        assert_eq!(def_scope("pkg/index/index.go", "pkg.index"), "pkg.index");
        assert_eq!(def_scope("src/index.ts", "src.index"), "src");
        assert_eq!(def_scope("index.unknownext", "index"), "", "no plugin: false");
    }

    impl LanguagePlugin for Fake {
        fn name(&self) -> &'static str {
            self.0
        }
        fn extensions(&self) -> &'static [&'static str] {
            self.1
        }
        fn version(&self) -> u32 {
            self.2
        }
        fn extract(&self, _: &str, _: &[u8], _: &QnCtx) -> Result<FileFacts, ExtractError> {
            Err(ExtractError::NoLanguage)
        }
    }

    static A: Fake = Fake("a", &["x", "y"], 1);
    static B: Fake = Fake("b", &["z", "justfile"], 1);
    static B2: Fake = Fake("b", &["w"], 1);
    static C: Fake = Fake("c", &["y"], 1);
    static A2: Fake = Fake("a", &["x", "y"], 2);

    #[test]
    fn duplicate_extension_is_refused() {
        assert_eq!(
            Registry::build(&[&A, &C]).err(),
            Some(RegistryError::DuplicateExtension {
                extension: "y".into(),
                first: "a".into(),
                second: "c".into()
            })
        );
    }

    #[test]
    fn duplicate_name_is_refused() {
        assert_eq!(
            Registry::build(&[&B, &B2]).err(),
            Some(RegistryError::DuplicateName("b".into()))
        );
    }

    #[test]
    fn lookup_by_extension_and_file_name() {
        let r = Registry::build(&[&B, &A]).unwrap();
        assert_eq!(r.plugins().iter().map(|p| p.name()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(r.for_path("d/e.y").map(|p| p.name()), Some("a"));
        assert_eq!(r.for_path("d/justfile").map(|p| p.name()), Some("b"));
        assert!(r.for_path("d/e.q").is_none());
        assert!(r.for_path("noext").is_none());
    }

    static SSH: Fake = Fake("sshconfig", &["ssh_config", ".ssh/config"], 1);
    static DOCKER: Fake = Fake("dockerfile", &["dockerfile", "Dockerfile", "Containerfile"], 1);
    static ENV: Fake = Fake("dotenv", &["env", ".env"], 1);
    static BLADE: Fake = Fake("blade", &[], 1);
    static PHP: Fake = Fake("php", &["php"], 1);
    static J2: Fake = Fake("jinja2", &["j2"], 1);

    #[test]
    fn routing_by_name_and_path() {
        let r = Registry::build(&[&SSH, &DOCKER, &ENV, &BLADE, &PHP, &J2, &B]).unwrap();
        let name = |p: &str| r.for_path(p).map(|p| p.name());
        // path suffix
        assert_eq!(name(".ssh/config"), Some("sshconfig"));
        assert_eq!(name("home/u/.ssh/config"), Some("sshconfig"));
        assert_eq!(name("x.ssh/config"), None);
        assert_eq!(name("config"), None);
        assert_eq!(name("etc/ssh_config"), Some("sshconfig"));
        // whole name, then the DotEnv prefix
        assert_eq!(name("a/justfile"), Some("b"));
        assert_eq!(name(".env"), Some("dotenv"));
        assert_eq!(name("app/.env.production"), Some("dotenv"));
        assert_eq!(name("x.env"), Some("dotenv"));
        // Dockerfile variants (test_language.c:553, 571)
        for p in [
            "Dockerfile",
            "Dockerfile.debug",
            "Dockerfile-test",
            "Dockerfile_base",
            "Containerfile.arm64",
            "pipeline.Dockerfile",
        ] {
            assert_eq!(name(p), Some("dockerfile"), "{p}");
        }
        assert_eq!(name("Dockerfile.j2"), Some("jinja2"));
        for p in [
            "Dockerfile.dockerignore",
            "Dockerfile.",
            "Dockerfiles",
            "Dock",
            "Dockerf",
            "Containe",
            "a.go",
        ] {
            assert_ne!(name(p), Some("dockerfile"), "{p}");
        }
        // compound extension: the most specific wins
        assert_eq!(name("views/login.blade.php"), Some("blade"));
        assert_eq!(name("index.php"), Some("php"));
        assert_eq!(name("a.drawio.svg"), None); // the diagram row has no plugin
    }

    #[test]
    fn linked_registry_is_valid() {
        check_registry().unwrap();
        let names: Vec<&str> = registry().plugins().iter().map(|p| p.name()).collect();
        for n in ["python", "tsx", "typescript"] {
            assert!(names.contains(&n), "{names:?}");
        }
        // Slice 5: the resolvers enter the engine fingerprint (D3).
        let inputs = fingerprint_inputs();
        assert!(
            inputs.iter().any(|l| l == "plugin python [py] v6 resolver python v5"),
            "{inputs:?}"
        );
        for row in ["tsx", "typescript"] {
            assert!(
                inputs
                    .iter()
                    .any(|l| l.starts_with(&format!("plugin {row} ")) && l.ends_with("v8 resolver typescript v5")),
                "{row}: {inputs:?}"
            );
        }
        // `javascript-resolver` D1: the JavaScript row uses the TypeScript resolver.
        assert!(
            inputs
                .iter()
                .any(|l| l.starts_with("plugin javascript ") && l.ends_with("v6 resolver typescript v5")),
            "{inputs:?}"
        );
        // `signature-type-edges` D8: the bumps are load-bearing (a row whose
        // output changes without one folds TYPE_REF for changed files only),
        // and ArkTS, which clears the copied hook, keeps its version (4 is
        // `callee-name-chains`). `row-fixes-from-probe` D5: `rust`, `rustai`,
        // `csharp`, and `kotlin` each go up by one. `python-proof-coverage`
        // D6: the JS call hook records `self_class_qn`, which only a resolver
        // reads; the host rows
        // and ArkTS have none, so their graph output and version stay.
        // `javascript-resolver` D3: a `require` binding gives no `Variable`
        // node in the shared hooks, so ArkTS and the hosts of an embedded
        // script change their output (tests/js_resolution.rs).
        // `node-key-collisions` D3: the Go method QN changes `go` and `templ`;
        // the overload fold sits in the TypeScript-only hooks, so ArkTS and
        // the hosts of an embedded TypeScript script change and JavaScript
        // does not (tests/ts_overload_sets.rs).
        for (row, v) in [
            ("rust", 5),
            ("rustai", 4),
            ("csharp", 5),
            ("kotlin", 5),
            ("javascript", 6),
            ("html", 6),
            ("vue", 6),
            ("svelte", 6),
            ("astro", 6),
            ("arkts", 6),
            ("go", 3),
            ("templ", 3),
            ("c", 4),
            ("cpp", 5),
            ("cuda", 5),
            ("java", 4),
        ] {
            assert!(
                inputs
                    .iter()
                    .any(|l| l.starts_with(&format!("plugin {row} [")) && l.contains(&format!("] v{v} "))),
                "{row} v{v}: {inputs:?}"
            );
        }
        // `slang-first-class` D5, `slang-member-lookup`: the Slang row and
        // its resolver.
        #[cfg(feature = "lang-slang")]
        assert!(
            inputs
                .iter()
                .any(|l| l.starts_with("plugin slang ") && l.ends_with("v5 resolver slang v2")),
            "{inputs:?}"
        );
    }

    /// The routing probe names the row of each path rule.
    #[test]
    fn routing_probe_names_the_path_rules() {
        let probe = routing_probe();
        for want in [
            ".env.x=dotenv",
            "Dockerfile.dev=dockerfile",
            "Dockerfile_x=dockerfile",
            "a.blade.php=blade",
            "Makefile=makefile",
        ] {
            assert!(probe.iter().any(|l| l == want), "{want}: {probe:?}");
        }
        for path in ["Dockerfile.j2", "Dockerfile.dockerignore", "Dockerfile.cob"] {
            let row = probe.iter().find_map(|l| l.strip_prefix(&format!("{path}=")));
            assert!(row.is_some_and(|r| r != "dockerfile"), "{path}: {probe:?}");
        }
        assert!(fingerprint_inputs().iter().any(|l| l == "route .env.x=dotenv"));
    }

    /// query-answer-economy D7: each data row is a row of the registry, and
    /// the scenarios "JSON and Python" and "Row with embedded code".
    #[test]
    fn data_rows_are_registry_rows() {
        let names: Vec<&str> = registry().plugins().iter().map(|p| p.name()).collect();
        for row in DATA_ROWS {
            assert!(names.contains(row), "{row} is not a registry row");
        }
        let data = |p| registry().for_path(p).map(|pl| pl.is_data());
        assert_eq!(data("a.json"), Some(true));
        assert_eq!(data("a.py"), Some(false));
        assert_eq!(data("comp.vue"), Some(false));
    }

    /// unproven-match-scope D1: the scenarios "Family of a path" and "Row
    /// with no shared family", and the row sets of a family.
    #[test]
    fn families_of_paths() {
        assert_eq!(family_of_path("src/a.tsx"), "ecmascript");
        assert_eq!(family_of_path("src/b.js"), "ecmascript");
        assert_eq!(family_of_path("a.py"), "python");
        assert_eq!(family_of_path("a.swift"), "swift");
        assert_eq!(family_of_path("a.cpp"), family_of_path("a.h"));
        assert_eq!(family_of_path("a.unknownext"), "");
        assert_eq!(family_rows("python"), ["python"]);
        assert_eq!(family_rows(""), [""]);
        assert_eq!(family_rows("jvm"), ["java", "kotlin", "scala", "groovy"]);
    }

    /// unproven-match-scope D1: each name of the table is a registry row of
    /// an `all-languages` build, and no family name is the name of a row
    /// outside its family (a row that is its own family would join it).
    #[cfg(feature = "all-languages")]
    #[test]
    fn family_rows_are_registry_rows() {
        let names: Vec<&str> = registry().plugins().iter().map(|p| p.name()).collect();
        for (row, _) in FAMILIES {
            assert!(names.contains(row), "{row} is not a registry row");
        }
        for (_, family) in FAMILIES {
            if let Some(p) = registry().named(family) {
                assert_eq!(p.family(), *family, "row {family} is outside the family {family}");
            }
        }
    }

    #[test]
    fn fingerprint_inputs_follow_plugin_version_and_ignore_order() {
        let one = fingerprint_inputs_of(&[&A, &B]);
        assert_eq!(one, fingerprint_inputs_of(&[&B, &A]));
        assert_ne!(one, fingerprint_inputs_of(&[&A2, &B]));
        assert!(one.iter().any(|l| l == "plugin a [x,y] v1 resolver  v0"));
    }

    #[test]
    fn fingerprint_inputs_list_the_grammar_crates() {
        let inputs = fingerprint_inputs();
        for g in ["tree-sitter", "tree-sitter-python", "tree-sitter-typescript"] {
            assert!(
                inputs.iter().any(|l| l.starts_with(&format!("grammar {g} "))),
                "{g}: {inputs:?}"
            );
        }
        // US-006: vendored grammars enter as directory content hashes, and the
        // enabled language features enter as one line.
        assert!(
            inputs
                .iter()
                .any(|l| l.starts_with("grammar vendored/javascript blake3:")),
            "{inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|l| l.starts_with("features ") && l.contains("python"))
        );
        // A crate of a language that is off does not enter.
        assert_eq!(
            inputs.iter().any(|l| l.starts_with("grammar tree-sitter-cfml ")),
            cfg!(feature = "lang-cfml")
        );
    }
}
