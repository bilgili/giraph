//! Affected partitions and the incremental delta body (design D7).
//!
//! # Design note (slice 8)
//!
//! Owner: `graph` (pure). `sync` and `watch` call [`affected`] and
//! [`incremental`]; neither repeats a rule. Inputs across the seam: the
//! folded base ([`Folded`]: graph, deps, base fingerprint), the changed paths
//! from `repo` ([`Changes`], renames already split into delete + add), and a
//! [`TreeView`] at the target. Output: the partition keys to rebuild, then the
//! delta [`Records`] (lineage included, D9).
//!
//! Rules, in D7 order: fingerprint rule (base fingerprint differs → all),
//! changed paths, dep rule (every file whose dep set names a changed path,
//! present or absent — absent probes are deps too), folder rule (every
//! ancestor folder of an added or deleted path), manifest rule (a changed
//! resolver manifest → every file of that language, rules from the plugin
//! registry). Resolver deps are the `Dep` records of the fold (slice 5); the
//! dep rule reads only those.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use super::build::{TreeView, basename, build_files, build_partitions};
use super::diff::{diff, diff_partitions};
use super::domain;
use super::fold::Folded;
use super::lineage;
use super::model::{Graph, Hash16, Records};

/// Changed paths between the base and the target commit (D7 step 2).
/// `changed` holds every path; `added_deleted` the subset that appeared or
/// disappeared (renames count as both; type changes too, because a mode change
/// can move a path in or out of the tree domain). `renames` maps old → new
/// path and feeds only lineage (D9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub changed: BTreeSet<String>,
    pub added_deleted: BTreeSet<String>,
    pub renames: BTreeMap<String, String>,
}

/// One resolver's manifest rule (D7 step 5): a changed file whose basename is
/// in `manifests` makes every file of the plugin affected. `extensions` uses
/// the plugin spelling: no dot, or a whole file name.
#[derive(Clone, Copy, Debug)]
pub struct ManifestRule {
    pub manifests: &'static [&'static str],
    pub extensions: &'static [&'static str],
}

/// Manifest rules of the linked resolvers: one per plugin with a resolver,
/// in registry (name) order, then the package rule
/// (`add-schema-and-package-nodes` D5): a changed manifest makes every
/// manifest file affected, because each manifest partition reads the
/// package index of the whole domain.
pub fn manifest_rules() -> Vec<ManifestRule> {
    let mut rules: Vec<ManifestRule> = gg_extract::registry()
        .plugins()
        .iter()
        .filter_map(|p| {
            p.resolver().map(|r| ManifestRule {
                manifests: r.manifests(),
                extensions: p.extensions(),
            })
        })
        .collect();
    rules.push(PACKAGE_RULE);
    rules
}

