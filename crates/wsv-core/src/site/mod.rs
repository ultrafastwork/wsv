//! Sites: list, info, create (database, WordPress, Nginx, hosts) and delete.
//! Reference: `src/commands/site/*`, `src/utils/string-util.js`.
//!
//! Prompts belong to the front end: it gathers every answer first (root
//! password, hosts handling, installer details), then calls [`create`] or
//! [`delete`], which only report progress.

pub mod place;
pub mod record;
pub mod root;
pub mod source;
pub mod sqldump;
pub mod wordpress;
pub mod wpress;

pub use place::{
    Placement, PlacementCheck, check_placement, default_domain, placement, site_url,
    validate_domain,
};
pub use record::{FolderOrigin, SiteRecord};
pub use source::{SourceCheck, SourceKind, SourceOptions, check_source};

use crate::certs::{self, TrustReport};
use crate::config::{Config, MYSQL_DEFAULT_PORT, PHP_BASE_PORT};
use crate::error::{Context, Error, Result};
use crate::fsutil;
use crate::hosts::{self, Action, Change, HostsError};
use crate::process::{self, MYSQLD_EXE, Snapshot};
use crate::service::mysql_client::{self as sql, Login};
use crate::service::php_pool::{self, Minor};
use crate::service::{Mysql, Nginx, Reporter, ServiceKind};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// MySQL user names are limited to 32 characters; the DB user is "<name>_user".
pub const MAX_NAME_LEN: usize = 32 - "_user".len();

/// Device names Windows won't allow as folder names.
const RESERVED_NAMES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

pub const DEFAULT_ADMIN_EMAIL: &str = "admin@localhost.local";
pub const DEFAULT_ADMIN_USER: &str = "admin";
pub const ADMIN_PASSWORD_ENV: &str = "WSV_WP_ADMIN_PASSWORD";

/// Check a site name. Existing sites (info/delete) only need the safe
/// character set; new ones must also work as a host name label, a folder
/// name and a MySQL user name.
pub fn validate_name(name: &str, for_create: bool) -> Result<()> {
    let invalid = |msg: String| Err(Error::new(msg));
    if name.is_empty() {
        return invalid("Site name is required.".into());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return invalid(
            "Invalid site name. Allowed characters: letters, numbers, underscore, hyphen.".into(),
        );
    }
    if !for_create {
        return Ok(());
    }
    let alnum = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    if !alnum(name.as_bytes().first()) || !alnum(name.as_bytes().last()) {
        return invalid("Site name must start and end with a letter or number.".into());
    }
    if name.len() > MAX_NAME_LEN {
        return invalid(format!(
            "Site name must be at most {MAX_NAME_LEN} characters (MySQL user names are limited to 32)."
        ));
    }
    if RESERVED_NAMES.contains(&name.to_lowercase().as_str()) {
        return invalid(format!("\"{name}\" is a reserved name on Windows."));
    }
    Ok(())
}

/// The site name for what the user typed: in lower case (it names the
/// folder and the domain) if it is already a valid one, else made into one
/// ("My Café site" → "my-cafe-site"), so a free-form name works too (it
/// stays the default title).
pub fn slug(input: &str) -> Result<String> {
    let input = input.trim();
    if validate_name(input, true).is_ok() {
        return Ok(input.to_ascii_lowercase());
    }
    let folded: String = input
        .chars()
        .map(|c| fold_accent(c).map_or_else(|| c.to_string(), str::to_owned))
        .collect();
    let mut out = String::new();
    for c in folded.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(MAX_NAME_LEN);
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        return Err(Error::new(if input.is_empty() {
            "Site name is required."
        } else {
            "Site name needs at least one letter or number."
        }));
    }
    validate_name(&out, true)?;
    Ok(out)
}

/// A Latin letter with an accent → the plain letter(s).
fn fold_accent(c: char) -> Option<&'static str> {
    Some(match c {
        'à'..='å' | 'À'..='Å' => "a",
        'æ' | 'Æ' => "ae",
        'ç' | 'Ç' => "c",
        'è'..='ë' | 'È'..='Ë' => "e",
        'ì'..='ï' | 'Ì'..='Ï' => "i",
        'ñ' | 'Ñ' => "n",
        'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' => "o",
        'ù'..='ü' | 'Ù'..='Ü' => "u",
        'ý' | 'ÿ' | 'Ý' => "y",
        'ß' => "ss",
        _ => return None,
    })
}

/// What PHP may open for a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileAccess {
    /// Every file the user can open.
    #[default]
    All,
    /// Only the site's folder and the temp folder (PHP's `open_basedir`,
    /// set in the site's `.user.ini`).
    Site,
}

impl FileAccess {
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Site => "site",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All files",
            Self::Site => "Site folder only",
        }
    }

    /// What a site's folder says: `Site` if its `.user.ini` sets
    /// `open_basedir`.
    pub fn of(site_path: &Path) -> Self {
        let restricted = std::fs::read_to_string(site_path.join(USER_INI)).is_ok_and(|ini| {
            ini.lines()
                .any(|l| l.trim_start().starts_with("open_basedir"))
        });
        if restricted { Self::Site } else { Self::All }
    }
}

impl std::str::FromStr for FileAccess {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "all" => Ok(Self::All),
            "site" => Ok(Self::Site),
            _ => Err(Error::new(format!(
                "Invalid file access: {s} (all or site)"
            ))),
        }
    }
}

/// PHP's per-folder settings file (read by php-cgi and php-fpm alike).
const USER_INI: &str = ".user.ini";

/// The `.user.ini` that keeps PHP to `folders`. Each ends with a separator,
/// so "C:/www/blog/" doesn't also allow "C:/www/blog2".
fn user_ini(folders: &[&Path]) -> Result<String> {
    let list: Vec<String> = folders
        .iter()
        .map(|f| format!("{}/", fsutil::posix(f).trim_end_matches('/')))
        .collect();
    if list
        .iter()
        .any(|f| f.contains(['"', '\n', '\r', crate::platform::PATH_LIST_SEPARATOR]))
    {
        return Err(Error::new(
            "The site or temp folder has a character PHP's open_basedir can't hold.",
        ));
    }
    Ok(format!(
        "; Written by wsv: PHP may only open files in these folders (\"File access: site folder only\").\n\
         ; Delete this file to allow all files again (PHP rereads it within 5 minutes).\n\
         open_basedir = \"{}\"\n",
        list.join(&crate::platform::PATH_LIST_SEPARATOR.to_string())
    ))
}

/// Characters of generated WordPress admin passwords: easy to copy and type.
const ADMIN_PASSWORD_CHARS: &str =
    "abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!@#$%^*-_";

/// A strong WordPress admin password, for when none is given.
pub fn generate_admin_password() -> Result<String> {
    wordpress::random_string(20, ADMIN_PASSWORD_CHARS)
}

/// Database name and user for a site: "my-site" → ("my_site", "my_site_user").
pub fn db_names(site: &str) -> (String, String) {
    let db = site.replace('-', "_");
    let user = format!("{db}_user");
    (db, user)
}

/// Same rule as `EMAIL_PATTERN` in Node: something@something, no spaces.
pub fn validate_email(email: &str) -> Result<()> {
    let ok = email
        .split_once('@')
        .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@'))
        && !email.chars().any(char::is_whitespace);
    if ok {
        Ok(())
    } else {
        Err(Error::new(format!("Invalid admin email: {email}")))
    }
}

