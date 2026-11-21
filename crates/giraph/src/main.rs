//! giraph CLI entry point.
// ponytail: hand-rolled argv dispatch; move to clap if the flag grammar grows.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value};

use giraph::graph::{build, codec, model::Delta};
use giraph::repo::resolve_commit;
use giraph::repo::tree::GitTree;

const USAGE: &str = "usage: giraph <--version | -V | index <path> [--rev <rev>] [-o <file>] | init [--graph-repo <path>] | install [--force] | uninstall [--delete-graph] [--delete-notes] [--force] | agent install [--platform <name>]... [--scope project|user] [--nudge] | agent uninstall [--platform <name>]... [--scope project|user] | backfill [--since <rev> | --all] | watch [-d | --stop] | fetch [<remote>] | push [<remote>] | mcp [--store <url>] [--vectors <url>] [--model <name>] [--workspace <file>] [--http <ip:port> [--token-file <path>] [--allowed-host <name>]... [--project <name>=<path>]...] | embed [--rev <rev>] [--model <name>] [--vectors <url>] [--max-memory <size>] [--max-tokens <n>] [--precision fp32|fp16|int8] | embed --queue | docs [--rev <rev>] | docs --queue | q <tool> [<key>=<value>]... [--json <object>] [--format json|text] | q --list | search <text> [--rev <rev>] [--k <n>] [--max-tokens <n>] [--precision fp32|fp16|int8] | export <json|graphml|cypher|mermaid|html> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>] [--node <id>] | report [--rev <rev>] [-o <file>]>";

fn index(args: &[String]) -> Result<(), String> {
    let (mut path, mut rev, mut out): (Option<PathBuf>, String, Option<PathBuf>) = (None, "HEAD".into(), None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--rev" => rev = it.next().ok_or(USAGE)?.clone(),
            "-o" => out = Some(it.next().ok_or(USAGE)?.into()),
            p if path.is_none() && !p.starts_with('-') => path = Some(p.into()),
            _ => return Err(USAGE.into()),
        }
    }
    let path = path.ok_or(USAGE)?;
    let sha = resolve_commit(&path, &rev).map_err(|e| e.to_string())?;
    let bytes = codec::encode(&root_delta(&path, &sha)?);
    match out {
        Some(f) => std::fs::write(&f, bytes).map_err(|e| format!("{}: {e}", f.display())),
        None => std::io::stdout().lock().write_all(&bytes).map_err(|e| e.to_string()),
    }
}

/// Root delta of the source tree at `sha`: the extractor over the git `TreeView`.
fn root_delta(source: &Path, sha: &str) -> Result<Delta, String> {
    let tree = GitTree::open(source, sha).map_err(|e| e.to_string())?;
    build::root_delta(&tree, sha).map_err(|e| e.to_string())
}

/// The checked graph repository of the source at `cwd`.
fn open_repo(cwd: &Path) -> Result<giraph::repo::GraphRepo, String> {
    giraph::repo::marker::open(cwd)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "no graph repository; run `giraph init`".into())
}

fn init(cwd: &Path, exe: &Path, args: &[String]) -> Result<(), String> {
    let graph_repo = match args {
        [] => None,
        [flag, p] if flag == "--graph-repo" => Some(PathBuf::from(p)),
        _ => return Err(USAGE.into()),
    };
    let r = giraph::init::init(cwd, graph_repo.as_deref(), exe, &root_delta).map_err(|e| e.to_string())?;
    print_lines(r.notes);
    println!(
        "graph repository {} (from {}) at {} for {}",
        r.graph.display(),
        r.graph_from,
        r.graph_commit,
        r.head
    );
    Ok(())
}

fn uninstall(cwd: &Path, args: &[String]) -> Result<(), String> {
    let mut f = giraph::uninstall::Flags::default();
    for a in args {
        match a.as_str() {
            "--delete-graph" => f.delete_graph = true,
            "--delete-notes" => f.delete_notes = true,
            "--force" => f.force = true,
            _ => return Err(USAGE.into()),
        }
    }
    giraph::uninstall::run(cwd, f, &mut |l| println!("{l}")).map_err(|e| e.to_string())
}

