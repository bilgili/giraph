//! The project registry (add-http-mcp-transport D5, D7): the project names,
//! the `project` argument, the view cache of at most [`CAP`] sessions, the
//! evicted sessions that a call still holds, and the MCP resources. The
//! protocol handler talks only to a [`Registry`]; the session owns the view.
//!
//! Without `--project`, [`Registry::single`] wraps the one session of the
//! start and adds no argument, so standard input and output answers as before.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde_json::{Map, Value, json};
use tokio::sync::OnceCell;

use super::tools::{self, ToolError};
use super::{Session, Writes};

/// The number of resident sessions (D5).
pub const CAP: usize = 8;

/// The guide of `giraph://tools` (D7): one line per tool.
pub const TOOLS_MD: &str = crate::agent::TOOLS;

type Cell = Arc<OnceCell<Arc<Session>>>;

pub struct Registry {
    mode: Mode,
}

enum Mode {
    Single(Arc<Session>),
    Many {
        /// Registration order, fixed.
        projects: Vec<(String, PathBuf)>,
        /// The `--store` option of each session.
        flag: Option<String>,
        state: Mutex<State>,
    },
}

#[derive(Default)]
struct State {
    entries: BTreeMap<String, (u64, Cell)>,
    evicted: BTreeMap<String, Weak<OnceCell<Arc<Session>>>>,
    clock: u64,
}

impl Registry {
    /// The one session of a start without `--project`.
    pub fn single(session: Session) -> Registry {
        Registry {
            mode: Mode::Single(Arc::new(session)),
        }
    }

    /// The registered projects (`--project`), opened at their first call.
    pub fn many(projects: Vec<(String, PathBuf)>, flag: Option<String>) -> Registry {
        Registry {
            mode: Mode::Many {
                projects,
                flag,
                state: Mutex::default(),
            },
        }
    }

    /// The project names in registration order; none in single mode.
    pub fn names(&self) -> Vec<&str> {
        match &self.mode {
            Mode::Single(_) => Vec::new(),
            Mode::Many { projects, .. } => projects.iter().map(|(n, _)| n.as_str()).collect(),
        }
    }

