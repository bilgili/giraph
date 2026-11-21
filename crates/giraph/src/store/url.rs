//! Store URLs and their selection (add-mcp-query-server D6). One URL picks a
//! backend, so a user swaps a store with one line of configuration.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

/// `%XX` and `+` decoded, as a URL query parser decodes a key.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                {
                    Some(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A URL that may hold a password. `Debug` and `Display` never print it.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretUrl(String);

impl SecretUrl {
    pub fn new(url: impl Into<String>) -> SecretUrl {
        SecretUrl(url.into())
    }

    /// The URL with its password; for the driver only.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// `(start, end)` of every secret in the URL: the userinfo password,
    /// and the value of each query parameter whose name holds `pass`,
    /// `secret`, or `token` (libpq takes `password` and `sslpassword` there).
    fn secret_spans(&self) -> Vec<(usize, usize)> {
        let s = &self.0;
        let mut spans = Vec::new();
        let Some(start) = s.find("://").map(|i| i + 3) else {
            return spans;
        };
        let auth_end = s[start..].find(['/', '?', '#']).map_or(s.len(), |i| start + i);
        if let Some(at) = s[start..auth_end].rfind('@').map(|i| start + i)
            && let Some(colon) = s[start..at].find(':').map(|i| start + i)
        {
            spans.push((colon + 1, at));
        }
        if let Some(q) = s[auth_end..].find('?').map(|i| auth_end + i + 1) {
            let q_end = s[q..].find('#').map_or(s.len(), |i| q + i);
            let mut pos = q;
            for pair in s[q..q_end].split('&') {
                if let Some(eq) = pair.find('=') {
                    // The drivers decode the key, so `p%61ssword` is `password`.
                    let key = decode(&pair[..eq]).to_ascii_lowercase();
                    if ["pass", "secret", "token"].iter().any(|w| key.contains(w)) {
                        spans.push((pos + eq + 1, pos + pair.len()));
                    }
                }
                pos += pair.len() + 1;
            }
        }
        spans
    }

    /// Whether the URL holds a secret anywhere (userinfo or query).
    pub fn has_password(&self) -> bool {
        self.secret_spans().iter().any(|(a, b)| b > a)
    }
}

impl fmt::Display for SecretUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut last = 0;
        for (a, b) in self.secret_spans() {
            f.write_str(&self.0[last..a])?;
            f.write_str("***")?;
            last = b;
        }
        f.write_str(&self.0[last..])
    }
}

impl fmt::Debug for SecretUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretUrl({self})")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreUrl {
    Memory,
    /// `None`: the default directory `<graph common dir>/giraph/index`.
    Sqlite {
        dir: Option<PathBuf>,
    },
    Postgres {
        url: SecretUrl,
    },
}

impl StoreUrl {
    pub fn parse(s: &str) -> Result<StoreUrl, String> {
        if s == "memory:" {
            return Ok(StoreUrl::Memory);
        }
        if let Some(rest) = s.strip_prefix("sqlite:") {
            return match rest {
                "" => Ok(StoreUrl::Sqlite { dir: None }),
                p if std::path::Path::new(p).is_absolute() => Ok(StoreUrl::Sqlite { dir: Some(p.into()) }),
                _ => Err(format!("sqlite store path must be absolute: {s}")),
            };
        }
        if s.starts_with("postgres://") || s.starts_with("postgresql://") {
            return Ok(StoreUrl::Postgres { url: SecretUrl::new(s) });
        }
        let shown = SecretUrl::new(s);
        Err(format!(
            "unknown store URL (use memory:, sqlite:, or postgres://): {shown}"
        ))
    }
}

impl fmt::Display for StoreUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreUrl::Memory => f.write_str("memory:"),
            StoreUrl::Sqlite { dir: None } => f.write_str("sqlite:"),
            StoreUrl::Sqlite { dir: Some(d) } => write!(f, "sqlite:{}", d.display()),
            StoreUrl::Postgres { url } => url.fmt(f),
        }
    }
}

/// Picks the store URL: the command option, else the environment variable,
/// else the git config key, else `default` (D6). A URL from the git config
/// key must hold no password, because `.git/config` is a plain text file.
pub fn select(
    flag: Option<&str>,
    env: Option<&str>,
    git_config: Option<(&str, &str)>,
    default: &str,
) -> Result<StoreUrl, String> {
    if let Some(s) = flag.or(env) {
        return StoreUrl::parse(s);
    }
    if let Some((key, s)) = git_config {
        if SecretUrl::new(s).has_password() {
            return Err(format!(
                "{key} holds a password; remove it and use PGPASSWORD or ~/.pgpass"
            ));
        }
        return StoreUrl::parse(s);
    }
    StoreUrl::parse(default)
}

