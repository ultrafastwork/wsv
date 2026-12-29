//! What the app asks of wsv. [`Core`] is `wsv-core` itself; tests give the
//! app a fake instead, so they never touch the machine's services.
//!
//! Every method blocks (a status takes ~30 ms, an install minutes), so the
//! app calls them on a worker thread (`nsh_core::blocking`), never on the
//! UI's.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use wsv_core::catalog::Catalog;
use wsv_core::install::{self as installer, InstallOptions, UpgradeWarning};
use wsv_core::logs::{self, LogFile, Tail};
use wsv_core::service::php_pool::Minor;
use wsv_core::service::{self, Reporter, ServiceStatus};
use wsv_core::settings::Settings;
use wsv_core::site::root::RootInfo;
use wsv_core::site::wordpress::{self, Release};
use wsv_core::site::{
    self, CreateOptions, FileAccess, HostsMode, PhpChoice, SiteDetails, SiteSummary,
};
use wsv_core::supervisor::{self, Control, Info, StartOutcome, Update};
use wsv_core::update::{self, Found, Offer};
use wsv_core::upstream::{self, Freshness};
use wsv_core::versions::{self, StackVersions};
use wsv_core::{Config, Error, ServiceKind, secrets};

pub use wsv_core::certs::CaStatus;
pub use wsv_core::secrets::PasswordState;
pub use wsv_core::service::ConfigEntry;

/// The largest part of a log read at once, and the lines kept of it.
pub const LOG_TAIL_BYTES: u64 = 128 * 1024;
pub const LOG_TAIL_LINES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Stop => "Stop",
            Self::Restart => "Restart",
        }
    }
}

/// A finished job: what to tell the user.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Done {
    pub message: String,
    pub notes: Vec<String>,
    /// The notice stays until dismissed.
    pub keep: bool,
    /// A new site's admin login with a password wsv generated: its page
    /// shows it until the user has saved it.
    pub login: Option<NewLogin>,
}

/// A WordPress admin whose password wsv generated and doesn't store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLogin {
    pub user: String,
    pub password: String,
}

impl Done {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }
}

/// A site to create, as the form gathered it.
#[derive(Debug, Clone)]
pub struct NewSite {
    /// A valid site name (`site::slug` of what was typed).
    pub name: String,
    /// "latest", a branch ("7.0") or a release ("7.0.9").
    pub wp_version: String,
    pub file_access: FileAccess,
    /// The site's folder (a new or empty one); `None`: `<document root>/<name>`.
    pub path: Option<String>,
    /// Its host name; `None`: `<name>.local`.
    pub domain: Option<String>,
    /// Serve it over HTTPS (the local CA is made and trusted first if needed).
    pub https: bool,
    /// `None`: the one from the environment or the credential store.
    pub root_password: Option<String>,
    /// Store `root_password` in the OS credential store.
    pub save_password: bool,
    /// `None`: leave the WordPress installer for the browser.
    pub install: Option<site::InstallOptions>,
    /// `install`'s admin password is the one the form generated, so the
    /// result must show it: the form is gone by then.
    pub generated_password: bool,
    pub add_hosts: bool,
    /// Start from a WordPress folder or backup (then `install` is `None`
    /// and `wp_version` is ignored).
    pub source: Option<StartFrom>,
    /// Pin it to this installed PHP version; `None`: the active one.
    pub php: Option<Minor>,
}

/// A WordPress folder or backup archive to start a site from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartFrom {
    pub from: String,
    /// The dump to import; `None`: the one in the folder or backup.
    pub sql: Option<String>,
}

/// What a folder or backup holds, for the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    /// A backup archive (else a folder).
    pub archive: bool,
    /// An All-in-One WP Migration backup (`.wpress`, also `archive`): its
    /// `version` is downloaded, its wp-content laid over it.
    pub wpress: bool,
    /// The dump found or given; `None` for a .tar.* (found once extracted).
    pub dump: Option<String>,
    /// WordPress's version, if it could be read.
    pub version: Option<String>,
}

/// Whether a new site's name, folder and domain are free and usable, each
/// on its own, for the form to show under its field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteCheck {
    /// What is wrong with the name (taken), if anything.
    pub name: Option<String>,
    /// The folder that would be used, and whether it already exists (empty).
    pub path: Result<(String, bool), String>,
    /// The domain that would be used.
    pub domain: Result<String, String>,
}

impl SiteCheck {
    pub fn is_ok(&self) -> bool {
        self.name.is_none() && self.path.is_ok() && self.domain.is_ok()
    }
}

/// Status the supervisor pushes as it changes.
pub trait Feed: Send {
    /// Blocks until the next update; `None` once the supervisor is gone.
    fn next_update(&mut self) -> Option<Update>;
}