    /// The tools in list order. With projects: the static list, plus the
    /// `project` argument, required with two or more projects. The registry
    /// adds the key and removes it, so `check_args` and the tools do not change.
    pub fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        let projects = match &self.mode {
            Mode::Single(s) => return s.tools(),
            Mode::Many { projects, .. } => projects,
        };
        let mut list = tools::list();
        for (_, _, schema) in &mut list {
            schema["properties"]["project"] =
                json!({"type": "string", "enum": self.names(), "description": "the registered project"});
            if projects.len() >= 2
                && let Some(r) = schema["required"].as_array_mut()
            {
                r.push(json!("project"));
            }
        }
        list
    }

    /// Runs tool `name` (D5 steps 1 to 4): the `project` key selects the
    /// session and never reaches it.
    pub async fn call(&self, name: &str, mut args: Map<String, Value>) -> Result<Value, ToolError> {
        let (projects, flag, state) = match &self.mode {
            Mode::Single(s) => return s.call(name, &args).await,
            Mode::Many { projects, flag, state } => (projects, flag, state),
        };
        let names = || self.names().join(", ");
        let project = match args.remove("project") {
            None | Some(Value::Null) if projects.len() == 1 => projects[0].0.clone(),
            None | Some(Value::Null) => {
                return Err(ToolError(format!("project is required; projects: {}", names())));
            }
            Some(Value::String(s)) => s,
            Some(v) => return Err(ToolError(format!("unknown project {v}; projects: {}", names()))),
        };
        let Some((_, path)) = projects.iter().find(|(n, _)| *n == project) else {
            return Err(ToolError(format!("unknown project {project}; projects: {}", names())));
        };
        let cell = lease(state, &project);
        let (path, flag) = (path.clone(), flag.clone());
        // In its own task, as `Session::open`: a deadline or a cancel of this
        // call leaves the open running, and the task holds the lease.
        // D5 step 3: an HTTP session never writes (add-work-memory D8).
        let session = tokio::spawn(async move {
            cell.get_or_try_init(|| async {
                Session::start(&path, flag.as_deref(), None, None, Writes::No)
                    .await
                    .map(Arc::new)
            })
            .await
            .cloned()
        })
        .await
        .unwrap_or_else(|e| {
            Err(format!(
                "the open of project {project} failed: {e}; call the tool again"
            ))
        })
        .map_err(ToolError)?;
        session.call(name, &args).await
    }

    /// The resources in list order (add-http-mcp-transport D7): `(uri, MIME
    /// type)`. The report URIs come with the tool `graph_report`
    /// (add-orientation-report D8).
    pub fn resources(&self) -> Vec<(String, &'static str)> {
        let mut v = vec![
            ("giraph://status".to_owned(), "application/json"),
            ("giraph://tools".to_owned(), "text/markdown"),
            ("giraph://report".to_owned(), "text/markdown"),
        ];
        v.extend(
            self.names()
                .iter()
                .map(|n| (format!("giraph://status/{n}"), "application/json")),
        );
        v.extend(
            self.names()
                .iter()
                .map(|n| (format!("giraph://report/{n}"), "text/markdown")),
        );
        // add-multi-repo-graph: one report per repository of a workspace.
        if let Mode::Single(s) = &self.mode {
            v.extend(
                s.repos()
                    .iter()
                    .map(|r| (format!("giraph://report/{r}"), "text/markdown")),
            );
        }
        v
    }

    /// The content of resource `uri`, or `None` for an unknown URI. A status
    /// URI runs `graph_status`, so the content equals the tool result. A
    /// report URI runs `graph_report` and gives its `text`. In a workspace,
    /// `giraph://report/<repo>` passes `repo`, and `giraph://report` reads the
    /// default repository.
    pub async fn read(&self, uri: &str) -> Option<Result<(&'static str, String), ToolError>> {
        if uri == "giraph://tools" {
            return Some(Ok(("text/markdown", TOOLS_MD.to_owned())));
        }
        // add-mcp-served-skill D5: readable, not listed.
        if uri == super::skill::URI {
            return Some(Ok(("text/markdown", super::skill::text().to_owned())));
        }
        let (tool, name) = match uri {
            "giraph://status" => ("graph_status", None),
            "giraph://report" => ("graph_report", None),
            _ => match (
                uri.strip_prefix("giraph://status/"),
                uri.strip_prefix("giraph://report/"),
            ) {
                (Some(n), _) => ("graph_status", Some(n)),
                (_, Some(n)) => ("graph_report", Some(n)),
                _ => return None,
            },
        };
        // add-multi-repo-graph: the workspace status reads every repository;
        // a workspace report reads one repository, by `repo`.
        let mut args = match (&self.mode, tool) {
            (Mode::Single(s), "graph_status") => s.status_args(),
            _ => Map::new(),
        };
        match (&self.mode, name) {
            (Mode::Single(s), Some(n)) => {
                (tool == "graph_report" && s.repos().contains(&n)).then_some(())?;
                args.insert("repo".into(), json!(n));
            }
            (Mode::Many { .. }, Some(n)) => {
                self.names().contains(&n).then_some(())?;
                args.insert("project".into(), json!(n));
            }
            (_, None) => {
                if let Some(first) = self.names().first() {
                    args.insert("project".into(), json!(first));
                }
            }
        }
        Some(self.call(tool, args).await.map(|v| match tool {
            "graph_report" => ("text/markdown", v["text"].as_str().unwrap_or_default().to_owned()),
            _ => ("application/json", v.to_string()),
        }))
    }

    /// Closes the store of each resident session. An evicted session that a
    /// call still holds closes when its last holder drops it (D2, D5).
    pub async fn close(&self) {
        let sessions: Vec<Arc<Session>> = match &self.mode {
            Mode::Single(s) => vec![s.clone()],
            Mode::Many { state, .. } => {
                let st = state.lock().unwrap_or_else(PoisonError::into_inner);
                st.entries.values().filter_map(|(_, c)| c.get().cloned()).collect()
            }
        };
        for s in sessions {
            s.close().await;
        }
    }

    #[cfg(test)]
    fn resident(&self) -> Vec<String> {
        let Mode::Many { state, .. } = &self.mode else {
            return Vec::new();
        };
        state.lock().unwrap().entries.keys().cloned().collect()
    }
}

