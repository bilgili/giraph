//! Shared harness for the backfill and watch tests. Every repository lives in
//! a temp dir; git and giraph run with a temp `HOME`, `GIT_CONFIG_GLOBAL`,
//! and `GIT_CONFIG_NOSYSTEM`, so real repositories and the real user config
//! are never touched.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// Cap for every positive `wait_until` ("X happens eventually"). A passing wait
/// returns early, so a large cap costs nothing; a loaded CI Mac needs the room
/// because each hook or watcher cycle spawns about twenty git processes.
pub const WAIT: Duration = Duration::from_secs(60);

/// `GIRAPH_DEADLINE_SECS` for tests that let the deadline fire. It must stay
/// well above the time the real work needs on a loaded machine, so the
/// deadline hits the stalled step and not an earlier one. Derive every
/// dependent number (pauses, sleeps, log text) from this constant.
pub const DEADLINE_SECS: u64 = 10;
/// `GIRAPH_DEADLINE_SECS` for tests where the deadline must never fire: far past `WAIT`,
/// so a passing wait proves the code under test ended the work, not the deadline.
pub const NO_DEADLINE_SECS: u64 = WAIT.as_secs() * 10;

pub struct Env {
    tmp: TempDir,
}

impl Env {
    pub fn new() -> Env {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("home")).unwrap();
        // No detached `git maintenance run --auto` after each command: in a
        // run of many commits it races the next `git commit` ("could not
        // parse HEAD"). giraph's own `gc --auto` is an explicit command.
        fs::write(tmp.path().join("home/.gitconfig"), "[maintenance]\n\tauto = false\n").unwrap();
        fs::create_dir(tmp.path().join("nohooks")).unwrap();
        Env { tmp }
    }

    pub fn root(&self) -> PathBuf {
        self.tmp.path().canonicalize().unwrap()
    }

    pub fn cmd(&self, prog: impl AsRef<std::ffi::OsStr>, dir: &Path) -> Command {
        let home = self.root().join("home");
        let mut c = Command::new(prog);
        for (k, _) in std::env::vars_os() {
            if k.as_encoded_bytes().starts_with(b"GIT_") || k.as_encoded_bytes().starts_with(b"GIRAPH_") {
                c.env_remove(k);
            }
        }
        c.current_dir(dir)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("GIT_AUTHOR_DATE", "1700000000 +0200")
            .env("GIT_COMMITTER_DATE", "1700000000 +0200")
            .stdin(Stdio::null());
        c
    }

    pub fn try_git(&self, dir: &Path, args: &[&str]) -> Output {
        self.cmd("git", dir).args(args).output().unwrap()
    }

    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.try_git(dir, args);
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    pub fn giraph(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut c = self.cmd(env!("CARGO_BIN_EXE_giraph"), dir);
        c.args(args).envs(env.iter().copied());
        c.output().unwrap()
    }

    /// An empty source repository at `<tmp>/src` (no init).
    pub fn bare_source(&self) -> PathBuf {
        let dir = self.root().join("src");
        fs::create_dir(&dir).unwrap();
        self.git(&dir, &["init", "-q", "-b", "main"]);
        dir
    }

    /// `giraph init` in `dir`; returns the graph repository path.
    pub fn init(&self, dir: &Path) -> PathBuf {
        let out = self.giraph(dir, &["init"], &[]);
        assert!(out.status.success(), "init: {}", String::from_utf8_lossy(&out.stderr));
        self.root().join("src-graph")
    }

    pub fn commit(&self, dir: &Path, msg: &str) -> String {
        self.git(dir, &["add", "-A"]);
        self.git(dir, &["commit", "-q", "-m", msg]);
        self.git(dir, &["rev-parse", "HEAD"])
    }

    /// Commit that no hook sees (models a hook crash).
    pub fn commit_nohook(&self, dir: &Path, msg: &str) -> String {
        let hooks = format!("core.hooksPath={}", self.root().join("nohooks").display());
        self.git(dir, &["add", "-A"]);
        self.git(dir, &["-c", &hooks, "commit", "-q", "-m", msg]);
        self.git(dir, &["rev-parse", "HEAD"])
    }

    pub fn tag(&self, graph: &Path, sha: &str) -> Option<String> {
        let out = self.try_git(graph, &["rev-parse", "-q", "--verify", &format!("refs/tags/src/{sha}")]);
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
}

pub fn write(dir: &Path, path: &str, text: &str) {
    let p = dir.join(path);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

pub fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .unwrap()
        .status
        .success()
}

pub fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

/// A detached watcher; Drop runs `watch --stop`, then SIGKILL if needed.
pub struct Daemon<'a> {
    pub e: &'a Env,
    pub src: PathBuf,
    pub pid: u32,
}

impl<'a> Daemon<'a> {
    pub fn start(e: &'a Env, src: &Path, env: &[(&str, &str)]) -> Daemon<'a> {
        let out = e.giraph(src, &["watch", "-d"], env);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "watch -d: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let pid = stdout
            .trim()
            .strip_prefix("watcher started (pid ")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap()
            .parse()
            .unwrap();
        let d = Daemon {
            e,
            src: src.to_owned(),
            pid,
        };
        assert!(
            wait_until(WAIT, || d.log().contains("idle")),
            "watcher never idle:\n{}",
            d.log()
        );
        d
    }

    pub fn log(&self) -> String {
        // `--git-path` also checks that the state directory is git's path.
        let path = self.e.git(
            &self.src,
            &["rev-parse", "--path-format=absolute", "--git-path", "giraph/watch.log"],
        );
        fs::read_to_string(path).unwrap_or_default()
    }

    pub fn stop(&self) -> std::process::Output {
        self.e.giraph(&self.src, &["watch", "--stop"], &[])
    }
}

impl Drop for Daemon<'_> {
    fn drop(&mut self) {
        if alive(self.pid) {
            let _ = self.stop();
        }
        if !wait_until(WAIT, || !alive(self.pid)) {
            let _ = Command::new("kill").args(["-9", &self.pid.to_string()]).status();
        }
    }
}

pub struct KillOnDrop(pub Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The state directory `<src>/.git/giraph` with mode 0700, as giraph
/// creates it (D16).
pub fn state_dir(src: &Path) -> PathBuf {
    let d = src.join(".git/giraph");
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&d).unwrap();
    d
}
