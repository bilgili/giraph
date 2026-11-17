//! `giraph hook <name> [args]` (design D10). Two processes:
//!
//! - [`hook`], the supervisor that git starts: it runs no git. It starts
//!   `giraph hook --worker <name> [args]` under [`supervise::run`] with the
//!   hard deadline. A worker that passes the deadline is killed with all its
//!   git children; a worker that dies (crash, abort) is reported. Either way
//!   the supervisor appends one line to `hook.log` in the state directory
//!   ([`state::dir`]), prints one stderr line, and exits 0.
//! - [`worker`] turns hook argv and stdin (inherited) into targets and calls
//!   `sync::run`, queues the created graph commits for embedding
//!   ([`embed::enqueue`], add-embedding-store D6), appends the document
//!   trigger ([`docs::enqueue`], add-document-ingest D7), then runs `gc
//!   --auto`. A gone `giraph.graphRepo` (`Synced::KeyGone`) skips both
//!   appends. The
//!   append comes first, so a slow `gc` cannot cost a queue line. Failure policy: catch every error and panic, append it to
//!   `hook.log`, print one stderr line, exit 0. A source without
//!   `giraph.graphRepo`, or a graph path without the marker, is a silent
//!   no-op.

use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};

use crate::repo::read::source_head;
use crate::repo::{GraphRepo, marker, toplevel, valid_sha};
use crate::state;
use crate::supervise::{self, Outcome};
use crate::sync;
use crate::{docs, embed};

fn sha(s: &str) -> sync::Result<String> {
    if valid_sha(s) {
        Ok(s.to_owned())
    } else {
        Err(format!("not a 40-hex sha: {s:?}").into())
    }
}

/// Target table (D10).
fn targets(name: &str, args: &[String], repo: &GraphRepo) -> sync::Result<Vec<String>> {
    let head = || -> sync::Result<Vec<String>> { Ok(source_head(&repo.source)?.into_iter().collect()) };
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    match name {
        "post-commit" => head(),
        "post-merge" if arg(0) == "1" => Ok(Vec::new()),
        "post-merge" => head(),
        "post-rewrite" => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input)?;
            input
                .lines()
                .filter_map(|l| l.split_whitespace().nth(1))
                .map(sha)
                .collect()
        }
        "post-checkout" if arg(2) == "1" => Ok(vec![sha(arg(1))?]),
        "post-checkout" => Ok(Vec::new()),
        _ => Err(format!("unknown hook {name:?}").into()),
    }
}

/// Whether a run of hook `name` appends the document trigger
/// (add-document-ingest D7): every commit hook, and `post-checkout` only
/// for a branch checkout.
fn doc_trigger(name: &str, args: &[String]) -> bool {
    match name {
        "post-checkout" => args.get(2).is_some_and(|f| f == "1"),
        _ => true,
    }
}

/// Logs one failure line to `hook.log` and one line to stderr that names it.
fn log(top: &Path, name: &str, msg: &str) {
    match state::log(top, "hook.log", &format!("{name}: {msg}")) {
        Ok(p) => eprintln!("giraph: {name} failed, see {}", p.display()),
        Err(e) => eprintln!("giraph: {name} failed: {msg} (hook.log: {e})"),
    }
}

/// Supervises one hook run under the hard deadline. Always exit 0 (D10).
/// Git runs a hook in the worktree top, so `cwd` names the state directory.
pub fn hook(cwd: &Path, exe: &Path, args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        return ExitCode::SUCCESS;
    };
    let mut cmd = Command::new(exe);
    cmd.args(["hook", "--worker"]).args(args).current_dir(cwd);
    let limit = supervise::deadline();
    // SIGINT, SIGTERM, and SIGHUP cancel the run: the worker group ends
    // before this process does (Codex M1).
    let cancel = supervise::cancel_on_signals();
    let err = match supervise::run(cmd, limit, cancel) {
        Ok(Outcome::Exited(s)) if s.success() => return ExitCode::SUCCESS,
        Ok(Outcome::Exited(s)) => format!("worker ended: {s}"),
        Ok(Outcome::TimedOut) => {
            format!(
                "deadline of {} s passed; killed the worker and its git children",
                limit.as_secs()
            )
        }
        Ok(Outcome::WriteTimedOut) => format!(
            "a git write passed the write deadline of {} s; killed the worker; a git lock file can be left",
            (limit * supervise::WRITE_FACTOR).as_secs()
        ),
        Ok(Outcome::Cancelled) => "cancelled by a signal; killed the worker and its git children".into(),
        Err(e) => format!("cannot start the worker: {e}"),
    };
    log(cwd, name, &err);
    ExitCode::SUCCESS
}

/// Runs one hook in the worker process. Always exit 0 (D10).
pub fn worker(cwd: &Path, args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        return ExitCode::SUCCESS;
    };
    // An orphaned worker ends its own group (Codex M1).
    supervise::worker_init();
    let Ok(Some(repo)) = marker::open(cwd) else {
        return ExitCode::SUCCESS;
    };
    let top = toplevel(cwd).ok().flatten().unwrap_or_else(|| cwd.to_path_buf());
    let panic_msg = Arc::new(Mutex::new(String::new()));
    let slot = panic_msg.clone();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut s) = slot.lock() {
            *s = info.to_string();
        }
    }));
    let res = catch_unwind(AssertUnwindSafe(|| -> sync::Result<()> {
        if cfg!(feature = "test-seams") && std::env::var("GIRAPH_CRASH_AT").as_deref() == Ok("panic") {
            panic!("injected panic");
        }
        let t = targets(name, &args[1..], &repo)?;
        let mut created = Vec::new();
        let res = sync::run(&repo, &t, name == "post-checkout", &mut created);
        if matches!(res, Ok(sync::Synced::KeyGone)) {
            return Ok(());
        }
        for e in embed::enqueue(&repo, &top, &created) {
            log(&top, name, &e);
        }
        if doc_trigger(name, &args[1..])
            && let Some(e) = docs::enqueue(&repo, &top)
        {
            log(&top, name, &e);
        }
        res?.done()?;
        repo.gc_auto();
        Ok(())
    }));
    let err = match res {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => e.to_string(),
        Err(_) => format!("panic: {}", panic_msg.lock().map(|s| s.clone()).unwrap_or_default()),
    };
    log(&top, name, &err);
    ExitCode::SUCCESS
}