/// D5 step 2, all under the mutex: find or revive the cell of `project`,
/// stamp it, evict the least recently used entry over [`CAP`], drop the dead
/// `Weak`s, and clone the `Arc` (the lease) before the lock ends. The TLA+
/// model (`SpecR`) shows that a lease taken after the lock can be closed.
fn lease(state: &Mutex<State>, project: &str) -> Cell {
    let mut s = state.lock().unwrap_or_else(PoisonError::into_inner);
    s.clock += 1;
    let now = s.clock;
    let cell = match s.entries.get_mut(project) {
        Some(e) => {
            e.0 = now;
            e.1.clone()
        }
        None => {
            // A held evicted cell is revived, so a project never has two
            // live sessions on one slot (design_review_reinsert.cfg).
            let cell = s.evicted.remove(project).and_then(|w| w.upgrade()).unwrap_or_default();
            s.entries.insert(project.to_owned(), (now, cell.clone()));
            cell
        }
    };
    if s.entries.len() > CAP {
        let oldest = s.entries.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| k.clone());
        if let Some(k) = oldest
            && let Some((_, c)) = s.entries.remove(&k)
        {
            s.evicted.insert(k, Arc::downgrade(&c));
        }
    }
    s.evicted.retain(|_, w| w.strong_count() > 0);
    cell
}

/// The `--project <name>=<path>` options (D5): each name matches
/// `[A-Za-z0-9_.-]{1,64}` and is unique, and each path is canonical and
/// unique. A usage error starts with `usage: `; a missing path is not one.
pub fn parse_projects(specs: &[String], cwd: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for spec in specs {
        let (name, path) = spec
            .split_once('=')
            .ok_or_else(|| format!("usage: --project needs <name>=<path>: {spec}"))?;
        let good = |b: u8| b.is_ascii_alphanumeric() || b"_.-".contains(&b);
        if name.is_empty() || name.len() > 64 || !name.bytes().all(good) {
            return Err(format!("usage: project name must match [A-Za-z0-9_.-]{{1,64}}: {name}"));
        }
        if out.iter().any(|(n, _)| n == name) {
            return Err(format!("usage: project name {name} is given twice"));
        }
        let canonical =
            crate::platform::canonical(&cwd.join(path)).map_err(|e| format!("project {name}: {path}: {e}"))?;
        if let Some((other, _)) = out.iter().find(|(_, p)| *p == canonical) {
            return Err(format!(
                "usage: projects {other} and {name} name one path {}",
                canonical.display()
            ));
        }
        out.push((name.to_owned(), canonical));
    }
    Ok(out)
}

