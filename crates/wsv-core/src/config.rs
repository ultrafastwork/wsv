//! Paths and settings, from environment variables, an optional `.env` file
//! and platform defaults.
//!
//! Every path the core touches comes from here, so tests and the sandbox can
//! point wsv somewhere else entirely:
//!
//! | Variable | Default (Windows) |
//! |---|---|
//! | `NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, `REDIS_PATH`, `VALKEY_PATH`, `MAILPIT_PATH` | `C:/tools/<stack>` |
//! | `NGINX_CONFIG_PATH`, `PHP_CONFIG_PATH`, `MYSQL_CONFIG_PATH` | `C:/ProgramData/{nginx,php,MySQL}` |
//!
//! The variable names and folder names come from each service's definition
//! (`service::def`).
//! | `DOCUMENT_ROOT` | `C:/www` |
//! | `PHP_WORKERS` | 4 (1–32) |
//! | `WSV_DATA_DIR` | `%LOCALAPPDATA%/wsv` (logs) |
//! | `WSV_ENV_FILE` | `<data dir>/.env` |
//!
//! Variables already set in the environment win over the `.env` file.
//! The `.env` file is read, never applied to the process environment.

use crate::platform;
use crate::service::ServiceKind;
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

/// Loopback only: local dev services must not be reachable from the network.
pub const LISTEN_ADDRESS: Ipv4Addr = Ipv4Addr::LOCALHOST;
pub const NGINX_PORT: u16 = 80;
/// HTTPS sites (Nginx listens here once one exists).
pub const NGINX_TLS_PORT: u16 = 443;
pub const MYSQL_DEFAULT_PORT: u16 = 3306;
pub const PHP_BASE_PORT: u16 = 9000;
pub const PHP_DEFAULT_WORKERS: u16 = 4;
pub const PHP_MAX_WORKERS: u16 = 32;

#[derive(Debug, Clone)]
pub struct StackPaths {
    /// Folder holding all versions, e.g. `C:/tools/php`.
    pub base: PathBuf,
    /// The active version, e.g. `C:/tools/php/php-default`.
    pub install: PathBuf,
    /// Shared configuration, e.g. `C:/ProgramData/php` (Nginx, PHP and
    /// MySQL; Redis, Valkey and Mailpit keep theirs in the install folder).
    pub config_dir: PathBuf,
}

/// Where a setting's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// The platform default.
    Default,
    /// wsv's `.env` file (wsv can change it there).
    EnvFile,
    /// The process environment, which wins over `.env`.
    Environment,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// In [`ServiceKind`] order; see [`Config::stack`].
    stacks: Vec<StackPaths>,
    pub document_root: PathBuf,
    /// Where [`Config::document_root`] came from.
    pub document_root_origin: Origin,
    pub php_workers: u16,
    /// Where wsv keeps its own files (logs).
    pub data_dir: PathBuf,
    /// The `.env` file read (it may not exist).
    pub env_path: PathBuf,
    /// Values from the `.env` file (process environment wins).
    env_file: HashMap<String, String>,
}

/// The variable holding the document root.
pub const DOCUMENT_ROOT_VAR: &str = "DOCUMENT_ROOT";

