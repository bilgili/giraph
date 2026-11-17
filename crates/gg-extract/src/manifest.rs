//! The manifest pass (`add-schema-and-package-nodes` D4): the package name
//! and the dependency names of `Cargo.toml`, `go.mod`, `package.json`,
//! `pom.xml`, and `pyproject.toml`.
//!
//! # Design note
//!
//! Owner of the syntax of the five formats. Seam: [`FileFacts::package`] out
//! (ecosystem, name, dependency names as written); `graph::build` owns the
//! Package node, the edges, and the tree-wide package lookup, and
//! `query::impact` matches names through [`package_key`]. The pass reads the
//! tree that the row already parsed (TOML, JSON, gomod, XML by the path
//! routing), so it adds no parse and no crate. Every rule is a function of
//! the file bytes.
//!
//! [`FileFacts::package`]: crate::FileFacts::package

use tree_sitter::Node;

use crate::ExtractCtx;
use crate::facts::PackageFact;

/// The manifest file names, in byte order.
pub const MANIFEST_NAMES: [&str; 5] = ["Cargo.toml", "go.mod", "package.json", "pom.xml", "pyproject.toml"];

/// The version of the pass (an engine fingerprint input, D8).
pub const VERSION: u32 = 1;

/// The ecosystem of a manifest file name; `None` for any other name.
pub fn ecosystem(basename: &str) -> Option<&'static str> {
    match basename {
        "Cargo.toml" => Some("cargo"),
        "go.mod" => Some("go"),
        "package.json" => Some("npm"),
        "pom.xml" => Some("maven"),
        "pyproject.toml" => Some("python"),
        _ => None,
    }
}

/// The match key of a package name: for `python` the PEP 503 normal form
/// (lowercase, each run of `-`, `_`, `.` is one `-`), else the name as written.
pub fn package_key(ecosystem: &str, name: &str) -> String {
    if ecosystem != "python" {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len());
    let mut sep = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !sep {
                out.push('-');
            }
            sep = true;
        } else {
            out.extend(c.to_lowercase());
            sep = false;
        }
    }
    out
}

/// The grammar row that the path routing gives each ecosystem.
fn row_of(ecosystem: &str) -> &'static str {
    match ecosystem {
        "cargo" | "python" => "toml",
        "npm" => "json",
        "go" => "gomod",
        _ => "xml",
    }
}

/// Fills `ctx.facts.package` for a manifest file (D4).
pub(crate) fn scan(ctx: &mut ExtractCtx) {
    let base = ctx.path.rsplit('/').next().unwrap_or(ctx.path);
    let Some(eco) = ecosystem(base) else { return };
    if ctx.spec.name != row_of(eco) {
        return;
    }
    let (root, src) = (ctx.root, ctx.src);
    let found = match eco {
        "cargo" => cargo(&toml_entries(root, src), src),
        "python" => python(&toml_entries(root, src), src),
        "npm" => npm(root, src),
        "go" => gomod(root, src),
        _ => maven(root, src),
    };
    ctx.facts.package = found.map(|(name, names)| PackageFact {
        ecosystem: eco,
        name,
        deps: sorted_deps(eco, names),
    });
}

/// `names` in source order → sorted by [`package_key`] with a stable sort,
/// each key once: the first spelling in source order survives (D4).
fn sorted_deps(eco: &str, mut names: Vec<String>) -> Vec<String> {
    names.retain(|n| !n.is_empty());
    names.sort_by_key(|n| package_key(eco, n));
    names.dedup_by_key(|n| package_key(eco, n));
    names
}

fn text(n: Node, src: &[u8]) -> String {
    String::from_utf8_lossy(&src[n.byte_range()]).into_owned()
}

fn named_children(n: Node) -> Vec<Node> {
    let mut c = n.walk();
    n.named_children(&mut c).collect()
}

// --- TOML ---