impl Feed for supervisor::Subscription {
    fn next_update(&mut self) -> Option<Update> {
        supervisor::Subscription::next_update(self)
    }
}

pub trait Backend: Send + Sync + 'static {
    /// All services, in the order of [`ServiceKind::ALL`].
    fn status(&self) -> Result<Vec<ServiceStatus>, Error>;
    /// The supervisor's updates, if one runs.
    fn subscribe(&self) -> Option<Box<dyn Feed>> {
        None
    }
    /// The running supervisor, if any.
    fn supervisor(&self) -> Option<Info> {
        None
    }
    fn settings(&self) -> Settings {
        Settings::default()
    }
    /// Save the settings and tell the supervisor.
    fn save_settings(&self, _settings: &Settings) -> Result<(), Error> {
        Ok(())
    }
    fn supervisor_start(&self) -> Result<Done, Error> {
        Err(Error::new("There is no supervisor here."))
    }
    fn supervisor_stop(&self) -> Result<Done, Error> {
        Err(Error::new("There is no supervisor here."))
    }
    /// Start the supervisor if the settings say so and none runs: `Some`
    /// when one was started (or failed to).
    fn auto_start(&self) -> Option<Result<Done, Error>> {
        None
    }
    fn supervisor_log(&self) -> PathBuf {
        PathBuf::new()
    }
    /// Where wsv keeps things: label and path, for the Settings page.
    fn locations(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// The files and folders that configure a service, for its page.
    fn config_files(&self, _kind: ServiceKind) -> Vec<ConfigEntry> {
        Vec::new()
    }
    /// The document root and where it comes from.
    fn document_root(&self) -> Option<RootInfo> {
        None
    }
    /// Make `path` the document root (`None`: back to the default). The
    /// app works in the new one from then on.
    fn set_document_root(&self, _path: Option<&str>) -> Result<Done, Error> {
        Err(Error::new("The document root can't be changed here."))
    }
    /// Where a MySQL root password is configured.
    fn password_state(&self) -> PasswordState {
        PasswordState::default()
    }
    /// Make `new` MySQL's root password (if MySQL runs) and store it, as
    /// `wsv config mysql-password`. `current`: MySQL's root password now,
    /// when the known ones don't work.
    fn set_mysql_password(&self, _new: &str, _current: Option<&str>) -> Result<Done, Error> {
        Err(Error::new("The MySQL root password can't be stored here."))
    }
    /// Delete the stored password (MySQL keeps its own).
    fn forget_mysql_password(&self) -> Result<Done, Error> {
        Err(Error::new("There is no stored password here."))
    }
    /// The local certificate authority of HTTPS sites.
    fn ca_status(&self) -> Result<CaStatus, Error> {
        Err(Error::new("There is no certificate authority here."))
    }
    /// Trust the CA (made first if needed), or remove it from the trust store.
    fn trust_ca(&self, _trust: bool) -> Result<Done, Error> {
        Err(Error::new("There is no certificate authority here."))
    }
    /// A site's paths, database, Nginx config and WordPress version.
    fn site_info(&self, name: &str) -> Result<SiteDetails, Error> {
        Err(Error::new(format!("No details for {name} here.")))
    }
    /// Open a folder in VS Code (its `code` command, from the PATH).
    fn open_in_editor(&self, path: &Path) -> Result<(), Error> {
        Err(Error::new(format!(
            "Can't open {} in an editor here.",
            path.display()
        )))
    }
    fn act(&self, kind: ServiceKind, action: Action, r: &dyn Reporter) -> Result<Done, Error>;
    /// `nginx -t`: its output, or an error carrying it.
    fn test_nginx(&self) -> Result<String, Error>;
    fn log_files(&self, kind: ServiceKind) -> Vec<LogFile>;
    fn tail(&self, path: &Path) -> std::io::Result<Tail>;
    fn versions(&self) -> Result<Vec<StackVersions>, Error>;
    /// A newer wsv, from the signed release feed.
    fn check_update(&self) -> Result<Found, Error> {
        Ok(Found::UpToDate)
    }
    /// Whether this copy may update itself (`Err`: why not).
    fn can_update(&self) -> Result<(), Error> {
        Err(Error::new("Updates aren't available here."))
    }
    /// Have `wanted` downloaded and verified for `install_update`, and delete
    /// every other download (`None`: all).
    fn prepare_update(&self, _wanted: Option<&Offer>) -> Result<(), Error> {
        Err(Error::new("Updates aren't available here."))
    }
    /// Install `offer` over this copy, downloading it first if it isn't here (the app then restarts).
    fn install_update(&self, _offer: &Offer, _r: &dyn Reporter) -> Result<Done, Error> {
        Err(Error::new("Updates aren't available here."))
    }
    /// Newer releases of `kind`: in the catalog and upstream (`wsv stack outdated`).
    fn outdated(&self, _kind: ServiceKind) -> Result<Freshness, Error> {
        Err(Error::new(
            "Checking for newer releases isn't available here.",
        ))
    }
    fn install(&self, kind: ServiceKind, version: &str, r: &dyn Reporter) -> Result<Done, Error>;
    /// Download a release without activating it (PHP: for pinned sites).
    fn install_only(
        &self,
        kind: ServiceKind,
        version: &str,
        r: &dyn Reporter,
    ) -> Result<Done, Error>;
    fn use_version(
        &self,
        kind: ServiceKind,
        version: &str,
        r: &dyn Reporter,
    ) -> Result<Done, Error>;
    /// What to say before switching to `version`, if it can't be undone (MySQL).
    fn upgrade_warning(&self, _kind: ServiceKind, _version: &str) -> Option<UpgradeWarning> {
        None
    }
    /// The document root, and the folders in it.
    fn sites(&self) -> Result<(String, Vec<SiteSummary>), Error>;
    /// A MySQL root password is configured (environment or credential store).
    fn has_root_password(&self) -> bool;
    /// The WordPress releases to offer (newest of each branch), from
    /// wordpress.org.
    fn wordpress_releases(&self) -> Result<Vec<Release>, Error>;
    /// Check a new site's name (a valid one), folder and domain (`None`:
    /// the defaults). Quick: no MySQL, no network.
    fn check_site(&self, name: &str, path: Option<&str>, domain: Option<&str>) -> SiteCheck;
    /// Check a folder or backup to start from (and the dump, if named).
    /// Quick: a zip's directory is read, nothing extracted.
    fn check_source(&self, source: &StartFrom) -> Result<SourceInfo, String>;
    /// The installed PHP versions a site can be pinned to, newest first.
    fn php_versions(&self) -> Vec<PhpChoice>;
    /// Pin a site to a PHP version (`None`: follow the active one).
    fn set_php(&self, name: &str, php: Option<Minor>, r: &dyn Reporter) -> Result<Done, Error>;
    fn create_site(&self, site: &NewSite, r: &dyn Reporter) -> Result<Done, Error>;
    fn delete_site(
        &self,
        name: &str,
        root_password: Option<&str>,
        remove_hosts: bool,
        r: &dyn Reporter,
    ) -> Result<Done, Error>;
    /// Serve an existing site over HTTPS (`on`) or plain HTTP. A WordPress
    /// site's address changes in its database (root password needed).
    fn set_https(
        &self,
        name: &str,
        on: bool,
        root_password: Option<&str>,
        r: &dyn Reporter,
    ) -> Result<Done, Error>;
}