impl Config {
    /// Read the configuration from the process environment and `.env`.
    pub fn load() -> Self {
        let env_path = std::env::var_os("WSV_ENV_FILE")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("WSV_DATA_DIR")
                    .map(PathBuf::from)
                    .or_else(platform::default_data_dir)
                    .map(|d| d.join(".env"))
            });
        let env_file = env_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| parse_env_file(&s))
            .unwrap_or_default();
        let mut cfg = Self::from_lookup(env_file, |key| std::env::var(key).ok());
        if let Some(p) = env_path {
            cfg.env_path = p;
        }
        cfg
    }

    /// Build the configuration from explicit values (used by tests).
    pub fn from_lookup(
        env_file: HashMap<String, String>,
        process_env: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let get = |key: &str| -> Option<String> {
            process_env(key)
                .or_else(|| env_file.get(key).cloned())
                .filter(|v| !v.trim().is_empty())
        };
        let defaults = platform::default_paths();
        let stack = |kind: ServiceKind| {
            let def = kind.def();
            let base = PathBuf::from(
                get(def.path_var).unwrap_or_else(|| format!("{}/{}", defaults.tools, def.folder)),
            );
            StackPaths {
                install: join_like(&base, &format!("{}-default", kind.id())),
                base,
                config_dir: PathBuf::from(
                    get(def.config_var)
                        .unwrap_or_else(|| format!("{}/{}", defaults.config, def.config_folder)),
                ),
            }
        };
        let data_dir = get("WSV_DATA_DIR")
            .map(PathBuf::from)
            .or_else(platform::default_data_dir)
            .unwrap_or_else(|| std::env::temp_dir().join("wsv"));
        let set = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
        let document_root_origin = if set(process_env(DOCUMENT_ROOT_VAR)).is_some() {
            Origin::Environment
        } else if set(env_file.get(DOCUMENT_ROOT_VAR).cloned()).is_some() {
            Origin::EnvFile
        } else {
            Origin::Default
        };
        let env_path = process_env("WSV_ENV_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join(".env"));
        Self {
            stacks: ServiceKind::ALL.iter().map(|&k| stack(k)).collect(),
            document_root: PathBuf::from(
                get(DOCUMENT_ROOT_VAR).unwrap_or_else(|| defaults.document_root.clone()),
            ),
            document_root_origin,
            php_workers: parse_worker_count(get("PHP_WORKERS").as_deref()),
            data_dir,
            env_path,
            env_file,
        }
    }

    /// The platform's default document root.
    pub fn default_document_root() -> PathBuf {
        PathBuf::from(platform::default_paths().document_root)
    }

    pub fn stack(&self, kind: ServiceKind) -> &StackPaths {
        // Built from ServiceKind::ALL, which is in enum order.
        &self.stacks[kind as usize]
    }

    pub fn nginx(&self) -> &StackPaths {
        self.stack(ServiceKind::Nginx)
    }

    pub fn php(&self) -> &StackPaths {
        self.stack(ServiceKind::Php)
    }

    pub fn mysql(&self) -> &StackPaths {
        self.stack(ServiceKind::Mysql)
    }

    /// A variable from the process environment, else from `.env`.
    pub fn var(&self, key: &str) -> Option<String> {
        std::env::var(key)
            .ok()
            .or_else(|| self.env_file.get(key).cloned())
    }

    /// A site's folder, joined with the separator the document root already
    /// uses ("C:/www/blog", not "C:/www\blog").
    pub fn site_dir(&self, name: &str) -> PathBuf {
        join_like(&self.document_root, name)
    }

    /// TCP ports PHP listens on: one per php-cgi worker (9000, 9001, ...),
    /// or php-fpm's single port, whose master shares it among its workers.
    pub fn php_ports(&self) -> Vec<u16> {
        if platform::PHP_FPM {
            return vec![PHP_BASE_PORT];
        }
        (0..self.php_workers).map(|i| PHP_BASE_PORT + i).collect()
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
}

/// Number of php-cgi workers: php-cgi on Windows serves one request at a time,
/// so several are needed for concurrent requests. Invalid values fall back to 4.
pub fn parse_worker_count(value: Option<&str>) -> u16 {
    value
        .and_then(|v| v.trim().parse::<u16>().ok())
        .filter(|n| (1..=PHP_MAX_WORKERS).contains(n))
        .unwrap_or(PHP_DEFAULT_WORKERS)
}

/// Parse `KEY=value` lines. Supports comments, `export KEY=...`, and single or
/// double quotes (double quotes understand `\n`, `\"` and `\\`).
pub fn parse_env_file(content: &str) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        vars.insert(key.to_owned(), parse_env_value(value.trim()));
    }
    vars
}

