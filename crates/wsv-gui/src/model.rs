//! What the screens show, as plain values: converted from `wsv-core`'s
//! reports, compared by value (so an unchanged poll wakes nothing), and
//! formatted here, where `cargo test` reaches them without an engine.

use std::time::Duration;
use wsv_core::ServiceKind;
use wsv_core::service::{ServiceStatus, State};
use wsv_core::site::SiteSummary;
use wsv_core::supervisor::{Info, Level};
use wsv_core::versions::{ActiveState, StackVersions};

/// One service in the sidebar, on the Overview and in the tray.
#[derive(Debug, Clone, PartialEq)]
pub struct Svc {
    pub kind: ServiceKind,
    pub state: State,
    pub version: Option<String>,
    pub installed: bool,
    pub ports: Vec<u16>,
    pub pids: Vec<u32>,
    pub uptime_secs: Option<u64>,
    /// Problems and notes, one line each.
    pub issues: Vec<String>,
    /// Label and value rows for the details line.
    pub details: Vec<(String, String)>,
    /// The web interface (Mailpit).
    pub url: Option<String>,
    /// The active version's folder.
    pub path: String,
    /// PHP: the pools of pinned versions (minor, e.g. "8.3") and their state.
    pub pools: Vec<(String, State)>,
}

impl From<&ServiceStatus> for Svc {
    fn from(s: &ServiceStatus) -> Self {
        let mut details = Vec::new();
        if let Some(v) = &s.server_version {
            details.push(("Server".into(), format!("MySQL {v}")));
        }
        if let Some(svc) = &s.os_service {
            details.push(("Windows service".into(), svc.clone()));
        }
        if let Some(w) = &s.watchdog_pids {
            let value = if w.is_empty() {
                "not running".into()
            } else {
                join(w)
            };
            details.push(("Watchdog".into(), value));
        }
        // PHP: the pools of pinned versions, one row each.
        for p in &s.pools {
            let state = match p.state {
                State::Running => "running",
                State::Degraded => "degraded",
                State::Stopped => "stopped",
            };
            let ports: Vec<u16> = p.ports.iter().map(|x| x.port).collect();
            let mut value = state.to_owned();
            if !ports.is_empty() {
                value.push_str(&format!(" · ports {}", format_ports(&ports)));
            }
            value.push_str(&if p.sites.is_empty() {
                " · no site".to_owned()
            } else {
                format!(" · {}", p.sites.join(", "))
            });
            let label = p.version.clone().unwrap_or_else(|| p.php.to_string());
            details.push((format!("PHP {label}"), value));
        }
        let mut issues = s.issues.clone();
        if s.state == State::Stopped {
            issues.extend(
                wsv_core::service::describe_installs(&s.foreign)
                    .into_iter()
                    .map(|f| format!("Another install is running (not managed by wsv): {f}")),
            );
        }
        Self {
            kind: s.service,
            state: s.state,
            version: s.version.clone(),
            installed: s.installed,
            ports: s.ports.iter().map(|p| p.port).collect(),
            pids: s.pids.clone(),
            uptime_secs: s.uptime_secs.filter(|_| s.state != State::Stopped),
            issues,
            details,
            url: s.url.clone(),
            path: wsv_core::fsutil::posix(&s.install_path),
            pools: s
                .pools
                .iter()
                .map(|p| (p.php.to_string(), p.state))
                .collect(),
        }
    }
}

impl Svc {
    pub fn running(&self) -> bool {
        self.state != State::Stopped
    }

    /// In the tray and in "all": Nginx, PHP and MySQL
    /// always; Redis and Mailpit once installed (or running from an
    /// install that was removed underneath).
    pub fn shown(&self) -> bool {
        self.kind.is_core() || self.installed || self.running()
    }