/// One key of a TOML file: the full key path (table header, then the pair
/// key, then the keys of inline tables), with its value node (`None` for a
/// table header), in source order.
type Entry<'t> = (Vec<String>, Option<Node<'t>>);

/// The text of a TOML string without its quotes (escapes are kept as written).
fn toml_string(n: Node, src: &[u8]) -> Option<String> {
    if n.kind() != "string" {
        return None;
    }
    let t = text(n, src);
    for q in ["\"\"\"", "'''", "\"", "'"] {
        if let Some(inner) = t.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return Some(inner.to_owned());
        }
    }
    Some(t)
}

/// The pass descends into an inline table only while its key path is shorter
/// than this. No D4 rule reads a path longer than 6 segments
/// (`tool.poetry.group.<g>.dependencies.<dep>`), and the bound keeps the walk
/// over untrusted bytes shallow and linear.
const MAX_KEY_PATH: usize = 8;

/// The key path of a `bare_key`, `quoted_key`, or `dotted_key`. A stack, not
/// recursion: `dotted_key` nests once per `.`, and the bytes are untrusted.
fn toml_key(n: Node, src: &[u8], out: &mut Vec<String>) {
    let mut stack = vec![n];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "dotted_key" => stack.extend(named_children(n).into_iter().rev()),
            "quoted_key" => {
                let t = text(n, src);
                out.push(t.get(1..t.len().saturating_sub(1)).unwrap_or_default().to_owned());
            }
            _ => out.push(text(n, src)),
        }
    }
}

fn is_key(n: Node) -> bool {
    matches!(n.kind(), "bare_key" | "quoted_key" | "dotted_key")
}

/// The pairs of `n` (a table or an inline table) under `prefix`. Each level
/// adds at least one key segment, so [`MAX_KEY_PATH`] bounds the recursion.
fn toml_pairs<'t>(n: Node<'t>, src: &[u8], prefix: &[String], out: &mut Vec<Entry<'t>>) {
    for p in named_children(n).into_iter().filter(|p| p.kind() == "pair") {
        let kids = named_children(p);
        let (Some(k), Some(v)) = (kids.first(), kids.last()) else {
            continue;
        };
        if !is_key(*k) {
            continue;
        }
        let mut path = prefix.to_vec();
        toml_key(*k, src, &mut path);
        if v.kind() == "inline_table" {
            out.push((path.clone(), None));
            if path.len() < MAX_KEY_PATH {
                toml_pairs(*v, src, &path, out);
            }
        } else {
            out.push((path, Some(*v)));
        }
    }
}

/// Every key of a TOML document in source order.
fn toml_entries<'t>(root: Node<'t>, src: &[u8]) -> Vec<Entry<'t>> {
    let mut out = Vec::new();
    toml_pairs(root, src, &[], &mut out);
    for t in named_children(root) {
        if !matches!(t.kind(), "table" | "table_array_element") {
            continue;
        }
        let mut path = Vec::new();
        if let Some(k) = named_children(t).into_iter().find(|k| is_key(*k)) {
            toml_key(k, src, &mut path);
        }
        out.push((path.clone(), None));
        toml_pairs(t, src, &path, &mut out);
    }
    out
}

fn toml_str_at(entries: &[Entry], path: &[&str], src: &[u8]) -> Option<String> {
    entries
        .iter()
        .find(|(p, v)| p.iter().map(String::as_str).eq(path.iter().copied()) && v.is_some())
        .and_then(|(_, v)| v.and_then(|v| toml_string(v, src)))
}

/// The string elements of a TOML array value.
fn toml_strings(v: Option<Node>, src: &[u8]) -> Vec<String> {
    v.filter(|v| v.kind() == "array")
        .map(|v| {
            named_children(v)
                .into_iter()
                .filter_map(|s| toml_string(s, src))
                .collect()
        })
        .unwrap_or_default()
}

