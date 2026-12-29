//! Switching MySQL to a newer release line (8.4 to 9.7) is a one-way street:
//! the new version upgrades `data/` in place on its first start, and an
//! older MySQL can't read it afterwards. So wsv says so before the switch,
//! names a backup command, and goes on only once the user agreed
//! ([`Reporter::confirm_upgrade`]). The other way is refused, naming the
//! backup folder that does go back.
//!
//! [`Reporter::confirm_upgrade`]: crate::service::Reporter::confirm_upgrade

use crate::config::Config;
use crate::error::Error;
use crate::fsutil::posix;
use crate::platform;
use crate::service::{ServiceKind, VERSION_FILE, read_version_marker};
use crate::version;
use serde::Serialize;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// What to know before MySQL switches to a newer release line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpgradeWarning {
    /// The active version (`None`: unknown).
    pub from: Option<String>,
    pub to: String,
    /// What happens, one point per line.
    pub points: Vec<String>,
    /// Dumps every database into the current folder (MySQL must run; it
    /// asks for the root password).
    pub backup_command: String,
}

impl UpgradeWarning {
    pub fn title(&self) -> String {
        match &self.from {
            Some(from) => format!("MySQL {from} -> {} can't be undone in place.", self.to),
            None => format!("Switching to MySQL {} can't be undone in place.", self.to),
        }
    }

    /// The error when nobody agreed.
    pub fn refusal(&self) -> Error {
        Error::new(format!("{}\n{}", self.title(), self.points.join("\n"))).hint(format!(
            "Back up first, while MySQL runs:\n{}\nThen stop it (wsv stack stop mysql) and repeat the command with --yes.",
            self.backup_command
        ))
    }
}

/// The release line: "8.4" of "8.4.13.1".
fn line(v: &str) -> String {
    v.split('.').take(2).collect::<Vec<_>>().join(".")
}

fn major(v: &str) -> u32 {
    v.split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(0)
}

/// The warning for switching the active install to `to`, if there is one:
/// only MySQL, only with data, and only to a newer line (a patch release
/// of the same line keeps the data format).
pub fn upgrade_warning(cfg: &Config, kind: ServiceKind, to: &str) -> Option<UpgradeWarning> {
    let install = &cfg.mysql().install;
    if kind != ServiceKind::Mysql || !install.join("data").is_dir() {
        return None;
    }
    let from = read_version_marker(install);
    if let Some(from) = &from
        && (line(from) == line(to) || version::compare(to, from) != Ordering::Greater)
    {
        return None;
    }
    let mut points = vec![
        format!(
            "MySQL {to} upgrades your databases on its first start; an older MySQL can't read them after that."
        ),
        format!(
            "wsv keeps a copy of the current install and its data as {}.bak-<time>. Going back to it loses what changed since.",
            posix(install)
        ),
    ];
    if major(to) >= 9 && from.as_deref().is_none_or(|f| major(f) < 9) {
        points.push(
            "MySQL 9 has no mysql_native_password: accounts that still use it can't log in (accounts made by wsv don't)."
                .into(),
        );
        let ini = std::fs::read_to_string(install.join("my.ini")).unwrap_or_default();
        points.extend(native_password_setting(&ini).map(|setting| {
            format!("Remove \"{setting}\" from my.ini before the first start: MySQL {to} doesn't start with it.")
        }));
    }
    Some(UpgradeWarning {
        from: from.clone(),
        to: to.to_owned(),
        points,
        backup_command: backup_command(install, from.as_deref()),
    })
}

/// The my.ini line that sets the authentication plugin MySQL 9 dropped.
fn native_password_setting(ini: &str) -> Option<&str> {
    ini.lines().map(str::trim).find(|l| {
        !l.starts_with(['#', ';'])
            && l.to_ascii_lowercase()
                .replace('-', "_")
                .contains("mysql_native_password")
    })
}

fn backup_command(install: &Path, from: Option<&str>) -> String {
    let quote = |s: String| {
        if s.contains(char::is_whitespace) {
            format!("\"{s}\"")
        } else {
            s
        }
    };
    let exe = quote(posix(
        &install.join("bin").join(platform::exe_name("mysqldump")),
    ));
    // PowerShell runs a quoted path only with the call operator.
    let call = if cfg!(windows) && exe.starts_with('"') {
        "& "
    } else {
        ""
    };
    format!(
        "{call}{exe} {} -u root -p --all-databases --single-transaction --routines --events --triggers --result-file=mysql-{}.sql",
        quote(format!(
            "--defaults-file={}",
            posix(&install.join("my.ini"))
        )),
        from.unwrap_or("backup"),
    )
}