    /// "Running", "Degraded", "Stopped", "Not installed".
    pub fn state_label(&self) -> &'static str {
        match (self.installed, self.state) {
            (false, State::Stopped) => "Not installed",
            (_, State::Running) => "Running",
            (_, State::Degraded) => "Degraded",
            (_, State::Stopped) => "Stopped",
        }
    }

    /// "port 80 · pid 1234 · up 3h 12m": what is known, nothing else.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.ports.is_empty() {
            let word = if self.ports.len() == 1 {
                "port"
            } else {
                "ports"
            };
            parts.push(format!("{word} {}", format_ports(&self.ports)));
        }
        match self.pids.as_slice() {
            [] => {}
            [one] => parts.push(format!("pid {one}")),
            [first, rest @ ..] => parts.push(format!("pids {first} +{}", rest.len())),
        }
        if let Some(up) = self.uptime_secs {
            parts.push(format!("up {}", format_uptime(up)));
        }
        parts.join(" · ")
    }
}

/// Redis while Valkey is installed: it gives way to Valkey (same port).
pub fn yields(svc: &Svc, services: &[Svc]) -> bool {
    svc.kind == ServiceKind::Redis
        && !svc.running()
        && services
            .iter()
            .any(|s| s.kind == ServiceKind::Valkey && s.installed)
}

/// How much of the stack runs, as the sidebar and the Overview say it:
/// running services of every service listed ("4 of 6").
pub fn listed_tally(services: &[Svc]) -> (usize, usize) {
    (
        services.iter().filter(|s| s.running()).count(),
        services.len(),
    )
}

/// Whether a site can be reached, from the services that serve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiteState {
    /// Nginx and its PHP run.
    Serving,
    /// Nginx is stopped.
    Stopped,
    /// Its PHP version is stopped ("8.2").
    PhpStopped(String),
    /// Its pinned PHP version is not installed.
    PhpMissing(String),
    /// Not known yet (no status).
    Unknown,
}

impl SiteState {
    pub fn label(&self) -> String {
        match self {
            Self::Serving => "Serving".into(),
            Self::Stopped => "Stopped".into(),
            Self::PhpStopped(m) => format!("PHP {m} stopped"),
            Self::PhpMissing(m) => format!("PHP {m} missing"),
            Self::Unknown => "Checking…".into(),
        }
    }

    /// A problem to fix, not only a stopped stack.
    pub fn is_warning(&self) -> bool {
        matches!(self, Self::PhpStopped(_) | Self::PhpMissing(_))
    }
}

/// `site`'s state: Nginx's, then its PHP version's (a pinned version's pool,
/// or PHP's own).
pub fn site_state(site: &Site, services: &[Svc]) -> SiteState {
    let find = |k| services.iter().find(|s| s.kind == k);
    let (Some(nginx), Some(php)) = (find(ServiceKind::Nginx), find(ServiceKind::Php)) else {
        return SiteState::Unknown;
    };
    if let Some(m) = &site.php
        && site.php_version.is_none()
    {
        return SiteState::PhpMissing(m.clone());
    }
    if !nginx.running() {
        return SiteState::Stopped;
    }
    let php_up = match &site.php {
        Some(m) => match php.pools.iter().find(|(p, _)| p == m) {
            Some((_, state)) => *state != State::Stopped,
            None => php.running(),
        },
        None => php.running(),
    };
    if php_up {
        SiteState::Serving
    } else {
        let minor = site.php.clone().unwrap_or_else(|| {
            php.version
                .as_deref()
                .map(|v| v.split('.').take(2).collect::<Vec<_>>().join("."))
                .unwrap_or_default()
        });
        SiteState::PhpStopped(minor)
    }
}

/// How many of the shown services run (degraded counts: it is up), of how
/// many shown.
pub fn tally(services: &[Svc]) -> (usize, usize) {
    let shown = services.iter().filter(|s| s.shown());
    let total = shown.clone().count();
    (shown.filter(|s| s.running()).count(), total)
}