const CARGO_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// `Cargo.toml`: `[package] name`, and the keys of the dependency tables, at
/// the top or under `[target.<cfg>]`; a `package = "<real>"` value replaces
/// the key of its own table entry (one key can name two packages in two
/// tables).
fn cargo(entries: &[Entry], src: &[u8]) -> Option<(String, Vec<String>)> {
    let name = toml_str_at(entries, &["package", "name"], src)?;
    // One dependency per table entry (the key path up to the dependency key).
    let mut deps: Vec<String> = Vec::new();
    let mut at: std::collections::BTreeMap<&[String], usize> = std::collections::BTreeMap::new();
    for (p, v) in entries {
        let rest = match p.as_slice() {
            [t, rest @ ..] if CARGO_TABLES.contains(&t.as_str()) => rest,
            [target, _, t, rest @ ..] if target == "target" && CARGO_TABLES.contains(&t.as_str()) => rest,
            _ => continue,
        };
        let Some((dep, tail)) = rest.split_first() else {
            continue;
        };
        let i = *at.entry(&p[..p.len() - tail.len()]).or_insert_with(|| {
            deps.push(dep.clone());
            deps.len() - 1
        });
        if tail == ["package"]
            && let Some(r) = v.and_then(|v| toml_string(v, src))
        {
            deps[i] = r;
        }
    }
    Some((name, deps))
}

/// The PEP 508 name of a requirement: the leading run of letters, digits,
/// `.`, `_`, and `-`.
fn pep508_name(req: &str) -> String {
    req.trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect()
}

/// `pyproject.toml`: `[project] name`, else `[tool.poetry] name`; the PEP 508
/// names of `[project] dependencies`, `[project.optional-dependencies]`, and
/// `[dependency-groups]`; the keys of the Poetry dependency tables except
/// `python`.
fn python(entries: &[Entry], src: &[u8]) -> Option<(String, Vec<String>)> {
    let name = toml_str_at(entries, &["project", "name"], src)
        .or_else(|| toml_str_at(entries, &["tool", "poetry", "name"], src))?;
    let mut deps = Vec::new();
    for (p, v) in entries {
        let p: Vec<&str> = p.iter().map(String::as_str).collect();
        match p.as_slice() {
            ["project", "dependencies"] | ["project", "optional-dependencies", _] | ["dependency-groups", _] => {
                deps.extend(toml_strings(*v, src).iter().map(|r| pep508_name(r)));
            }
            ["tool", "poetry", "dependencies" | "dev-dependencies", k, ..]
            | ["tool", "poetry", "group", _, "dependencies", k, ..]
                if *k != "python" =>
            {
                deps.push((*k).to_owned());
            }
            _ => {}
        }
    }
    Some((name, deps))
}

// --- JSON ---

fn json_string(n: Node, src: &[u8]) -> Option<String> {
    (n.kind() == "string").then(|| {
        named_children(n)
            .into_iter()
            .filter(|c| c.kind() == "string_content")
            .map(|c| text(c, src))
            .collect()
    })
}

/// The pairs of a JSON object as (key, value).
fn json_pairs<'t>(obj: Node<'t>, src: &[u8]) -> Vec<(String, Node<'t>)> {
    named_children(obj)
        .into_iter()
        .filter(|p| p.kind() == "pair")
        .filter_map(|p| {
            let k = p.child_by_field_name("key")?;
            let v = p.child_by_field_name("value")?;
            Some((json_string(k, src)?, v))
        })
        .collect()
}

const NPM_TABLES: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

/// `package.json`: the top-level `"name"` string, and the keys of the four
/// dependency objects.
fn npm(root: Node, src: &[u8]) -> Option<(String, Vec<String>)> {
    let obj = named_children(root).into_iter().find(|n| n.kind() == "object")?;
    let top = json_pairs(obj, src);
    let name = top
        .iter()
        .find(|(k, _)| k == "name")
        .and_then(|(_, v)| json_string(*v, src))?;
    let mut deps = Vec::new();
    for (k, v) in &top {
        if NPM_TABLES.contains(&k.as_str()) && v.kind() == "object" {
            deps.extend(json_pairs(*v, src).into_iter().map(|(k, _)| k));
        }
    }
    Some((name, deps))
}