/// D6: two projects of two graph repositories with one store location prune
/// each other's slots, and two projects with one location and one slot share
/// a slot, so the start stops. Two worktrees of one graph repository (one
/// default SQLite directory, two slots) know each other's worktrees and pass.
/// A project without a graph repository has no location yet; a late
/// `giraph init` is not checked (D6). Synchronous: it runs git children.
pub fn check_stores(projects: &[(String, PathBuf)], flag: Option<&str>) -> Result<(), String> {
    let mut seen: Vec<(String, PathBuf, super::SlotKey, &str)> = Vec::new();
    for (name, path) in projects {
        let Ok(Some(repo)) = crate::repo::marker::open(path) else {
            continue;
        };
        let (url, opts, dir, slot) = super::store_args(&repo, flag)?;
        let Some(loc) = super::store_location(&url, &opts, &dir) else {
            continue;
        };
        let clash = seen.iter().find(|(l, d, s, _)| *l == loc && (*d != dir || *s == slot));
        if let Some((.., other)) = clash {
            return Err(format!(
                "projects {other} and {name} use one store location {loc}; give each project its own store"
            ));
        }
        seen.push((loc, dir, slot, name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` plain directories: each session starts closed, with no graph.
    fn plain(n: usize) -> (tempfile::TempDir, Registry) {
        let tmp = tempfile::tempdir().unwrap();
        let projects = (0..n)
            .map(|i| {
                let p = tmp.path().join(format!("p{i}"));
                std::fs::create_dir(&p).unwrap();
                (format!("p{i}"), p)
            })
            .collect();
        (tmp, Registry::many(projects, Some("memory:".into())))
    }

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    fn args(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn eviction_is_least_recently_used() {
        let (_tmp, r) = plain(CAP + 1);
        for i in 0..CAP {
            let _ = lease(state(&r), &format!("p{i}"));
        }
        let _ = lease(state(&r), "p0");
        let _ = lease(state(&r), &format!("p{CAP}"));
        let resident = r.resident();
        assert_eq!(resident.len(), CAP);
        assert!(
            resident.contains(&"p0".to_owned()) && !resident.contains(&"p1".to_owned()),
            "{resident:?}"
        );
    }

    /// A held evicted cell stays usable, and a call of its project revives
    /// the same cell, not a second one; an unheld one is dropped.
    #[test]
    fn a_held_evicted_cell_is_revived() {
        let (_tmp, r) = plain(CAP + 1);
        let held = lease(state(&r), "p0");
        for i in 1..=CAP {
            let _ = lease(state(&r), &format!("p{i}"));
        }
        assert!(!r.resident().contains(&"p0".to_owned()));
        assert!(Arc::ptr_eq(&held, &lease(state(&r), "p0")), "revived the held cell");
        let weak = Arc::downgrade(&lease(state(&r), "p1"));
        drop(held);
        for i in 2..=CAP {
            let _ = lease(state(&r), &format!("p{i}"));
        }
        let _ = lease(state(&r), "p0");
        assert!(!r.resident().contains(&"p1".to_owned()));
        assert!(weak.upgrade().is_none(), "an evicted cell with no holder is dropped");
        assert!(state(&r).lock().unwrap().evicted.is_empty());
    }

    fn state(r: &Registry) -> &Mutex<State> {
        let Mode::Many { state, .. } = &r.mode else {
            unreachable!()
        };
        state
    }

    #[test]
    fn project_argument_rules() {
        let rt = rt();
        let (_tmp, two) = plain(2);
        let e = rt.block_on(two.call("graph_status", Map::new())).unwrap_err();
        assert_eq!(e.0, "project is required; projects: p0, p1");
        let e = rt
            .block_on(two.call("graph_status", args(json!({"project": "other"}))))
            .unwrap_err();
        assert_eq!(e.0, "unknown project other; projects: p0, p1");
        // A known project reaches the session without the key: the closed
        // session gives its own "no graph repository" error, not an
        // unknown-argument error.
        let e = rt
            .block_on(two.call("graph_status", args(json!({"project": "p1"}))))
            .unwrap_err();
        assert!(e.0.contains("no graph repository") && e.0.contains("p1"), "{}", e.0);
        let (_tmp1, one) = plain(1);
        let e = rt.block_on(one.call("graph_status", Map::new())).unwrap_err();
        assert!(e.0.contains("no graph repository"), "{}", e.0);
        let tools = two.tools();
        let schema = &tools[0].2;
        assert_eq!(schema["properties"]["project"]["enum"], json!(["p0", "p1"]));
        assert!(schema["required"].as_array().unwrap().contains(&json!("project")));
        let one_schema = &one.tools()[0].2;
        assert!(!one_schema["required"].as_array().unwrap().contains(&json!("project")));
    }

    #[test]
    fn resources_and_unknown_uris() {
        let rt = rt();
        let (_tmp, r) = plain(2);
        let uris: Vec<String> = r.resources().into_iter().map(|(u, _)| u).collect();
        assert_eq!(
            uris,
            [
                "giraph://status",
                "giraph://tools",
                "giraph://report",
                "giraph://status/p0",
                "giraph://status/p1",
                "giraph://report/p0",
                "giraph://report/p1"
            ]
        );
        assert!(rt.block_on(r.read("giraph://status/other")).is_none());
        assert!(rt.block_on(r.read("giraph://report/other")).is_none());
        assert!(rt.block_on(r.read("giraph://nope")).is_none());
        let (mime, text) = rt.block_on(r.read("giraph://tools")).unwrap().unwrap();
        assert_eq!((mime, text.as_str()), ("text/markdown", TOOLS_MD));
    }

    #[test]
    fn project_option_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let cwd = tmp.path();
        std::fs::create_dir(cwd.join("a")).unwrap();
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let ok = parse_projects(&s(&["a=a", "b.x-1_=."]), cwd).unwrap();
        assert_eq!(ok[0].1, crate::platform::canonical(&cwd.join("a")).unwrap());
        for bad in [&["a"][..], &["=a"], &["a b=a"], &["a=a", "a=."], &["a=a", "b=./a"]] {
            let e = parse_projects(&s(bad), cwd).unwrap_err();
            assert!(e.starts_with("usage: "), "{bad:?}: {e}");
        }
        let long = format!("{}=a", "n".repeat(65));
        assert!(parse_projects(&[long], cwd).unwrap_err().starts_with("usage: "));
        let missing = parse_projects(&s(&["a=nope"]), cwd).unwrap_err();
        assert!(!missing.starts_with("usage: "), "{missing}");
    }

    /// Task: each tool name occurs in `assets/tools.md` (D7).
    #[test]
    fn tools_md_names_every_tool() {
        #[allow(unused_mut)]
        let mut names: Vec<&str> = tools::list().iter().map(|t| t.0).collect();
        #[cfg(feature = "embed")]
        names.push(super::super::semantic::schema().0);
        for n in names {
            assert!(
                TOOLS_MD.contains(&format!("`{n}`")),
                "assets/tools.md has no line for {n}"
            );
        }
    }
}
