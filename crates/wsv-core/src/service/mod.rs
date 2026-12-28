//! Services wsv manages, behind one trait so the CLI and GUI treat them alike.

pub mod def;
mod generic;
mod mysql;
pub mod mysql_client;
mod nginx;
pub mod nginx_conf;
mod php;
pub mod php_fpm;
mod php_ini;
pub mod php_pool;
pub mod probe;
pub mod watchdog;

pub use def::ServiceDef;
pub use generic::Generic;
pub use mysql::{Greeting, Mysql, ensure_loopback, mysqld_option, parse_greeting};
pub use nginx::Nginx;
pub use php::Php;
pub use php_fpm::PhpFpm;

use crate::config::Config;
use crate::error::{Error, Result};
use crate::install::UpgradeWarning;
use crate::platform;
use crate::process::{ProcessInfo, Snapshot};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::SystemTime;

/// The services wsv manages. Everything about one lives in its
/// [`ServiceDef`] (`kind.def()`), in the same order as this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceKind {
    Nginx,
    Php,
    Mysql,
    Redis,
    Valkey,
    Mailpit,
}

impl ServiceKind {
    pub const COUNT: usize = 6;
    /// Display order.
    pub const ALL: [Self; Self::COUNT] = [
        Self::Nginx,
        Self::Php,
        Self::Mysql,
        Self::Redis,
        Self::Valkey,
        Self::Mailpit,
    ];
    /// Backends before the web server that depends on them.
    pub const START_ORDER: [Self; Self::COUNT] = [
        Self::Mysql,
        Self::Redis,
        Self::Valkey,
        Self::Mailpit,
        Self::Php,
        Self::Nginx,
    ];
    /// Web server first, so it stops taking requests.
    pub const STOP_ORDER: [Self; Self::COUNT] = [
        Self::Nginx,
        Self::Php,
        Self::Mailpit,
        Self::Valkey,
        Self::Redis,
        Self::Mysql,
    ];

    pub fn def(self) -> &'static ServiceDef {
        &def::DEFS[self as usize]
    }

    /// Identifier used on the command line and in paths: "nginx", "php", ...
    pub fn id(self) -> &'static str {
        self.def().id
    }

    /// Human name of the running service: "Nginx", "PHP FastCGI", "MySQL".
    pub fn display_name(self) -> &'static str {
        self.def().display_name
    }

    /// Human name of the installed software: "Nginx", "PHP", "MySQL".
    pub fn stack_name(self) -> &'static str {
        self.def().stack_name
    }

    /// Part of "all services" whether installed or not (Nginx, PHP, MySQL).
    pub fn is_core(self) -> bool {
        self.def().core
    }

    /// "nginx, php, mysql, redis, valkey, mailpit"
    pub fn id_list() -> String {
        Self::ALL.map(Self::id).join(", ")
    }
}

/// What "all services" means: the core ones, plus each optional service
/// (Redis, Valkey, Mailpit) that is installed. Keeps `order`.
pub fn default_set(cfg: &Config, order: &[ServiceKind]) -> Vec<ServiceKind> {
    order
        .iter()
        .copied()
        .filter(|&k| k.is_core() || is_installed(cfg, k))
        .collect()
}

/// What starting "all" starts out of `kinds`: each one, except a service
/// that yields to another one in the list ([`ServiceDef::yields_to`]: Redis
/// with Valkey installed too, as both serve port 6379). Keeps the order.
pub fn startable(kinds: &[ServiceKind]) -> Vec<ServiceKind> {
    kinds
        .iter()
        .copied()
        .filter(|k| {
            k.def()
                .yields_to
                .is_none_or(|other| !kinds.contains(&other))
        })
        .collect()
}

/// Whether the active install of `kind` has its program.
pub fn is_installed(cfg: &Config, kind: ServiceKind) -> bool {
    cfg.stack(kind)
        .install
        .join(kind.def().process_path())
        .is_file()
}

/// A file or folder that configures a service, for the user to open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigEntry {
    /// "nginx.conf", "Site configs", "Install folder".
    pub label: &'static str,
    pub path: PathBuf,
    pub folder: bool,
}

