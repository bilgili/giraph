//! The workspace runtime of `giraph mcp --workspace` (add-multi-repo-graph
//! D1, D3, D4, D6, D7): one whole [`Server`] per repository, the default
//! repository, the open checks, the workspace tool schemas, the `repo` and
//! `dependents` rules, the routing, the fan-out, and the parts.
//!
//! This module is the one owner of `repo` and `dependents`: it checks them,
//! removes them, and passes the rest to the servers. The single-repository
//! modules never see them, so a server without a workspace answers with the
//! same bytes as before.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::tools::{self, ToolError};
use super::{Known, Server, ViewCtx, ViewOp, ViewOpts, Writes, check_args, log, log_opened};
use crate::graph::model::Node;
use crate::query::overlay::Overlay;
use crate::repo::GraphRepo;
use crate::store::any::AnyRead;
use crate::workspace::{self, Workspace};

/// The tools that take `repo: "*"` (D6). Every other tool is routed by
/// `repo`; a later tool, such as `graph_report` of add-orientation-report,
/// gets that rule with no code here.
const FAN_OUT: [&str; 2] = ["graph_status", "search_nodes"];
/// The tools that take `dependents` (D6).
const DEPENDENTS: [&str; 2] = ["callers", "impact"];

pub struct Multi {
    ws: Workspace,
    servers: BTreeMap<String, Arc<Server>>,
    /// The repository of the working directory (D3).
    default: Option<String>,
    cwd: PathBuf,
    tools: Vec<(&'static str, &'static str, Value)>,
}