/// `content` with `key` set to `value` (`None`: removed). The first line
/// setting it is replaced in place and any later ones dropped; everything
/// else (comments, other keys, line endings) stays as it was.
pub fn set_env_line(content: &str, key: &str, value: Option<&str>) -> String {
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let sets_key = |line: &str| {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        !line.starts_with('#') && line.split_once('=').is_some_and(|(k, _)| k.trim() == key)
    };
    let new_line = value.map(|v| format!("{key}={}", quote_env_value(v)));
    let mut lines: Vec<String> = Vec::new();
    let mut placed = false;
    for line in content.lines() {
        if sets_key(line) {
            if !placed {
                placed = true;
                lines.extend(new_line.clone());
            }
            continue;
        }
        lines.push(line.to_owned());
    }
    if !placed {
        lines.extend(new_line);
    }
    let mut out = lines.join(newline);
    if !out.is_empty() {
        out.push_str(newline);
    }
    out
}

/// A value as `.env` text that [`parse_env_file`] reads back unchanged.
fn quote_env_value(v: &str) -> String {
    if !v.is_empty() && !v.contains([' ', '\t', '#', '"', '\'', '\\']) {
        return v.to_owned();
    }
    let mut out = String::from("\"");
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Set `key` in the `.env` file at `path` (`None`: remove it), creating
/// the file if needed. Written through a temporary file, so a reader never
/// sees half of it.
pub fn write_env_var(path: &Path, key: &str, value: Option<&str>) -> std::io::Result<()> {
    let content = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let next = set_env_line(&content, key, value);
    if next == content {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, next)?;
    crate::fsutil::rename(&tmp, path)
}

fn parse_env_value(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix('"')
        && let Some(end) = find_closing_quote(rest)
    {
        let mut out = String::new();
        let mut chars = rest[..end].chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    if let Some(rest) = raw.strip_prefix('\'')
        && let Some(end) = rest.find('\'')
    {
        return rest[..end].to_owned();
    }
    // Unquoted: an inline comment starts at " #"
    match raw.find(" #") {
        Some(i) => raw[..i].trim_end().to_owned(),
        None => raw.to_owned(),
    }
}

fn find_closing_quote(s: &str) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some(i),
            _ => escaped = false,
        }
    }
    None
}

/// Join with the separator `base` already uses, so "C:/tools/php" gives
/// "C:/tools/php/php-default" rather than a mixed-slash path.
fn join_like(base: &Path, child: &str) -> PathBuf {
    let s = base.to_string_lossy();
    let sep = if s.contains('/') && !s.contains('\\') {
        '/'
    } else {
        std::path::MAIN_SEPARATOR
    };
    PathBuf::from(format!("{}{sep}{child}", s.trim_end_matches(['/', '\\'])))
}

