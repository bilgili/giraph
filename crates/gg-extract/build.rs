//! Links the grammars of the enabled languages and records the engine
//! fingerprint inputs (design D3, US-006).
//!
//! Inputs: the enabled `lang-<name>` features (`CARGO_FEATURE_LANG_*`), the
//! `[features]` table of `Cargo.toml` (which feature turns on which grammar
//! crate), `Cargo.lock` (crate versions), and `third_party/grammars/<name>`.
//!
//! - A feature whose `Cargo.toml` line names a `dep:` is crate-backed.
//! - A feature without one is vendored: this script compiles
//!   `third_party/grammars/<name>/{parser.c,scanner.c}` with `cc` into one
//!   static library.
//!
//! Outputs (`rustc-env`):
//! - `GG_GRAMMAR_VERSIONS`: `<crate> <version>` of `tree-sitter` and of each
//!   enabled grammar crate, and `vendored/<name> blake3:<hash>` of each
//!   compiled grammar directory; sorted, joined by `;`.
//! - `GG_LANG_FEATURES`: the enabled language names, sorted, joined by `,`.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

/// `(name, version, dependencies)` of every `[[package]]` entry of `Cargo.lock`.
fn packages(lock: &str) -> Vec<(String, String, Vec<String>)> {
    let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut in_deps = false;
    for line in lock.lines() {
        let line = line.trim();
        if line == "[[package]]" {
            out.push((String::new(), String::new(), Vec::new()));
            in_deps = false;
        } else if let Some(p) = out.last_mut() {
            if let Some(v) = line.strip_prefix("name = ") {
                p.0 = v.trim_matches('"').to_owned();
            } else if let Some(v) = line.strip_prefix("version = ") {
                p.1 = v.trim_matches('"').to_owned();
            } else if line == "dependencies = [" {
                in_deps = true;
            } else if line == "]" {
                in_deps = false;
            } else if in_deps {
                p.2.push(line.trim_end_matches(',').trim_matches('"').to_owned());
            }
        }
    }
    out
}

/// `lang-<name>` → the crates its `Cargo.toml` line turns on (`dep:<crate>`).
fn lang_features(manifest: &str) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for line in manifest.lines() {
        let Some(rest) = line.strip_prefix("lang-") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(" = ") else {
            continue;
        };
        let deps = value
            .split('"')
            .filter_map(|t| t.strip_prefix("dep:"))
            .map(str::to_owned)
            .collect();
        out.insert(name.to_owned(), deps);
    }
    out
}

/// Every file under `dir`, sorted by path relative to `dir`.
fn files(dir: &Path, rel: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("directory entry").path())
        .collect();
    entries.sort();
    for p in entries {
        let r = rel.join(p.file_name().expect("file name"));
        if p.is_dir() {
            files(&p, &r, out);
        } else {
            out.push((r, p));
        }
    }
}

/// Content hash of a grammar directory: relative path, length, and bytes of
/// every file, in path order.
fn dir_hash(dir: &Path) -> String {
    let mut all = Vec::new();
    files(dir, Path::new(""), &mut all);
    let mut h = blake3::Hasher::new();
    for (rel, path) in all {
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        h.update(rel.to_string_lossy().as_bytes());
        h.update(&[0]);
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    h.finalize().to_hex().to_string()
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let manifest_path = manifest_dir.join("Cargo.toml");
    let lock_path = manifest_dir.join("../../Cargo.lock");
    let grammars = manifest_dir.join("../../third_party/grammars");
    println!("cargo:rerun-if-changed={}", manifest_path.display());
    println!("cargo:rerun-if-changed={}", lock_path.display());

    let manifest = fs::read_to_string(&manifest_path).unwrap_or_else(|e| panic!("{}: {e}", manifest_path.display()));
    let features = lang_features(&manifest);
    let enabled: BTreeSet<String> = env::vars()
        .filter_map(|(k, _)| k.strip_prefix("CARGO_FEATURE_LANG_").map(str::to_lowercase))
        .collect();

    let lock = fs::read_to_string(&lock_path).unwrap_or_else(|e| panic!("{}: {e}", lock_path.display()));
    let pkgs = packages(&lock);
    let me = env::var("CARGO_PKG_NAME").expect("CARGO_PKG_NAME");
    let my_deps = &pkgs
        .iter()
        .find(|p| p.0 == me)
        .unwrap_or_else(|| panic!("package {me} is not in Cargo.lock"))
        .2;
    // A dependency line is `name` or `name version` when two versions exist.
    let version_of = |name: &str| -> String {
        let pinned = my_deps
            .iter()
            .find_map(|d| {
                let mut it = d.split(' ');
                (it.next() == Some(name)).then(|| it.next().map(str::to_owned))
            })
            .unwrap_or_else(|| panic!("{name} is not a dependency of {me} in Cargo.lock"));
        pinned.unwrap_or_else(|| {
            pkgs.iter()
                .find(|p| p.0 == name)
                .unwrap_or_else(|| panic!("{name} is not in Cargo.lock"))
                .1
                .clone()
        })
    };

    let mut inputs: BTreeSet<String> = BTreeSet::new();
    inputs.insert(format!("tree-sitter {}", version_of("tree-sitter")));
    let mut build = cc::Build::new();
    build.std("c11").warnings(false).cargo_warnings(false);
    let mut vendored = 0;
    for name in &enabled {
        let deps = features
            .get(name)
            .unwrap_or_else(|| panic!("feature lang-{name} is not a single-line `lang-` entry of Cargo.toml"));
        for dep in deps {
            inputs.insert(format!("{dep} {}", version_of(dep)));
        }
        if !deps.is_empty() {
            continue;
        }
        let dir = grammars.join(name);
        if !dir.join("parser.c").is_file() {
            panic!(
                "lang-{name} needs the vendored grammar {}: run `git submodule update --init third_party/grammars`",
                dir.display()
            );
        }
        println!("cargo:rerun-if-changed={}", dir.display());
        build.file(dir.join("parser.c"));
        if dir.join("scanner.c").is_file() {
            build.file(dir.join("scanner.c"));
        }
        inputs.insert(format!("vendored/{name} blake3:{}", dir_hash(&dir)));
        vendored += 1;
    }
    if vendored > 0 {
        build.compile("gg_vendored_grammars");
    }
    let value: Vec<String> = inputs.into_iter().collect();
    println!("cargo:rustc-env=GG_GRAMMAR_VERSIONS={}", value.join(";"));
    let names: Vec<String> = enabled.into_iter().collect();
    println!("cargo:rustc-env=GG_LANG_FEATURES={}", names.join(","));
}