fn backfill(cwd: &Path, args: &[String]) -> Result<(), String> {
    use giraph::backfill::Scope;
    let scope = match args {
        [] => Scope::FirstParent { since: None },
        [flag, rev] if flag == "--since" => Scope::FirstParent {
            since: Some(rev.as_str()),
        },
        [flag] if flag == "--all" => Scope::All,
        _ => return Err(USAGE.into()),
    };
    let tagged = giraph::backfill::backfill(&open_repo(cwd)?, scope).map_err(|e| e.to_string())?;
    println!("backfilled {} commits", tagged.len());
    Ok(())
}

fn watch(cwd: &Path, exe: &Path, args: &[String]) -> Result<(), String> {
    use giraph::watch::daemon;
    let repo = open_repo(cwd)?;
    match args.first().map(String::as_str) {
        None | Some("--child") if args.len() <= 1 => daemon::serve(&repo, exe, args.len() == 1),
        Some("-d") if args.len() == 1 => daemon::detach(&repo, exe).map(|pid| println!("watcher started (pid {pid})")),
        Some("--stop") if args.len() == 1 => daemon::stop(&repo).map(|m| println!("{m}")),
        _ => return Err(USAGE.into()),
    }
    .map_err(|e| e.to_string())
}

fn share(cwd: &Path, push: bool, args: &[String]) -> Result<(), String> {
    use giraph::sync::share;
    let remote = match args {
        [] => "origin",
        [r] => r.as_str(),
        _ => return Err(USAGE.into()),
    };
    let repo = open_repo(cwd)?;
    let lines = if push {
        share::push(&repo, remote)
    } else {
        share::fetch(&repo, remote).map(|f| f.lines)
    };
    lines.map(print_lines).map_err(|e| e.to_string())
}

/// The repository of a `watch --cycle` worker. An orphaned cycle ends its
/// own group (Codex M1), so the parent watch starts before any git.
fn cycle_repo(cwd: &Path) -> Result<giraph::repo::GraphRepo, String> {
    giraph::supervise::worker_init();
    open_repo(cwd)
}

/// `giraph mcp [--store <url>]` (add-mcp-query-server D12, D15): the only
/// command that builds an async runtime; hooks and the watcher never do.
/// With `--http`, the same tools over Streamable HTTP (add-http-mcp-transport).
fn mcp(cwd: &Path, args: &[String]) -> Result<(), String> {
    use giraph::serve::{Session, Writes, http, protocol, registry};
    let (mut flag, mut vectors, mut model) = (None, None, None);
    let (mut addr, mut token_file, mut hosts, mut projects) = (None, None, Vec::new(), Vec::new());
    let mut workspace = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let v = it.next().ok_or(USAGE)?.as_str();
        match a.as_str() {
            "--store" => flag = Some(v),
            // add-embedding-store D12.
            "--vectors" => vectors = Some(v),
            "--model" => model = Some(v),
            "--http" => addr = Some(v),
            "--token-file" => token_file = Some(Path::new(v)),
            "--allowed-host" => hosts.push(v.to_owned()),
            "--project" => projects.push(v.to_owned()),
            // add-multi-repo-graph D1.
            "--workspace" => workspace = Some(Path::new(v)),
            _ => return Err(USAGE.into()),
        }
    }
    if workspace.is_some() && !projects.is_empty() {
        return Err("usage: --workspace does not work with --project".into());
    }
    // D3: read once, then gone, so no git child inherits the token.
    let env_token = std::env::var(http::TOKEN_ENV).ok();
    // SAFETY: no other thread runs yet; the runtime starts below.
    unsafe { std::env::remove_var(http::TOKEN_ENV) };
    let http = match addr {
        None if token_file.is_some() || !hosts.is_empty() || !projects.is_empty() => {
            return Err("usage: --token-file, --allowed-host, and --project need --http".into());
        }
        None => None,
        Some(a) => {
            // An IP address only: no DNS lookup decides the bind (D3).
            let addr: std::net::SocketAddr = a
                .parse()
                .map_err(|_| format!("usage: --http needs an IP address and a port: {a}"))?;
            Some((addr, http::read_token(token_file, env_token)?))
        }
    };
    let projects = registry::parse_projects(&projects, cwd)?;
    if !projects.is_empty() {
        // D6: no embedding model per session, one store location per project.
        if vectors.is_some() {
            return Err("--vectors does not work with --project: each project would load its own model".into());
        }
        if let Some(s) = flag
            .map(str::to_owned)
            .or_else(|| std::env::var("GIRAPH_INDEX_URL").ok())
        {
            giraph::store::url::StoreUrl::parse(&s)?;
        }
        registry::check_stores(&projects, flag)?;
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let res = rt.block_on(async {
        // add-work-memory D8: standard input and output is the transport of
        // the local user, so it may append findings; an HTTP session never
        // writes (add-http-mcp-transport D4).
        let writes = if http.is_some() { Writes::No } else { Writes::Local };
        let registry = if let Some(file) = workspace {
            // add-multi-repo-graph D3: each broken rule ends the start.
            registry::Registry::single(Session::workspace(file, cwd, flag, vectors, model, writes).await?)
        } else if projects.is_empty() {
            // mcp-serve-without-graph D1: a bad option ends the start; a missing
            // graph repository gives a closed session.
            registry::Registry::single(Session::start(cwd, flag, vectors, model, writes).await?)
        } else {
            registry::Registry::many(projects, flag.map(str::to_owned))
        };
        let registry = std::sync::Arc::new(registry);
        let deadline = protocol::deadline_from_env();
        match http {
            Some((addr, token)) => http::serve(addr, token, hosts, registry, deadline).await,
            None => protocol::run(registry, tokio::io::stdin(), tokio::io::stdout(), deadline)
                .await
                .map_err(|e| e.to_string()),
        }
    });
    // add-cli-queries D4 step 9: the `Drop` of a runtime waits for each
    // blocking task, so a long fold would keep the process alive.
    rt.shutdown_background();
    res
}