/// The statuses as the screens show them, with what the supervisor says
/// about each: kept running (a detail), or given up on (an issue).
pub fn services(list: &[ServiceStatus], sup: Option<&Info>) -> Vec<Svc> {
    let mut services: Vec<Svc> = list
        .iter()
        .map(|s| {
            let mut svc = Svc::from(s);
            match sup.and_then(|i| i.watch(s.service)) {
                Some(w) if w.gave_up => svc.issues.push(
                    "wsvd stopped restarting it: it kept stopping. Start it to try again.".into(),
                ),
                Some(w) if w.wanted => {
                    svc.details
                        .push(("Supervisor".into(), "keeps it running".into()));
                }
                _ => {}
            }
            svc
        })
        .collect();
    // Redis while Valkey runs: its port is Valkey's. That is the
    // arrangement ("Valkey is used"), not a problem to show.
    if services
        .iter()
        .any(|s| s.kind == ServiceKind::Valkey && s.running())
    {
        for svc in services
            .iter_mut()
            .filter(|s| s.kind == ServiceKind::Redis && !s.running())
        {
            svc.issues.retain(|i| !i.starts_with("Port "));
        }
    }
    services
}

/// The supervisor on the Settings page.
#[derive(Debug, Clone, PartialEq)]
pub struct Sup {
    pub pid: u32,
    /// "PID 1234 · up 3m · v0.1.0"
    pub summary: String,
    /// "Nginx, PHP FastCGI, MySQL", or "Nothing yet: …".
    pub keeps: String,
    /// It runs an older wsv than this app (it runs from a copy).
    pub outdated: Option<String>,
    pub gave_up: Vec<String>,
    /// Newest first: (local time, message, level).
    pub events: Vec<(String, String, Level)>,
}

/// Events the Settings page lists.
const SHOWN_EVENTS: usize = 12;

