//! Run SQL through the `mysql` command-line client, as the Node version does.
//!
//! The password goes into a temporary option file and the SQL into stdin, so
//! neither shows up in the process list or in error messages.
//!
//! Values are never spliced into SQL as quoted text. Each one becomes a
//! session variable set from a hex literal (only `0-9a-f` reach the SQL
//! text), and statements use it as a `?` parameter (`PREPARE ... EXECUTE
//! USING`). Where MySQL's grammar demands a literal (`IDENTIFIED BY '...'`,
//! database names), the statement is assembled on the server with `QUOTE()`
//! and prepared from there.

use super::Mysql;
use crate::config::Config;
use crate::error::{Context, Error, Result};
use crate::install::hex;
use crate::platform;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// Keeps backslash escapes on for the session even if the server runs with
/// NO_BACKSLASH_ESCAPES, so `QUOTE()` output parses back as written.
/// (It contains no backslash, so it works either way.)
const KEEP_BACKSLASH_ESCAPES: &str = "SET SESSION sql_mode = TRIM(BOTH ',' FROM REPLACE(CONCAT(',', @@SESSION.sql_mode, ','), ',NO_BACKSLASH_ESCAPES,', ','));";

/// A MySQL tool (`mysql`, `mysqldump`): the managed one, else from PATH.
fn tool_path(cfg: &Config, tool: &str) -> PathBuf {
    let managed = cfg
        .mysql()
        .install
        .join("bin")
        .join(platform::exe_name(tool));
    if managed.is_file() {
        managed
    } else {
        PathBuf::from(platform::exe_name(tool))
    }
}