// --- go.mod ---

/// `go.mod`: the `module` path, and the module path of each `require`.
fn gomod(root: Node, src: &[u8]) -> Option<(String, Vec<String>)> {
    let kids = named_children(root);
    let path_of = |n: Node| {
        named_children(n)
            .into_iter()
            .find(|c| c.kind() == "module_path")
            .map(|c| text(c, src).trim_matches('"').to_owned())
    };
    let name = kids
        .iter()
        .find(|n| n.kind() == "module_directive")
        .and_then(|n| path_of(*n))?;
    let deps = kids
        .iter()
        .filter(|n| n.kind() == "require_directive")
        .flat_map(|n| named_children(*n))
        .filter(|s| s.kind() == "require_spec")
        .filter_map(path_of)
        .collect();
    Some((name, deps))
}

// --- pom.xml ---

/// The tag name of an `element`.
fn xml_name(el: Node, src: &[u8]) -> Option<String> {
    let tag = named_children(el)
        .into_iter()
        .find(|c| matches!(c.kind(), "STag" | "EmptyElemTag"))?;
    named_children(tag)
        .into_iter()
        .find(|c| c.kind() == "Name")
        .map(|n| text(n, src))
}

/// The child elements of an `element`.
fn xml_children(el: Node) -> Vec<Node> {
    named_children(el)
        .into_iter()
        .filter(|c| c.kind() == "content")
        .flat_map(named_children)
        .filter(|c| c.kind() == "element")
        .collect()
}

fn xml_child<'t>(el: Node<'t>, name: &str, src: &[u8]) -> Option<Node<'t>> {
    xml_children(el)
        .into_iter()
        .find(|c| xml_name(*c, src).as_deref() == Some(name))
}