/// The text of the usage line of `giraph q`.
const Q_USAGE: &str =
    "usage: giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text] | giraph q --list";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Format {
    Json,
    Text,
}

/// The parsed command line of `giraph q` (add-cli-queries D2).
#[derive(Debug, PartialEq)]
enum Q {
    List,
    Call {
        tool: String,
        pairs: Vec<(String, String)>,
        json: Option<Map<String, Value>>,
        format: Option<Format>,
    },
}

fn parse_q(args: &[String]) -> Result<Q, String> {
    let Some(first) = args.first() else {
        return Err("usage: missing tool name".into());
    };
    if first == "--list" {
        return if args.len() == 1 {
            Ok(Q::List)
        } else {
            Err("usage: --list takes no other word".into())
        };
    }
    if first.starts_with('-') {
        return Err(format!("usage: unknown option {first}"));
    }
    let mut pairs = Vec::new();
    let mut json: Option<Map<String, Value>> = None;
    let mut format = None;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => {
                let v = it.next().ok_or("usage: --json needs a value")?;
                let parsed: Value = serde_json::from_str(v).map_err(|e| format!("usage: --json is not JSON: {e}"))?;
                let Value::Object(m) = parsed else {
                    return Err("usage: --json must be a JSON object".into());
                };
                if json.replace(m).is_some() {
                    return Err("usage: --json twice".into());
                }
            }
            "--format" => {
                let f = match it.next().map(String::as_str) {
                    Some("json") => Format::Json,
                    Some("text") => Format::Text,
                    _ => return Err("usage: --format takes json or text".into()),
                };
                if format.replace(f).is_some() {
                    return Err("usage: --format twice".into());
                }
            }
            w if w.starts_with("--") => return Err(format!("usage: unknown option {w}")),
            w => {
                let (k, v) = w
                    .split_once('=')
                    .ok_or_else(|| format!("usage: {w:?} is not <key>=<value>"))?;
                if pairs.iter().any(|(p, _)| p == k) {
                    return Err(format!("usage: key {k} twice"));
                }
                pairs.push((k.to_owned(), v.to_owned()));
            }
        }
    }
    if json.is_some() && !pairs.is_empty() {
        return Err("usage: --json together with <key>=<value> words".into());
    }
    Ok(Q::Call {
        tool: first.clone(),
        pairs,
        json,
        format,
    })
}