impl From<&Info> for Sup {
    fn from(i: &Info) -> Self {
        let kept = i.kept();
        Self {
            pid: i.pid,
            summary: format!(
                "PID {} · up {} · v{}",
                i.pid,
                format_uptime(i.uptime_secs),
                i.version
            ),
            keeps: if kept.is_empty() {
                "Nothing yet: it keeps the services you start.".into()
            } else {
                kept.iter()
                    .map(|k| k.display_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            outdated: (i.version != wsv_core::VERSION).then(|| {
                format!(
                    "It runs wsv {} and this app is {}: restart it to update it.",
                    i.version,
                    wsv_core::VERSION
                )
            }),
            gave_up: i
                .services
                .iter()
                .filter(|w| w.gave_up)
                .map(|w| w.service.display_name().to_owned())
                .collect(),
            events: i
                .events
                .iter()
                .rev()
                .take(SHOWN_EVENTS)
                .map(|e| {
                    let when = wsv_core::fsutil::parse_utc(&e.at)
                        .map(wsv_core::fsutil::local_datetime)
                        .unwrap_or_else(|| e.at.clone());
                    (when, e.message.clone(), e.level)
                })
                .collect(),
        }
    }
}

/// A headline for a [`tally`].
pub fn tally_label((running, total): (usize, usize)) -> String {
    match (running, total) {
        (_, 0) => "Checking services…".into(),
        (0, _) => "All services stopped".into(),
        (r, t) if r == t => format!("All {t} services running"),
        (r, t) => format!("{r} of {t} services running"),
    }
}

fn join(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// "80", "9000–9003" for a run of consecutive ports, else "80, 443".
pub fn format_ports(ports: &[u16]) -> String {
    match ports {
        [] => String::new(),
        [one] => one.to_string(),
        [first, .., last] if ports.windows(2).all(|w| w[1] == w[0] + 1) => {
            format!("{first}–{last}")
        }
        _ => ports
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// "45s", "12m", "3h 12m", "2d 4h".
pub fn format_uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{secs}s"),
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// The tray's view of the stack: all, some or none running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overall {
    /// Not known yet (the first status hasn't arrived).
    Unknown,
    AllRunning,
    Some,
    NoneRunning,
}

pub fn overall(services: &[(ServiceKind, State)]) -> Overall {
    if services.is_empty() {
        return Overall::Unknown;
    }
    let running = services
        .iter()
        .filter(|(_, s)| *s == State::Running)
        .count();
    let stopped = services
        .iter()
        .filter(|(_, s)| *s == State::Stopped)
        .count();
    if running == services.len() {
        Overall::AllRunning
    } else if stopped == services.len() {
        Overall::NoneRunning
    } else {
        Overall::Some
    }
}

/// The tray icon's tooltip, e.g. "wsv: Nginx running, PHP stopped, MySQL
/// running", and a line for a newer wsv (`update`, its version).
pub fn tray_tooltip(services: &[(ServiceKind, State)], update: Option<&str>) -> String {
    let line = services_line(services);
    match update {
        Some(v) => format!("{line}\nUpdate to v{v} available"),
        None => line,
    }
}

/// A running app asks the release feed again on this timer's ticks...
pub const UPDATE_TICK: Duration = Duration::from_secs(60 * 60);
/// ...every tick while its window is on screen, every this many while it
/// lives in the tray only (six hours).
pub const UPDATE_TICKS_HIDDEN: u32 = 6;

/// Whether the update timer's `tick`th tick asks the feed (`shown`: the
/// window is on screen).
pub fn update_check_due(tick: u32, shown: bool) -> bool {
    shown || tick.is_multiple_of(UPDATE_TICKS_HIDDEN)
}

fn services_line(services: &[(ServiceKind, State)]) -> String {
    if services.is_empty() {
        return "wsv".into();
    }
    let parts: Vec<String> = services
        .iter()
        .map(|(k, s)| {
            let word = match s {
                State::Running => "running",
                State::Degraded => "degraded",
                State::Stopped => "stopped",
            };
            format!("{} {word}", k.stack_name())
        })
        .collect();
    format!("wsv: {}", parts.join(", "))
}

/// The most sites the tray menu lists; the rest are a click away in the app.
pub const TRAY_SITES: usize = 15;

/// The tray's Sites menu: each site's label and address (those whose folder
/// is gone left out), and whether there are more than it shows.
pub fn tray_sites(sites: &[Site]) -> (Vec<(String, String)>, bool) {
    let mut entries: Vec<_> = sites
        .iter()
        .filter(|s| !s.missing)
        .map(|s| (s.domain.clone(), s.url.clone()))
        .collect();
    let more = entries.len() > TRAY_SITES;
    entries.truncate(TRAY_SITES);
    (entries, more)
}

/// One version of a stack on the Versions screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ver {
    pub version: String,
    pub installed: bool,
    pub in_catalog: bool,
    pub default: bool,
    pub active: bool,
}

/// What pressing a version's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerAction {
    /// Download, verify and activate it.
    Install,
    /// Activate the installed copy.
    Activate,
}

impl Ver {
    pub fn action(&self) -> Option<VerAction> {
        match (self.active, self.installed, self.in_catalog) {
            (true, _, _) => None,
            (false, true, _) => Some(VerAction::Activate),
            (false, false, true) => Some(VerAction::Install),
            (false, false, false) => None,
        }
    }

    /// "installed, default", "available", "not in catalog".
    pub fn tags(&self) -> String {
        let mut tags = vec![if self.active {
            "active"
        } else if self.installed {
            "installed"
        } else {
            "available"
        }];
        if self.default {
            tags.push("default");
        }
        if !self.in_catalog {
            tags.push("not in catalog");
        }
        tags.join(", ")
    }
}

/// One stack on the Versions screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub kind: ServiceKind,
    pub base_path: String,
    /// "8.4.28", "unknown (no .wsv-version marker)", "none".
    pub active: String,
    pub versions: Vec<Ver>,
}

impl From<&StackVersions> for Stack {
    fn from(s: &StackVersions) -> Self {
        let active = match s.active_state {
            ActiveState::None => "none".into(),
            ActiveState::Unknown => "unknown (no .wsv-version marker)".into(),
            ActiveState::Listed | ActiveState::Unlisted => s.active.clone().unwrap_or_default(),
        };
        Self {
            kind: s.stack,
            base_path: wsv_core::fsutil::posix(&s.base_path),
            active,
            versions: s
                .versions
                .iter()
                .map(|v| Ver {
                    version: v.version.clone(),
                    installed: v.installed,
                    in_catalog: v.in_catalog,
                    default: v.default,
                    active: v.active,
                })
                .collect(),
        }
    }
}

/// One site on the Sites screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub name: String,
    pub kind: &'static str,
    pub url: String,
    pub domain: String,
    /// Served over HTTPS.
    pub https: bool,
    pub path: String,
    /// The user picked the folder: deleting the site empties it, keeps it.
    pub keeps_folder: bool,
    /// The folder is gone.
    pub missing: bool,
    /// The pinned PHP minor version, e.g. "8.3" (`None`: the active one).
    pub php: Option<String>,
    /// The PHP release that serves it (`None`: not installed).
    pub php_version: Option<String>,
}