/// The local CA's outcome, as a note: nothing when it was already trusted.
fn ca_notes(ca: Option<&wsv_core::certs::TrustReport>) -> Vec<String> {
    let Some(ca) = ca else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    if ca.created {
        notes.push("Made wsv's local certificate authority for HTTPS sites.".to_owned());
    }
    match ca.status {
        "already_trusted" => {}
        _ if ca.ok() => notes.push(ca.message.clone()),
        _ => notes.push(format!(
            "{} Browsers warn about the site until it is trusted: wsv config ca --trust",
            ca.message
        )),
    }
    if ca.created || !ca.ok() {
        notes.push(wsv_core::certs::browser_note(&ca.cert));
    }
    notes
}

/// The real thing: `wsv-core` with the configuration from the environment
/// and `.env`, as the CLI uses it.
pub struct Core {
    /// Read again when the app changes it (the document root); a job
    /// already running keeps the one it started with.
    cfg: RwLock<Arc<Config>>,
    catalog: OnceLock<Result<Catalog, Error>>,
}

impl Core {
    pub fn load() -> Self {
        Self {
            cfg: RwLock::new(Arc::new(Config::load())),
            catalog: OnceLock::new(),
        }
    }

    fn cfg(&self) -> Arc<Config> {
        Arc::clone(&self.cfg.read().unwrap_or_else(|e| e.into_inner()))
    }

    fn reload(&self) {
        *self.cfg.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(Config::load());
    }

    /// Parsed on first use only: the Overview never needs it.
    fn catalog(&self) -> Result<&Catalog, Error> {
        self.catalog
            .get_or_init(Catalog::embedded)
            .as_ref()
            .map_err(Clone::clone)
    }