/// The files that configure `kind` (the active install's), then its folders:
/// what a user edits to tune it. Entries that don't exist are left out.
pub fn config_files(cfg: &Config, kind: ServiceKind) -> Vec<ConfigEntry> {
    let stack = cfg.stack(kind);
    let install = &stack.install;
    let file = |label, path: PathBuf| ConfigEntry {
        label,
        path,
        folder: false,
    };
    let mut list = match kind {
        ServiceKind::Nginx => vec![
            file("nginx.conf", install.join("conf").join("nginx.conf")),
            ConfigEntry {
                label: "Site configs",
                path: stack.config_dir.clone(),
                folder: true,
            },
        ],
        ServiceKind::Php => {
            let mut v = vec![file("php.ini", install.join("php.ini"))];
            if platform::PHP_FPM {
                v.push(file("php-fpm.conf", install.join("php-fpm.conf")));
            }
            v
        }
        ServiceKind::Mysql => vec![file("my.ini", install.join("my.ini"))],
        _ => kind
            .def()
            .run
            .and_then(|r| r.config)
            .map(|c| file(c.file, install.join(c.file)))
            .into_iter()
            .collect(),
    };
    list.push(ConfigEntry {
        label: "Install folder",
        path: install.clone(),
        folder: true,
    });
    list.retain(|e| {
        if e.folder {
            e.path.is_dir()
        } else {
            e.path.is_file()
        }
    });
    list
}

impl fmt::Display for ServiceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for ServiceKind {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|k| k.id().eq_ignore_ascii_case(s))
            .ok_or_else(|| {
                Error::new(format!("Unknown stack: {s}"))
                    .hint(format!("Available stacks: {}", Self::id_list()))
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Processes up and every port accepting connections.
    Running,
    /// Processes up but not (fully) serving, e.g. a port is closed.
    Degraded,
    Stopped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortStatus {
    pub port: u16,
    pub listening: bool,
    /// Processes listening on it (ours or not).
    pub pids: Vec<u32>,
}

/// Also read back: the supervisor sends it to the GUI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub service: ServiceKind,
    pub state: State,
    /// Active version (from the `.wsv-version` marker).
    pub version: Option<String>,
    pub install_path: PathBuf,
    pub installed: bool,
    pub pids: Vec<u32>,
    pub ports: Vec<PortStatus>,
    pub uptime_secs: Option<u64>,
    /// PHP only: the watchdog that restarts crashed workers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watchdog_pids: Option<Vec<u32>>,
    /// MySQL only: version from the server's protocol greeting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    /// MySQL only: the OS service running it, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os_service: Option<String>,
    /// The service's web interface (Mailpit), e.g. `http://127.0.0.1:8025`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The same program running from another install (never touched by wsv).
    pub foreign: Vec<ProcessInfo>,
    /// Problems worth showing, e.g. "port 80 is used by httpd.exe (PID 7)".
    pub issues: Vec<String>,
    /// PHP only: the pools of pinned PHP versions other than the active one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pools: Vec<PoolStatus>,
}

/// One PHP pool besides the default one: a pinned minor version that is not
/// the active version, run from its versioned folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolStatus {
    /// The minor version, e.g. "8.3".
    pub php: php_pool::Minor,
    /// The release that runs it, e.g. "8.3.37" (None: not installed).
    pub version: Option<String>,
    pub install_path: Option<PathBuf>,
    pub state: State,
    pub pids: Vec<u32>,
    /// Windows: the pool's own watchdog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watchdog_pids: Option<Vec<u32>>,
    pub ports: Vec<PortStatus>,
    pub uptime_secs: Option<u64>,
    /// The sites pinned to it (none: a leftover pool, stopped by the next
    /// start or by the site change that made it unused).
    pub sites: Vec<String>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    Started,
    AlreadyRunning,
    Stopped,
    NotRunning,
    Restarted,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub outcome: OutcomeKind,
    pub message: String,
}

impl Outcome {
    pub fn new(outcome: OutcomeKind, message: impl Into<String>) -> Self {
        Self {
            outcome,
            message: message.into(),
        }
    }
}

/// Where progress goes while a service starts or stops. The CLI prints it;
/// the GUI can show it; `--json` collects warnings.
pub trait Reporter: Sync {
    /// A step that is about to happen, e.g. "Starting MySQL".
    fn step(&self, message: &str);
    /// Something the user should know, though the action goes on.
    fn warn(&self, message: &str);
    /// Detail worth showing, e.g. "Download URL: ...".
    fn note(&self, _message: &str) {}
    /// A measurable task begins (`total` in bytes or items, if known).
    /// Called from one thread; `advance` may come from several.
    fn progress_start(&self, _label: &str, _total: Option<u64>) {}
    fn progress_advance(&self, _amount: u64) {}
    fn progress_end(&self) {}
    /// Whether to go on with an upgrade that can't be undone (`Err`: no).
    /// Nobody to ask means no.
    fn confirm_upgrade(&self, warning: &UpgradeWarning) -> Result<()> {
        Err(warning.refusal())
    }
}

/// A reporter that discards everything.
pub struct Silent;

impl Reporter for Silent {
    fn step(&self, _: &str) {}
    fn warn(&self, _: &str) {}
}

