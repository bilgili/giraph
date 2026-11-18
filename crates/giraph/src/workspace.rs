//! The workspace file of `giraph mcp --workspace` (add-multi-repo-graph D2):
//! the parse, the name rules, the dependency rules, the cycle check, and the
//! topological order. Pure: no git, no store.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The most repositories of one workspace (D2, "Resource budgets").
pub const MAX_REPOS: usize = 32;

/// One `[[repo]]` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// The path of the table, resolved against the directory of the file.
    pub path: PathBuf,
    /// The names of the repositories that this one depends on, in file order.
    pub depends_on: Vec<String>,
}

/// The checked workspace: the entries in byte order of the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub repos: Vec<Entry>,
}

impl Workspace {
    /// The names in byte order.
    pub fn names(&self) -> Vec<&str> {
        self.repos.iter().map(|e| e.name.as_str()).collect()
    }

    /// The repositories whose `depends_on` lists `name`, in name order.
    pub fn dependents(&self, name: &str) -> Vec<&str> {
        self.repos
            .iter()
            .filter(|e| e.depends_on.iter().any(|d| d == name))
            .map(|e| e.name.as_str())
            .collect()
    }

    /// `name` and every repository that depends on it, directly or through
    /// other repositories, in the order of [`order`] (D7 step 1). `name` is
    /// first: every other repository of the set lists one of the set, and
    /// the dependencies have no cycle, so `name` alone has no dependency in
    /// the set.
    pub fn walk_order(&self, name: &str) -> Vec<String> {
        let mut set: BTreeSet<&str> = BTreeSet::from([name]);
        loop {
            let more: Vec<&str> = self
                .repos
                .iter()
                .filter(|e| !set.contains(e.name.as_str()) && e.depends_on.iter().any(|d| set.contains(d.as_str())))
                .map(|e| e.name.as_str())
                .collect();
            if more.is_empty() {
                break;
            }
            set.extend(more);
        }
        order(&set, &self.deps())
    }

    /// The dependency lists by name.
    pub fn deps(&self) -> BTreeMap<&str, Vec<&str>> {
        self.repos
            .iter()
            .map(|e| (e.name.as_str(), e.depends_on.iter().map(String::as_str).collect()))
            .collect()
    }
}

/// Reads and checks the workspace file `file` (D2). `file` resolves against
/// `cwd`, each relative path against the directory of the file. The error
/// is the message `workspace <file>: <rule>`, with `file` as given.
pub fn load(file: &Path, cwd: &Path) -> Result<Workspace, String> {
    let at = cwd.join(file);
    let err = |m: String| format!("workspace {}: {m}", file.display());
    let text = std::fs::read_to_string(&at).map_err(|e| err(format!("cannot read: {e}")))?;
    let dir = at.parent().unwrap_or(cwd);
    parse(&text, dir).map_err(err)
}