    fn root_password(&self, given: Option<&str>) -> Result<String, Error> {
        match given {
            Some(pw) => Ok(pw.to_owned()),
            None => secrets::mysql_root_password(&self.cfg()).ok_or_else(|| {
                Error::new("The MySQL root password is needed.")
                    .hint("Enter it on the site's page, or store it on MySQL's page")
            }),
        }
    }
}

impl Backend for Core {
    fn status(&self) -> Result<Vec<ServiceStatus>, Error> {
        service::status_of(&self.cfg(), &ServiceKind::ALL)
    }

    fn subscribe(&self) -> Option<Box<dyn Feed>> {
        supervisor::subscribe(&self.cfg()).map(|s| Box::new(s) as Box<dyn Feed>)
    }

    fn supervisor(&self) -> Option<Info> {
        supervisor::info(&self.cfg())
    }

    fn settings(&self) -> Settings {
        Settings::load(&self.cfg())
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), Error> {
        settings.save(&self.cfg())?;
        supervisor::reload(&self.cfg());
        Ok(())
    }

    fn supervisor_start(&self) -> Result<Done, Error> {
        let (outcome, info) = supervisor::start(&self.cfg())?;
        Ok(Done::new(match outcome {
            StartOutcome::Started => format!("wsvd started (PID {}).", info.pid),
            StartOutcome::AlreadyRunning => {
                format!("wsvd is already running (PID {}).", info.pid)
            }
        }))
    }

    fn supervisor_stop(&self) -> Result<Done, Error> {
        Ok(Done::new(match supervisor::stop(&self.cfg())? {
            Some(pid) => format!("wsvd stopped (PID {pid}). The services keep running."),
            None => "wsvd is not running.".to_owned(),
        }))
    }

    fn auto_start(&self) -> Option<Result<Done, Error>> {
        // After an update, a wsvd still running the old wsv is restarted
        // from this one (services keep running meanwhile: wsvd only keeps).
        let cfg = self.cfg();
        if let Some(info) = supervisor::info(&cfg)
            && info.version != wsv_core::VERSION
        {
            let restarted = supervisor::stop(&cfg).and_then(|_| supervisor::start(&cfg));
            return Some(restarted.map(|(_, info)| {
                Done::new(format!(
                    "wsvd restarted on wsv {} (PID {}).",
                    wsv_core::VERSION,
                    info.pid
                ))
            }));
        }
        supervisor::auto_start(&self.cfg()).map(|r| {
            r.map(|info| {
                Done::new(format!(
                    "wsvd started (PID {}): it keeps the services running.",
                    info.pid
                ))
            })
        })
    }

    fn supervisor_log(&self) -> PathBuf {
        supervisor::log_file(&self.cfg())
    }

    fn locations(&self) -> Vec<(String, String)> {
        let p = |path: &Path| wsv_core::fsutil::posix(path);
        vec![
            ("Data folder".into(), p(&self.cfg().data_dir)),
            (
                "Settings file".into(),
                p(&wsv_core::settings::path(&self.cfg())),
            ),
            (
                "Supervisor log".into(),
                p(&supervisor::log_file(&self.cfg())),
            ),
        ]
    }

    fn config_files(&self, kind: ServiceKind) -> Vec<ConfigEntry> {
        service::config_files(&self.cfg(), kind)
    }

    fn document_root(&self) -> Option<RootInfo> {
        Some(site::root::info(&self.cfg()))
    }

    fn set_document_root(&self, path: Option<&str>) -> Result<Done, Error> {
        let change = site::root::set(&self.cfg(), path.map(Path::new))?;
        if !change.unchanged {
            self.reload();
        }
        Ok(Done {
            notes: site::root::notes(&change),
            message: change.message,
            ..Done::default()
        })
    }

    fn password_state(&self) -> PasswordState {
        secrets::password_state(&self.cfg())
    }

    fn set_mysql_password(&self, new: &str, current: Option<&str>) -> Result<Done, Error> {
        let cfg = &self.cfg();
        let change = secrets::set_mysql_root(cfg, new, current)?;
        let mut notes = vec![
            match change {
                secrets::ServerChange::Verified => "Verified: MySQL accepts it.",
                secrets::ServerChange::Changed => "MySQL's root password was changed to it.",
                secrets::ServerChange::NotRunning => {
                    "MySQL isn't running, so it wasn't checked: start MySQL and store it again if sites can't connect."
                }
            }
            .to_owned(),
        ];
        if cfg.var(secrets::MYSQL_ROOT_ENV).is_some() {
            notes.push(format!(
                "{} is set and wins over the stored password: remove it to use this one.",
                secrets::MYSQL_ROOT_ENV
            ));
        }
        Ok(Done {
            message: "MySQL root password stored in the Windows Credential Manager.".to_owned(),
            notes,
            keep: change == secrets::ServerChange::NotRunning,
            ..Done::default()
        })
    }