pub trait Service: Sync {
    fn kind(&self) -> ServiceKind;
    /// Status from a snapshot taken by the caller (one per command).
    fn status(&self, snap: &Snapshot) -> ServiceStatus;
    fn start(&self, r: &dyn Reporter) -> Result<Outcome>;
    fn stop(&self, r: &dyn Reporter) -> Result<Outcome>;
    fn restart(&self, r: &dyn Reporter) -> Result<Outcome> {
        r.step(&format!("Restarting {}", self.kind().display_name()));
        self.stop(r)?;
        self.start(r)?;
        Ok(Outcome::new(
            OutcomeKind::Restarted,
            format!("{} restarted.", self.kind().display_name()),
        ))
    }
}

pub fn get(kind: ServiceKind, cfg: &Config) -> Box<dyn Service + '_> {
    match kind {
        ServiceKind::Nginx => Box::new(Nginx::new(cfg)),
        ServiceKind::Php if platform::PHP_FPM => Box::new(PhpFpm::new(cfg)),
        ServiceKind::Php => Box::new(Php::new(cfg)),
        ServiceKind::Mysql => Box::new(Mysql::new(cfg)),
        // Defined entirely by data (`def.rs`).
        ServiceKind::Redis | ServiceKind::Valkey | ServiceKind::Mailpit => {
            Box::new(Generic::new(cfg, kind).expect("data-driven services have a run spec"))
        }
    }
}

/// After a site's PHP version changed (create, `site php`, delete), before
/// Nginx reloads: start the pools of pinned versions that should run. Only
/// while PHP runs; a stopped PHP starts them all on start. Returns a line
/// per pool started.
pub fn start_php_pools(cfg: &Config, r: &dyn Reporter) -> Result<Vec<String>> {
    if platform::PHP_FPM {
        PhpFpm::new(cfg).sync_pools(false, r)
    } else {
        Php::new(cfg).sync_pools(false, r)
    }
}

/// After Nginx reloaded (its new workers route elsewhere): stop the pools no
/// site uses any more. Returns a line per pool stopped.
pub fn stop_unused_php_pools(cfg: &Config, r: &dyn Reporter) -> Result<Vec<String>> {
    if platform::PHP_FPM {
        PhpFpm::new(cfg).sync_pools(true, r)
    } else {
        Php::new(cfg).sync_pools(true, r)
    }
}

/// Status of several services from one snapshot, checked in parallel.
pub fn status_of(cfg: &Config, kinds: &[ServiceKind]) -> Result<Vec<ServiceStatus>> {
    let snap = Snapshot::capture()?;
    let services: Vec<_> = kinds.iter().map(|&k| get(k, cfg)).collect();
    Ok(std::thread::scope(|s| {
        let handles: Vec<_> = services
            .iter()
            .map(|svc| s.spawn(|| svc.status(&snap)))
            .collect();
        handles
            .into_iter()
            .zip(&services)
            .map(|(h, svc)| h.join().unwrap_or_else(|_| broken_status(svc.kind(), cfg)))
            .collect()
    }))
}

fn broken_status(kind: ServiceKind, cfg: &Config) -> ServiceStatus {
    let mut st = empty_status(kind, &cfg.stack(kind).install);
    st.issues.push("Status check failed unexpectedly.".into());
    st
}

fn empty_status(kind: ServiceKind, install: &Path) -> ServiceStatus {
    ServiceStatus {
        service: kind,
        state: State::Stopped,
        version: None,
        install_path: install.to_path_buf(),
        installed: false,
        pids: Vec::new(),
        ports: Vec::new(),
        uptime_secs: None,
        watchdog_pids: None,
        server_version: None,
        os_service: None,
        url: None,
        foreign: Vec::new(),
        issues: Vec::new(),
        pools: Vec::new(),
    }
}

/// The parts of a status every service shares: processes, ports, uptime.
fn base_status(
    kind: ServiceKind,
    install: &Path,
    exe: &Path,
    stem: &str,
    ports: &[u16],
    snap: &Snapshot,
) -> ServiceStatus {
    let mut st = empty_status(kind, install);
    st.installed = exe.is_file();
    st.version = read_version_marker(install);
    let managed = snap.managed(stem, install);
    st.pids = managed.iter().map(|p| p.pid).collect();
    st.uptime_secs = uptime(managed.iter().filter_map(|p| p.started));
    st.foreign = snap.foreign(stem, install).into_iter().cloned().collect();
    st.ports = ports
        .iter()
        .map(|&port| {
            let pids = snap.listener_pids(port);
            PortStatus {
                port,
                listening: !pids.is_empty(),
                pids,
            }
        })
        .collect();
    let all_open = st.ports.iter().all(|p| p.listening);
    st.state = match (st.pids.is_empty(), all_open) {
        (true, _) => State::Stopped,
        (false, true) => State::Running,
        (false, false) => State::Degraded,
    };
    for port in &st.ports {
        if !port.listening && !st.pids.is_empty() {
            st.issues
                .push(format!("Port {} is not listening.", port.port));
        }
        // Another program holds our port: we can't start until it's gone.
        // The same program from another install is already reported in
        // `foreign` (one line per install), so it isn't repeated here.
        let others: Vec<String> = port
            .pids
            .iter()
            .filter(|pid| !st.pids.contains(pid))
            .filter(|pid| !st.foreign.iter().any(|f| f.pid == **pid))
            .map(|&pid| describe_pid(snap, pid))
            .collect();
        if !others.is_empty() && st.pids.is_empty() {
            st.issues.push(format!(
                "Port {} is in use by {}.",
                port.port,
                others.join(", ")
            ));
        }
    }
    st
}