/// The error for a downgrade, which would leave MySQL unable to start.
pub(super) fn downgrade_refused(install: &Path, from: &str, to: &str) -> Error {
    let err = Error::new(format!(
        "MySQL can't be downgraded in place ({from} -> {to}): its data/ may already be upgraded for {from}."
    ));
    err.hint(match backup_of(install, to) {
        Some(backup) => format!(
            "The switch away from {to} kept that install with its data. To go back to it (what changed since then stays in {0}-{from}-data only):\nwsv stack stop mysql\n{1}\n{2}",
            posix(install),
            rename(install, &PathBuf::from(format!("{}-{from}-data", install.display()))),
            rename(&backup, install),
        ),
        None => format!(
            "No {0}.bak-* folder holds MySQL {to}. To move the data anyway, dump the databases with mysqldump, set up {to} with an empty data/ and import the dump.",
            posix(install)
        ),
    })
}

fn rename(from: &Path, to: &Path) -> String {
    let verb = if cfg!(windows) { "Move-Item" } else { "mv" };
    format!("{verb} \"{}\" \"{}\"", posix(from), posix(to))
}

/// The newest `<install>.bak-*` folder that holds `version` and its data.
fn backup_of(install: &Path, version: &str) -> Option<PathBuf> {
    let prefix = format!("{}.bak-", install.file_name()?.to_str()?);
    let mut found: Vec<PathBuf> = std::fs::read_dir(install.parent()?)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
        .filter(|p| {
            p.join("data").is_dir()
                && std::fs::read_to_string(p.join(VERSION_FILE)).is_ok_and(|v| v.trim() == version)
        })
        .collect();
    // The names end in a UTC stamp, so they sort by time.
    found.sort();
    found.pop()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsutil;
    use std::collections::HashMap;
    use std::fs;

    /// A fake MySQL base folder with an active `version`, and its config.
    fn mysql(name: &str, version: &str) -> (PathBuf, Config) {
        let base = std::env::temp_dir().join(format!("wsv-test-{name}-{}", std::process::id()));
        let _ = fsutil::remove_all(&base);
        let install = base.join("mysql-default");
        fs::create_dir_all(install.join("data")).unwrap();
        fs::write(install.join(VERSION_FILE), version).unwrap();
        let path = base.to_string_lossy().into_owned();
        let cfg = Config::from_lookup(HashMap::new(), move |k| {
            (k == "MYSQL_PATH").then(|| path.clone())
        });
        (base, cfg)
    }

    #[test]
    fn warns_before_a_newer_line_only() {
        let (base, cfg) = mysql("mysql-warn", "8.4.13.1");
        let warn = |to| upgrade_warning(&cfg, ServiceKind::Mysql, to);
        assert_eq!(warn("8.4.14"), None);
        assert_eq!(warn("8.4.13.1"), None);
        // Refused elsewhere, not warned about.
        assert_eq!(warn("8.0.40"), None);
        assert_eq!(upgrade_warning(&cfg, ServiceKind::Php, "9.7.4.1"), None);

        let w = warn("9.7.4.1").unwrap();
        assert_eq!(w.from.as_deref(), Some("8.4.13.1"));
        assert!(w.backup_command.contains("--all-databases"));
        assert!(w.backup_command.ends_with("mysql-8.4.13.1.sql"));
        assert!(w.refusal().hint.unwrap().contains(&w.backup_command));
        assert!(!w.points.iter().any(|p| p.contains("Remove")));

        // An option MySQL 9 refuses to start with.
        let ini = base.join("mysql-default/my.ini");
        fs::write(&ini, "[mysqld]\n#mysql_native_password=ON\n").unwrap();
        assert_eq!(warn("9.7.4.1").unwrap().points.len(), 3);
        fs::write(&ini, "[mysqld]\nmysql-native-password=ON\n").unwrap();
        assert!(warn("9.7.4.1").unwrap().points[3].contains("mysql-native-password=ON"));

        // Nothing to lose without data.
        fs::remove_dir(base.join("mysql-default/data")).unwrap();
        assert_eq!(warn("9.7.4.1"), None);
        fsutil::remove_all(&base).unwrap();
    }

    #[test]
    fn a_downgrade_names_the_backup_that_goes_back() {
        let (base, cfg) = mysql("mysql-down", "9.7.4.1");
        let install = &cfg.mysql().install;
        let hint = || {
            downgrade_refused(install, "9.7.4.1", "8.4.13.1")
                .hint
                .unwrap()
        };
        assert!(hint().starts_with("No "));
        for (stamp, version) in [
            ("20260101T000000", "8.4.13.1"),
            ("20260201T000000", "8.4.13.1"),
            ("20260301T000000", "8.4.12"),
        ] {
            let b = base.join(format!("mysql-default.bak-{stamp}"));
            fs::create_dir_all(b.join("data")).unwrap();
            fs::write(b.join(VERSION_FILE), version).unwrap();
        }
        assert!(hint().contains("bak-20260201T000000"));
        fsutil::remove_all(&base).unwrap();
    }
}
