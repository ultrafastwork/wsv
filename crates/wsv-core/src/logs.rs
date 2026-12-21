//! Service log files, and reading the end of one.
//!
//! - Nginx: `logs/error.log` and `logs/access.log` in the active install.
//! - PHP: the watchdog's log in wsv's data folder (php-cgi itself logs to
//!   the web server through FastCGI); with php-fpm (Linux/macOS), its log
//!   and PHP's error log in `logs/` of the active install.
//! - MySQL: `log-error` from `my.ini`, else the `*.err` files in the data
//!   folder (MySQL's default name is `<host name>.err`).
//! - Others (Redis, Valkey, Mailpit): the files their definition names, e.g.
//!   `logs/redis.log` in the active install.

use crate::config::Config;
use crate::service::{Mysql, Php, PhpFpm, ServiceKind, mysqld_option};
use serde::Serialize;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogFile {
    pub service: ServiceKind,
    /// Short name to show, e.g. "error.log".
    pub name: String,
    pub path: PathBuf,
}

/// The log files of `kind`, existing or not (a service that never ran has
/// none yet), most useful first.
pub fn log_files(cfg: &Config, kind: ServiceKind) -> Vec<LogFile> {
    let file = |path: PathBuf| LogFile {
        service: kind,
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path,
    };
    match kind {
        ServiceKind::Php if crate::platform::PHP_FPM => {
            let fpm = PhpFpm::new(cfg);
            let errors = cfg.php().install.join("logs").join("php-error.log");
            vec![file(fpm.log_file()), file(errors)]
        }
        ServiceKind::Php => vec![file(Php::new(cfg).log_file())],
        ServiceKind::Mysql => mysql_logs(cfg).into_iter().map(file).collect(),
        // Fixed files in the install folder, from the definition.
        _ => {
            let install = &cfg.stack(kind).install;
            kind.def()
                .logs
                .iter()
                .map(|rel| file(rel.split('/').fold(install.clone(), |p, part| p.join(part))))
                .collect()
        }
    }
}

fn mysql_logs(cfg: &Config) -> Vec<PathBuf> {
    let mysql = Mysql::new(cfg);
    let ini = std::fs::read_to_string(mysql.my_ini()).unwrap_or_default();
    let datadir = mysqld_option(&ini, "datadir")
        .map(PathBuf::from)
        .unwrap_or_else(|| cfg.mysql().install.join("data"));
    let configured = mysqld_option(&ini, "log-error")
        .or_else(|| mysqld_option(&ini, "log_error"))
        .filter(|v| !v.is_empty());
    if let Some(log) = configured {
        let log = PathBuf::from(log);
        // A relative name is relative to the data folder, as in MySQL.
        return vec![if log.is_absolute() {
            log
        } else {
            datadir.join(log)
        }];
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(&datadir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("err")))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

/// The end of a log file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tail {
    /// The last lines, oldest first, without a trailing newline.
    pub text: String,
    /// The file's size and modification time: unchanged values mean
    /// unchanged content, so a reader can skip work.
    pub len: u64,
    #[serde(skip)]
    pub modified: Option<SystemTime>,
    /// Earlier content was left out.
    pub truncated: bool,
}

/// The last `max_lines` lines of `path`, reading at most `max_bytes` from
/// its end (a log can be gigabytes). Invalid UTF-8 is replaced, not an error.
pub fn tail(path: &Path, max_bytes: u64, max_lines: usize) -> io::Result<Tail> {
    let mut f = File::open(path)?;
    let meta = f.metadata()?;
    let len = meta.len();
    let start = len.saturating_sub(max_bytes);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(usize::try_from(len - start).unwrap_or(0));
    f.take(max_bytes).read_to_end(&mut buf)?;
    let (text, truncated) = last_lines(&buf, start > 0, max_lines);
    Ok(Tail {
        text,
        len,
        modified: meta.modified().ok(),
        truncated,
    })
}