/// The trimmed character data of the child element `name`.
fn xml_text(el: Node, name: &str, src: &[u8]) -> Option<String> {
    let c = xml_child(el, name, src)?;
    let t: String = named_children(c)
        .into_iter()
        .filter(|k| k.kind() == "content")
        .flat_map(named_children)
        .filter(|k| k.kind() == "CharData")
        .map(|k| text(k, src))
        .collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

/// `pom.xml`: `<groupId>:<artifactId>` of `<project>` (the `groupId` of
/// `<parent>` when the project has none), and of each `<dependency>` of
/// `<project><dependencies>`, after the `groupId` properties of the same file.
fn maven(root: Node, src: &[u8]) -> Option<(String, Vec<String>)> {
    let project = named_children(root)
        .into_iter()
        .find(|n| n.kind() == "element" && xml_name(*n, src).as_deref() == Some("project"))?;
    let parent_group = xml_child(project, "parent", src).and_then(|p| xml_text(p, "groupId", src));
    let group = xml_text(project, "groupId", src).or_else(|| parent_group.clone())?;
    let artifact = xml_text(project, "artifactId", src)?;
    let subst = |v: String| {
        let mut v = v.replace("${project.groupId}", &group).replace("${groupId}", &group);
        if let Some(pg) = &parent_group {
            v = v.replace("${project.parent.groupId}", pg);
        }
        v
    };
    let deps = xml_child(project, "dependencies", src)
        .map(|ds| {
            xml_children(ds)
                .into_iter()
                .filter(|d| xml_name(*d, src).as_deref() == Some("dependency"))
                .filter_map(|d| {
                    let g = subst(xml_text(d, "groupId", src)?);
                    let a = subst(xml_text(d, "artifactId", src)?);
                    Some(format!("{g}:{a}"))
                })
                .collect()
        })
        .unwrap_or_default();
    Some((format!("{group}:{artifact}"), deps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{QnCtx, extract};

    fn pkg(path: &str, src: &str) -> Option<PackageFact> {
        extract(path, src.as_bytes(), &QnCtx { project: "" })
            .expect("parses")
            .package
    }

    fn deps(p: &Option<PackageFact>) -> Vec<&str> {
        p.as_ref().expect("a package").deps.iter().map(String::as_str).collect()
    }

    #[test]
    fn keys_and_ecosystems() {
        assert_eq!(package_key("python", "Foo_Bar"), "foo-bar");
        assert_eq!(package_key("python", "a.-_b"), "a-b");
        assert_eq!(package_key("cargo", "Foo_Bar"), "Foo_Bar");
        let mut sorted = MANIFEST_NAMES;
        sorted.sort_unstable();
        assert_eq!(sorted, MANIFEST_NAMES);
        assert!(MANIFEST_NAMES.iter().all(|m| ecosystem(m).is_some()));
        assert_eq!(ecosystem("Cargo.lock"), None);
    }

    #[test]
    fn cargo_tables_renames_and_targets() {
        let p = pkg(
            "app/Cargo.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ncore = { path = \"../core\" }\nserde = \"1\"\nfoo = { package = \"real-foo\", version = \"1\" }\nbaz.workspace = true\n\n[dependencies.bar]\nversion = \"1\"\n\n[dev-dependencies]\nproptest = \"1\"\n\n[build-dependencies]\ncc = \"1\"\n\n[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n\n[workspace.dependencies]\nignored = \"1\"\n",
        );
        let p2 = p.clone().unwrap();
        assert_eq!((p2.ecosystem, p2.name.as_str()), ("cargo", "app"));
        assert_eq!(
            deps(&p),
            ["bar", "baz", "cc", "core", "libc", "proptest", "real-foo", "serde"]
        );
    }

    /// One key renamed to two packages in two tables gives both (D4: the
    /// `package` value replaces the key of its own table entry).
    #[test]
    fn cargo_rename_per_table_entry() {
        let p = pkg(
            "Cargo.toml",
            "[package]\nname = \"app\"\n[dependencies]\nfoo = { package = \"a\" }\n[target.'cfg(unix)'.dependencies.foo]\npackage = \"b\"\n[dev-dependencies]\nfoo = \"1\"\n",
        );
        assert_eq!(deps(&p), ["a", "b", "foo"]);
    }

    /// Repository bytes are untrusted: deep inline tables and long dotted
    /// keys, in any table, extract without a stack overflow.
    #[test]
    fn deep_toml_does_not_overflow() {
        let n = 100_000;
        let deep = format!("{}1{}", "{a=".repeat(n), "}".repeat(n));
        let dotted = format!("{}b", "a.".repeat(n));
        let src = format!(
            "[package]\nname = \"app\"\n[dependencies]\nfoo = {{ package = \"real\", x = {deep} }}\n{dotted} = 1\n[dev]\nx = {deep}\n{dotted} = 1\n"
        );
        let p = pkg("Cargo.toml", &src);
        assert_eq!(deps(&p), ["a", "real"]);
        let py = format!("[project]\nname = \"svc\"\ndependencies = [\"x\"]\n[tool]\ny = {deep}\n{dotted} = 1\n");
        assert_eq!(deps(&pkg("pyproject.toml", &py)), ["x"]);
    }

    #[test]
    fn cargo_workspace_root_has_no_package() {
        assert_eq!(pkg("Cargo.toml", "[workspace]\nmembers = [\"app\", \"core\"]\n"), None);
    }

    #[test]
    fn pyproject_all_tables() {
        let p = pkg(
            "pyproject.toml",
            "[project]\nname = \"svc\"\ndependencies = [\"Foo_Bar>=1\", \"foo-bar\", \"requests[socks] ; python_version > '3'\"]\n\n[project.optional-dependencies]\ntest = [\"pytest>=7\"]\n\n[dependency-groups]\ndev = [\"ruff\", { include-group = \"test\" }]\n\n[tool.poetry.dependencies]\npython = \"^3.11\"\nclick = \"*\"\n\n[tool.poetry.dev-dependencies]\nblack = \"*\"\n\n[tool.poetry.group.docs.dependencies]\nmkdocs = \"*\"\n",
        );
        assert_eq!(p.as_ref().unwrap().name, "svc");
        // `Foo_Bar` before `foo-bar`: the first spelling survives.
        assert_eq!(
            deps(&p),
            ["black", "click", "Foo_Bar", "mkdocs", "pytest", "requests", "ruff"]
        );
    }

    #[test]
    fn poetry_name_and_no_name() {
        let p = pkg(
            "pyproject.toml",
            "[tool.poetry]\nname = \"poet\"\n[tool.poetry.dependencies]\npython = \"*\"\n",
        );
        assert_eq!(p.as_ref().unwrap().name, "poet");
        assert!(deps(&p).is_empty());
        assert_eq!(pkg("pyproject.toml", "[tool.ruff]\nline-length = 100\n"), None);
    }

    #[test]
    fn package_json_tables() {
        let p = pkg(
            "web/package.json",
            r#"{"name": "@acme/web", "version": "1.0.0",
               "dependencies": {"react": "^18", "@acme/core": "workspace:*"},
               "devDependencies": {"vitest": "1"}, "peerDependencies": {"react-dom": "*"},
               "optionalDependencies": {"fsevents": "*"}, "scripts": {"build": "x"}}"#,
        );
        assert_eq!(p.as_ref().unwrap().name, "@acme/web");
        assert_eq!(deps(&p), ["@acme/core", "fsevents", "react", "react-dom", "vitest"]);
        assert_eq!(pkg("package.json", r#"{"private": true}"#), None);
    }

    #[test]
    fn go_mod_single_and_block() {
        let p = pkg(
            "go.mod",
            "module github.com/acme/app\n\ngo 1.21\n\nrequire github.com/x/y v1.0.0\n\nrequire (\n\tgithub.com/a/b v1.2.3 // indirect\n\tgolang.org/x/c v0.1.0\n)\n",
        );
        assert_eq!(p.as_ref().unwrap().name, "github.com/acme/app");
        assert_eq!(deps(&p), ["github.com/a/b", "github.com/x/y", "golang.org/x/c"]);
    }

    #[test]
    fn pom_parent_group_and_properties() {
        let p = pkg(
            "app/pom.xml",
            "<?xml version=\"1.0\"?>\n<project>\n  <parent><groupId>com.acme</groupId><artifactId>parent</artifactId></parent>\n  <artifactId>app</artifactId>\n  <dependencies>\n    <dependency><groupId>${project.groupId}</groupId><artifactId>core</artifactId></dependency>\n    <dependency><groupId>${project.parent.groupId}</groupId><artifactId>util</artifactId></dependency>\n    <dependency><groupId>org.junit</groupId><artifactId>junit</artifactId></dependency>\n    <dependency><groupId>${other}</groupId><artifactId>x</artifactId></dependency>\n  </dependencies>\n  <dependencyManagement><dependencies><dependency><groupId>m</groupId><artifactId>managed</artifactId></dependency></dependencies></dependencyManagement>\n</project>\n",
        );
        assert_eq!(p.as_ref().unwrap().name, "com.acme:app");
        assert_eq!(
            deps(&p),
            ["${other}:x", "com.acme:core", "com.acme:util", "org.junit:junit"]
        );
    }

    #[test]
    fn other_files_have_no_package() {
        assert_eq!(pkg("config.toml", "[package]\nname = \"x\"\n"), None);
        assert_eq!(pkg("a/tsconfig.json", r#"{"name": "x"}"#), None);
    }
}