pub fn validate_admin_user(user: &str) -> Result<()> {
    let user = user.trim();
    if !user.is_empty()
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _.@-".contains(c))
    {
        Ok(())
    } else {
        Err(Error::new(
            "Invalid admin user. Allowed characters: letters, numbers, space, _ . @ -",
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SiteKind {
    WordPress,
    Php,
    Static,
}

impl SiteKind {
    pub fn of(path: &Path) -> Self {
        if path.join("wp-config.php").is_file() {
            Self::WordPress
        } else if path.join("index.php").is_file() {
            Self::Php
        } else {
            Self::Static
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WordPress => "WordPress",
            Self::Php => "PHP",
            Self::Static => "Static/Unknown",
        }
    }
}

// ---------------------------------------------------------------------------
// list / info

#[derive(Debug, Clone, Serialize)]
pub struct SiteSummary {
    pub name: String,
    pub kind: SiteKind,
    pub path: PathBuf,
    pub url: String,
    pub domain: String,
    /// Served over HTTPS.
    pub https: bool,
    /// Who made its folder; `None` for a site older than the records
    /// ([`older_site`]).
    pub folder: Option<FolderOrigin>,
    /// The folder exists (a recorded site's may have been removed by hand).
    pub exists: bool,
    /// The pinned PHP minor version (`None`: the active version).
    pub php: Option<Minor>,
    /// The PHP release that serves it (`None`: not installed).
    pub php_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SiteList {
    pub document_root: PathBuf,
    pub document_root_exists: bool,
    pub sites: Vec<SiteSummary>,
    /// Records that could not be read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

fn same_name(a: &str, b: &str) -> bool {
    if crate::platform::CASE_INSENSITIVE_PATHS {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// The folder of a site made before wsv kept records: `<document root>/<name>`,
/// if the Nginx config wsv wrote for that name serves it. Any other folder
/// there is the user's own, not a site: it is never listed, changed or
/// deleted.
pub(crate) fn older_site(cfg: &Config, name: &str) -> Option<PathBuf> {
    let path = cfg.site_dir(name);
    if !path.is_dir() {
        return None;
    }
    let config = std::fs::read_to_string(Nginx::new(cfg).site_config_path(name)).ok()?;
    config
        .lines()
        .filter_map(|l| l.trim().strip_prefix("root")?.strip_suffix(';'))
        .filter(|v| v.starts_with(char::is_whitespace))
        .map(|v| Path::new(v.trim().trim_matches('"')))
        .any(|root| fsutil::same_or_inside(root, &path) && fsutil::same_or_inside(&path, root))
        .then_some(path)
}

/// The sites wsv made: the recorded ones, plus those in the document root
/// from before the records ([`older_site`]).
pub fn list(cfg: &Config) -> Result<SiteList> {
    let root = &cfg.document_root;
    let (records, problems) = record::all(cfg);
    let php = php_pool::Plan::load(cfg);
    let mut sites: Vec<SiteSummary> = records
        .into_iter()
        .map(|r| SiteSummary {
            kind: SiteKind::of(&r.path),
            exists: r.path.is_dir(),
            url: site_url(&r.domain, r.https),
            https: r.https,
            php: r.php_minor(),
            php_version: php.serves(r.php_minor()),
            name: r.name,
            path: r.path,
            domain: r.domain,
            folder: Some(r.folder),
        })
        .collect();
    let document_root_exists = match std::fs::read_dir(root) {
        Ok(entries) => {
            for e in entries.flatten() {
                if !e.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(path) = older_site(cfg, &name) else {
                    continue;
                };
                let recorded = sites.iter().any(|s| {
                    same_name(&s.name, &name)
                        || (fsutil::same_or_inside(&s.path, &path)
                            && fsutil::same_or_inside(&path, &s.path))
                });
                if recorded {
                    continue;
                }
                let domain = default_domain(&name);
                sites.push(SiteSummary {
                    kind: SiteKind::of(&path),
                    url: site_url(&domain, false),
                    https: false,
                    exists: true,
                    folder: None,
                    php: None,
                    php_version: php.active.clone(),
                    domain,
                    path,
                    name,
                });
            }
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            return Err(Error::new(format!(
                "Could not read {}: {e}",
                root.display()
            )));
        }
    };
    sites.sort_by_key(|s| s.name.to_lowercase());
    Ok(SiteList {
        document_root: root.clone(),
        document_root_exists,
        sites,
        problems,
    })
}

/// An existing site: from its record, or one from before the records.
struct Located {
    name: String,
    path: PathBuf,
    domain: String,
    https: bool,
    php: Option<Minor>,
    record: Option<SiteRecord>,
}

/// A name without a site is returned too while nothing is in its folder (so
/// `delete` can clean up a leftover database); a folder wsv didn't make a
/// site in is refused.
fn locate(cfg: &Config, name: &str) -> Result<Located> {
    validate_name(name, false)?;
    let record = record::load(cfg, name)?;
    let own = cfg.site_dir(name);
    if record.is_none() && own.exists() && older_site(cfg, name).is_none() {
        return Err(Error::new(format!(
            "{} is not a site wsv made, so wsv leaves it alone.",
            fsutil::posix(&own)
        ))
        .hint("See the sites with: wsv site list"));
    }
    Ok(match record {
        Some(r) => Located {
            name: r.name.clone(),
            path: r.path.clone(),
            domain: r.domain.clone(),
            https: r.https,
            php: r.php_minor(),
            record: Some(r),
        },
        None => Located {
            name: name.to_owned(),
            path: own,
            domain: default_domain(name),
            https: false,
            php: None,
            record: None,
        },
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SiteDetails {
    pub name: String,
    pub kind: SiteKind,
    pub path: PathBuf,
    pub url: String,
    pub domain: String,
    /// Served over HTTPS, with this certificate (its key is next to it).
    pub https: bool,
    pub certificate: Option<PathBuf>,
    /// The title the installer was given (recorded sites).
    pub title: Option<String>,
    /// Who made its folder; `None` without a record.
    pub folder: Option<FolderOrigin>,
    /// The site's record file, if it has one.
    pub record: Option<PathBuf>,
    /// The folder exists.
    pub exists: bool,
    /// Creation and modification times, ISO 8601 UTC.
    pub created: Option<String>,
    pub modified: Option<String>,
    /// The same times for display in local time.
    #[serde(skip)]
    pub created_at: Option<SystemTime>,
    #[serde(skip)]
    pub modified_at: Option<SystemTime>,
    /// Expected names (they follow from the site name).
    pub db_name: String,
    pub db_user: String,
    /// The Nginx config file, if it exists, and its content.
    pub nginx_config: Option<String>,
    pub nginx_config_content: Option<String>,
    pub wordpress_version: Option<String>,
    /// What PHP may open (the site's `.user.ini`).
    pub file_access: FileAccess,
    /// Whether the hosts file maps the site's host name to 127.0.0.1.
    pub hosts_entry: Option<bool>,
    /// The pinned PHP minor version (`None`: the active version).
    pub php: Option<Minor>,
    /// The PHP release that serves it (`None`: not installed).
    pub php_version: Option<String>,
}

fn iso(t: Option<SystemTime>) -> Option<String> {
    t.map(crate::service::watchdog::iso8601)
}

pub fn info(cfg: &Config, name: &str) -> Result<SiteDetails> {
    let site = locate(cfg, name)?;
    let path = site.path;
    let meta = std::fs::metadata(&path)
        .ok()
        .filter(std::fs::Metadata::is_dir);
    if meta.is_none() && site.record.is_none() {
        return Err(Error::new(format!(
            "Site not found: {name} (expected {})",
            path.display()
        ))
        .hint("See the sites with: wsv site list"));
    }
    let name = site.name;
    let kind = SiteKind::of(&path);
    let nginx = Nginx::new(cfg);
    let config = nginx.site_config_path(&name);
    let certificate = Some(nginx.site_cert_files(&name).cert).filter(|c| site.https && c.is_file());
    let content = std::fs::read_to_string(&config).ok();
    let (db_name, db_user) = db_names(&name);
    // The record knows when the site was made, even in a folder that is older.
    let created_at = site
        .record
        .as_ref()
        .and_then(|r| fsutil::parse_utc(&r.created))
        .or_else(|| meta.as_ref().and_then(|m| m.created().ok()));
    let modified_at = meta.as_ref().and_then(|m| m.modified().ok());
    let created = iso(created_at);
    Ok(SiteDetails {
        kind,
        url: site_url(&site.domain, site.https),
        https: site.https,
        certificate,
        hosts_entry: hosts::exists(&hosts::hosts_path(cfg), &site.domain).ok(),
        domain: site.domain,
        title: site.record.as_ref().and_then(|r| r.title.clone()),
        folder: site.record.as_ref().map(|r| r.folder),
        record: site.record.as_ref().map(|_| record::file(cfg, &name)),
        exists: meta.is_some(),
        created,
        modified: iso(modified_at),
        created_at,
        modified_at,
        db_name,
        db_user,
        nginx_config: content.is_some().then_some(config),
        nginx_config_content: content,
        wordpress_version: (kind == SiteKind::WordPress)
            .then(|| wordpress::version(&path).unwrap_or_else(|| "Unknown".into())),
        file_access: FileAccess::of(&path),
        php: site.php,
        php_version: php_pool::Plan::load(cfg).serves(site.php),
        name,
        path,
    })
}

// ---------------------------------------------------------------------------
// create

/// How to handle the hosts file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostsMode {
    /// Don't touch it (`--skip-hosts`, or the user will do it by hand).
    Skip,
    /// Edit it; if that needs administrator rights, ask for elevation (UAC)
    /// only when `elevate` is true.
    Edit { elevate: bool },
}

#[derive(Debug, Clone, Serialize)]
pub struct HostsResult {
    /// added, already_present, removed, not_present, skipped, needs_admin, failed
    pub status: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepResult {
    pub ok: bool,
    pub message: String,
}

/// Everything needed to create a site; gathered by the front end.
#[derive(Debug, Clone)]
pub struct CreateOptions {
    /// A valid site name ([`slug`] of what the user typed).
    pub name: String,
    pub root_password: String,
    /// "latest" (also `None`), a branch ("7.0": its newest release) or a
    /// release ("7.0.9"). A chosen version is kept: core auto-updates off.
    pub wp_version: Option<String>,
    pub file_access: FileAccess,
    /// The site's folder: a missing or empty one. `None`: `<document root>/<name>`.
    pub path: Option<PathBuf>,
    /// The host name to serve it at. `None`: `<name>.local`.
    pub domain: Option<String>,
    /// Serve it over HTTPS with a certificate from the local CA, which is
    /// made and trusted first if needed.
    pub https: bool,
    /// `None`: leave the WordPress installer for the browser.
    pub install: Option<InstallOptions>,
    pub hosts: HostsMode,
    /// Start from an existing WordPress folder or backup instead of a fresh
    /// download (then `wp_version` and `install` must be `None`).
    pub source: Option<SourceOptions>,
    /// Pin the site to this PHP minor version (installed); `None`: the
    /// active version.
    pub php: Option<Minor>,
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub title: String,
    pub admin_user: String,
    /// Empty: generate one (returned in [`CreateReport::admin_password`]).
    pub admin_password: String,
    pub admin_email: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateReport {
    pub name: String,
    pub url: String,
    pub domain: String,
    pub https: bool,
    /// The site's certificate (HTTPS).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<PathBuf>,
    /// What happened to the local CA (HTTPS): made, trusted, or why not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca: Option<TrustReport>,
    pub path: PathBuf,
    /// Whether wsv made the folder or filled an empty one the user picked.
    pub folder: FolderOrigin,
    /// The site's record file.
    pub record: PathBuf,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
    pub db_host: String,
    pub nginx_config: String,
    pub hosts: HostsResult,
    pub nginx: StepResult,
    /// The release downloaded, e.g. "7.1.5".
    pub wordpress_version: Option<String>,
    /// Core auto-updates were turned off to keep a chosen version.
    pub auto_update_core: bool,
    pub file_access: FileAccess,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin_user: Option<String>,
    /// Only when wsv generated it: shown once, stored nowhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin_password: Option<String>,
    /// Why the installer didn't run or failed, if it didn't succeed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_note: Option<String>,
    /// What was imported, for a site started from a folder or backup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ImportReport>,
    /// The pinned PHP minor version (`None`: the active version).
    pub php: Option<Minor>,
    /// The PHP release that serves the site, e.g. "8.3.37".
    pub php_version: Option<String>,
    /// Pools started or stopped for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub php_pools: Vec<String>,
    pub next_step: String,
}

/// What starting from a folder or backup did.
#[derive(Debug, Clone, Serialize)]
pub struct ImportReport {
    pub kind: SourceKind,
    pub from: PathBuf,
    /// The dump imported (inside an archive: `<archive> → <name>`).
    pub dump: String,
    /// The address the site had (its `home`); replaced by the new one.
    pub old_url: String,
    pub table_prefix: String,
    /// wp-config.php: "updated" (the source's, with the new database
    /// settings) or "written" (new, from wp-config-sample.php).
    pub config: &'static str,
    #[serde(flatten)]
    pub stats: sqldump::Stats,
}

/// Checks that need no password: a free name, a usable folder and domain
/// ([`placement`]), MySQL running. Run it before prompting, so the user isn't
/// asked for nothing.
pub fn preflight_create(
    cfg: &Config,
    name: &str,
    path: Option<&Path>,
    domain: Option<&str>,
) -> Result<Placement> {
    let place = placement(cfg, name, path, domain)?;
    require_mysql(cfg, "")?;
    Ok(place)
}

fn require_mysql(cfg: &Config, extra: &str) -> Result<()> {
    let snap = Snapshot::capture()?;
    if snap.managed(MYSQLD_EXE, &cfg.mysql().install).is_empty() {
        return Err(
            Error::new(format!("MySQL is not running.{extra}")).hint("wsv stack start mysql")
        );
    }
    Ok(())
}

/// DB_HOST for wp-config.php: "localhost", or "127.0.0.1:<port>" when MySQL
/// listens on a port other than 3306.
fn db_host(cfg: &Config) -> String {
    match Mysql::new(cfg).port() {
        MYSQL_DEFAULT_PORT => "localhost".into(),
        port => format!("127.0.0.1:{port}"),
    }
}

/// What has been created so far, for rollback.
struct Created<'a> {
    cfg: &'a Config,
    name: &'a str,
    root_password: &'a str,
    /// The folder, and whether wsv made it (else: emptied, not removed).
    dir: Option<(PathBuf, FolderOrigin)>,
    record: bool,
    database: bool,
    nginx: bool,
}

impl Created<'_> {
    /// Undo everything; each step runs even if another fails.
    fn rollback(&self, r: &dyn Reporter) {
        r.warn("Cleaning up the partly created site.");
        let (db, user) = db_names(self.name);
        if let Some((dir, origin)) = &self.dir {
            let removed = match origin {
                FolderOrigin::Created => fsutil::remove_all(dir),
                FolderOrigin::Existing => fsutil::remove_contents(dir),
            };
            if let Err(e) = removed {
                r.warn(&format!("Could not clean up {}: {e}", dir.display()));
            }
        }
        if self.record
            && let Err(e) = record::remove(self.cfg, self.name)
        {
            r.warn(&e.message);
        }
        if self.database {
            for result in [
                sql::drop_database(self.cfg, &db, self.root_password),
                sql::drop_user(self.cfg, &user, self.root_password),
            ] {
                if let Err(e) = result {
                    r.warn(&e.message);
                }
            }
        }
        if self.nginx
            && let Err(e) = Nginx::new(self.cfg).delete_site_config(self.name)
        {
            r.warn(&e.message);
        }
    }
}

fn hosts_result(change: Change, host: &str) -> HostsResult {
    HostsResult {
        status: match change {
            Change::Added => "added",
            Change::AlreadyPresent => "already_present",
            Change::Removed => "removed",
            Change::NotPresent => "not_present",
        },
        message: change.message(host),
    }
}

/// Create a site. On failure, everything created so far is removed again.
pub fn create(cfg: &Config, opts: &CreateOptions, r: &dyn Reporter) -> Result<CreateReport> {
    let name = opts.name.as_str();
    let place = preflight_create(cfg, name, opts.path.as_deref(), opts.domain.as_deref())?;
    let requested = opts.wp_version.as_deref().unwrap_or(wordpress::LATEST);
    wordpress::validate_version(requested)?;
    // A site started from a folder or backup keeps its WordPress and users.
    let source = match &opts.source {
        Some(src) => {
            if opts.install.is_some() || requested != wordpress::LATEST {
                return Err(Error::new(
                    "A site started from a folder or backup keeps its own WordPress version and users.",
                )
                .hint("Leave out --wp-version and the installer options"));
            }
            Some((src, check_source(src)?))
        }
        None => None,
    };
    // Generate a missing admin password up front: a failure then creates nothing.
    let mut generated_password = None;
    let install = match &opts.install {
        Some(i) => {
            validate_admin_user(&i.admin_user)?;
            validate_email(&i.admin_email)?;
            let mut i = i.clone();
            if i.admin_password.is_empty() {
                i.admin_password = generate_admin_password()?;
                generated_password = Some(i.admin_password.clone());
            }
            Some(i)
        }
        None => None,
    };
    // A pinned PHP version must be installed: nothing is made otherwise.
    let php_version = match opts.php {
        Some(m) => Some(php_pool::require_installed(&php_pool::Plan::load(cfg), m)?),
        None => php_pool::Plan::load(cfg).active,
    };
    let Placement {
        path,
        domain: host,
        folder,
    } = place;
    let (db_name, db_user) = db_names(name);

    r.step("Checking the MySQL connection");
    sql::test_connection(cfg, &opts.root_password)
        .map_err(|e| e.hint("Check the password: wsv config mysql-password"))?;
    // Refuse to reuse an existing database/user: rollback would drop data
    // that isn't ours, and an existing user would keep its old password.
    let (db_exists, user_exists) =
        sql::site_exists(cfg, &db_name, &db_user, &opts.root_password)
            .map_err(|e| Error::new(format!("Failed to check for an existing database: {e}")))?;
    if db_exists || user_exists {
        let mut what = Vec::new();
        if db_exists {
            what.push(format!("Database \"{db_name}\" already exists."));
        }
        if user_exists {
            what.push(format!(
                "MySQL user \"{db_user}\"@\"localhost\" already exists."
            ));
        }
        return Err(Error::new(what.join("\n")).hint(format!(
            "Choose another site name, or remove them first: wsv site delete {name}"
        )));
    }
    // Before anything is made: a version that doesn't exist creates nothing.
    if requested != wordpress::LATEST {
        r.step("Looking up the WordPress release");
    }
    let wp_release = if source.is_some() {
        None
    } else {
        wordpress::resolve_version(requested)?
    };
    let user_ini = match opts.file_access {
        FileAccess::All => None,
        FileAccess::Site => Some(user_ini(&[&path, &std::env::temp_dir()])?),
    };
    // Before anything is made: the CA (and Windows' trust question). A CA
    // left untrusted is only a warning: the site works, with the
    // browser's warning page, until it is trusted.
    let tls = if opts.https {
        r.step("Preparing HTTPS (local certificate authority)");
        let (ca, report) = certs::trust_ca_with(cfg)?;
        if !report.ok() {
            r.warn(&format!(
                "{} Browsers will warn about the site until it is trusted: wsv config ca --trust",
                report.message
            ));
        }
        Some((ca, report))
    } else {
        None
    };

    let mut created = Created {
        cfg,
        name,
        root_password: &opts.root_password,
        dir: None,
        record: false,
        database: false,
        nginx: false,
    };
    let db_password = wordpress::random_string(32, wordpress::PASSWORD_CHARS)?;
    let db_host = db_host(cfg);
    let pinned = wp_release.is_some();
    let record_file = record::file(cfg, name);
    let url = site_url(&host, opts.https);
    let steps = (|| -> Result<(String, Option<String>, Option<ImportReport>)> {
        r.step("Creating the site folder");
        if folder == FolderOrigin::Created {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .context(|| format!("Could not create {}", parent.display()))?;
            }
            std::fs::create_dir(&path)
                .context(|| format!("Could not create {}", path.display()))?;
        } else if !fsutil::is_empty_dir(&path).unwrap_or(false) {
            return Err(Error::new(format!(
                "Folder is no longer empty: {}",
                path.display()
            )));
        }
        created.dir = Some((path.clone(), folder));

        // Recorded at once, so even an interrupted run can be deleted.
        created.record = true;
        record::save(
            cfg,
            &SiteRecord {
                schema: record::SCHEMA,
                name: name.to_owned(),
                title: install.as_ref().map(|i| i.title.clone()),
                path: path.clone(),
                domain: host.clone(),
                created: crate::service::watchdog::iso8601(SystemTime::now()),
                folder,
                https: opts.https,
                source: source.as_ref().map(|(_, c)| c.path.clone()),
                php: opts.php.map(|m| m.to_string()),
            },
        )?;

        r.step("Creating the database and user");
        created.database = true;
        sql::create_site_database(cfg, &db_name, &db_user, &db_password, &opts.root_password)?;

        let imported = match &source {
            Some((src, check)) => {
                let filled = source::fill(cfg, src, check, &path, r)?;
                let db = SiteDb {
                    name: &db_name,
                    user: &db_user,
                    password: &db_password,
                    host: &db_host,
                };
                Some(import_site(
                    cfg,
                    &path,
                    &filled,
                    &check.path,
                    &db,
                    &url,
                    opts.https,
                    r,
                )?)
            }
            None => None,
        };
        // A started-from site has its WordPress and wp-config.php already.
        if imported.is_none() {
            match &wp_release {
                Some(v) => r.step(&format!("Downloading WordPress {v}")),
                None => r.step("Downloading WordPress"),
            }
            wordpress::download(&path, wp_release.as_deref(), r)?;
            let version = wordpress::version(&path);
            r.note(&format!(
                "WordPress {}downloaded (checksum verified).",
                version
                    .as_deref()
                    .map(|v| format!("{v} "))
                    .unwrap_or_default()
            ));

            r.step("Writing wp-config.php");
            let sample_path = path.join("wp-config-sample.php");
            let sample = std::fs::read_to_string(&sample_path)
                .context(|| format!("Could not read {}", sample_path.display()))?;
            let config = wordpress::wp_config(
                &sample,
                &db_name,
                &db_user,
                &db_password,
                &db_host,
                &wordpress::salts()?,
            )
            .map_err(|e| Error::new(format!("Failed to create wp-config.php: {e}")))?;
            // A chosen version stays: no automatic core updates.
            let extra: Vec<String> = pinned
                .then(|| "define( 'WP_AUTO_UPDATE_CORE', false );".to_owned())
                .into_iter()
                .collect();
            let config = wordpress::add_to_config(&config, &extra)?;
            let config_path = path.join("wp-config.php");
            std::fs::write(&config_path, config)
                .context(|| format!("Could not write {}", config_path.display()))?;
        }
        let version = wordpress::version(&path);

        if let Some(ini) = &user_ini {
            r.step("Limiting PHP to the site folder");
            let ini_path = path.join(USER_INI);
            // A started-from site may have its own settings: keep them.
            let own = std::fs::read_to_string(&ini_path).unwrap_or_default();
            let kept: String = own
                .lines()
                .filter(|l| !l.trim_start().starts_with("open_basedir"))
                .map(|l| format!("{l}\n"))
                .collect();
            std::fs::write(&ini_path, format!("{kept}{ini}"))
                .context(|| format!("Could not write {}", ini_path.display()))?;
        }

        r.step("Writing the Nginx configuration");
        created.nginx = true;
        let nginx = Nginx::new(cfg);
        if let Some((ca, _)) = &tls {
            r.step("Issuing the site's certificate");
            certs::issue_site_cert(ca, &host, &nginx.site_cert_files(name))?;
        }
        let file = nginx
            .create_site_config(name, &path, &host, true, opts.https, opts.php)
            .map_err(|e| Error::new(format!("Failed to create the Nginx config: {e}")))?;
        Ok((file, version, imported))
    })();
    let (nginx_config, wordpress_version, imported) = match steps {
        Ok(file) => file,
        Err(e) => {
            created.rollback(r);
            return Err(e);
        }
    };

    let hosts = match opts.hosts {
        HostsMode::Skip => HostsResult {
            status: "skipped",
            message: format!(
                "Hosts file not changed. Add manually: {}",
                hosts::entry(&host)
            ),
        },
        HostsMode::Edit { elevate } => {
            r.step("Adding the hosts file entry");
            match hosts::edit(cfg, &host, Action::Add, elevate) {
                Ok(change) => hosts_result(change, &host),
                Err(HostsError::Cancelled) => {
                    // The user said no: undo, as the Node version does.
                    created.rollback(r);
                    let path = hosts::hosts_path(cfg);
                    return Err(HostsError::Cancelled.into_error(Action::Add, &host, &path)
                        .hint(format!("Nothing was kept. Retry, or skip the hosts file: wsv site create {name} --skip-hosts")));
                }
                Err(e) => {
                    let err = e.into_error(Action::Add, &host, &hosts::hosts_path(cfg));
                    let status = if err.message.starts_with("Administrator") {
                        "needs_admin"
                    } else {
                        "failed"
                    };
                    let message = format!("{} {}", err.message, err.hint.unwrap_or_default());
                    r.warn(&message);
                    HostsResult { status, message }
                }
            }
        }
    };

    // A pinned version's pool, if PHP runs (else it starts with PHP).
    let php_pools = if opts.php.is_some() {
        crate::service::start_php_pools(cfg, r).unwrap_or_else(|e| {
            r.warn(&e.message);
            Vec::new()
        })
    } else {
        Vec::new()
    };

    // Apply the Nginx config (validated, graceful reload). Never aborts.
    r.step("Reloading Nginx");
    let nginx = match Nginx::new(cfg).reload(r) {
        Ok(message) => StepResult { ok: true, message },
        Err(e) => {
            r.warn(&format!(
                "{}\nFix the problem, then run: wsv stack restart nginx",
                e.message
            ));
            StepResult {
                ok: false,
                message: e.message,
            }
        }
    };

    let endpoint = match &tls {
        Some((ca, _)) => wordpress::Endpoint::https(&host, ca.cert_der())?,
        None => wordpress::Endpoint::http(&host),
    };
    let (certificate, ca) = match tls {
        Some((_, report)) => (
            Some(Nginx::new(cfg).site_cert_files(name).cert),
            Some(report),
        ),
        None => (None, None),
    };
    let next_step = if imported.is_some() {
        format!("Log in at {url}/wp-admin with a user of the imported site")
    } else {
        format!("Finish setup at {url}/wp-admin/install.php")
    };
    let mut report = CreateReport {
        name: name.to_owned(),
        next_step,
        url,
        domain: host.clone(),
        https: opts.https,
        certificate,
        ca,
        path,
        folder,
        record: record_file,
        db_name,
        db_user,
        db_password,
        db_host,
        nginx_config,
        hosts,
        wordpress_version,
        auto_update_core: !pinned,
        file_access: opts.file_access,
        installed: false,
        admin_user: None,
        admin_password: None,
        install_note: None,
        source: imported,
        php: opts.php,
        php_version,
        php_pools,
        nginx,
    };

    let Some(install) = &install else {
        return Ok(report);
    };
    if !report.nginx.ok {
        report.install_note =
            Some("Skipped the WordPress installer because Nginx is not serving the site.".into());
        return Ok(report);
    }
    // The installer runs over HTTP, so PHP FastCGI must be up.
    if let Err(e) = ensure_php(cfg, opts.php, r) {
        report.install_note = Some(format!(
            "{} Start PHP (wsv stack start php), then finish setup in the browser.",
            e.message
        ));
        return Ok(report);
    }
    r.step("Installing WordPress");
    let admin = wordpress::Admin {
        title: &install.title,
        user: &install.admin_user,
        password: &install.admin_password,
        email: &install.admin_email,
    };
    match wordpress::install(&endpoint, &admin) {
        Ok(()) => {
            report.installed = true;
            report.admin_user = Some(install.admin_user.clone());
            report.admin_password = generated_password;
            report.next_step = format!("Log in at {}/wp-admin", report.url);
        }
        Err(e) => report.install_note = Some(e.message),
    }
    Ok(report)
}

/// A new site's database and the login wp-config.php gets.
struct SiteDb<'a> {
    name: &'a str,
    user: &'a str,
    password: &'a str,
    host: &'a str,
}

/// wp-config.php for a started-from site: the source's with the new
/// database settings (and address, if it sets one), or a new one from the
/// sample when it has none or its settings aren't plain values.
fn imported_config(
    path: &Path,
    prefix: &str,
    db: &SiteDb<'_>,
    url: &str,
    https: bool,
    r: &dyn Reporter,
) -> Result<(String, &'static str)> {
    if let Ok(text) = std::fs::read_to_string(path.join("wp-config.php")) {
        let mut config = Some(text);
        for (key, value) in [
            ("DB_NAME", db.name),
            ("DB_USER", db.user),
            ("DB_PASSWORD", db.password),
            ("DB_HOST", db.host),
        ] {
            config =
                config.and_then(|c| wordpress::set_define(&c, key, &wordpress::php_string(value)));
        }
        if let Some(mut config) = config {
            for key in ["WP_HOME", "WP_SITEURL"] {
                if let Some(c) = wordpress::set_define(&config, key, &wordpress::php_string(url)) {
                    config = c;
                }
            }
            if !https && let Some(c) = wordpress::set_define(&config, "FORCE_SSL_ADMIN", "false") {
                config = c;
            }
            return Ok((config, "updated"));
        }
        r.warn("The source's wp-config.php doesn't set the database as plain values, so a new one was written from wp-config-sample.php (its other settings are not kept).");
    }
    let sample_path = path.join("wp-config-sample.php");
    let sample = std::fs::read_to_string(&sample_path).map_err(|_| {
        Error::new("The source has neither wp-config.php nor wp-config-sample.php.")
    })?;
    let config = wordpress::wp_config(
        &sample,
        db.name,
        db.user,
        db.password,
        db.host,
        &wordpress::salts()?,
    )
    .map_err(|e| Error::new(format!("Failed to create wp-config.php: {e}")))?;
    Ok((wordpress::set_table_prefix(&config, prefix)?, "written"))
}

/// Import a started-from site's dump into its new database (as the site's
/// own user, statements for other databases left out, the old address
/// replaced by `url`) and point wp-config.php at it.
#[allow(clippy::too_many_arguments)]
fn import_site(
    cfg: &Config,
    path: &Path,
    filled: &source::Filled,
    from: &Path,
    db: &SiteDb<'_>,
    url: &str,
    https: bool,
    r: &dyn Reporter,
) -> Result<ImportReport> {
    r.step("Reading the database dump");
    let dump = filled.dump.clone();
    if !source::looks_like_sql(&dump) {
        return Err(Error::new(format!(
            "{} is not an SQL dump.",
            filled.dump_shown
        )));
    }
    let config_text = std::fs::read_to_string(path.join("wp-config.php")).ok();
    let config_prefix = config_text.as_deref().and_then(wordpress::table_prefix);
    let read_err =
        |e: std::io::Error| Error::new(format!("Could not read {}: {e}", filled.dump_shown));
    let facts = sqldump::scan(
        source::open_dump(&dump).map_err(read_err)?,
        config_prefix.as_deref(),
    )
    .map_err(read_err)?;
    // The prefix in the dump, and the one the site gets: they differ for a
    // dump that names its tables with a placeholder (.wpress).
    let dump_prefix = config_prefix
        .or_else(|| facts.table_prefix())
        .ok_or_else(|| {
            Error::new(format!(
                "No WordPress tables in {} (an options and a posts table).",
                filled.dump_shown
            ))
        })?;
    if !facts
        .tables
        .iter()
        .any(|t| *t == format!("{dump_prefix}options"))
    {
        return Err(Error::new(format!(
            "{} has no {dump_prefix}options table, though wp-config.php's $table_prefix is {dump_prefix}.",
            filled.dump_shown
        )));
    }
    let (prefix, prefix_pair) = if dump_prefix == wpress::PLACEHOLDER_PREFIX {
        let to = filled.prefix.clone().unwrap_or_else(|| "wp_".to_owned());
        let pair = sqldump::Pair::prefix(&dump_prefix, &to);
        (to, Some(pair))
    } else {
        (dump_prefix.clone(), None)
    };
    if facts
        .tables
        .iter()
        .any(|t| *t == format!("{dump_prefix}blogs"))
    {
        return Err(Error::new(format!(
            "{} is from a WordPress multisite network; wsv makes single sites.",
            filled.dump_shown
        )));
    }
    let old_url = facts
        .home
        .clone()
        .or_else(|| facts.siteurl.clone())
        .ok_or_else(|| {
            Error::new(format!(
                "{} has no home or siteurl in {prefix}options.",
                filled.dump_shown
            ))
        })?;

    r.step("Writing wp-config.php");
    let (config, how) = imported_config(path, &prefix, db, url, https, r)?;
    let config_path = path.join("wp-config.php");
    std::fs::write(&config_path, config)
        .context(|| format!("Could not write {}", config_path.display()))?;

    r.step(&format!("Importing the database ({old_url} becomes {url})"));
    let rewrite = sqldump::Rewrite {
        pairs: sqldump::url_pairs(&old_url, url),
        sanitize: true,
        prefix: prefix_pair,
    };
    let stats = sql::import(
        cfg,
        Login::User {
            name: db.user,
            password: db.password,
        },
        db.name,
        move |mut w| {
            // As mysqldump's and phpMyAdmin's headers set it: WordPress's
            // tables default dates to zero, which MySQL 8's default mode
            // refuses. A dump that sets its own mode still wins.
            std::io::Write::write_all(&mut w, sqldump::SESSION_SQL_MODE)?;
            rewrite.run(source::open_dump(&dump)?, &mut w)
        },
    )
    .map_err(|e| {
        Error::new(format!(
            "Failed to import {}: {}",
            filled.dump_shown, e.message
        ))
    })?;
    if stats.statements_skipped > 0 || stats.definers_removed > 0 {
        r.note(&format!(
            "Left out {} statement(s) for other databases or server settings and {} DEFINER clause(s).",
            stats.statements_skipped, stats.definers_removed
        ));
    }
    Ok(ImportReport {
        kind: filled.kind,
        from: from.to_path_buf(),
        dump: filled.dump_shown.clone(),
        old_url,
        table_prefix: prefix,
        config: how,
        stats,
    })
}

/// A temporary dump file in wsv's data folder, removed when dropped.
struct DumpFile(PathBuf);

impl Drop for DumpFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl DumpFile {
    fn new(cfg: &Config, label: &str) -> Result<Self> {
        let dir = cfg.data_dir.join("tmp");
        std::fs::create_dir_all(&dir).context(|| format!("Could not create {}", dir.display()))?;
        let nanos = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        Ok(Self(dir.join(format!("{label}-{nanos}.sql"))))
    }
}

/// Load a dump wsv made back into `db` (as root).
fn load_dump(cfg: &Config, db: &str, root_password: &str, file: &Path) -> Result<()> {
    sql::import(cfg, Login::Root(root_password), db, |w| {
        let mut f = std::io::BufReader::new(std::fs::File::open(file)?);
        std::io::copy(&mut f, w).map(drop)
    })
}

/// Replace a site's address `from` with `to` throughout its database
/// (serialized values kept valid): dump it, rewrite the dump, load it back.
/// Returns how many values changed and the original dump (to undo with
/// [`load_dump`]); nothing is loaded if nothing changed.
fn replace_address(
    cfg: &Config,
    db: &str,
    root_password: &str,
    from: &str,
    to: &str,
) -> Result<(u64, Option<DumpFile>)> {
    let original = DumpFile::new(cfg, db)?;
    let write_err =
        |p: &Path, e: std::io::Error| Error::new(format!("Could not write {}: {e}", p.display()));
    {
        let file = std::fs::File::create(&original.0).map_err(|e| write_err(&original.0, e))?;
        let mut w = std::io::BufWriter::new(file);
        sql::dump(cfg, root_password, db, &mut w)?;
        std::io::Write::flush(&mut w).map_err(|e| write_err(&original.0, e))?;
    }
    let rewritten = DumpFile::new(cfg, &format!("{db}-new"))?;
    let stats = {
        let input = std::fs::File::open(&original.0)
            .map(|f| std::io::BufReader::with_capacity(1 << 18, f))
            .map_err(|e| Error::new(format!("Could not read {}: {e}", original.0.display())))?;
        let file = std::fs::File::create(&rewritten.0).map_err(|e| write_err(&rewritten.0, e))?;
        let mut out = std::io::BufWriter::with_capacity(1 << 18, file);
        sqldump::Rewrite {
            pairs: sqldump::url_pairs(from, to),
            sanitize: false,
            prefix: None,
        }
        .run(input, &mut out)
        .map_err(|e| write_err(&rewritten.0, e))?
    };
    if stats.values_changed == 0 {
        return Ok((0, None));
    }
    if let Err(e) = load_dump(cfg, db, root_password, &rewritten.0) {
        return Err(match load_dump(cfg, db, root_password, &original.0) {
            Ok(()) => Error::new(format!(
                "Failed to update the site's address in its database (restored as it was): {}",
                e.message
            )),
            Err(undo) => Error::new(format!(
                "Failed to update the site's address in its database: {}\nRestoring it failed too: {}",
                e.message, undo.message
            )),
        });
    }
    Ok((stats.values_changed, Some(original)))
}

/// Make sure PHP FastCGI is running and accepting connections, including
/// the pool of the site's pinned version (`php`).
fn ensure_php(cfg: &Config, php: Option<Minor>, r: &dyn Reporter) -> Result<()> {
    let snap = Snapshot::capture()?;
    let stem = ServiceKind::Php.def().process_stem();
    let running = !snap.managed(stem, &cfg.php().install).is_empty()
        || !snap.php_watchdogs(&cfg.php().install).is_empty();
    if !running {
        crate::service::get(ServiceKind::Php, cfg).start(r)?;
    }
    // The pinned version's own pool (none when it is the active version).
    let port = php
        .filter(|&m| php_pool::Plan::load(cfg).active_minor() != Some(m))
        .map_or(PHP_BASE_PORT, Minor::base_port);
    let ready = process::wait_until(Duration::from_secs(5), Duration::from_millis(100), || {
        process::port_listening(port)
    });
    if ready {
        Ok(())
    } else {
        Err(Error::new(
            "PHP FastCGI is running but not accepting connections.",
        ))
    }
}

// ---------------------------------------------------------------------------
// HTTPS on or off for an existing site

/// What switching HTTPS touches. Front ends ask for the MySQL root password
/// only when `wordpress` is set.
#[derive(Debug, Clone, Serialize)]
pub struct HttpsPlan {
    pub name: String,
    pub domain: String,
    pub path: PathBuf,
    /// Served over HTTPS now.
    pub https: bool,
    /// A WordPress site: its address changes throughout its database too.
    pub wordpress: bool,
    /// The site has a record (one is written for an older site).
    pub recorded: bool,
    /// Its pinned PHP version (kept in the rewritten server block).
    pub php: Option<Minor>,
}

pub fn https_plan(cfg: &Config, name: &str) -> Result<HttpsPlan> {
    let site = locate(cfg, name)?;
    if !site.path.is_dir() {
        return Err(Error::new(format!(
            "Site not found: {name} (expected {})",
            site.path.display()
        ))
        .hint("See the sites with: wsv site list"));
    }
    Ok(HttpsPlan {
        wordpress: SiteKind::of(&site.path) == SiteKind::WordPress,
        recorded: site.record.is_some(),
        php: site.php,
        name: site.name,
        domain: site.domain,
        path: site.path,
        https: site.https,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct HttpsReport {
    pub name: String,
    pub https: bool,
    pub url: String,
    /// It already was so: nothing changed.
    pub unchanged: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<PathBuf>,
    /// What happened to the local CA (turning HTTPS on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca: Option<TrustReport>,
    /// How many database values had the old address (settings, links in
    /// posts, serialized options); `None` for a site that isn't WordPress.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced: Option<u64>,
    pub nginx_config: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nginx: Option<StepResult>,
}

/// The database of a WordPress site, from wp-config.php.
fn wordpress_db(path: &Path) -> Result<String> {
    let file = path.join("wp-config.php");
    let text =
        std::fs::read_to_string(&file).context(|| format!("Could not read {}", file.display()))?;
    wordpress::config_define(&text, "DB_NAME")
        .ok_or_else(|| Error::new(format!("No DB_NAME in {}", file.display())))
}

/// Serve an existing site over HTTPS (`on`) or plain HTTP again: its
/// certificate, Nginx block, the address throughout WordPress's database,
/// and the record. The database changes first; if the Nginx step fails
/// after it, it is loaded back from the dump taken before.
pub fn set_https(
    cfg: &Config,
    plan: &HttpsPlan,
    on: bool,
    root_password: Option<&str>,
    r: &dyn Reporter,
) -> Result<HttpsReport> {
    let nginx = Nginx::new(cfg);
    let name = plan.name.as_str();
    let files = nginx.site_cert_files(name);
    let nginx_config = nginx.site_config_path(name);
    let url = site_url(&plan.domain, on);
    if plan.https == on && (!on || files.cert.is_file()) {
        return Ok(HttpsReport {
            name: name.to_owned(),
            https: on,
            url,
            unchanged: true,
            certificate: on.then(|| files.cert.clone()),
            ca: None,
            replaced: None,
            nginx_config,
            nginx: None,
        });
    }
    // Checks first: nothing changes if any fails.
    let database = if plan.wordpress {
        let password = root_password.ok_or_else(|| {
            Error::new(
                "The MySQL root password is needed to change the address in WordPress's database.",
            )
            .hint("Store it with: wsv config mysql-password")
        })?;
        require_mysql(cfg, " WordPress's address is in its database.")?;
        sql::test_connection(cfg, password)
            .map_err(|e| e.hint("Check the password: wsv config mysql-password"))?;
        Some((wordpress_db(&plan.path)?, password))
    } else {
        None
    };
    let ca = if on {
        r.step("Preparing HTTPS (local certificate authority)");
        let (ca, report) = certs::trust_ca_with(cfg)?;
        if !report.ok() {
            r.warn(&format!(
                "{} Browsers will warn about the site until it is trusted: wsv config ca --trust",
                report.message
            ));
        }
        r.step("Issuing the site's certificate");
        certs::issue_site_cert(&ca, &plan.domain, &files)?;
        Some(report)
    } else {
        None
    };

    let (from, to) = (site_url(&plan.domain, !on), url.clone());
    let replaced = match &database {
        Some((db, password)) => {
            r.step("Changing the address in WordPress's database");
            match replace_address(cfg, db, password, &from, &to) {
                Ok((n, backup)) => {
                    if n == 0 {
                        r.warn(&format!(
                            "Nothing in WordPress's database had the address {from}, so it was left as it is. Change it in Settings > General if needed."
                        ));
                    }
                    Some((n, backup))
                }
                Err(e) => {
                    if on {
                        let _ = certs::remove_site_cert(&files);
                    }
                    return Err(e);
                }
            }
        }
        None => None,
    };

    r.step("Writing the Nginx configuration");
    let written = nginx
        .create_site_config(name, &plan.path, &plan.domain, plan.wordpress, on, plan.php)
        .map_err(|e| Error::new(format!("Failed to write the Nginx config: {e}")));
    if let Err(e) = written {
        if let (Some((db, password)), Some((_, Some(backup)))) = (&database, &replaced)
            && let Err(undo) = load_dump(cfg, db, password, &backup.0)
        {
            r.warn(&format!(
                "Could not put WordPress's database back: {}",
                undo.message
            ));
        }
        if on {
            let _ = certs::remove_site_cert(&files);
        }
        return Err(e);
    }
    if !on {
        certs::remove_site_cert(&files)?;
    }

    let record = match record::load(cfg, name)? {
        Some(rec) => SiteRecord { https: on, ..rec },
        // An older site gets a record, which is where HTTPS is kept.
        None => SiteRecord {
            schema: record::SCHEMA,
            name: name.to_owned(),
            title: None,
            path: plan.path.clone(),
            domain: plan.domain.clone(),
            created: crate::service::watchdog::iso8601(
                std::fs::metadata(&plan.path)
                    .and_then(|m| m.created())
                    .unwrap_or_else(|_| SystemTime::now()),
            ),
            folder: FolderOrigin::Created,
            https: on,
            source: None,
            php: None,
        },
    };
    record::save(cfg, &record)?;

    r.step("Reloading Nginx");
    let reloaded = match nginx.reload(r) {
        Ok(message) => StepResult { ok: true, message },
        Err(e) => {
            r.warn(&format!(
                "{}\nFix the problem, then run: wsv stack restart nginx",
                e.message
            ));
            StepResult {
                ok: false,
                message: e.message,
            }
        }
    };
    Ok(HttpsReport {
        name: name.to_owned(),
        https: on,
        url,
        unchanged: false,
        certificate: on.then(|| files.cert.clone()),
        ca,
        replaced: replaced.map(|(n, _)| n),
        nginx_config,
        nginx: Some(reloaded),
    })
}

// ---------------------------------------------------------------------------
// PHP version of a site

/// A PHP version a site can be pinned to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhpChoice {
    /// The minor version, e.g. "8.3".
    pub php: Minor,
    /// The release that would serve the site, e.g. "8.3.37".
    pub version: String,
    /// It is the active version (what sites without a pin run on).
    pub active: bool,
}

/// The installed PHP versions, newest first: what `--php` and the GUI's
/// picker offer.
pub fn php_choices(cfg: &Config) -> Vec<PhpChoice> {
    let plan = php_pool::Plan::load(cfg);
    let active = plan.active_minor();
    plan.choices()
        .into_iter()
        .map(|(php, version)| PhpChoice {
            active: Some(php) == active,
            php,
            version,
        })
        .collect()
}

/// What switching a site's PHP version touches; front ends read it first.
#[derive(Debug, Clone, Serialize)]
pub struct PhpPlan {
    pub name: String,
    pub path: PathBuf,
    pub domain: String,
    pub https: bool,
    pub wordpress: bool,
    /// The site has a record (one is written for an older site).
    pub recorded: bool,
    /// Pinned now (`None`: the active version).
    pub php: Option<Minor>,
    /// The release serving it now.
    pub php_version: Option<String>,
    /// The active version.
    pub active: Option<String>,
    pub choices: Vec<PhpChoice>,
}

pub fn php_plan(cfg: &Config, name: &str) -> Result<PhpPlan> {
    let site = locate(cfg, name)?;
    if !site.path.is_dir() {
        return Err(Error::new(format!(
            "Site not found: {name} (expected {})",
            site.path.display()
        ))
        .hint("See the sites with: wsv site list"));
    }
    let plan = php_pool::Plan::load(cfg);
    Ok(PhpPlan {
        wordpress: SiteKind::of(&site.path) == SiteKind::WordPress,
        recorded: site.record.is_some(),
        php: site.php,
        php_version: plan.serves(site.php),
        active: plan.active.clone(),
        choices: php_choices(cfg),
        name: site.name,
        domain: site.domain,
        path: site.path,
        https: site.https,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct PhpReport {
    pub name: String,
    /// The pin now (`None`: the active version).
    pub php: Option<Minor>,
    /// The release serving it now.
    pub php_version: Option<String>,
    /// It already was so: nothing changed.
    pub unchanged: bool,
    pub nginx_config: String,
    /// Pools started or stopped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub php_pools: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nginx: Option<StepResult>,
}

/// Pin a site to a PHP version (`None`: follow the active version): its
/// record, its server block's upstream, the pools (if PHP runs), then a
/// graceful Nginx reload. The record goes first, so the upstream exists
/// when the block is written; it is put back if the block can't be.
pub fn set_php(
    cfg: &Config,
    plan: &PhpPlan,
    php: Option<Minor>,
    r: &dyn Reporter,
) -> Result<PhpReport> {
    let nginx = Nginx::new(cfg);
    let name = plan.name.as_str();
    let nginx_config = nginx.site_config_path(name);
    let pool_plan = php_pool::Plan::load(cfg);
    let php_version = match php {
        Some(m) => Some(php_pool::require_installed(&pool_plan, m)?),
        None => pool_plan.active.clone(),
    };
    if plan.php == php {
        return Ok(PhpReport {
            name: name.to_owned(),
            php,
            php_version,
            unchanged: true,
            nginx_config,
            php_pools: Vec::new(),
            nginx: None,
        });
    }

    let previous = record::load(cfg, name)?;
    let record = match &previous {
        Some(rec) => SiteRecord {
            php: php.map(|m| m.to_string()),
            ..rec.clone()
        },
        // An older site gets a record, which is where the version is kept.
        None => SiteRecord {
            schema: record::SCHEMA,
            name: name.to_owned(),
            title: None,
            path: plan.path.clone(),
            domain: plan.domain.clone(),
            created: crate::service::watchdog::iso8601(
                std::fs::metadata(&plan.path)
                    .and_then(|m| m.created())
                    .unwrap_or_else(|_| SystemTime::now()),
            ),
            folder: FolderOrigin::Created,
            https: plan.https,
            source: None,
            php: php.map(|m| m.to_string()),
        },
    };
    record::save(cfg, &record)?;

    r.step("Writing the Nginx configuration");
    if let Err(e) = nginx.create_site_config(
        name,
        &plan.path,
        &plan.domain,
        plan.wordpress,
        plan.https,
        php,
    ) {
        let undo = match &previous {
            Some(rec) => record::save(cfg, rec).map(|_| ()),
            None => record::remove(cfg, name),
        };
        if let Err(u) = undo {
            r.warn(&u.message);
        }
        return Err(Error::new(format!(
            "Failed to write the Nginx config: {}",
            e.message
        )));
    }

    // A new pool first, so the reloaded Nginx finds it; an unused one is
    // stopped once Nginx no longer routes to it.
    let mut php_pools = crate::service::start_php_pools(cfg, r).unwrap_or_else(|e| {
        r.warn(&e.message);
        Vec::new()
    });
    r.step("Reloading Nginx");
    let reloaded = match nginx.reload(r) {
        Ok(message) => StepResult { ok: true, message },
        Err(e) => {
            r.warn(&format!(
                "{}\nFix the problem, then run: wsv stack restart nginx",
                e.message
            ));
            StepResult {
                ok: false,
                message: e.message,
            }
        }
    };
    match crate::service::stop_unused_php_pools(cfg, r) {
        Ok(lines) => php_pools.extend(lines),
        Err(e) => r.warn(&e.message),
    }
    Ok(PhpReport {
        name: name.to_owned(),
        php,
        php_version,
        unchanged: false,
        nginx_config,
        php_pools,
        nginx: Some(reloaded),
    })
}

// ---------------------------------------------------------------------------
// delete

/// What `delete` will touch; shown before asking for confirmation.
#[derive(Debug, Clone, Serialize)]
pub struct DeletePlan {
    pub name: String,
    pub path: PathBuf,
    pub has_directory: bool,
    pub nginx_config: String,
    pub has_nginx_config: bool,
    pub db_name: String,
    pub db_user: String,
    /// The site's domain (its hosts entry).
    pub host: String,
    /// The site has a record (deleted last).
    pub recorded: bool,
    /// The user picked the folder (it existed, empty): its contents are
    /// deleted, the folder is kept.
    pub keep_folder: bool,
}

pub fn delete_plan(cfg: &Config, name: &str) -> Result<DeletePlan> {
    let site = locate(cfg, name)?;
    if site.record.is_some() {
        // A record could have been edited: never delete a folder wsv
        // wouldn't have made a site in.
        place::check_folder_location(cfg, &site.path).map_err(|e| {
            Error::new(format!(
                "Site {name}'s record points at a folder wsv won't delete: {}",
                e.message
            ))
            .hint(format!(
                "Fix the path in {}, or delete that file",
                record::file(cfg, name).display()
            ))
        })?;
    }
    let name = site.name;
    let nginx_config = Nginx::new(cfg).site_config_path(&name);
    let (db_name, db_user) = db_names(&name);
    Ok(DeletePlan {
        has_directory: site.path.is_dir(),
        has_nginx_config: Path::new(&nginx_config).is_file(),
        recorded: site.record.is_some(),
        keep_folder: site
            .record
            .is_some_and(|r| r.folder == FolderOrigin::Existing),
        path: site.path,
        nginx_config,
        db_name,
        db_user,
        host: site.domain,
        name,
    })
}

/// Checks that need no password: MySQL must run, or nothing is deleted.
pub fn preflight_delete(cfg: &Config) -> Result<()> {
    require_mysql(
        cfg,
        " The database can't be dropped, so nothing was deleted.",
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct DeleteReport {
    pub name: String,
    pub database_dropped: bool,
    pub nginx_config: StepResult,
    pub hosts: HostsResult,
    pub directory: StepResult,
    /// The site's record was deleted (false if it had none).
    pub record_removed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nginx_reload: Option<StepResult>,
}

/// Delete a site. The database goes first, and files are removed only if
/// that worked: otherwise a failed run would delete the folder but leave the
/// database, blocking both `site delete` and `site create` for the name.
pub fn delete(
    cfg: &Config,
    plan: &DeletePlan,
    root_password: &str,
    hosts_mode: HostsMode,
    r: &dyn Reporter,
) -> Result<DeleteReport> {
    preflight_delete(cfg)?;
    r.step("Checking the MySQL connection");
    sql::test_connection(cfg, root_password).map_err(|e| {
        Error::new(format!("{}\nNothing was deleted.", e.message))
            .hint("Check the password: wsv config mysql-password")
    })?;

    r.step("Dropping the database and user");
    for result in [
        sql::drop_database(cfg, &plan.db_name, root_password),
        sql::drop_user(cfg, &plan.db_user, root_password),
    ] {
        result.map_err(|e| {
            Error::new(format!("{}\nSite files were kept.", e.message)).hint(format!(
                "Fix the problem and run again: wsv site delete {}",
                plan.name
            ))
        })?;
    }

    r.step("Deleting the Nginx configuration");
    let nginx_config = match Nginx::new(cfg).delete_site_config(&plan.name) {
        Ok(()) => StepResult {
            ok: true,
            message: "Nginx configuration deleted.".into(),
        },
        Err(e) => {
            r.warn(&e.message);
            StepResult {
                ok: false,
                message: e.message,
            }
        }
    };

    let hosts = match hosts_mode {
        HostsMode::Skip => HostsResult {
            status: "skipped",
            message: format!(
                "Hosts file not changed. Remove manually: {}",
                hosts::entry(&plan.host)
            ),
        },
        HostsMode::Edit { elevate } => {
            r.step("Removing the hosts file entry");
            match hosts::edit(cfg, &plan.host, Action::Remove, elevate) {
                Ok(change) => hosts_result(change, &plan.host),
                Err(e) => {
                    let status = match e {
                        HostsError::NeedsAdmin => "needs_admin",
                        HostsError::Cancelled => "cancelled",
                        HostsError::Failed(_) => "failed",
                    };
                    let err = e.into_error(Action::Remove, &plan.host, &hosts::hosts_path(cfg));
                    let message = format!("{} {}", err.message, err.hint.unwrap_or_default());
                    r.warn(&message);
                    HostsResult { status, message }
                }
            }
        }
    };

    let directory = if plan.has_directory && plan.keep_folder {
        r.step("Emptying the site folder");
        match fsutil::remove_contents(&plan.path) {
            Ok(()) => StepResult {
                ok: true,
                message: format!(
                    "Site folder emptied and kept (it existed before the site): {}",
                    fsutil::posix(&plan.path)
                ),
            },
            Err(e) => {
                let message = format!(
                    "Failed to empty the site folder: {e}. Empty it manually: {}",
                    plan.path.display()
                );
                r.warn(&message);
                StepResult { ok: false, message }
            }
        }
    } else if plan.has_directory {
        r.step("Deleting the site folder");
        match fsutil::remove_all(&plan.path) {
            Ok(()) => StepResult {
                ok: true,
                message: "Site directory deleted.".into(),
            },
            Err(e) => {
                let message = format!(
                    "Failed to delete the site directory: {e}. Delete it manually: {}",
                    plan.path.display()
                );
                r.warn(&message);
                StepResult { ok: false, message }
            }
        }
    } else {
        StepResult {
            ok: true,
            message: "Site directory not found.".into(),
        }
    };

    // Last, and only once the files are gone: until then the record is
    // what lets a rerun find a folder outside the document root.
    let record_removed = if !plan.recorded {
        false
    } else if directory.ok {
        match record::remove(cfg, &plan.name) {
            Ok(()) => true,
            Err(e) => {
                r.warn(&e.message);
                false
            }
        }
    } else {
        r.warn(&format!(
            "The site record was kept, so this can be finished with: wsv site delete {}",
            plan.name
        ));
        false
    };

    // Apply the Nginx change, only if it runs and had this site.
    let nginx = Nginx::new(cfg);
    let nginx_reload = if plan.has_nginx_config && nginx.is_running().unwrap_or(false) {
        r.step("Reloading Nginx");
        Some(match nginx.reload(r) {
            Ok(message) => StepResult { ok: true, message },
            Err(e) => {
                r.warn(&e.message);
                StepResult {
                    ok: false,
                    message: e.message,
                }
            }
        })
    } else {
        None
    };
    // A pinned version's pool nobody uses any more stops (after the reload).
    if record_removed && let Err(e) = crate::service::stop_unused_php_pools(cfg, r) {
        r.warn(&e.message);
    }

    Ok(DeleteReport {
        name: plan.name.clone(),
        database_dropped: true,
        nginx_config,
        hosts,
        directory,
        record_removed,
        nginx_reload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_names() {
        assert!(validate_name("blog", true).is_ok());
        assert!(validate_name("my-site_2", true).is_ok());
        assert!(validate_name(&"a".repeat(27), true).is_ok());
        assert!(validate_name(&"a".repeat(28), true).is_err());
        assert!(validate_name(&"a".repeat(28), false).is_ok());
        assert!(validate_name("", false).is_err());
        assert!(validate_name("a b", false).is_err());
        assert!(validate_name("a.b", false).is_err());
        assert!(validate_name("../x", false).is_err());
        assert!(validate_name("-a", true).is_err());
        assert!(validate_name("a_", true).is_err());
        assert!(validate_name("_a", false).is_ok());
        assert!(validate_name("CON", true).is_err());
        assert!(validate_name("lpt9", true).is_err());
        assert!(validate_name("ünï", false).is_err());
    }

    #[test]
    fn slugs() {
        let s = |i: &str| slug(i).map_err(|e| e.message);
        assert_eq!(s("blog").unwrap(), "blog");
        assert_eq!(s("My_Blog-2").unwrap(), "my_blog-2");
        assert_eq!(s("WP").unwrap(), "wp");
        assert_eq!(s("  blog  ").unwrap(), "blog");
        assert_eq!(s("My site").unwrap(), "my-site");
        assert_eq!(s("My Café   Site!").unwrap(), "my-cafe-site");
        assert_eq!(s("Straße & Æther").unwrap(), "strasse-aether");
        assert_eq!(s("-a-").unwrap(), "a");
        assert_eq!(s("a.b").unwrap(), "a-b");
        assert_eq!(s("日本 blog").unwrap(), "blog");
        let long = s(&format!("{} {}", "a".repeat(26), "b".repeat(5))).unwrap();
        assert_eq!(long, "a".repeat(26));
        assert!(s("").is_err());
        assert!(s("日本").is_err());
        assert!(s("!!!").is_err());
        assert!(s("Con").is_err());
    }

    #[test]
    fn file_access() {
        let sep = crate::platform::PATH_LIST_SEPARATOR;
        let ini = user_ini(&[Path::new("/www/blog"), Path::new("/tmp/")]).unwrap();
        assert!(ini.contains(&format!("open_basedir = \"/www/blog/{sep}/tmp/\"\n")));
        if cfg!(windows) {
            let ini = user_ini(&[Path::new("C:\\www\\blog")]).unwrap();
            assert!(ini.contains("open_basedir = \"C:/www/blog/\"\n"));
        }
        assert!(user_ini(&[Path::new("/a\"b")]).is_err());
        assert!(user_ini(&[Path::new(&format!("/a{sep}b"))]).is_err());
        let dir = std::env::temp_dir().join(format!("wsv-access-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(FileAccess::of(&dir), FileAccess::All);
        std::fs::write(dir.join(USER_INI), &ini).unwrap();
        assert_eq!(FileAccess::of(&dir), FileAccess::Site);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!("site".parse::<FileAccess>().unwrap(), FileAccess::Site);
        assert!("none".parse::<FileAccess>().is_err());
        let pw = generate_admin_password().unwrap();
        assert_eq!(pw.chars().count(), 20);
    }

    #[test]
    fn names_follow_the_site() {
        assert_eq!(
            db_names("my-site"),
            ("my_site".to_owned(), "my_site_user".to_owned())
        );
        assert_eq!(default_domain("blog"), "blog.local");
        assert_eq!(
            site_url(&default_domain("blog"), false),
            "http://blog.local"
        );
    }

    #[test]
    fn admin_fields() {
        assert!(validate_email("a@b").is_ok());
        assert!(validate_email("admin@localhost.local").is_ok());
        assert!(validate_email("a b@c").is_err());
        assert!(validate_email("@c").is_err());
        assert!(validate_email("a@").is_err());
        assert!(validate_email("a@b@c").is_err());
        assert!(validate_admin_user("admin").is_ok());
        assert!(validate_admin_user("Jane Doe-1@x.y_z").is_ok());
        assert!(validate_admin_user("  ").is_err());
        assert!(validate_admin_user("a<b").is_err());
    }

    #[test]
    fn lists_sites() {
        let base = std::env::temp_dir().join(format!("wsv-sites-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("www");
        let data = base.join("data");
        let cfg = Config::from_lookup(std::collections::HashMap::new(), |k| match k {
            "DOCUMENT_ROOT" => Some(root.to_string_lossy().into_owned()),
            "WSV_DATA_DIR" => Some(data.to_string_lossy().into_owned()),
            // No PHP installed: not the machine's real one.
            "PHP_PATH" => Some(base.join("php").to_string_lossy().into_owned()),
            "NGINX_CONFIG_PATH" => Some(base.join("nginx").to_string_lossy().into_owned()),
            _ => None,
        });
        // The Nginx config of a site from before the records.
        let serve = |name: &str, folder: &Path| {
            let file = PathBuf::from(Nginx::new(&cfg).site_config_path(name));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let root = fsutil::posix(folder);
            std::fs::write(file, format!("server {{\n\troot \"{root}\";\n}}\n")).unwrap();
        };
        assert!(!list(&cfg).unwrap().document_root_exists);
        std::fs::create_dir_all(root.join("b-wp")).unwrap();
        std::fs::create_dir_all(root.join("a-php")).unwrap();
        std::fs::create_dir_all(root.join("c-static")).unwrap();
        std::fs::write(root.join("b-wp").join("wp-config.php"), "").unwrap();
        std::fs::write(root.join("a-php").join("index.php"), "").unwrap();
        std::fs::write(root.join("file.txt"), "").unwrap();
        for name in ["a-php", "b-wp", "c-static"] {
            serve(name, &root.join(name));
        }
        // The user's own folders: no config, or one that serves another folder.
        std::fs::create_dir_all(root.join("mine")).unwrap();
        std::fs::write(root.join("mine").join("index.php"), "").unwrap();
        std::fs::create_dir_all(root.join("moved")).unwrap();
        serve("moved", &base.join("old-root").join("moved"));
        for name in ["mine", "moved"] {
            for err in [
                info(&cfg, name).unwrap_err(),
                delete_plan(&cfg, name).unwrap_err(),
                https_plan(&cfg, name).unwrap_err(),
                php_plan(&cfg, name).unwrap_err(),
            ] {
                assert!(
                    err.message.contains("not a site wsv made"),
                    "{}",
                    err.message
                );
            }
        }
        let l = list(&cfg).unwrap();
        let got: Vec<_> = l.sites.iter().map(|s| (s.name.as_str(), s.kind)).collect();
        assert_eq!(
            got,
            [
                ("a-php", SiteKind::Php),
                ("b-wp", SiteKind::WordPress),
                ("c-static", SiteKind::Static)
            ]
        );
        let i = info(&cfg, "b-wp").unwrap();
        assert_eq!(i.kind, SiteKind::WordPress);
        assert_eq!(i.wordpress_version.as_deref(), Some("Unknown"));
        assert_eq!(i.db_user, "b_wp_user");
        assert!(info(&cfg, "missing").is_err());
        let plan = delete_plan(&cfg, "a-php").unwrap();
        assert!(plan.has_directory && !plan.recorded && !plan.keep_folder);
        assert_eq!(plan.host, "a-php.local");
        assert!(!delete_plan(&cfg, "zzz").unwrap().has_directory);

        // A recorded site in a folder the user picked, with its own domain.
        let away = base.join("away shop");
        std::fs::create_dir_all(&away).unwrap();
        std::fs::write(away.join("index.php"), "").unwrap();
        let rec = SiteRecord {
            schema: record::SCHEMA,
            name: "shop".into(),
            title: Some("My Shop".into()),
            path: away.clone(),
            domain: "shop.test".into(),
            created: "2026-11-23T10:00:00Z".into(),
            folder: FolderOrigin::Existing,
            https: true,
            source: None,
            php: Some("8.3".into()),
        };
        record::save(&cfg, &rec).unwrap();
        // A record in the document root's own folder isn't listed twice.
        record::save(
            &cfg,
            &SiteRecord {
                name: "b-wp".into(),
                path: cfg.site_dir("b-wp"),
                domain: "b.test".into(),
                folder: FolderOrigin::Created,
                ..rec.clone()
            },
        )
        .unwrap();
        let l = list(&cfg).unwrap();
        let got: Vec<_> = l
            .sites
            .iter()
            .map(|s| (s.name.as_str(), s.domain.as_str(), s.folder))
            .collect();
        assert_eq!(
            got,
            [
                ("a-php", "a-php.local", None),
                ("b-wp", "b.test", Some(FolderOrigin::Created)),
                ("c-static", "c-static.local", None),
                ("shop", "shop.test", Some(FolderOrigin::Existing)),
            ]
        );
        let i = info(&cfg, "shop").unwrap();
        assert_eq!(
            (i.url.as_str(), i.kind),
            ("https://shop.test", SiteKind::Php)
        );
        assert!(i.https && i.certificate.is_none());
        let plan = https_plan(&cfg, "shop").unwrap();
        assert!(plan.https && !plan.wordpress && plan.recorded);
        // The PHP pin is read from the record (no PHP installed here).
        assert_eq!(i.php.map(|m| m.to_string()).as_deref(), Some("8.3"));
        assert_eq!(i.php_version, None);
        assert_eq!(plan.php, i.php);
        let pp = php_plan(&cfg, "shop").unwrap();
        assert_eq!((pp.php, pp.active.as_deref()), (i.php, None));
        let err = set_php(&cfg, &pp, Minor::parse("8.4"), &crate::service::Silent).unwrap_err();
        assert!(
            err.message.contains("PHP 8.4 is not installed"),
            "{}",
            err.message
        );
        let b = l.sites.iter().find(|s| s.name == "b-wp").unwrap();
        assert_eq!(b.php, i.php);
        assert!(https_plan(&cfg, "zzz").is_err());
        assert_eq!(i.path, away);
        assert_eq!(i.created.as_deref(), Some("2026-11-23T10:00:00.000Z"));
        assert_eq!(i.title.as_deref(), Some("My Shop"));
        let plan = delete_plan(&cfg, "shop").unwrap();
        assert!(plan.recorded && plan.keep_folder);
        assert_eq!(
            (plan.path.as_path(), plan.host.as_str()),
            (away.as_path(), "shop.test")
        );

        // A record pointing at a folder wsv won't delete.
        record::save(
            &cfg,
            &SiteRecord {
                path: data.clone(),
                ..rec
            },
        )
        .unwrap();
        assert!(delete_plan(&cfg, "shop").is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