/// The rules of D2 over the text of a workspace file; `dir` is the
/// directory of the file. The error is the rule, without the file prefix.
pub fn parse(text: &str, dir: &Path) -> Result<Workspace, String> {
    let doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let mut tables = None;
    for (k, item) in doc.as_table().iter() {
        if k != "repo" {
            return Err(format!("unknown key {k:?}"));
        }
        tables = Some(item.as_array_of_tables().ok_or("\"repo\" is not an array of tables")?);
    }
    let mut repos: Vec<Entry> = Vec::new();
    for (i, t) in tables.into_iter().flat_map(|t| t.iter()).enumerate() {
        // A table is named by its name when that is a string, else by its place.
        let label = match t.get("name").and_then(|v| v.as_str()) {
            Some(n) => format!("repo {n:?}"),
            None => format!("repo {}", i + 1),
        };
        if let Some((k, _)) = t.iter().find(|(k, _)| !["name", "path", "depends_on"].contains(k)) {
            return Err(format!("{label}: unknown key {k:?}"));
        }
        let string = |k: &str| match t.get(k) {
            None => Err(format!("{label}: {k} is missing")),
            Some(v) => v
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{label}: {k} is not a string")),
        };
        let (name, path) = (string("name")?, string("path")?);
        let depends_on = match t.get("depends_on") {
            None => Vec::new(),
            Some(v) => v
                .as_array()
                .and_then(|a| {
                    a.iter()
                        .map(|x| x.as_str().map(str::to_owned))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| format!("{label}: depends_on is not an array of strings"))?,
        };
        if !valid_name(&name) {
            return Err(format!("{label}: name must match [a-z0-9][a-z0-9_-]{{0,31}}"));
        }
        if repos.iter().any(|e| e.name == name) {
            return Err(format!("{label} is listed twice"));
        }
        repos.push(Entry {
            name,
            path: dir.join(path),
            depends_on,
        });
    }
    if repos.is_empty() || repos.len() > MAX_REPOS {
        return Err(format!("{} repositories; list 1 to {MAX_REPOS}", repos.len()));
    }
    let names: BTreeSet<&str> = repos.iter().map(|e| e.name.as_str()).collect();
    for e in &repos {
        for (j, d) in e.depends_on.iter().enumerate() {
            if *d == e.name {
                return Err(format!("repo {:?}: depends_on lists {d:?}", e.name));
            }
            if e.depends_on[..j].contains(d) {
                return Err(format!("repo {:?}: depends_on lists {d:?} twice", e.name));
            }
            if !names.contains(d.as_str()) {
                return Err(format!("repo {:?}: depends_on names unknown repo {d:?}", e.name));
            }
        }
    }
    repos.sort_by(|a, b| a.name.cmp(&b.name));
    let ws = Workspace { repos };
    if let Some(c) = cycle(&ws.deps()) {
        return Err(format!("dependency cycle {}", c.join(" -> ")));
    }
    Ok(ws)
}

/// `[a-z0-9][a-z0-9_-]{0,31}`: so `*` is never a name.
fn valid_name(n: &str) -> bool {
    let b = n.as_bytes();
    (1..=32).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(c))
}

/// The first cycle of a depth-first walk in name order, as a closed path
/// (`app -> core -> app`); `None` when the graph has no cycle.
fn cycle<'a>(deps: &BTreeMap<&'a str, Vec<&'a str>>) -> Option<Vec<&'a str>> {
    fn visit<'a>(
        n: &'a str,
        deps: &BTreeMap<&'a str, Vec<&'a str>>,
        stack: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> Option<Vec<&'a str>> {
        if let Some(i) = stack.iter().position(|s| *s == n) {
            let mut c = stack[i..].to_vec();
            c.push(n);
            return Some(c);
        }
        if done.contains(n) {
            return None;
        }
        stack.push(n);
        let mut next: Vec<&str> = deps.get(n).cloned().unwrap_or_default();
        next.sort_unstable();
        for d in next {
            if let Some(c) = visit(d, deps, stack, done) {
                return Some(c);
            }
        }
        stack.pop();
        done.insert(n);
        None
    }
    let (mut stack, mut done) = (Vec::new(), BTreeSet::new());
    deps.keys().find_map(|n| visit(n, deps, &mut stack, &mut done))
}