    fn forget_mysql_password(&self) -> Result<Done, Error> {
        Ok(Done::new(if secrets::delete_password(&self.cfg())? {
            "Stored MySQL root password deleted. MySQL keeps its password; wsv asks for it when needed."
        } else {
            "No stored MySQL root password found."
        }))
    }

    fn ca_status(&self) -> Result<CaStatus, Error> {
        wsv_core::certs::ca_status(&self.cfg())
    }

    fn trust_ca(&self, trust: bool) -> Result<Done, Error> {
        let cfg = &self.cfg();
        let report = if trust {
            wsv_core::certs::trust_ca(cfg)?
        } else {
            wsv_core::certs::untrust_ca(cfg)?
        };
        if !report.ok() {
            return Err(Error::new(report.message));
        }
        let mut notes = Vec::new();
        if report.created {
            notes.push("Made wsv's local certificate authority for HTTPS sites.".to_owned());
        }
        if trust {
            notes.push(wsv_core::certs::browser_note(&report.cert));
        }
        Ok(Done {
            message: report.message,
            notes,
            ..Done::default()
        })
    }

    fn site_info(&self, name: &str) -> Result<SiteDetails, Error> {
        site::info(&self.cfg(), name)
    }

    fn open_in_editor(&self, path: &Path) -> Result<(), Error> {
        // VS Code's command is a batch file on the PATH (`code.cmd`); Rust
        // quotes the folder for cmd.exe when it runs one.
        let code = std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths)
            .map(|dir| dir.join("code.cmd"))
            .find(|p| p.is_file())
            .ok_or_else(|| {
                Error::new("VS Code's `code` command isn't on the PATH.").hint(
                    "In VS Code: Ctrl+Shift+P, \"Shell Command: Install 'code' command in PATH\"",
                )
            })?;
        let mut cmd = std::process::Command::new(code);
        cmd.arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        wsv_core::platform::hide_window(&mut cmd)
            .spawn()
            .map(drop)
            .map_err(|e| Error::new(format!("Could not start VS Code: {e}")))
    }

    fn act(&self, kind: ServiceKind, action: Action, r: &dyn Reporter) -> Result<Done, Error> {
        let control = match action {
            Action::Start => Control::Start,
            Action::Stop => Control::Stop,
            Action::Restart => Control::Restart,
        };
        // As a client of the supervisor, if one runs (hold, then want).
        let outcome = supervisor::control(&self.cfg(), kind, control, r)?;
        let mut notes: Vec<String> = outcome.message.lines().skip(1).map(str::to_owned).collect();
        // As `wsv stack start`: a new supervisor keeps what runs then.
        if action != Action::Stop {
            match self.auto_start() {
                Some(Ok(done)) => notes.push(done.message),
                Some(Err(e)) => r.warn(&format!(
                    "Could not start the supervisor (wsvd): {}",
                    e.message
                )),
                None => {}
            }
        }
        Ok(Done {
            message: outcome
                .message
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
            notes,
            ..Done::default()
        })
    }

    fn test_nginx(&self) -> Result<String, Error> {
        service::Nginx::new(&self.cfg()).test_config()
    }

    fn log_files(&self, kind: ServiceKind) -> Vec<LogFile> {
        logs::log_files(&self.cfg(), kind)
    }

    fn tail(&self, path: &Path) -> std::io::Result<Tail> {
        logs::tail(path, LOG_TAIL_BYTES, LOG_TAIL_LINES)
    }

    fn versions(&self) -> Result<Vec<StackVersions>, Error> {
        let catalog = self.catalog()?;
        Ok(ServiceKind::ALL
            .iter()
            .map(|&k| versions::list(&self.cfg(), catalog, k))
            .collect())
    }

    fn check_update(&self) -> Result<Found, Error> {
        update::check()
    }

    fn can_update(&self) -> Result<(), Error> {
        update::installation().map(|_| ())
    }

    fn prepare_update(&self, wanted: Option<&Offer>) -> Result<(), Error> {
        // A copy that can't update itself has no use for a download, and
        // leaves an installed copy's alone.
        update::installation()?;
        update::prepare(&self.cfg(), wanted)
    }

    fn install_update(&self, offer: &Offer, r: &dyn Reporter) -> Result<Done, Error> {
        update::install(&self.cfg(), offer, r)?;
        Ok(Done::new(format!(
            "wsv {} is installed: restarting.",
            offer.version
        )))
    }

    fn outdated(&self, kind: ServiceKind) -> Result<Freshness, Error> {
        let catalog = self.catalog()?;
        let mut found = upstream::check(&self.cfg(), catalog, &[kind]);
        found
            .pop()
            .ok_or_else(|| Error::new("No result from the release check."))
    }

    fn install(&self, kind: ServiceKind, version: &str, r: &dyn Reporter) -> Result<Done, Error> {
        // Pressing Install on a version means "this one, active": the CLI's
        // `--force`, which upgrades or switches from the active one.
        let opts = InstallOptions {
            version: Some(version.to_owned()),
            force: true,
            system: false,
            no_activate: false,
        };
        let report = installer::install(&self.cfg(), self.catalog()?, kind, &opts, r)?;
        Ok(Done {
            message: report.message,
            notes: report.notes,
            ..Done::default()
        })
    }

    fn install_only(
        &self,
        kind: ServiceKind,
        version: &str,
        r: &dyn Reporter,
    ) -> Result<Done, Error> {
        let opts = InstallOptions {
            version: Some(version.to_owned()),
            force: false,
            system: false,
            no_activate: true,
        };
        let report = installer::install(&self.cfg(), self.catalog()?, kind, &opts, r)?;
        Ok(Done {
            message: report.message,
            notes: report.notes,
            ..Done::default()
        })
    }

    fn use_version(
        &self,
        kind: ServiceKind,
        version: &str,
        r: &dyn Reporter,
    ) -> Result<Done, Error> {
        let report = versions::use_version(&self.cfg(), self.catalog()?, kind, Some(version), r)?;
        Ok(Done {
            message: report.message,
            notes: report.notes,
            ..Done::default()
        })
    }

    fn upgrade_warning(&self, kind: ServiceKind, version: &str) -> Option<UpgradeWarning> {
        installer::upgrade_warning(&self.cfg(), kind, version)
    }

    fn sites(&self) -> Result<(String, Vec<SiteSummary>), Error> {
        let list = site::list(&self.cfg())?;
        Ok((wsv_core::fsutil::posix(&list.document_root), list.sites))
    }

    fn has_root_password(&self) -> bool {
        secrets::mysql_root_password(&self.cfg()).is_some()
    }

    fn wordpress_releases(&self) -> Result<Vec<Release>, Error> {
        wordpress::releases()
    }

    fn check_site(&self, name: &str, path: Option<&str>, domain: Option<&str>) -> SiteCheck {
        let c = site::check_placement(&self.cfg(), name, path.map(Path::new), domain);
        SiteCheck {
            name: c.name.err().map(|e| e.message),
            path: c
                .path
                .map(|(p, origin)| {
                    (
                        wsv_core::fsutil::posix(&p),
                        origin == site::FolderOrigin::Existing,
                    )
                })
                .map_err(|e| e.message),
            domain: c.domain.map_err(|e| e.message),
        }
    }

    fn check_source(&self, source: &StartFrom) -> Result<SourceInfo, String> {
        site::check_source(&source_options(source))
            .map(|c| SourceInfo {
                archive: c.kind != site::SourceKind::Folder,
                wpress: c.kind == site::SourceKind::Wpress,
                dump: c.dump.as_deref().map(wsv_core::fsutil::posix),
                version: c.version,
            })
            .map_err(|e| e.message)
    }

    fn php_versions(&self) -> Vec<PhpChoice> {
        site::php_choices(&self.cfg())
    }

    fn set_php(&self, name: &str, php: Option<Minor>, r: &dyn Reporter) -> Result<Done, Error> {
        let plan = site::php_plan(&self.cfg(), name)?;
        let report = site::set_php(&self.cfg(), &plan, php, r)?;
        let what = php_note(report.php, report.php_version.as_deref());
        if report.unchanged {
            return Ok(Done::new(format!("{} already runs on {what}", report.name)));
        }
        let mut notes = report.php_pools.clone();
        notes.extend(report.nginx.as_ref().map(|s| s.message.clone()));
        Ok(Done {
            message: format!("{} runs on {what}", report.name),
            notes,
            ..Done::default()
        })
    }

    fn create_site(&self, s: &NewSite, r: &dyn Reporter) -> Result<Done, Error> {
        let cfg = &self.cfg();
        site::preflight_create(
            cfg,
            &s.name,
            s.path.as_deref().map(Path::new),
            s.domain.as_deref(),
        )?;
        if let Some(src) = &s.source {
            site::check_source(&source_options(src))?;
        } else {
            wordpress::validate_version(&s.wp_version)?;
        }
        if let Some(i) = &s.install {
            site::validate_admin_user(&i.admin_user)?;
            site::validate_email(&i.admin_email)?;
        }
        let root_password = self.root_password(s.root_password.as_deref())?;
        if s.save_password && s.root_password.is_some() {
            // Only once it works: a wrong password must not be kept.
            service::mysql_client::test_connection(cfg, &root_password)?;
            if let Err(e) = secrets::store_password(cfg, &root_password) {
                r.warn(&e.message);
            }
        }
        let opts = CreateOptions {
            name: s.name.clone(),
            root_password,
            wp_version: s.source.is_none().then(|| s.wp_version.clone()),
            file_access: s.file_access,
            path: s.path.as_ref().map(PathBuf::from),
            domain: s.domain.clone(),
            https: s.https,
            install: s.install.clone(),
            hosts: if s.add_hosts {
                HostsMode::Edit { elevate: true }
            } else {
                HostsMode::Skip
            },
            source: s.source.as_ref().map(source_options),
            php: s.php,
        };
        let report = site::create(cfg, &opts, r)?;
        let kept = match report.folder {
            site::FolderOrigin::Created => "",
            site::FolderOrigin::Existing => " (your folder: kept when the site is deleted)",
        };
        // A generated password is in `Done::login`.
        let mut notes: Vec<String> = report
            .admin_user
            .iter()
            .map(|user| format!("WordPress admin: {user}"))
            .collect();
        notes.extend([
            format!("Folder: {}{kept}", wsv_core::fsutil::posix(&report.path)),
            format!(
                "Database: {} (user {}, host {})",
                report.db_name, report.db_user, report.db_host
            ),
            report.hosts.message.clone(),
            report.nginx.message.clone(),
        ]);
        if let Some(c) = &report.certificate {
            notes.push(format!("HTTPS certificate: {}", wsv_core::fsutil::posix(c)));
        }
        notes.extend(ca_notes(report.ca.as_ref()));
        if let Some(v) = &report.wordpress_version {
            let updates = if report.auto_update_core {
                ""
            } else {
                " (core auto-updates off)"
            };
            notes.push(format!("WordPress {v}{updates}"));
        }
        notes.push(php_note(report.php, report.php_version.as_deref()));
        notes.extend(report.php_pools.iter().cloned());
        notes.push(format!("PHP file access: {}", report.file_access.label()));
        if let Some(src) = &report.source {
            notes.push(format!(
                "Started from: {} {}",
                src.kind.label(),
                wsv_core::fsutil::posix(&src.from)
            ));
            notes.push(format!(
                "Database imported from {}: {} became {} in {} value(s).",
                src.dump, src.old_url, report.url, src.stats.values_changed
            ));
            if src.config == "written" {
                notes.push("wp-config.php was written new from wp-config-sample.php.".to_owned());
            }
        }
        notes.extend(report.install_note.clone());
        notes.push(report.next_step.clone());
        Ok(Done {
            message: format!("Site {} created: {}", report.name, report.url),
            notes: notes.into_iter().filter(|n| !n.is_empty()).collect(),
            // Only for a WordPress that was installed with it.
            login: report
                .admin_password
                .or_else(|| {
                    (report.installed && s.generated_password)
                        .then(|| s.install.as_ref().map(|i| i.admin_password.clone()))
                        .flatten()
                })
                .map(|password| NewLogin {
                    user: report.admin_user.clone().unwrap_or_default(),
                    password,
                }),
            // A CA still to trust: until dismissed.
            keep: report.ca.as_ref().is_some_and(|c| !c.ok()),
        })
    }

    fn delete_site(
        &self,
        name: &str,
        root_password: Option<&str>,
        remove_hosts: bool,
        r: &dyn Reporter,
    ) -> Result<Done, Error> {
        let cfg = &self.cfg();
        let plan = site::delete_plan(cfg, name)?;
        site::preflight_delete(cfg)?;
        let password = self.root_password(root_password)?;
        let hosts = if remove_hosts {
            HostsMode::Edit { elevate: true }
        } else {
            HostsMode::Skip
        };
        let report = site::delete(cfg, &plan, &password, hosts, r)?;
        let mut notes = vec![
            report.nginx_config.message.clone(),
            report.hosts.message.clone(),
            report.directory.message.clone(),
        ];
        notes.extend(report.nginx_reload.as_ref().map(|s| s.message.clone()));
        Ok(Done {
            message: format!("Site {} deleted.", report.name),
            notes: notes.into_iter().filter(|n| !n.is_empty()).collect(),
            ..Done::default()
        })
    }

    fn set_https(
        &self,
        name: &str,
        on: bool,
        root_password: Option<&str>,
        r: &dyn Reporter,
    ) -> Result<Done, Error> {
        let cfg = &self.cfg();
        let plan = site::https_plan(cfg, name)?;
        let password = if plan.wordpress && plan.https != on {
            Some(self.root_password(root_password)?)
        } else {
            None
        };
        let report = site::set_https(cfg, &plan, on, password.as_deref(), r)?;
        let state = if on { "on" } else { "off" };
        if report.unchanged {
            return Ok(Done::new(format!(
                "HTTPS is already {state} for {}: {}",
                report.name, report.url
            )));
        }
        let mut notes = Vec::new();
        if let Some(c) = &report.certificate {
            notes.push(format!("HTTPS certificate: {}", wsv_core::fsutil::posix(c)));
        }
        notes.extend(ca_notes(report.ca.as_ref()));
        if let Some(n) = report.replaced {
            notes.push(format!(
                "Address changed in {n} database value(s): settings, links in posts, serialized options."
            ));
        }
        notes.extend(report.nginx.as_ref().map(|s| s.message.clone()));
        Ok(Done {
            message: format!("HTTPS {state} for {}: {}", report.name, report.url),
            notes,
            ..Done::default()
        })
    }
}