/// `giraph export` (add-graph-exports D6): reads the graph repository only.
fn export(cwd: &Path, args: &[String]) -> Result<(), String> {
    let o = giraph::export::Options::parse(args)?;
    giraph::export::run(&open_repo(cwd)?, &o)
}

/// `giraph report` (add-orientation-report D6): reads the graph repository only.
fn report(cwd: &Path, args: &[String]) -> Result<(), String> {
    giraph::report::main(|| open_repo(cwd), args)
}

/// D3: a string schema keeps the text; else JSON when it parses, else text.
fn q_value(schema: &Value, key: &str, text: &str) -> Value {
    let prop = &schema["properties"][key];
    let strings = prop["type"] == "string"
        || prop["enum"]
            .as_array()
            .is_some_and(|e| !e.is_empty() && e.iter().all(Value::is_string));
    if strings {
        return Value::String(text.to_owned());
    }
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

/// D6: no match is an empty top-level list that `tools::cap` did not cut, or
/// `found` false. One rule for every result shape.
fn no_match(v: &Value) -> bool {
    if v.get("found") == Some(&Value::Bool(false)) {
        return true;
    }
    if v.get("truncated") == Some(&Value::Bool(true)) {
        return false;
    }
    // The `brief` shape lists name-targeted hits beside `groups`.
    if v.get("names").and_then(Value::as_array).is_some_and(|n| !n.is_empty()) {
        return false;
    }
    ["items", "groups", "nodes"]
        .iter()
        .any(|k| v.get(*k).and_then(Value::as_array).is_some_and(Vec::is_empty))
}

/// Writes `lines` to standard output. A closed pipe is success (D5).
fn out_lines(lines: &[String]) -> u8 {
    let mut o = std::io::stdout().lock();
    for l in lines {
        match writeln!(o, "{l}") {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => return 0,
            Err(e) => {
                eprintln!("giraph q: {e}");
                return 1;
            }
        }
    }
    match o.flush() {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            eprintln!("giraph q: {e}");
            1
        }
        _ => 0,
    }
}

/// `giraph q` (add-cli-queries D4): one tool call through `Session::call`.
fn q(cwd: &Path, args: &[String]) -> ExitCode {
    let usage = |m: &str| {
        eprintln!("{m}");
        eprintln!("{Q_USAGE}");
        ExitCode::from(2)
    };
    let (tool, pairs, json, format) = match parse_q(args) {
        Ok(Q::List) => return ExitCode::from(out_lines(&q_list(&giraph::serve::tools::list()))),
        Ok(Q::Call {
            tool,
            pairs,
            json,
            format,
        }) => (tool, pairs, json, format),
        Err(m) => return usage(&m),
    };
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("giraph q: {e}");
            return ExitCode::from(1);
        }
    };
    let code = rt.block_on(async {
        let session = match giraph::serve::Session::start(cwd, None, None, None, giraph::serve::Writes::Local).await {
            Ok(s) => s,
            Err(e) => {
                eprintln!("giraph q: {e}");
                return 1;
            }
        };
        // One owner of the session lifecycle: every exit after the start
        // closes the store (D4 step 8).
        let code = q_run(&session, &tool, pairs, json, format).await;
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), session.close()).await;
        code
    });
    // D4 step 9: do not wait for blocking tasks of a call that timed out.
    rt.shutdown_background();
    ExitCode::from(code)
}