fn uptime(starts: impl Iterator<Item = SystemTime>) -> Option<u64> {
    let earliest = starts.min()?;
    SystemTime::now()
        .duration_since(earliest)
        .ok()
        .map(|d| d.as_secs())
}

/// The version marker wsv writes into an install folder.
pub const VERSION_FILE: &str = ".wsv-version";

pub fn read_version_marker(install: &Path) -> Option<String> {
    std::fs::read_to_string(install.join(VERSION_FILE))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// "httpd.exe (PID 7) C:\Apache\bin\httpd.exe", using the snapshot when the
/// process is one wsv knows, else asking the OS.
pub fn describe_pid(snap: &Snapshot, pid: u32) -> String {
    if let Some(p) = snap.by_pid(pid) {
        return p.describe();
    }
    if pid == 4 && cfg!(windows) {
        return "System (PID 4: http.sys, e.g. IIS or another Windows web service)".into();
    }
    // The port table names no owner we may see (Linux: another user's socket)
    if pid == 0 {
        return "another user's program, e.g. a system service".into();
    }
    ProcessInfo::from(platform::describe_pid(pid)).describe()
}

/// Foreign processes, one line per executable:
/// `C:\other\nginx.exe (PIDs 12, 13)`. An install usually runs several
/// processes (Nginx's master and worker, PHP's workers).
pub fn describe_installs(procs: &[ProcessInfo]) -> Vec<String> {
    let mut groups: Vec<(String, Vec<u32>)> = Vec::new();
    for p in procs {
        let key = match &p.path {
            Some(path) => path.display().to_string(),
            None if p.other_user => format!("{} run by another user", p.name),
            None => p.name.clone(),
        };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, pids)) => pids.push(p.pid),
            None => groups.push((key, vec![p.pid])),
        }
    }
    groups
        .into_iter()
        .map(|(key, pids)| {
            let list = pids
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let word = if pids.len() == 1 { "PID" } else { "PIDs" };
            format!("{key} ({word} {list})")
        })
        .collect()
}

/// One line per process, for messages.
pub fn describe_all(procs: &[&ProcessInfo]) -> String {
    procs
        .iter()
        .map(|p| p.describe())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Who listens on `ports` right now, or `None` if all are free.
fn port_owners(ports: &[u16]) -> Result<Option<String>> {
    let snap = Snapshot::capture()?;
    let busy: Vec<String> = ports
        .iter()
        .filter(|&&p| snap.is_listening(p))
        .map(|&p| {
            let owners: Vec<String> = snap
                .listener_pids(p)
                .into_iter()
                .map(|pid| describe_pid(&snap, pid))
                .collect();
            format!("{p} ({})", owners.join(", "))
        })
        .collect();
    Ok((!busy.is_empty()).then(|| busy.join("; ")))
}

#[cfg(test)]
mod config_files_tests {
    use super::*;

    #[test]
    fn lists_what_exists_files_first() {
        let base = std::env::temp_dir().join(format!("wsv-config-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let tools = base.join("mysql");
        let install = tools.join("mysql-default");
        std::fs::create_dir_all(&install).unwrap();
        let t = tools.to_string_lossy().into_owned();
        let cfg = Config::from_lookup(std::collections::HashMap::new(), move |k| {
            (k == "MYSQL_PATH").then(|| t.clone())
        });
        // No my.ini yet: only the folder.
        let labels = |cfg: &Config| -> Vec<&str> {
            config_files(cfg, ServiceKind::Mysql)
                .iter()
                .map(|e| e.label)
                .collect()
        };
        assert_eq!(labels(&cfg), ["Install folder"]);
        std::fs::write(install.join("my.ini"), "[mysqld]\n").unwrap();
        assert_eq!(labels(&cfg), ["my.ini", "Install folder"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