/// Option-file value: quoted, with backslashes and quotes escaped.
pub fn quote_option_value(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `SET @name = <value>;` with the value as a hex literal.
pub fn set_var(name: &str, value: &str) -> String {
    debug_assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    format!(
        "SET @{name} = CONVERT(X'{}' USING utf8mb4);",
        hex(value.as_bytes())
    )
}

/// Prepare `statement` (an SQL expression, e.g. a string literal with `?`
/// or a `CONCAT(...)`), execute it with the given variables, deallocate it.
fn prepared(statement: &str, using: &[&str]) -> String {
    let using = if using.is_empty() {
        String::new()
    } else {
        format!(
            " USING {}",
            using
                .iter()
                .map(|v| format!("@{v}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    format!(
        "SET @wsv_sql = {statement};\nPREPARE wsv_stmt FROM @wsv_sql;\nEXECUTE wsv_stmt{using};\nDEALLOCATE PREPARE wsv_stmt;"
    )
}

/// SQL expression for a backtick-quoted identifier built from a variable.
fn ident(var: &str) -> String {
    format!("'`', REPLACE(@{var}, '`', '``'), '`'")
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Who connects: root, or a site's own user (who can reach only its
/// database, so a dump from elsewhere can't touch anything else).
#[derive(Clone, Copy)]
pub enum Login<'a> {
    Root(&'a str),
    User { name: &'a str, password: &'a str },
}

/// A temporary option file holding the login (removed when dropped).
struct OptionFile {
    _dir: TempDir,
    path: PathBuf,
}

impl OptionFile {
    fn new(cfg: &Config, login: Login<'_>) -> Result<Self> {
        let (user, password) = match login {
            Login::Root(p) => ("root", p),
            Login::User { name, password } => (name, password),
        };
        if password.contains(['\r', '\n']) || user.contains(['\r', '\n']) {
            return Err(Error::new(
                "The MySQL password must not contain line breaks.",
            ));
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("wsv-mysql-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).context(|| format!("Could not create {}", dir.display()))?;
        let dir = TempDir(dir);
        let path = dir.0.join("client.cnf");
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .context(|| "Could not write the MySQL option file".into())?;
        // The port comes from the managed my.ini, so a second MySQL (e.g. a
        // sandbox on 3307) is never confused with the one on 3306.
        // utf8mb4: on Windows the client otherwise takes the console code
        // page (e.g. cp850) as its charset, so `IDENTIFIED BY` would hash a
        // converted password while logins send this file's UTF-8 bytes.
        // 127.0.0.1: "localhost" tries ::1 first and waits ~2 s for it,
        // since MySQL listens on 127.0.0.1 only. (user@localhost still
        // matches: the server resolves 127.0.0.1 to localhost.)
        // [client] is read by mysql and mysqldump alike.
        write!(
            f,
            "[client]\nuser={}\npassword={}\nhost=127.0.0.1\nport={}\ndefault-character-set=utf8mb4\n",
            quote_option_value(user),
            quote_option_value(password),
            Mysql::new(cfg).port()
        )
        .context(|| "Could not write the MySQL option file".into())?;
        Ok(Self { _dir: dir, path })
    }

    /// A command for `tool` reading this file (its first argument).
    fn command(&self, cfg: &Config, tool: &str) -> (Command, PathBuf) {
        let exe = tool_path(cfg, tool);
        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--defaults-extra-file={}", self.path.display()));
        platform::hide_window(&mut cmd);
        (cmd, exe)
    }
}

/// A failed tool's message: its stderr, or its exit status.
fn failure(stderr: &[u8], status: std::process::ExitStatus, tool: &str) -> Error {
    let stderr = String::from_utf8_lossy(stderr).trim().to_owned();
    Error::new(if stderr.is_empty() {
        format!("{tool} exited with {status}")
    } else {
        stderr
    })
}

/// Run SQL as root. Returns stdout (`--batch` format).
pub fn run_sql(cfg: &Config, sql: &str, root_password: &str) -> Result<String> {
    run_as(cfg, Login::Root(root_password), None, sql)
}

/// Run SQL as `login`, in `database` if given. Returns stdout (`--batch`).
pub fn run_as(cfg: &Config, login: Login<'_>, database: Option<&str>, sql: &str) -> Result<String> {
    let options = OptionFile::new(cfg, login)?;
    let (mut cmd, client) = options.command(cfg, "mysql");
    cmd.arg("--batch");
    if let Some(db) = database {
        cmd.arg(format!("--database={db}"));
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(|| format!("Could not run {}", client.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let script = format!("{KEEP_BACKSLASH_ESCAPES}\n{sql}\n");
        // A broken pipe means mysql already exited; its stderr says why.
        let _ = stdin.write_all(script.as_bytes());
    }
    let out = child
        .wait_with_output()
        .context(|| format!("Could not run {}", client.display()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(failure(&out.stderr, out.status, "mysql"))
    }
}

/// Feed SQL (a dump) into `database` as `login`: `feed` writes it while
/// mysql runs it, so nothing is held in memory. mysql stops at the first
/// failing statement; its message is the error.
pub fn import<T: Send>(
    cfg: &Config,
    login: Login<'_>,
    database: &str,
    feed: impl FnOnce(&mut dyn Write) -> std::io::Result<T> + Send,
) -> Result<T> {
    let options = OptionFile::new(cfg, login)?;
    let (mut cmd, client) = options.command(cfg, "mysql");
    // --binary-mode: bytes pass as they are (no \r\n or \0 handling);
    // DELIMITER still works. 1 GB packets: dumps with long INSERTs.
    cmd.args([
        "--batch",
        "--binary-mode",
        "--max-allowed-packet=1073741824",
        &format!("--database={database}"),
    ]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(|| format!("Could not run {}", client.display()))?;
    let stdin = child.stdin.take();
    let (fed, out) = std::thread::scope(|s| {
        let writer = s.spawn(move || {
            let mut w = std::io::BufWriter::with_capacity(
                1 << 18,
                stdin.ok_or_else(|| std::io::Error::other("no stdin"))?,
            );
            let r = feed(&mut w)?;
            w.flush()?;
            Ok::<T, std::io::Error>(r)
        });
        let out = child.wait_with_output();
        let fed = writer
            .join()
            .unwrap_or_else(|_| Err(std::io::Error::other("the SQL writer panicked")));
        (fed, out)
    });
    let out = out.context(|| format!("Could not run {}", client.display()))?;
    if !out.status.success() {
        return Err(failure(&out.stderr, out.status, "mysql"));
    }
    fed.map_err(|e| Error::new(format!("Could not read the SQL: {e}")))
}

/// Write a dump of `database` (as root) to `out`: tables, data, triggers
/// and routines, in one consistent snapshot.
pub fn dump(cfg: &Config, root_password: &str, database: &str, out: &mut dyn Write) -> Result<()> {
    let options = OptionFile::new(cfg, Login::Root(root_password))?;
    let (mut cmd, tool) = options.command(cfg, "mysqldump");
    cmd.args([
        "--single-transaction",
        "--quick",
        "--no-tablespaces",
        "--routines",
        "--triggers",
        "--max-allowed-packet=1073741824",
        database,
    ]);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(|| format!("Could not run {}", tool.display()))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let (copied, errors) = std::thread::scope(|s| {
        let errors = s.spawn(move || {
            let mut buf = Vec::new();
            if let Some(e) = stderr.as_mut() {
                let _ = std::io::Read::read_to_end(e, &mut buf);
            }
            buf
        });
        let copied = match stdout.as_mut() {
            Some(o) => std::io::copy(o, out).map(drop),
            None => Ok(()),
        };
        (copied, errors.join().unwrap_or_default())
    });
    let status = child
        .wait()
        .context(|| format!("Could not run {}", tool.display()))?;
    if !status.success() {
        return Err(failure(&errors, status, "mysqldump"));
    }
    copied.map_err(|e| Error::new(format!("Could not write the dump: {e}")))
}
/// Check that MySQL accepts `root_password` for root.
pub fn test_connection(cfg: &Config, root_password: &str) -> Result<()> {
    run_sql(cfg, "SELECT 1;", root_password)
        .map(drop)
        .map_err(|e| Error::new(format!("Cannot connect to MySQL as root: {e}")))
}

/// SQL for [`site_exists`]: two counts, database then user.
pub fn exists_sql(db: &str, user: &str) -> String {
    [
        set_var("wsv_db", db),
        set_var("wsv_user", user),
        prepared(
            "'SELECT COUNT(*) FROM INFORMATION_SCHEMA.SCHEMATA WHERE SCHEMA_NAME = ?'",
            &["wsv_db"],
        ),
        prepared(
            "'SELECT COUNT(*) FROM mysql.user WHERE User = ? AND Host = ''localhost'''",
            &["wsv_user"],
        ),
    ]
    .join("\n")
}

/// Whether a database and a `'user'@'localhost'` account exist.
pub fn site_exists(
    cfg: &Config,
    db: &str,
    user: &str,
    root_password: &str,
) -> Result<(bool, bool)> {
    let out = run_sql(cfg, &exists_sql(db, user), root_password)?;
    // --batch output: a header line, then the value, per SELECT
    let counts: Vec<u64> = out.lines().filter_map(|l| l.trim().parse().ok()).collect();
    match counts.as_slice() {
        [d, u] => Ok((*d > 0, *u > 0)),
        _ => Err(Error::new(format!(
            "Unexpected answer from MySQL: {}",
            out.trim()
        ))),
    }
}

/// SQL for [`create_site_database`].
pub fn create_site_sql(db: &str, user: &str, password: &str) -> String {
    let account = "QUOTE(@wsv_user), '@''localhost'''";
    [
        set_var("wsv_db", db),
        set_var("wsv_user", user),
        set_var("wsv_pw", password),
        prepared(
            &format!(
                "CONCAT('CREATE DATABASE IF NOT EXISTS ', {}, ' CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci')",
                ident("wsv_db")
            ),
            &[],
        ),
        prepared(
            &format!("CONCAT('CREATE USER IF NOT EXISTS ', {account}, ' IDENTIFIED BY ', QUOTE(@wsv_pw))"),
            &[],
        ),
        prepared(
            &format!(
                "CONCAT('GRANT ALL PRIVILEGES ON ', {}, '.* TO ', {account})",
                ident("wsv_db")
            ),
            &[],
        ),
        "SET @wsv_pw = NULL, @wsv_sql = NULL;".to_owned(),
    ]
    .join("\n")
}

/// Create a site's database and user and grant the user access, in one
/// client call. mysql stops at the first failing statement; the caller's
/// cleanup drops whatever was created.
pub fn create_site_database(
    cfg: &Config,
    db: &str,
    user: &str,
    password: &str,
    root_password: &str,
) -> Result<()> {
    run_sql(cfg, &create_site_sql(db, user, password), root_password)
        .map(drop)
        .map_err(|e| {
            Error::new(format!(
                "Failed to set up database \"{db}\" / user \"{user}\": {e}"
            ))
        })
}

pub fn drop_database_sql(db: &str) -> String {
    [
        set_var("wsv_db", db),
        prepared(
            &format!("CONCAT('DROP DATABASE IF EXISTS ', {})", ident("wsv_db")),
            &[],
        ),
    ]
    .join("\n")
}

pub fn drop_user_sql(user: &str) -> String {
    [
        set_var("wsv_user", user),
        prepared(
            "CONCAT('DROP USER IF EXISTS ', QUOTE(@wsv_user), '@''localhost''')",
            &[],
        ),
    ]
    .join("\n")
}

pub fn drop_database(cfg: &Config, db: &str, root_password: &str) -> Result<()> {
    run_sql(cfg, &drop_database_sql(db), root_password)
        .map(drop)
        .map_err(|e| Error::new(format!("Failed to drop database \"{db}\": {e}")))
}

pub fn drop_user(cfg: &Config, user: &str, root_password: &str) -> Result<()> {
    run_sql(cfg, &drop_user_sql(user), root_password)
        .map(drop)
        .map_err(|e| Error::new(format!("Failed to drop user \"{user}\": {e}")))
}

pub fn set_root_password_sql(new_password: &str) -> String {
    [
        set_var("wsv_pw", new_password),
        prepared(
            "CONCAT('ALTER USER ''root''@''localhost'' IDENTIFIED BY ', QUOTE(@wsv_pw))",
            &[],
        ),
        "SET @wsv_pw = NULL, @wsv_sql = NULL;".to_owned(),
    ]
    .join("\n")
}

/// Change the password of `root@localhost`.
pub fn set_root_password(cfg: &Config, current: &str, new_password: &str) -> Result<()> {
    run_sql(cfg, &set_root_password_sql(new_password), current)
        .map(drop)
        .map_err(|e| Error::new(format!("Failed to change the MySQL root password: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_option_values() {
        assert_eq!(quote_option_value("pa\"ss\\w"), "\"pa\\\"ss\\\\w\"");
        assert_eq!(quote_option_value(""), "\"\"");
    }

    #[test]
    fn values_travel_as_hex() {
        assert_eq!(
            set_var("wsv_pw", "a'b\\"),
            "SET @wsv_pw = CONVERT(X'6127625c' USING utf8mb4);"
        );
        assert_eq!(set_var("x", ""), "SET @x = CONVERT(X'' USING utf8mb4);");
        // Nothing from the values appears as text in the SQL.
        let evil = "x'); DROP DATABASE mysql; --";
        for sql in [
            create_site_sql(evil, evil, evil),
            exists_sql(evil, evil),
            drop_database_sql(evil),
            drop_user_sql(evil),
            set_root_password_sql(evil),
        ] {
            assert!(!sql.contains("DROP DATABASE mysql"), "{sql}");
            assert!(!sql.contains(evil));
        }
    }

    #[test]
    fn create_site_statements() {
        let sql = create_site_sql("my_site", "my_site_user", "pw");
        assert!(sql.contains("SET @wsv_db = CONVERT(X'6d795f73697465' USING utf8mb4);"));
        assert!(sql.contains("CONCAT('CREATE DATABASE IF NOT EXISTS ', '`', REPLACE(@wsv_db, '`', '``'), '`', ' CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci')"));
        assert!(sql.contains("IDENTIFIED BY ', QUOTE(@wsv_pw))"));
        assert!(sql.ends_with("SET @wsv_pw = NULL, @wsv_sql = NULL;"));
        assert_eq!(sql.matches("EXECUTE wsv_stmt;").count(), 3);
    }
}