impl Multi {
    /// D3: the checks of `file` and of each repository, then one server per
    /// repository in name order. `--store`, `--vectors`, and `--model` apply
    /// to each repository (D4). Each error ends the start.
    pub async fn open(
        file: &Path,
        cwd: &Path,
        flag: Option<&str>,
        vectors: Option<&str>,
        model: Option<&str>,
        writes: Writes,
    ) -> Result<Multi, String> {
        let label = file.display().to_string();
        let ws = workspace::load(file, cwd)?;
        let (w, dir, l, f) = (ws.clone(), cwd.to_path_buf(), label.clone(), flag.map(str::to_owned));
        let (repos, default) = tokio::task::spawn_blocking(move || check(&w, &dir, f.as_deref()))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("workspace {l}: {e}"))?;
        let names = ws.names().join(", ");
        let def = default
            .as_deref()
            .map_or_else(|| "no default".to_owned(), |d| format!("default {d}"));
        log(format_args!("serving workspace {label}: {names} ({def})"));
        let mut servers = BTreeMap::new();
        for (name, repo) in repos {
            let server = Server::open_flags(repo, flag, vectors, model, writes).await?;
            log_opened(&server);
            servers.insert(name, Arc::new(server));
        }
        let tools = schemas(&ws, &servers);
        Ok(Multi {
            ws,
            servers,
            default,
            cwd: cwd.to_path_buf(),
            tools,
        })
    }

    /// The workspace schemas (D6).
    pub fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        self.tools.clone()
    }

    /// The repository names in name order.
    pub fn names(&self) -> Vec<&str> {
        self.ws.names()
    }

    fn valid(&self) -> String {
        self.ws.names().join(", ")
    }

    /// D6 steps 1 to 6.
    pub async fn call(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let Some((_, _, schema)) = self.tools.iter().find(|(n, _, _)| *n == name) else {
            return Err(ToolError(format!("unknown tool {name}")));
        };
        check_args(schema, args)?;
        let mut args = args.clone();
        let repo = match args.remove("repo") {
            None | Some(Value::Null) => self.default.clone().ok_or_else(|| {
                ToolError(format!(
                    "repo is required: {} is in no repository of the workspace; valid: {}",
                    self.cwd.display(),
                    self.valid()
                ))
            })?,
            Some(Value::String(s)) => s,
            Some(v) => return Err(ToolError(format!("unknown repo {v}; valid: {}", self.valid()))),
        };
        let dependents = tools::bool_arg(&args, "dependents", false)?;
        args.remove("dependents");
        if repo == "*" {
            if !FAN_OUT.contains(&name) {
                return Err(ToolError(
                    "repo \"*\" is valid only for graph_status and search_nodes; use dependents for callers and impact"
                        .into(),
                ));
            }
            return self.fan_out(name, &args).await;
        }
        let Some(server) = self.servers.get(&repo) else {
            return Err(ToolError(format!("unknown repo {repo}; valid: {}", self.valid())));
        };
        if dependents {
            if !tools::bool_arg(&args, "include_unproven", false)? {
                return Err(ToolError(
                    "dependents needs include_unproven: links between repositories are unproven".into(),
                ));
            }
            return match name {
                "callers" => self.callers_dependents(&repo, &args).await,
                _ => self.impact_dependents(&repo, &args).await,
            };
        }
        if !server.tools().iter().any(|(n, _, _)| *n == name) {
            return Err(ToolError(format!("no {name} for repo {repo}")));
        }
        // D6: the single-repository result with the view map in place of
        // `view`; the tools that run apart have no `view`.
        let mut out = server.call(name, &args).await?;
        if let Some(view) = out.as_object_mut().and_then(|m| m.remove("view")) {
            out["view"] = Value::Object(Map::from_iter([(repo, view)]));
            tools::cap(&mut out, tools::MAX_RESULT);
        }
        Ok(out)
    }

    /// `repo: "*"` (D7): one part per repository, in name order. No home
    /// repository, so each failure is a part.
    async fn fan_out(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let mut parts = Parts::default();
        for (n, s) in &self.servers {
            parts.add(n, s.part(name, args).await);
        }
        Ok(parts.assemble())
    }

    /// `callers` with `dependents` (D7): the home part, then the links in
    /// each repository that lists the home repository.
    async fn callers_dependents(&self, home: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let ((v, n), view) = self.servers[home]
            .on_view(ViewOpts::default(), &CallersHome { args })
            .await?;
        let mut parts = Parts::default();
        parts.add(home, Ok((v, view)));
        for a in self.ws.dependents(home) {
            let op = CallersLinks { n: &n, args };
            parts.add(a, self.servers[a].on_view(ViewOpts::default(), &op).await);
        }
        Ok(parts.assemble())
    }

    /// `impact` with `dependents` (D7 steps 1 to 5): the repositories of the
    /// walk in topological order, each seeded by the links to the reached
    /// nodes of the repositories that it lists. A repository that lists a
    /// repository of the walk whose part failed or was cut gets
    /// `truncated: true`: its targets are a lower bound (D7 "Budgets").
    async fn impact_dependents(&self, home: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let order = self.ws.walk_order(home);
        debug_assert_eq!(order.first().map(String::as_str), Some(home));
        let ((v, start), view) = self.servers[home]
            .on_view(ViewOpts::default(), &ImpactHome { args })
            .await?;
        // The repositories whose reached nodes are a lower bound.
        let mut partial: Vec<&str> = Vec::new();
        if v["truncated"] == json!(true) {
            partial.push(home);
        }
        let mut reached: BTreeMap<&str, Vec<(Node, usize)>> = BTreeMap::from([(home, start)]);
        let mut parts = Parts::default();
        parts.add(home, Ok((v, view)));
        let deps = self.ws.deps();
        for a in order.iter().filter(|a| *a != home) {
            let inside: Vec<&str> = deps[a.as_str()]
                .iter()
                .copied()
                .filter(|b| order.iter().any(|o| o == b))
                .collect();
            let short = inside.iter().any(|b| partial.contains(b) || !reached.contains_key(b));
            let targets: Vec<(Node, usize)> = inside
                .iter()
                .filter_map(|b| reached.get(b))
                .flatten()
                .cloned()
                .collect();
            let got = self.servers[a]
                .on_view(
                    ViewOpts::default(),
                    &ImpactLinks {
                        targets: &targets,
                        args,
                    },
                )
                .await;
            let got = got.map(|((mut v, hits), view)| {
                if short {
                    v["truncated"] = json!(true);
                }
                if v["truncated"] == json!(true) {
                    partial.push(a);
                }
                reached.insert(a, hits);
                (v, view)
            });
            parts.add(a, got);
        }
        Ok(parts.assemble())
    }

    /// Closes the store of each server in name order (D3).
    pub async fn close(&self) {
        for s in self.servers.values() {
            s.store().close().await;
        }
    }
}

