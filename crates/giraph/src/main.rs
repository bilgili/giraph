//! giraph CLI entry point.
// ponytail: hand-rolled argv dispatch; move to clap if the flag grammar grows.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use giraph::graph::{build, codec, model::Delta};
use giraph::repo::resolve_commit;
use giraph::repo::tree::GitTree;

const USAGE: &str = "usage: giraph <--version | -V | index <path> [--rev <rev>] [-o <file>] | init [--graph-repo <path>] | install [--force] | backfill [--since <rev> | --all] | watch [-d | --stop] | fetch [<remote>] | push [<remote>] | mcp [--store <url>] [--vectors <url>] [--model <name>] [--http <ip:port> [--token-file <path>] [--allowed-host <name>]... [--project <name>=<path>]...] | embed [--rev <rev>] [--model <name>] [--vectors <url>] [--max-memory <size>] [--max-tokens <n>] [--precision fp32|fp16|int8] | embed --queue | search <text> [--rev <rev>] [--k <n>] [--max-tokens <n>] [--precision fp32|fp16|int8]>";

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
    use giraph::serve::{Session, http, protocol, registry};
    let (mut flag, mut vectors, mut model) = (None, None, None);
    let (mut addr, mut token_file, mut hosts, mut projects) = (None, None, Vec::new(), Vec::new());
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
            _ => return Err(USAGE.into()),
        }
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
    rt.block_on(async {
        let registry = if projects.is_empty() {
            // mcp-serve-without-graph D1: a bad option ends the start; a missing
            // graph repository gives a closed session.
            registry::Registry::single(Session::start(cwd, flag, vectors, model).await?)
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
    })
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
        Some("fetch") => share(&cwd, false, &args[1..]),
        Some("push") => share(&cwd, true, &args[1..]),
        Some("mcp") => mcp(&cwd, &args[1..]),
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