/// A path as text with forward slashes, the form Nginx config files use.
pub fn slash_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_count() {
        assert_eq!(parse_worker_count(None), 4);
        assert_eq!(parse_worker_count(Some("8")), 8);
        assert_eq!(parse_worker_count(Some(" 32 ")), 32);
        assert_eq!(parse_worker_count(Some("0")), 4);
        assert_eq!(parse_worker_count(Some("33")), 4);
        assert_eq!(parse_worker_count(Some("abc")), 4);
        assert_eq!(parse_worker_count(Some("-1")), 4);
    }

    #[test]
    fn env_file() {
        let vars = parse_env_file(
            "# comment\nA=1\nexport B = two \nC=\"x \\\"q\\\" \\n y\"\nD='a # b'\nE=v # note\nbad line\n1X=ok\nF=\n",
        );
        assert_eq!(vars["A"], "1");
        assert_eq!(vars["B"], "two");
        assert_eq!(vars["C"], "x \"q\" \n y");
        assert_eq!(vars["D"], "a # b");
        assert_eq!(vars["E"], "v");
        assert_eq!(vars["1X"], "ok");
        assert_eq!(vars["F"], "");
        assert_eq!(vars.len(), 7);
    }

    #[test]
    fn env_line_set_replace_remove() {
        let file =
            "# wsv\r\nA=1\r\nDOCUMENT_ROOT=C:/old\r\nexport DOCUMENT_ROOT = C:/dup\r\nB=2\r\n";
        let set = set_env_line(file, "DOCUMENT_ROOT", Some("D:/sites"));
        assert_eq!(set, "# wsv\r\nA=1\r\nDOCUMENT_ROOT=D:/sites\r\nB=2\r\n");
        let removed = set_env_line(&set, "DOCUMENT_ROOT", None);
        assert_eq!(removed, "# wsv\r\nA=1\r\nB=2\r\n");
        assert_eq!(set_env_line("", "K", Some("v")), "K=v\n");
        assert_eq!(set_env_line("A=1", "K", Some("v")), "A=1\nK=v\n");
        assert_eq!(set_env_line("", "K", None), "");
        // A commented-out line stays.
        assert_eq!(
            set_env_line("#DOCUMENT_ROOT=x\n", "DOCUMENT_ROOT", Some("y")),
            "#DOCUMENT_ROOT=x\nDOCUMENT_ROOT=y\n"
        );
        // Values read back as written.
        for v in ["D:/My Sites", "C:\\www", "a#b", "q\"uote", "it's", "plain"] {
            let text = set_env_line("", "K", Some(v));
            assert_eq!(parse_env_file(&text)["K"], v, "{text}");
        }
    }

    #[test]
    fn document_root_origin() {
        let file = |v: &str| HashMap::from([(DOCUMENT_ROOT_VAR.to_owned(), v.to_owned())]);
        let none = |_: &str| None;
        assert_eq!(
            Config::from_lookup(HashMap::new(), none).document_root_origin,
            Origin::Default
        );
        let cfg = Config::from_lookup(file("D:/sites"), none);
        assert_eq!(cfg.document_root_origin, Origin::EnvFile);
        assert_eq!(cfg.document_root, PathBuf::from("D:/sites"));
        assert_eq!(
            Config::from_lookup(file(" "), none).document_root_origin,
            Origin::Default
        );
        let cfg = Config::from_lookup(file("D:/sites"), |k| {
            (k == DOCUMENT_ROOT_VAR).then(|| "E:/env".to_owned())
        });
        assert_eq!(cfg.document_root_origin, Origin::Environment);
        assert_eq!(cfg.document_root, PathBuf::from("E:/env"));
    }

    #[test]
    fn process_env_wins_and_paths_derive() {
        let mut file = HashMap::new();
        file.insert("PHP_PATH".to_owned(), "D:/file/php".to_owned());
        file.insert("NGINX_PATH".to_owned(), "D:/file/nginx".to_owned());
        file.insert("PHP_WORKERS".to_owned(), "6".to_owned());
        let cfg = Config::from_lookup(file, |k| (k == "PHP_PATH").then(|| "D:/env/php".to_owned()));
        assert_eq!(cfg.php().base, PathBuf::from("D:/env/php"));
        assert_eq!(
            cfg.php().install,
            PathBuf::from("D:/env/php").join("php-default")
        );
        assert_eq!(cfg.nginx().base, PathBuf::from("D:/file/nginx"));
        for kind in ServiceKind::ALL {
            assert!(
                cfg.stack(kind)
                    .install
                    .ends_with(format!("{}-default", kind.id()))
            );
        }
        #[cfg(windows)]
        {
            assert_eq!(
                cfg.stack(ServiceKind::Redis).install,
                PathBuf::from("C:/tools/redis/redis-default")
            );
            assert_eq!(
                cfg.mysql().config_dir,
                PathBuf::from("C:/ProgramData/MySQL")
            );
        }
        assert_eq!(cfg.php_workers, 6);
        if platform::PHP_FPM {
            assert_eq!(cfg.php_ports(), [9000]);
        } else {
            assert_eq!(cfg.php_ports(), [9000, 9001, 9002, 9003, 9004, 9005]);
        }
    }

    #[test]
    fn site_dir_keeps_the_separator() {
        let root = |r: &str| {
            let r = r.to_owned();
            Config::from_lookup(HashMap::new(), move |k| {
                (k == "DOCUMENT_ROOT").then(|| r.clone())
            })
        };
        assert_eq!(
            root("C:/www").site_dir("blog"),
            PathBuf::from("C:/www/blog")
        );
        assert_eq!(root("D:/sites/").site_dir("a"), PathBuf::from("D:/sites/a"));
        #[cfg(windows)]
        assert_eq!(
            root(r"C:\www").site_dir("blog"),
            PathBuf::from(r"C:\www\blog")
        );
    }
}