/// "PHP 8.3.37 (pinned to 8.3)", "PHP 8.6.0 (the active version)".
pub fn php_note(pin: Option<Minor>, version: Option<&str>) -> String {
    match (pin, version) {
        (Some(m), Some(v)) => format!("PHP {v} (pinned to {m})"),
        (Some(m), None) => format!("PHP {m} (not installed)"),
        (None, Some(v)) => format!("PHP {v} (the active version)"),
        (None, None) => "the active PHP version".to_owned(),
    }
}

fn source_options(s: &StartFrom) -> site::SourceOptions {
    site::SourceOptions {
        from: PathBuf::from(&s.from),
        sql: s.sql.as_ref().map(PathBuf::from),
    }
}

/// What a running job has reported, shared between the worker thread
/// (writing through [`JobReporter`]) and the UI (reading it a few times a
/// second).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// The current step, e.g. "Downloading PHP 8.6.0".
    pub step: String,
    /// A measured task: its label, how far along, out of how much.
    pub task: Option<(String, u64, Option<u64>)>,
    pub warnings: Vec<String>,
}

impl Progress {
    /// 0.0 to 1.0 when the size of the current task is known.
    pub fn fraction(&self) -> Option<f32> {
        let (_, done, total) = self.task.as_ref()?;
        let total = (*total).filter(|t| *t > 0)?;
        Some((*done as f64 / total as f64).clamp(0.0, 1.0) as f32)
    }
}