/// Steps 4 to 7 of D4 against an open session; returns the exit status.
async fn q_run(
    session: &giraph::serve::Session,
    tool: &str,
    pairs: Vec<(String, String)>,
    json: Option<Map<String, Value>>,
    format: Option<Format>,
) -> u8 {
    use std::io::IsTerminal;
    let tools = session.tools();
    let Some((_, _, schema)) = tools.iter().find(|(n, _, _)| *n == tool) else {
        let names: Vec<&str> = tools.iter().map(|(n, _, _)| *n).collect();
        eprintln!("usage: unknown tool {tool}; tools: {}", names.join(", "));
        return 2;
    };
    let call_args: Map<String, Value> =
        json.unwrap_or_else(|| pairs.iter().map(|(k, v)| (k.clone(), q_value(schema, k, v))).collect());
    if let Err(e) = giraph::serve::check_args(schema, &call_args) {
        eprintln!("usage: {}", e.0);
        return 2;
    }
    let deadline = giraph::serve::protocol::deadline_from_env();
    match tokio::time::timeout(deadline, session.call(tool, &call_args)).await {
        Err(_) => {
            eprintln!("giraph q: timed out");
            1
        }
        Ok(Err(e)) => {
            eprintln!("giraph q: {}", e.0);
            1
        }
        Ok(Ok(v)) => q_print(
            tool,
            &v,
            format.unwrap_or_else(|| {
                if std::io::stdout().is_terminal() {
                    Format::Text
                } else {
                    Format::Json
                }
            }),
        ),
    }
}

/// D5 and D6: print the result, then the exit status from the result only.
fn q_print(tool: &str, v: &Value, format: Format) -> u8 {
    let lines = match format {
        Format::Text => giraph::serve::text::lines(tool, v),
        Format::Json => None,
    };
    let lines = lines.unwrap_or_else(|| vec![v.to_string()]);
    if format == Format::Text && v["truncated"] == Value::Bool(true) {
        eprintln!("giraph q: truncated");
    }
    match out_lines(&lines) {
        0 if no_match(v) => 3,
        c => c,
    }
}