impl From<&SiteSummary> for Site {
    fn from(s: &SiteSummary) -> Self {
        Self {
            name: s.name.clone(),
            kind: s.kind.label(),
            url: s.url.clone(),
            domain: s.domain.clone(),
            https: s.https,
            path: wsv_core::fsutil::posix(&s.path),
            keeps_folder: s.folder == Some(wsv_core::site::FolderOrigin::Existing),
            missing: !s.exists,
            php: s.php.map(|m| m.to_string()),
            php_version: s.php_version.clone(),
        }
    }
}

/// "2026-11-30T09:15:02.000Z" as "2026-11-30 09:15 UTC".
fn short_utc(iso: &str) -> String {
    match (iso.get(..10), iso.get(11..16)) {
        (Some(day), Some(time)) => format!("{day} {time} UTC"),
        _ => iso.to_owned(),
    }
}

/// The local certificate authority, on the Settings screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ca {
    pub exists: bool,
    /// In the trust store (`None`: unknown, or no CA).
    pub trusted: Option<bool>,
    pub name: String,
    /// Label and value rows: expiry, fingerprint, files.
    pub rows: Vec<(&'static str, String)>,
    pub cert: String,
}

impl From<&wsv_core::certs::CaStatus> for Ca {
    fn from(s: &wsv_core::certs::CaStatus) -> Self {
        let p = |path: &std::path::Path| wsv_core::fsutil::posix(path);
        let mut rows = Vec::new();
        if s.exists {
            rows.push(("Trust store", s.store.to_owned()));
            rows.push((
                "Expires",
                s.expires
                    .as_deref()
                    .map_or_else(|| "unknown".to_owned(), short_utc),
            ));
            if let Some(f) = &s.sha256 {
                rows.push(("SHA-256", f.clone()));
            }
            rows.push(("CA file", p(&s.cert)));
            rows.push(("Key", format!("{} (only you may read it)", p(&s.key))));
        }
        Self {
            exists: s.exists,
            trusted: s.trusted,
            name: s
                .name
                .clone()
                .unwrap_or_else(|| "Local certificate authority".to_owned()),
            rows,
            cert: p(&s.cert),
        }
    }
}

/// A site's details (`wsv site info`), as label and value rows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SiteInfo {
    pub rows: Vec<(&'static str, String)>,
    /// The site's Nginx config file, if it exists.
    pub nginx_config: Option<String>,
}