/// The topological order of the repositories `set` (D2): dependencies
/// first, ties in byte order of the name (Kahn's algorithm with a sorted
/// ready set). Only the dependencies inside `set` count.
pub fn order(set: &BTreeSet<&str>, deps: &BTreeMap<&str, Vec<&str>>) -> Vec<String> {
    let inside = |n: &str| -> Vec<&str> {
        deps.get(n)
            .into_iter()
            .flatten()
            .copied()
            .filter(|d| set.contains(d))
            .collect()
    };
    let mut out: Vec<String> = Vec::new();
    let mut left: BTreeSet<&str> = set.clone();
    while let Some(n) = left
        .iter()
        .copied()
        .find(|n| inside(n).iter().all(|d| out.iter().any(|o| o == d)))
    {
        left.remove(n);
        out.push(n.to_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(text: &str) -> String {
        parse(text, Path::new("/w")).unwrap_err()
    }

    fn repo(name: &str, deps: &[&str]) -> String {
        let d: Vec<String> = deps.iter().map(|d| format!("{d:?}")).collect();
        format!(
            "[[repo]]\nname = {name:?}\npath = \"../{name}\"\ndepends_on = [{}]\n",
            d.join(", ")
        )
    }

    #[test]
    fn the_rules_of_d2() {
        assert!(err("[[repo").starts_with("not valid TOML: "));
        assert_eq!(err("[[repos]]\nname = \"a\"\npath = \"a\"\n"), "unknown key \"repos\"");
        assert_eq!(err("repo = 1\n"), "\"repo\" is not an array of tables");
        assert_eq!(
            err("[[repo]]\nname = \"app\"\npath = \"a\"\ndepend_on = []\n"),
            "repo \"app\": unknown key \"depend_on\""
        );
        assert_eq!(
            err(&format!("{}[[repo]]\nname = 1\npath = \"b\"\n", repo("a", &[]))),
            "repo 2: name is not a string"
        );
        assert_eq!(
            err("[[repo]]\nname = \"App\"\npath = \"a\"\n"),
            "repo \"App\": name must match [a-z0-9][a-z0-9_-]{0,31}"
        );
        assert_eq!(
            err("[[repo]]\nname = \"*\"\npath = \"a\"\n"),
            "repo \"*\": name must match [a-z0-9][a-z0-9_-]{0,31}"
        );
        assert_eq!(
            err(&format!("{}{}", repo("app", &[]), repo("app", &[]))),
            "repo \"app\" is listed twice"
        );
        assert_eq!(
            err(&repo("app", &["core"])),
            "repo \"app\": depends_on names unknown repo \"core\""
        );
        assert_eq!(err(&repo("app", &["app"])), "repo \"app\": depends_on lists \"app\"");
        assert_eq!(
            err(&format!("{}{}", repo("app", &["core", "core"]), repo("core", &[]))),
            "repo \"app\": depends_on lists \"core\" twice"
        );
        assert_eq!(
            err(&format!("{}{}", repo("core", &["app"]), repo("app", &["core"]))),
            "dependency cycle app -> core -> app"
        );
        assert_eq!(err(""), "0 repositories; list 1 to 32");
        let many: String = (0..33).map(|i| repo(&format!("r{i}"), &[])).collect();
        assert_eq!(err(&many), "33 repositories; list 1 to 32");
    }

    #[test]
    fn paths_resolve_against_the_file_directory() {
        let w = parse(&format!("{}{}", repo("b", &["a"]), repo("a", &[])), Path::new("/w/x")).unwrap();
        assert_eq!(w.names(), ["a", "b"]);
        assert_eq!(w.repos[0].path, Path::new("/w/x/../a"));
        let abs = parse("[[repo]]\nname = \"a\"\npath = \"/src/a\"\n", Path::new("/w")).unwrap();
        assert_eq!(abs.repos[0].path, Path::new("/src/a"));
    }

    #[test]
    fn order_puts_dependencies_first() {
        let text = format!(
            "{}{}{}{}",
            repo("cli", &["app"]),
            repo("app", &["core"]),
            repo("core", &[]),
            repo("aaa", &["core"])
        );
        let w = parse(&text, Path::new("/w")).unwrap();
        assert_eq!(w.walk_order("core"), ["core", "aaa", "app", "cli"]);
        assert_eq!(w.walk_order("app"), ["app", "cli"]);
        assert_eq!(w.dependents("core"), ["aaa", "app"]);
        assert_eq!(w.walk_order("cli"), ["cli"]);
    }
}