/// The parts of a result (D6), by name.
#[derive(Default)]
struct Parts {
    parts: BTreeMap<String, Value>,
    views: BTreeMap<String, Value>,
}

impl Parts {
    /// A part that answered, or `{"error": ...}` without a view entry.
    fn add(&mut self, name: &str, got: Result<(Value, Value), ToolError>) {
        match got {
            Ok((v, view)) => {
                self.parts.insert(name.to_owned(), v);
                self.views.insert(name.to_owned(), view);
            }
            Err(e) => {
                self.parts.insert(name.to_owned(), json!({"error": e.0}));
            }
        }
    }

    /// The result of D6: the view map and the wrapper first, then each part
    /// cut by its own rule to an equal share of the rest of 1 MiB. The keys
    /// come from a `BTreeMap`, so they are in byte order.
    fn assemble(self) -> Value {
        let n = self.parts.len().max(1);
        let shell: Map<String, Value> = self.parts.keys().map(|k| (k.clone(), json!({}))).collect();
        let mut out = json!({"repos": shell, "view": Map::from_iter(self.views)});
        let wrapper = serde_json::to_vec(&out).map_or(0, |b| b.len());
        let budget = tools::MAX_RESULT.saturating_sub(wrapper) / n;
        for (k, mut p) in self.parts {
            tools::cap(&mut p, budget);
            out["repos"][k] = p;
        }
        out
    }
}

/// The workspace schemas (D6): the tool list of the first repository in
/// name order, `semantic_search` when one repository or more has it, and
/// `repo` (and `dependents`) on each schema.
fn schemas(ws: &Workspace, servers: &BTreeMap<String, Arc<Server>>) -> Vec<(&'static str, &'static str, Value)> {
    let mut list = servers.values().next().map(|s| s.tools()).unwrap_or_default();
    for s in servers.values() {
        for t in s.tools() {
            if !list.iter().any(|(n, _, _)| *n == t.0) {
                list.push(t);
            }
        }
    }
    let names = ws.names();
    for (name, desc, schema) in &mut list {
        let mut values: Vec<&str> = names.clone();
        if FAN_OUT.contains(name) {
            values.push("*");
        }
        let text = match FAN_OUT.contains(name) {
            true => {
                "the repository of the workspace; absent: the repository of the working directory; \"*\": every repository"
            }
            false => "the repository of the workspace; absent: the repository of the working directory",
        };
        schema["properties"]["repo"] = json!({"type": "string", "enum": values, "description": text});
        if DEPENDENTS.contains(name) {
            schema["properties"]["dependents"] = json!({"type": "boolean", "default": false,
                "description": "with include_unproven: also the unproven uses in the repositories that depend on repo, one part per repository"});
        }
        if *name == "impact" {
            // One leak per tool list of a start: the list holds `&'static str`.
            let text = desc.replace(
                "One call reads at most 8,000 of these name edges",
                "One call reads at most 8,000 of these name edges in each repository",
            );
            *desc = Box::leak(text.into_boxed_str());
        }
    }
    list
}

/// The canonical common git directory of the source of `repo`.
fn common(repo: &GraphRepo) -> Option<PathBuf> {
    crate::repo::common_dir(&repo.source)
        .ok()
        .and_then(|d| crate::platform::canonical(&d).ok())
}

/// The checked repositories in name order, and the default repository.
type Checked = (Vec<(String, GraphRepo)>, Option<String>);