#[derive(Clone, Debug)]
pub struct ConnectOptions {
    /// Reader connections; SQLite adds one writer pool of size 1 (N7).
    pub max_connections: u32,
    pub acquire_timeout: Duration,
    /// SQLite: the busy timeout.
    pub statement_timeout: Duration,
    pub namespace: String,
}

impl Default for ConnectOptions {
    fn default() -> ConnectOptions {
        ConnectOptions {
            max_connections: 4,
            acquire_timeout: Duration::from_secs(5),
            statement_timeout: Duration::from_secs(5),
            namespace: "local".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_path_must_be_absolute() {
        assert!(StoreUrl::parse("sqlite:relative/dir").is_err());
        let abs = std::env::temp_dir();
        assert!(StoreUrl::parse(&format!("sqlite:{}", abs.display())).is_ok());
    }

    #[test]
    fn encoded_secret_keys_are_secret() {
        let u = SecretUrl::new("postgres://u@h/db?p%61ssword=hunter2&ssl%6Dode=require");
        assert!(u.has_password());
        assert!(!u.to_string().contains("hunter2"), "{u}");
        assert!(u.to_string().contains("ssl%6Dode=require"), "{u}");
        assert_eq!(decode("p%61ss+w%"), "pass w%");
    }

    #[test]
    fn password_never_prints() {
        let u = SecretUrl::new("postgres://u:secret@h:5432/db?sslmode=require");
        assert!(u.has_password());
        assert_eq!(u.to_string(), "postgres://u:***@h:5432/db?sslmode=require");
        assert!(!format!("{u:?}").contains("secret"));
        let plain = SecretUrl::new("postgres://u@h/db");
        assert!(!plain.has_password());
        assert_eq!(plain.to_string(), "postgres://u@h/db");
        let err = StoreUrl::parse("mysql://u:secret@h/db").unwrap_err();
        assert!(!err.contains("secret"), "{err}");
        // Codex finding 1: libpq also takes the password from the query.
        let q = SecretUrl::new("postgres://u@h/db?sslmode=require&password=secret&SSLPASSWORD=s2#x");
        assert!(q.has_password());
        assert_eq!(
            q.to_string(),
            "postgres://u@h/db?sslmode=require&password=***&SSLPASSWORD=***#x"
        );
        let both = SecretUrl::new("postgres://u:secret@h/db?password=secret");
        assert!(!both.to_string().contains("secret"), "{both}");
        assert!(!SecretUrl::new("postgres://u@h/db?sslmode=require").has_password());
        let q = select(
            None,
            None,
            Some(("giraph.indexUrl", "postgres://u@h/db?password=secret")),
            "sqlite:",
        );
        assert!(q.is_err_and(|e| !e.contains("secret")));
    }

    #[test]
    fn parse_each_scheme() {
        assert_eq!(StoreUrl::parse("memory:"), Ok(StoreUrl::Memory));
        assert_eq!(StoreUrl::parse("sqlite:"), Ok(StoreUrl::Sqlite { dir: None }));
        // An absolute path of this platform (design D8).
        let abs = if cfg!(windows) { r"C:\x\y" } else { "/x/y" };
        assert_eq!(
            StoreUrl::parse(&format!("sqlite:{abs}")),
            Ok(StoreUrl::Sqlite { dir: Some(abs.into()) })
        );
        assert!(StoreUrl::parse("sqlite:rel").is_err());
        assert!(matches!(
            StoreUrl::parse("postgresql://h/db"),
            Ok(StoreUrl::Postgres { .. })
        ));
    }

    #[test]
    fn select_order_and_git_config_password() {
        let git = Some(("giraph.indexUrl", "memory:"));
        assert_eq!(
            select(Some("sqlite:"), Some("memory:"), git, "sqlite:"),
            Ok(StoreUrl::Sqlite { dir: None })
        );
        assert_eq!(
            select(None, Some("sqlite:"), git, "memory:"),
            Ok(StoreUrl::Sqlite { dir: None })
        );
        assert_eq!(select(None, None, git, "sqlite:"), Ok(StoreUrl::Memory));
        assert_eq!(select(None, None, None, "sqlite:"), Ok(StoreUrl::Sqlite { dir: None }));
        let err = select(
            None,
            None,
            Some(("giraph.indexUrl", "postgres://u:secret@h/db")),
            "sqlite:",
        )
        .unwrap_err();
        assert!(err.contains("giraph.indexUrl") && !err.contains("secret"), "{err}");
        assert!(matches!(
            select(None, Some("postgres://u:secret@h/db"), None, "sqlite:"),
            Ok(StoreUrl::Postgres { .. })
        ));
    }
}
