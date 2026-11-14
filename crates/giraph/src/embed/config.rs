//! Vector store URL selection (add-embedding-store D12, task 2.3): the
//! command option, else `GIRAPH_VECTOR_URL`, else `giraph.vectorUrl` of
//! the source common config, else none (MCP D6 order). No URL comes from
//! repository content, and `GIRAPH_DATABASE_URL` is never read.

use std::fmt;
use std::path::{Path, PathBuf};

use super::{URL_ENV, URL_KEY, source_config};
use crate::store::url::SecretUrl;

/// The message of a command that needs a vector store and has none.
pub const NO_URL: &str = "no vector store: use --vectors <url>, GIRAPH_VECTOR_URL, or git config giraph.vectorUrl";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VectorUrl {
    /// `sqlite:` or `sqlite:<absolute file>`. `None`: the default file
    /// `<graph common dir>/giraph/vectors.sqlite` (D13, note I3).
    Sqlite {
        path: Option<PathBuf>,
    },
    Postgres {
        url: SecretUrl,
    },
}

impl VectorUrl {
    pub fn parse(s: &str) -> Result<VectorUrl, String> {
        if let Some(rest) = s.strip_prefix("sqlite:") {
            return match rest {
                "" => Ok(VectorUrl::Sqlite { path: None }),
                p if std::path::Path::new(p).is_absolute() => Ok(VectorUrl::Sqlite { path: Some(p.into()) }),
                _ => Err(format!("sqlite vector store path must be absolute: {s}")),
            };
        }
        if s.starts_with("postgres://") || s.starts_with("postgresql://") {
            return Ok(VectorUrl::Postgres { url: SecretUrl::new(s) });
        }
        Err(format!(
            "unknown vector store URL (use sqlite: or postgres://): {}",
            SecretUrl::new(s)
        ))
    }
}

impl fmt::Display for VectorUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VectorUrl::Sqlite { path: None } => f.write_str("sqlite:"),
            VectorUrl::Sqlite { path: Some(p) } => write!(f, "sqlite:{}", p.display()),
            VectorUrl::Postgres { url } => url.fmt(f),
        }
    }
}

/// The selection rule. A URL from the git config key must hold no password,
/// in the user part or in a `password` query parameter (finding E12).
pub fn select(flag: Option<&str>, env: Option<&str>, git_config: Option<&str>) -> Result<Option<VectorUrl>, String> {
    if let Some(s) = flag.or(env) {
        return VectorUrl::parse(s).map(Some);
    }
    match git_config {
        Some(s) if SecretUrl::new(s).has_password() => Err(format!(
            "{URL_KEY} holds a password; remove it and use PGPASSWORD or ~/.pgpass"
        )),
        Some(s) => VectorUrl::parse(s).map(Some),
        None => Ok(None),
    }
}

/// [`select`] over `flag`, the environment, and the git config of `source`.
pub fn vector_url(source: &Path, flag: Option<&str>) -> Result<Option<VectorUrl>, String> {
    let env = std::env::var(URL_ENV).ok().filter(|s| !s.is_empty());
    let git = match flag.or(env.as_deref()) {
        Some(_) => None,
        None => source_config(source, URL_KEY).map_err(|e| e.to_string())?,
    };
    select(flag, env.as_deref(), git.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_source_wins_over_the_next() {
        // Absolute paths of this platform (design D8).
        let p = |n: &str| {
            if cfg!(windows) {
                format!(r"C:\{n}")
            } else {
                format!("/{n}")
            }
        };
        let u = |n: &str| format!("sqlite:{}", p(n));
        let sq = |n: &str| {
            Some(VectorUrl::Sqlite {
                path: Some(p(n).into()),
            })
        };
        assert_eq!(select(Some(&u("a")), Some(&u("b")), Some(&u("c"))), Ok(sq("a")));
        assert_eq!(select(None, Some(&u("b")), Some(&u("c"))), Ok(sq("b")));
        assert_eq!(select(None, None, Some(&u("c"))), Ok(sq("c")));
        assert_eq!(select(None, None, None), Ok(None));
        assert!(select(None, None, Some("sqlite:rel")).is_err());
        assert!(select(None, None, Some("mysql://h/db")).is_err());
    }

    #[test]
    fn passwords_in_git_config_are_refused_and_never_printed() {
        for url in [
            "postgres://u:hunter2@h/db",
            "postgres://u@h/db?sslmode=require&password=hunter2",
        ] {
            let e = select(None, None, Some(url)).unwrap_err();
            assert!(e.contains(URL_KEY) && !e.contains("hunter2"), "{e}");
            // The option and the environment may hold one; it never prints.
            let u = select(None, Some(url), None).unwrap().unwrap();
            assert!(!u.to_string().contains("hunter2") && !format!("{u:?}").contains("hunter2"));
        }
        let e = VectorUrl::parse("mysql://u:hunter2@h/db").unwrap_err();
        assert!(!e.contains("hunter2"), "{e}");
    }
}