#[derive(Clone, Default)]
pub struct JobReporter(pub Arc<Mutex<Progress>>);

impl JobReporter {
    fn with(&self, f: impl FnOnce(&mut Progress)) {
        if let Ok(mut p) = self.0.lock() {
            f(&mut p);
        }
    }

    pub fn snapshot(&self) -> Progress {
        self.0.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

impl Reporter for JobReporter {
    /// The page asked before it started the job (`upgrade_warning`).
    fn confirm_upgrade(&self, _: &UpgradeWarning) -> Result<(), Error> {
        Ok(())
    }

    fn step(&self, message: &str) {
        self.with(|p| message.clone_into(&mut p.step));
    }

    fn warn(&self, message: &str) {
        self.with(|p| p.warnings.push(message.to_owned()));
    }

    fn progress_start(&self, label: &str, total: Option<u64>) {
        self.with(|p| p.task = Some((label.to_owned(), 0, total)));
    }

    fn progress_advance(&self, amount: u64) {
        self.with(|p| {
            if let Some((_, done, _)) = &mut p.task {
                *done += amount;
            }
        });
    }

    fn progress_end(&self) {
        self.with(|p| p.task = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reporter_tracks_progress() {
        let r = JobReporter::default();
        r.step("Downloading PHP 8.6.0");
        r.progress_start("php-8.6.0.zip", Some(200));
        r.progress_advance(50);
        r.progress_advance(50);
        let p = r.snapshot();
        assert_eq!(p.step, "Downloading PHP 8.6.0");
        assert_eq!(p.fraction(), Some(0.5));
        r.warn("careful");
        r.progress_end();
        let p = r.snapshot();
        assert_eq!(p.fraction(), None);
        assert_eq!(p.warnings, ["careful"]);
    }

    #[test]
    fn unknown_size_has_no_fraction() {
        let r = JobReporter::default();
        r.progress_start("extracting", None);
        r.progress_advance(10);
        assert_eq!(r.snapshot().fraction(), None);
        r.progress_start("empty", Some(0));
        assert_eq!(r.snapshot().fraction(), None);
    }
}
