//! `giraph --version` (add-version-flag D1 to D3).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Fresh empty directory, outside any git repository.
fn tmp(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("version").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn giraph(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_giraph"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn expected() -> String {
    format!("giraph {}\n", env!("CARGO_PKG_VERSION"))
}

#[test]
fn long_and_short_flag_print_the_version_outside_a_repository() {
    let dir = tmp("outside");
    for flag in ["--version", "-V"] {
        let out = giraph(&dir, &[flag]);
        assert_eq!(out.status.code(), Some(0), "{flag}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected(), "{flag}");
        assert!(
            out.stderr.is_empty(),
            "{flag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The shell removes its own working directory, then runs the binary there: the flag must not read it.
#[test]
fn the_flag_works_in_a_deleted_directory() {
    let dir = tmp("deleted");
    let out = Command::new("sh")
        .current_dir(&dir)
        .args(["-c", r#"mkdir gone && cd gone && rmdir ../gone && exec "$0" --version"#])
        .arg(env!("CARGO_BIN_EXE_giraph"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected());
}

/// A closed standard output is a write error, not a panic: the status stays 0.
#[test]
fn the_flag_survives_a_closed_standard_output() {
    let dir = tmp("closed");
    let out = Command::new("sh")
        .current_dir(&dir)
        .args(["-c", r#"exec "$0" --version >&-"#])
        .arg(env!("CARGO_BIN_EXE_giraph"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn the_flag_with_another_argument_is_a_usage_error() {
    let dir = tmp("extra");
    for args in [
        &["--version", "index"][..],
        &["index", "--version"][..],
        &["-V", "-V"][..],
    ] {
        let out = giraph(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("usage: giraph"), "{args:?}");
        assert!(err.contains("-V | index <path>"), "{args:?}: {err}");
    }
}