/// D7: `<name>\t<required> [<optional>]...`.
fn q_list(tools: &[(&'static str, &'static str, Value)]) -> Vec<String> {
    tools
        .iter()
        .map(|(name, _, schema)| {
            let mut args: Vec<String> = schema["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r.as_str().map(str::to_owned))
                .collect();
            let mut optional: Vec<&str> = schema["properties"]
                .as_object()
                .into_iter()
                .flat_map(|p| p.keys().map(String::as_str))
                .filter(|k| !args.iter().any(|a| a == k))
                .collect();
            optional.sort_unstable();
            args.extend(optional.into_iter().map(|k| format!("[{k}]")));
            format!("{name}\t{}", args.join(" "))
        })
        .collect()
}

fn print_lines(lines: Vec<String>) {
    lines.iter().for_each(|l| println!("{l}"));
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Before the current directory is read: the flag works in a deleted directory too, and a closed
    // standard output does not panic. The only owner of the line is `build::engine` (add-version-flag D1).
    if matches!(args.as_slice(), [a] if a == "--version" || a == "-V") {
        let _ = writeln!(std::io::stdout(), "{}", build::engine());
        return ExitCode::SUCCESS;
    }
    let cwd = std::env::current_dir().expect("current directory");
    let exe = std::env::current_exe()
        .and_then(|p| giraph::platform::canonical(&p))
        .unwrap_or_else(|_| PathBuf::from("giraph"));
    let force = args.iter().any(|a| a == "--force");
    let res: Result<(), String> = match args.first().map(String::as_str) {
        Some("index") => index(&args[1..]),
        Some("install") => giraph::install::install(&cwd, &exe, force)
            .map(print_lines)
            .map_err(|e| e.to_string()),
        // The internal hook always exits 0 (add-agent-install D8).
        Some("agent") if args.get(1).is_some_and(|a| a == "nudge") => {
            giraph::agent::nudge::main(&cwd);
            return ExitCode::SUCCESS;
        }
        // The lines that name the changed files print also when a later step fails (add-agent-install D6).
        Some("agent") => {
            let mut lines = Vec::new();
            let r = giraph::agent::cli(&cwd, &args[1..], &mut lines);
            print_lines(lines);
            r
        }
        Some("uninstall") => uninstall(&cwd, &args[1..]),
        Some("init") => init(&cwd, &exe, &args[1..]),
        Some("backfill") => backfill(&cwd, &args[1..]),
        // One supervised watcher cycle (D12); its exit status is the result.
        Some("watch") if args[1..] == ["--cycle"] => match cycle_repo(&cwd) {
            Ok(repo) => return giraph::watch::cycle_main(&repo),
            Err(e) => Err(e),
        },
        Some("watch") => watch(&cwd, &exe, &args[1..]),
        // The drain of the embed queue (add-embedding-store D7); feature `embed`.
        #[cfg(feature = "embed")]
        Some("embed") => return giraph::embed::run::main(&cwd, &args[1..]),
        #[cfg(not(feature = "embed"))]
        Some("embed") => Err("embedding support not built".into()),
        #[cfg(feature = "embed")]
        Some("search") => return giraph::embed::run::search_main(&cwd, &args[1..]),
        #[cfg(not(feature = "embed"))]
        Some("search") => Err("embedding support not built".into()),
        // add-document-ingest D12: in every build.
        Some("docs") => giraph::docs::run::main(&cwd, &args[1..]),
        Some("fetch") => share(&cwd, false, &args[1..]),
        Some("push") => share(&cwd, true, &args[1..]),
        Some("mcp") => mcp(&cwd, &args[1..]),
        Some("export") => export(&cwd, &args[1..]),
        Some("report") => report(&cwd, &args[1..]),
        Some("q") => return q(&cwd, &args[1..]),
        // Always exit 0 (D10).
        Some("hook") if args.get(1).is_some_and(|a| a == "--worker") => {
            return giraph::hook::worker(&cwd, &args[2..]);
        }
        Some("hook") => return giraph::hook::hook(&cwd, &exe, &args[1..]),
        _ => Err(USAGE.into()),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("giraph: {e}");
            // add-graph-exports D6: every usage error text starts with `usage: `.
            ExitCode::from(if e.starts_with("usage: ") { 2 } else { 1 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn w(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parse_rules() {
        assert_eq!(parse_q(&w(&["--list"])), Ok(Q::List));
        let Ok(Q::Call {
            tool, pairs, format, ..
        }) = parse_q(&w(&["callers", "id=a=b", "--format", "text"]))
        else {
            panic!()
        };
        assert_eq!((tool.as_str(), format), ("callers", Some(Format::Text)));
        assert_eq!(pairs, [("id".to_owned(), "a=b".to_owned())]);
        for bad in [
            &["x", "k"][..],
            &["x", "k=1", "k=2"],
            &["x", "--json", "{}", "k=1"],
            &["x", "--json", "[]"],
            &["x", "--format", "xml"],
            &["x", "--format", "json", "--format", "text"],
            &["--list", "x"],
            &["x", "--nope"],
            &[],
        ] {
            let e = parse_q(&w(bad)).unwrap_err();
            assert!(e.starts_with("usage: "), "{bad:?}: {e}");
        }
    }

    #[test]
    fn value_rule_reads_the_schema() {
        let s = json!({"properties": {"id": {"type": "string"}, "depth": {"type": "integer"},
                                      "mode": {"enum": ["a", "b"]}}});
        assert_eq!(
            q_value(&s, "id", "12345678901234567890123456789012"),
            json!("12345678901234567890123456789012")
        );
        assert_eq!(q_value(&s, "depth", "2"), json!(2));
        assert_eq!(q_value(&s, "mode", "a"), json!("a"));
        assert_eq!(q_value(&s, "other", "true"), json!(true));
        assert_eq!(q_value(&s, "other", "x y"), json!("x y"));
    }

    #[test]
    fn no_match_rule() {
        assert!(no_match(&json!({"items": [], "truncated": false})));
        assert!(no_match(&json!({"groups": []})));
        assert!(no_match(&json!({"nodes": [], "seeds": []})));
        assert!(no_match(&json!({"found": false})));
        assert!(!no_match(&json!({"items": [], "truncated": true})));
        assert!(!no_match(&json!({"items": [1]})));
        assert!(!no_match(&json!({"changes": {"items": []}, "untagged": 0})));
        assert!(!no_match(&json!({"found": true})));
        assert!(!no_match(&json!({"groups": [], "names": ["x"], "truncated": false})));
        assert!(no_match(&json!({"groups": [], "names": []})));
    }
}