impl From<&wsv_core::site::SiteDetails> for SiteInfo {
    fn from(d: &wsv_core::site::SiteDetails) -> Self {
        use wsv_core::site::FolderOrigin;
        let p = |path: &std::path::Path| wsv_core::fsutil::posix(path);
        let mut rows = Vec::new();
        if let Some(t) = &d.title {
            rows.push(("Title", t.clone()));
        }
        rows.push((
            "Folder",
            match d.folder {
                Some(FolderOrigin::Created) => format!("{} (made by wsv)", p(&d.path)),
                Some(FolderOrigin::Existing) => {
                    format!("{} (yours: kept when the site is deleted)", p(&d.path))
                }
                None => p(&d.path),
            },
        ));
        rows.push(("Database", format!("{} (user {})", d.db_name, d.db_user)));
        rows.push((
            "Nginx config",
            d.nginx_config
                .clone()
                .unwrap_or_else(|| "missing".to_owned()),
        ));
        if let Some(v) = &d.wordpress_version {
            rows.push(("WordPress", v.clone()));
        }
        rows.push((
            "PHP",
            crate::backend::php_note(d.php, d.php_version.as_deref()),
        ));
        rows.push(("File access", d.file_access.label().to_owned()));
        rows.push((
            "Hosts entry",
            match d.hosts_entry {
                Some(true) => format!("{} → 127.0.0.1", d.domain),
                Some(false) => format!("none for {} (the site may not open)", d.domain),
                None => "unknown (the hosts file can't be read)".to_owned(),
            },
        ));
        if let Some(c) = &d.certificate {
            rows.push(("Certificate", p(c)));
        }
        if let Some(c) = &d.created {
            rows.push(("Created", short_utc(c)));
        }
        if let Some(m) = &d.modified {
            rows.push(("Modified", short_utc(m)));
        }
        Self {
            rows,
            nginx_config: d.nginx_config.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use wsv_core::process::ProcessInfo;
    use wsv_core::service::PortStatus;

    fn status(kind: ServiceKind, state: State) -> ServiceStatus {
        ServiceStatus {
            service: kind,
            state,
            version: Some("1.31.8".into()),
            install_path: PathBuf::from("C:/tools/nginx/nginx-default"),
            installed: true,
            pids: vec![10, 11],
            ports: vec![PortStatus {
                port: 80,
                listening: true,
                pids: vec![10],
            }],
            uptime_secs: Some(3700),
            watchdog_pids: None,
            server_version: None,
            os_service: None,
            url: None,
            foreign: vec![ProcessInfo {
                pid: 99,
                name: "nginx.exe".into(),
                path: Some(PathBuf::from("D:/other/nginx.exe")),
                cmdline: None,
                started: None,
                other_user: false,
            }],
            issues: vec![],
            pools: vec![],
        }
    }

    #[test]
    fn service_summary() {
        let svc = Svc::from(&status(ServiceKind::Nginx, State::Running));
        assert_eq!(svc.summary(), "port 80 · pids 10 +1 · up 1h 1m");
        assert_eq!(svc.state_label(), "Running");
        // Foreign installs only matter while ours is down.
        assert!(svc.issues.is_empty());
        let down = Svc::from(&status(ServiceKind::Nginx, State::Stopped));
        assert_eq!(down.uptime_secs, None);
        assert_eq!(down.issues.len(), 1);
        assert!(
            down.issues[0].contains("D:/other/nginx.exe") || down.issues[0].contains("D:\\other")
        );
        // Master and worker of the same install: one line.
        let mut two = status(ServiceKind::Nginx, State::Stopped);
        let mut worker = two.foreign[0].clone();
        worker.pid = 98;
        two.foreign.push(worker);
        let issues = Svc::from(&two).issues;
        assert_eq!(issues.len(), 1);
        assert!(issues[0].ends_with("(PIDs 99, 98)"), "{}", issues[0]);
    }

    #[test]
    fn redis_giving_way_to_valkey_is_no_issue() {
        let mut redis = status(ServiceKind::Redis, State::Stopped);
        redis.foreign.clear();
        redis.issues = vec!["Port 6379 is in use by valkey-server.exe".into()];
        let mut valkey = status(ServiceKind::Valkey, State::Running);
        valkey.foreign.clear();
        let list = services(&[redis.clone(), valkey], None);
        assert!(list[0].issues.is_empty());
        assert!(yields(&list[0], &list));
        // Without Valkey running, the port is a problem to show.
        let list = services(&[redis], None);
        assert_eq!(list[0].issues.len(), 1);
    }

    #[test]
    fn not_installed_label() {
        let mut s = status(ServiceKind::Php, State::Stopped);
        s.installed = false;
        assert_eq!(Svc::from(&s).state_label(), "Not installed");
    }

    #[test]
    fn optional_services_show_once_installed() {
        let mut s = status(ServiceKind::Redis, State::Stopped);
        assert!(Svc::from(&s).shown());
        s.installed = false;
        assert!(!Svc::from(&s).shown());
        s.state = State::Running;
        assert!(Svc::from(&s).shown());
        let mut php = status(ServiceKind::Php, State::Stopped);
        php.installed = false;
        assert!(Svc::from(&php).shown());
        let mut mailpit = status(ServiceKind::Mailpit, State::Running);
        mailpit.url = Some("http://127.0.0.1:8025".into());
        assert_eq!(
            Svc::from(&mailpit).url.as_deref(),
            Some("http://127.0.0.1:8025")
        );
    }

    #[test]
    fn ports_and_uptime() {
        assert_eq!(format_ports(&[]), "");
        assert_eq!(format_ports(&[80]), "80");
        assert_eq!(format_ports(&[9000, 9001, 9002, 9003]), "9000–9003");
        assert_eq!(format_ports(&[80, 443]), "80, 443");
        assert_eq!(format_ports(&[9000, 9002]), "9000, 9002");
        assert_eq!(format_uptime(5), "5s");
        assert_eq!(format_uptime(125), "2m");
        assert_eq!(format_uptime(3 * 3600 + 12 * 60), "3h 12m");
        assert_eq!(format_uptime(2 * 86_400 + 4 * 3600 + 5), "2d 4h");
    }

    #[test]
    fn overall_state() {
        use ServiceKind::*;
        use State::*;
        assert_eq!(overall(&[]), Overall::Unknown);
        assert_eq!(
            overall(&[(Nginx, Running), (Php, Running)]),
            Overall::AllRunning
        );
        assert_eq!(
            overall(&[(Nginx, Stopped), (Php, Stopped)]),
            Overall::NoneRunning
        );
        assert_eq!(overall(&[(Nginx, Running), (Php, Stopped)]), Overall::Some);
        assert_eq!(overall(&[(Nginx, Degraded)]), Overall::Some);
        assert_eq!(
            tray_tooltip(&[(Nginx, Running), (Mysql, Stopped)], None),
            "wsv: Nginx running, MySQL stopped"
        );
        assert_eq!(
            tray_tooltip(&[(Nginx, Running)], Some("9.9.9")),
            "wsv: Nginx running\nUpdate to v9.9.9 available"
        );
    }

    #[test]
    fn update_checks_are_spaced() {
        assert_eq!(UPDATE_TICK.as_secs(), 3600);
        assert!(update_check_due(1, true));
        assert!(!update_check_due(1, false));
        assert!(!update_check_due(5, false));
        assert!(update_check_due(6, false));
        assert!(update_check_due(12, false));
    }

    #[test]
    fn running_tally() {
        let svc = |kind, state, installed| {
            let mut s = status(kind, state);
            s.installed = installed;
            Svc::from(&s)
        };
        let list = [
            svc(ServiceKind::Nginx, State::Running, true),
            svc(ServiceKind::Php, State::Degraded, true),
            svc(ServiceKind::Mysql, State::Stopped, true),
            // Not installed and stopped: not shown, not counted.
            svc(ServiceKind::Mailpit, State::Stopped, false),
        ];
        assert_eq!(tally(&list), (2, 3));
        assert_eq!(tally_label((2, 3)), "2 of 3 services running");
        assert_eq!(tally_label((3, 3)), "All 3 services running");
        assert_eq!(tally_label((0, 3)), "All services stopped");
        assert_eq!(tally_label((0, 0)), "Checking services…");
    }

    fn info(gave_up: bool) -> Info {
        use wsv_core::supervisor::{Event, Watch};
        Info {
            pid: 42,
            version: "0.0.1".into(),
            exe: None,
            started: "2026-11-27T10:00:00.000Z".into(),
            uptime_secs: 125,
            restart_crashed: true,
            services: vec![
                Watch {
                    service: ServiceKind::Nginx,
                    wanted: true,
                    held: false,
                    gave_up: false,
                    restarts: 0,
                },
                Watch {
                    service: ServiceKind::Mysql,
                    wanted: true,
                    held: false,
                    gave_up,
                    restarts: 5,
                },
            ],
            events: (0..20)
                .map(|n| Event {
                    at: "2026-11-27T10:00:00.000Z".into(),
                    service: None,
                    level: Level::Info,
                    message: format!("event {n}"),
                })
                .collect(),
        }
    }

    #[test]
    fn supervisor_view() {
        let list = [
            status(ServiceKind::Nginx, State::Running),
            status(ServiceKind::Mysql, State::Stopped),
            status(ServiceKind::Php, State::Running),
        ];
        let i = info(true);
        let svcs = services(&list, Some(&i));
        assert!(
            svcs[0]
                .details
                .contains(&("Supervisor".into(), "keeps it running".into()))
        );
        assert!(
            svcs[1]
                .issues
                .iter()
                .any(|l| l.starts_with("wsvd stopped restarting"))
        );
        assert!(svcs[2].details.iter().all(|(k, _)| k != "Supervisor"));
        assert_eq!(
            services(&list, None),
            list.iter().map(Svc::from).collect::<Vec<_>>()
        );

        let sup = Sup::from(&i);
        assert_eq!(sup.summary, "PID 42 · up 2m · v0.0.1");
        assert_eq!(sup.keeps, "Nginx");
        assert_eq!(sup.gave_up, ["MySQL"]);
        assert!(sup.outdated.is_some());
        assert_eq!(sup.events.len(), SHOWN_EVENTS);
        assert_eq!(sup.events[0].1, "event 19", "newest first");
        let sup = Sup::from(&info(false));
        assert_eq!(sup.keeps, "Nginx, MySQL");
    }

    #[test]
    fn site_states() {
        let svc = |kind, state| {
            let mut s = Svc::from(&status(kind, state));
            s.pools = vec![("8.3".into(), State::Stopped)];
            s
        };
        let site = |php: Option<&str>, version: Option<&str>| Site {
            name: "blog".into(),
            kind: "WordPress",
            url: "http://blog.local".into(),
            domain: "blog.local".into(),
            https: false,
            path: "C:/www/blog".into(),
            keeps_folder: false,
            missing: false,
            php: php.map(str::to_owned),
            php_version: version.map(str::to_owned),
        };
        let up = [
            svc(ServiceKind::Nginx, State::Running),
            svc(ServiceKind::Php, State::Running),
        ];
        assert_eq!(
            site_state(&site(None, Some("8.4.1")), &up),
            SiteState::Serving
        );
        assert_eq!(
            site_state(&site(Some("8.3"), Some("8.3.9")), &up),
            SiteState::PhpStopped("8.3".into())
        );
        assert_eq!(
            site_state(&site(Some("8.2"), None), &up),
            SiteState::PhpMissing("8.2".into())
        );
        let down = [
            svc(ServiceKind::Nginx, State::Stopped),
            svc(ServiceKind::Php, State::Running),
        ];
        assert_eq!(
            site_state(&site(None, Some("8.4.1")), &down),
            SiteState::Stopped
        );
        assert_eq!(site_state(&site(None, None), &[]), SiteState::Unknown);
        assert_eq!(
            SiteState::PhpStopped("8.2".into()).label(),
            "PHP 8.2 stopped"
        );
    }

    #[test]
    fn version_actions() {
        let v = |installed, in_catalog, active| Ver {
            version: "8.4.28".into(),
            installed,
            in_catalog,
            default: false,
            active,
        };
        assert_eq!(v(true, true, true).action(), None);
        assert_eq!(v(true, false, false).action(), Some(VerAction::Activate));
        assert_eq!(v(false, true, false).action(), Some(VerAction::Install));
        assert_eq!(v(false, false, false).action(), None);
        assert_eq!(v(true, true, true).tags(), "active");
        let mut d = v(false, false, false);
        d.default = true;
        assert_eq!(d.tags(), "available, default, not in catalog");
    }

    #[test]
    fn the_tray_lists_sites_up_to_a_limit() {
        let site = |i: usize, missing| Site {
            name: format!("s{i}"),
            kind: "WordPress",
            url: format!("http://s{i}.local"),
            domain: format!("s{i}.local"),
            https: false,
            path: String::new(),
            keeps_folder: false,
            missing,
            php: None,
            php_version: None,
        };
        assert_eq!(tray_sites(&[]), (Vec::new(), false));
        // A site whose folder is gone has nothing to open.
        let (list, more) = tray_sites(&[site(1, false), site(2, true)]);
        assert_eq!(list, [("s1.local".into(), "http://s1.local".into())]);
        assert!(!more);
        let many: Vec<Site> = (0..TRAY_SITES + 1).map(|i| site(i, false)).collect();
        assert!(!tray_sites(&many[1..]).1);
        let (list, more) = tray_sites(&many);
        assert_eq!((list.len(), more), (TRAY_SITES, true));
    }
}