/// The last `max_lines` lines of `bytes`. When `mid_file`, the bytes start
/// somewhere in the file, so their first (partial) line is dropped.
pub fn last_lines(bytes: &[u8], mid_file: bool, max_lines: usize) -> (String, bool) {
    let mut bytes = bytes;
    let mut truncated = false;
    if mid_file {
        truncated = true;
        bytes = match bytes.iter().position(|&b| b == b'\n') {
            Some(i) => &bytes[i + 1..],
            None => &[],
        };
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches(['\r', '\n']);
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(max_lines);
    if skip > 0 {
        truncated = true;
    }
    let kept: Vec<&str> = lines[skip..]
        .iter()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    (kept.join("\n"), truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;

    #[test]
    fn whole_file() {
        let (t, cut) = last_lines(b"a\r\nb\r\nc\r\n", false, 10);
        assert_eq!(t, "a\nb\nc");
        assert!(!cut);
    }

    #[test]
    fn keeps_the_last_lines() {
        let (t, cut) = last_lines(b"1\n2\n3\n4\n", false, 2);
        assert_eq!(t, "3\n4");
        assert!(cut);
    }

    #[test]
    fn drops_a_partial_first_line() {
        let (t, cut) = last_lines(b"tial line\nwhole\nlast", true, 10);
        assert_eq!(t, "whole\nlast");
        assert!(cut);
        assert_eq!(last_lines(b"no newline at all", true, 10).0, "");
    }

    #[test]
    fn replaces_invalid_utf8() {
        assert_eq!(last_lines(b"ok \xff\n", false, 5).0, "ok \u{fffd}");
    }

    #[test]
    fn empty() {
        assert_eq!(last_lines(b"", false, 5), (String::new(), false));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wsv-logs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn tails_a_large_file() {
        let dir = temp_dir("tail");
        let path = dir.join("big.log");
        let mut f = File::create(&path).unwrap();
        for i in 0..10_000 {
            writeln!(f, "line {i}").unwrap();
        }
        drop(f);
        let t = tail(&path, 4096, 3).unwrap();
        assert_eq!(t.text, "line 9997\nline 9998\nline 9999");
        assert!(t.truncated);
        assert_eq!(t.len, std::fs::metadata(&path).unwrap().len());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn config(mysql: &Path) -> Config {
        let env = HashMap::from([("MYSQL_PATH".to_owned(), mysql.display().to_string())]);
        Config::from_lookup(env, |_| None)
    }

    #[test]
    fn mysql_log_from_my_ini() {
        let base = temp_dir("mysql-ini");
        let install = base.join("mysql-default");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(
            install.join("my.ini"),
            "[mysqld]\ndatadir=D:/db/data\nlog-error=mysql-error.log\n",
        )
        .unwrap();
        let files = log_files(&config(&base), ServiceKind::Mysql);
        assert_eq!(files.len(), 1);
        assert_eq!(
            files[0].path,
            Path::new("D:/db/data").join("mysql-error.log")
        );
        assert_eq!(files[0].name, "mysql-error.log");

        // An absolute log path is used as is
        let abs = if cfg!(windows) {
            "C:/logs/m.log"
        } else {
            "/var/log/m.log"
        };
        std::fs::write(
            install.join("my.ini"),
            format!("[mysqld]\nlog_error={abs}\n"),
        )
        .unwrap();
        let files = log_files(&config(&base), ServiceKind::Mysql);
        assert_eq!(files[0].path, PathBuf::from(abs));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn mysql_err_files_without_my_ini_setting() {
        let base = temp_dir("mysql-err");
        let data = base.join("mysql-default").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("PC.err"), "x").unwrap();
        std::fs::write(data.join("ibdata1"), "x").unwrap();
        let files = log_files(&config(&base), ServiceKind::Mysql);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "PC.err");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn nginx_and_php_logs() {
        let cfg = config(Path::new("C:/x"));
        let nginx = log_files(&cfg, ServiceKind::Nginx);
        assert_eq!(
            nginx.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["error.log", "access.log"]
        );
        let php = log_files(&cfg, ServiceKind::Php);
        if crate::platform::PHP_FPM {
            let names: Vec<_> = php.iter().map(|f| f.name.as_str()).collect();
            assert_eq!(names, ["php-fpm.log", "php-error.log"]);
        } else {
            assert_eq!(php[0].name, "php-watchdog.log");
        }
    }
}