/// The package rule of [`manifest_rules`].
pub const PACKAGE_RULE: ManifestRule = ManifestRule {
    manifests: &gg_extract::manifest::MANIFEST_NAMES,
    extensions: &gg_extract::manifest::MANIFEST_NAMES,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Affected {
    /// Fingerprint rule: rebuild everything.
    All,
    /// Partition keys (file paths and `<dir>/` folder keys) to rebuild.
    Keys(BTreeSet<String>),
}

/// D7 steps 3–5 over the fold `base` (graph and base fingerprint).
pub fn affected(
    base: &Graph,
    base_fp: Hash16,
    current_fp: Hash16,
    changes: &Changes,
    rules: &[ManifestRule],
    files: &[String],
) -> Affected {
    if base_fp != current_fp {
        return Affected::All;
    }
    let mut keys = changes.changed.clone();
    // Dep rule: O(D) scan of the fold's deps.
    for d in &base.deps {
        if changes.changed.contains(&d.path) {
            keys.insert(d.file.clone());
        }
    }
    // Folder rule: all ancestors of added or deleted paths.
    for p in &changes.added_deleted {
        let mut dir = p.as_str();
        while let Some((d, _)) = dir.rsplit_once('/') {
            keys.insert(format!("{d}/"));
            dir = d;
        }
    }
    // Manifest rule.
    for r in rules {
        if changes.changed.iter().any(|p| r.manifests.contains(&basename(p))) {
            let lang = |p: &str| {
                let b = basename(p);
                r.extensions
                    .iter()
                    .any(|e| b == *e || b.rsplit_once('.').is_some_and(|(_, x)| x == *e))
            };
            keys.extend(files.iter().filter(|f| lang(f)).cloned());
        }
    }
    Affected::Keys(keys)
}

/// The delta body from `base` to the tree at the target (D7 steps 3–7, D9).
/// Empty records with an equal fingerprint mean the empty-delta alias (D3).
/// A delta that changes `.giraphignore` first widens `changes` by the paths
/// that move in or out of the domain (`add-index-exclude-file` D4).
pub fn incremental(base: &Folded, current_fp: Hash16, changes: &Changes, tree: &dyn TreeView) -> io::Result<Records> {
    let files = domain::files(tree)?;
    let widened;
    let changes = if changes.changed.contains(domain::EXCLUDE_FILE) {
        widened = domain::widen(&base.graph, &files, changes);
        &widened
    } else {
        changes
    };
    let mut r = match affected(
        &base.graph,
        base.fingerprint,
        current_fp,
        changes,
        &manifest_rules(),
        &files,
    ) {
        Affected::All => diff(&base.graph, &build_files(tree, &files)?),
        Affected::Keys(keys) => diff_partitions(&base.graph, &build_partitions(tree, &files, &keys)?),
    };
    r.lineage = lineage::pair(&base.graph, &r, &changes.renames);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::model::Dep;

    fn changes(changed: &[&str], added_deleted: &[&str]) -> Changes {
        Changes {
            changed: changed.iter().map(|s| s.to_string()).collect(),
            added_deleted: added_deleted.iter().map(|s| s.to_string()).collect(),
            renames: BTreeMap::new(),
        }
    }

    fn keys(a: Affected) -> Vec<String> {
        match a {
            Affected::Keys(k) => k.into_iter().collect(),
            Affected::All => panic!("expected keys"),
        }
    }

    #[test]
    fn dep_rule_includes_absent_probe() {
        // a.py probed c.py while it was absent; adding c.py re-resolves a.py.
        let mut g = Graph::default();
        g.deps.insert(Dep {
            file: "a.py".into(),
            path: "c.py".into(),
        });
        g.deps.insert(Dep {
            file: "b.py".into(),
            path: "z.py".into(),
        });
        let a = affected(&g, [0; 16], [0; 16], &changes(&["c.py"], &["c.py"]), &[], &[]);
        assert_eq!(keys(a), ["a.py", "c.py"]);
    }

    #[test]
    fn folder_rule_takes_all_ancestors() {
        let a = affected(
            &Graph::default(),
            [0; 16],
            [0; 16],
            &changes(&["x/y/z.py", "m.py"], &["x/y/z.py"]),
            &[],
            &[],
        );
        assert_eq!(keys(a), ["m.py", "x/", "x/y/", "x/y/z.py"]);
    }

    #[test]
    fn fingerprint_rule_is_all() {
        let a = affected(&Graph::default(), [0; 16], [1; 16], &changes(&[], &[]), &[], &[]);
        assert_eq!(a, Affected::All);
    }

    #[test]
    fn package_rule_takes_every_manifest() {
        let files: Vec<String> = [
            "Cargo.toml",
            "a/Cargo.toml",
            "a/x.rs",
            "b/package.json",
            "c/go.mod",
            "d/pom.xml",
            "e/pyproject.toml",
            "f/Cargo.lock",
        ]
        .map(String::from)
        .to_vec();
        let a = affected(
            &Graph::default(),
            [0; 16],
            [0; 16],
            &changes(&["a/Cargo.toml"], &[]),
            &[PACKAGE_RULE],
            &files,
        );
        assert_eq!(
            keys(a),
            [
                "Cargo.toml",
                "a/Cargo.toml",
                "b/package.json",
                "c/go.mod",
                "d/pom.xml",
                "e/pyproject.toml"
            ]
        );
        let none = affected(
            &Graph::default(),
            [0; 16],
            [0; 16],
            &changes(&["a/x.rs"], &[]),
            &[PACKAGE_RULE],
            &files,
        );
        assert_eq!(keys(none), ["a/x.rs"]);
    }

    #[test]
    fn manifest_rule_takes_language_files() {
        let rule = ManifestRule {
            manifests: &["pyproject.toml"],
            extensions: &["py"],
        };
        let files = vec!["a.py".to_string(), "b.ts".to_string(), "p/c.py".to_string()];
        let a = affected(
            &Graph::default(),
            [0; 16],
            [0; 16],
            &changes(&["sub/pyproject.toml"], &[]),
            &[rule],
            &files,
        );
        assert_eq!(keys(a), ["a.py", "p/c.py", "sub/pyproject.toml"]);
    }
}