/// D3 rules 1 to 4 and the default repository, on the blocking pool. The
/// error is the rule, without the file prefix.
fn check(ws: &Workspace, cwd: &Path, flag: Option<&str>) -> Result<Checked, String> {
    let mut repos: Vec<(String, GraphRepo, Option<PathBuf>)> = Vec::new();
    for e in &ws.repos {
        let at = crate::platform::canonical(&e.path).unwrap_or_else(|_| e.path.clone());
        let repo = match crate::repo::marker::open(&at) {
            Ok(Some(r)) => r,
            Ok(None) => {
                return Err(no_graph(
                    &e.name,
                    &at,
                    &format!("no {} key", crate::repo::marker::GRAPH_REPO_KEY),
                ));
            }
            Err(err) => return Err(no_graph(&e.name, &at, &err.to_string())),
        };
        let c = common(&repo);
        if let Some((other, ..)) = repos.iter().find(|(_, _, oc)| c.is_some() && *oc == c) {
            return Err(format!("repo {other:?} and repo {:?} are one repository", e.name));
        }
        if let Some((other, ..)) = repos.iter().find(|(_, r, _)| r.path == repo.path) {
            return Err(format!(
                "repo {other:?} and repo {:?} share the graph repository {}",
                e.name,
                repo.path.display()
            ));
        }
        repos.push((e.name.clone(), repo, c));
    }
    // The default repository: the entry of the common directory of `cwd`;
    // it serves the worktree of `cwd`, so its view follows that `HEAD`.
    let mut default = None;
    if let Ok(Some(here)) = crate::repo::marker::open(cwd) {
        let c = common(&here);
        if let Some(entry) = repos.iter_mut().find(|(_, _, oc)| c.is_some() && *oc == c) {
            default = Some(entry.0.clone());
            entry.1 = here;
        }
    }
    // D4: one store location per repository, before any open prunes a slot.
    let mut seen: Vec<(String, &str)> = Vec::new();
    for (name, repo, _) in &repos {
        let (url, opts, dir, _) = super::store_args(repo, flag)?;
        let Some(loc) = super::store_location(&url, &opts, &dir) else {
            continue;
        };
        if let Some((_, other)) = seen.iter().find(|(l, _)| *l == loc) {
            let ns = match (&url, std::env::var_os("GIRAPH_INDEX_NAMESPACE")) {
                (crate::store::url::StoreUrl::Postgres { .. }, Some(_)) => {
                    " (GIRAPH_INDEX_NAMESPACE gives every repository one namespace)"
                }
                _ => "",
            };
            return Err(format!(
                "repo {other:?} and repo {name:?} use one store location {loc}; give each repository its own store{ns}"
            ));
        }
        seen.push((loc, name));
    }
    Ok((repos.into_iter().map(|(n, r, _)| (n, r)).collect(), default))
}

fn no_graph(name: &str, at: &Path, cause: &str) -> String {
    format!(
        "repo {name:?}: no graph repository at {}: run \"giraph init\" there ({cause})",
        at.display()
    )
}

/// The home part of `callers` with `dependents`: the tool, and the node.
struct CallersHome<'a> {
    args: &'a Map<String, Value>,
}

impl ViewOp for CallersHome<'_> {
    type Prep = ();
    type Out = (Value, Node);

    async fn run(
        &self,
        o: &mut Overlay<'_, AnyRead>,
        _: &ViewCtx<'_>,
        _: Option<Known>,
    ) -> Result<(Value, Node), ToolError> {
        tools::callers_home(o, self.args).await
    }
}

/// The part of a repository that lists the home repository.
struct CallersLinks<'a> {
    n: &'a Node,
    args: &'a Map<String, Value>,
}

impl ViewOp for CallersLinks<'_> {
    type Prep = ();
    type Out = Value;

    async fn run(&self, o: &mut Overlay<'_, AnyRead>, _: &ViewCtx<'_>, _: Option<Known>) -> Result<Value, ToolError> {
        tools::callers_links(o, self.n, self.args).await
    }
}

/// The home part of `impact` with `dependents`: the tool, and the reached
/// nodes with their depths.
struct ImpactHome<'a> {
    args: &'a Map<String, Value>,
}

impl ViewOp for ImpactHome<'_> {
    type Prep = ();
    type Out = (Value, Vec<(Node, usize)>);

    async fn run(
        &self,
        o: &mut Overlay<'_, AnyRead>,
        _: &ViewCtx<'_>,
        _: Option<Known>,
    ) -> Result<Self::Out, ToolError> {
        tools::impact_home(o, self.args).await
    }
}

/// The part of a later repository of the walk: the targets are values, so
/// a later move of another view does not change them (D8).
struct ImpactLinks<'a> {
    targets: &'a [(Node, usize)],
    args: &'a Map<String, Value>,
}

impl ViewOp for ImpactLinks<'_> {
    type Prep = ();
    type Out = (Value, Vec<(Node, usize)>);

    async fn run(
        &self,
        o: &mut Overlay<'_, AnyRead>,
        _: &ViewCtx<'_>,
        _: Option<Known>,
    ) -> Result<Self::Out, ToolError> {
        tools::impact_links(o, self.targets, self.args).await
    }
}
