//! The app on the real NSH engine, headless, against a fake backend: what
//! the screens show for a status, and what pressing their buttons asks of
//! wsv. Nothing here touches the machine's services.
#![cfg(target_os = "windows")]

use nsh_core::time::Clock;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime};
use wsv_core::config::Origin;
use wsv_core::install::UpgradeWarning;
use wsv_core::logs::{LogFile, Tail};
use wsv_core::service::php_pool::Minor;
use wsv_core::service::{ConfigEntry, PortStatus, Reporter, ServiceStatus, State};
use wsv_core::settings::Settings;
use wsv_core::site::root::RootInfo;
use wsv_core::site::wordpress::Release;
use wsv_core::site::{self, FolderOrigin, PhpChoice, SiteDetails, SiteKind, SiteSummary};
use wsv_core::supervisor::{Event, Info, Level, Update, Watch};
use wsv_core::update::{Found, Offer};
use wsv_core::upstream::Freshness;
use wsv_core::versions::{ActiveState, StackVersions, VersionEntry};
use wsv_core::{Error, ServiceKind};
use wsv_gui::backend::{
    Action, Backend, CaStatus, Done, Feed, NewLogin, NewSite, PasswordState, SiteCheck, SourceInfo,
    StartFrom,
};
use wsv_gui::{App, AppProps};

const WAIT: Duration = Duration::from_secs(5);
/// Too long for a row of Settings on a narrow window.
const LONG_PATH: &str = "C:/Users/somebody-with-a-long-name/AppData/Local/wsv/a-folder/another-folder/one-more-folder/logs/wsvd.log";

/// Services that start and stop as asked, and a log of every call.
#[derive(Default)]
struct Fake {
    running: Mutex<Vec<ServiceKind>>,
    calls: Mutex<Vec<String>>,
    /// Starting this one fails.
    broken: Option<ServiceKind>,
    has_password: bool,
    /// Mailpit is installed (it isn't by default; Redis always is).
    mailpit: bool,
    /// Valkey is installed (it isn't by default).
    valkey: bool,
    /// The supervisor, while "running".
    sup: Mutex<Option<Info>>,
    settings: Mutex<Settings>,
    /// Updates the test pushes, taken by the first subscription.
    feed: Mutex<Option<mpsc::Receiver<Update>>>,
    /// The sites created, listed after blog and shop...
    made: Mutex<Vec<String>>,
    /// ...unless reading the list fails once there are some.
    unlisted: bool,
    /// This copy can't update itself (not a release install).
    fixed: bool,
    /// The document root chosen (`None`: the default).
    root: Mutex<Option<String>>,
    /// A newer wsv the release feed offers.
    newer: Mutex<Option<&'static str>>,
    /// Asking the release feed fails.
    offline: Mutex<bool>,
    /// The version downloaded in the background.
    prepared: Mutex<Option<String>>,
    /// How often the release feed was asked.
    checks: Mutex<usize>,
    /// While set, a service action waits for the test to send.
    gate: Mutex<Option<mpsc::Receiver<()>>>,
}

struct FakeFeed(mpsc::Receiver<Update>);

impl Feed for FakeFeed {
    fn next_update(&mut self) -> Option<Update> {
        self.0.recv().ok()
    }
}

/// A supervisor keeping Nginx, and given up on MySQL when `gave_up`.
fn sup_info(gave_up: bool) -> Info {
    Info {
        pid: 7,
        version: wsv_core::VERSION.into(),
        exe: None,
        started: "2026-11-27T10:00:00.000Z".into(),
        uptime_secs: 75,
        restart_crashed: true,
        services: vec![
            Watch {
                service: ServiceKind::Nginx,
                wanted: true,
                held: false,
                gave_up: false,
                restarts: 1,
            },
            Watch {
                service: ServiceKind::Mysql,
                wanted: gave_up,
                held: false,
                gave_up,
                restarts: 5,
            },
        ],
        events: vec![Event {
            at: "2026-11-27T10:00:05.000Z".into(),
            service: Some(ServiceKind::Nginx),
            level: Level::Warn,
            message: "Nginx stopped unexpectedly; restarting it.".into(),
        }],
    }
}

impl Fake {
    fn call(&self, c: impl Into<String>) {
        self.calls.lock().unwrap().push(c.into());
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

fn status(kind: ServiceKind, running: bool, installed: bool) -> ServiceStatus {
    let port = kind.def().ports[0];
    ServiceStatus {
        service: kind,
        state: if running {
            State::Running
        } else {
            State::Stopped
        },
        version: Some("1.0.0".into()),
        install_path: PathBuf::from("C:/fake"),
        installed,
        pids: if running { vec![100] } else { vec![] },
        ports: vec![PortStatus {
            port,
            listening: running,
            pids: vec![],
        }],
        uptime_secs: running.then_some(65),
        watchdog_pids: None,
        server_version: None,
        os_service: None,
        url: (kind == ServiceKind::Mailpit).then(|| "http://127.0.0.1:8025".into()),
        foreign: vec![],
        issues: vec![],
        pools: vec![],
    }
}

impl Backend for Fake {
    fn outdated(&self, kind: ServiceKind) -> Result<Freshness, Error> {
        Ok(Fake::freshness(kind))
    }

    fn check_update(&self) -> Result<Found, Error> {
        *self.checks.lock().unwrap() += 1;
        if *self.offline.lock().unwrap() {
            return Err(Error::new("Could not read the release feed: offline"));
        }
        Ok(match *self.newer.lock().unwrap() {
            Some(v) => Found::Newer(Offer::new(v, Some("- faster"), "https://x/wsv.zip", "00")),
            None => Found::UpToDate,
        })
    }

    fn can_update(&self) -> Result<(), Error> {
        if self.fixed {
            return Err(Error::new("This copy was not installed from a release."));
        }
        Ok(())
    }

    fn prepare_update(&self, wanted: Option<&Offer>) -> Result<(), Error> {
        self.can_update()?;
        *self.prepared.lock().unwrap() = wanted.map(|o| o.version.clone());
        Ok(())
    }

    fn install_update(&self, offer: &Offer, _: &dyn Reporter) -> Result<Done, Error> {
        self.call(format!("update {}", offer.version));
        Ok(Done::new(format!(
            "wsv {} is installed: restarting.",
            offer.version
        )))
    }

    fn status(&self) -> Result<Vec<ServiceStatus>, Error> {
        let running = self.running.lock().unwrap();
        Ok(ServiceKind::ALL
            .iter()
            .map(|&k| {
                let installed = match k {
                    ServiceKind::Mailpit => self.mailpit,
                    ServiceKind::Valkey => self.valkey,
                    _ => true,
                };
                status(k, running.contains(&k), installed)
            })
            .collect())
    }

    fn subscribe(&self) -> Option<Box<dyn Feed>> {
        let rx = self.feed.lock().unwrap().take()?;
        Some(Box::new(FakeFeed(rx)))
    }

    fn supervisor(&self) -> Option<Info> {
        self.sup.lock().unwrap().clone()
    }

    fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    fn save_settings(&self, s: &Settings) -> Result<(), Error> {
        self.call(format!(
            "save auto_start={} restart={}",
            s.supervisor.auto_start, s.supervisor.restart_crashed
        ));
        *self.settings.lock().unwrap() = s.clone();
        Ok(())
    }

    fn supervisor_start(&self) -> Result<Done, Error> {
        self.call("supervisor start");
        *self.sup.lock().unwrap() = Some(sup_info(false));
        Ok(Done::new("wsvd started (PID 7)."))
    }

    fn supervisor_stop(&self) -> Result<Done, Error> {
        self.call("supervisor stop");
        *self.sup.lock().unwrap() = None;
        Ok(Done::new(
            "wsvd stopped (PID 7). The services keep running.",
        ))
    }

    fn supervisor_log(&self) -> PathBuf {
        PathBuf::from("C:/fake/wsvd.log")
    }

    fn locations(&self) -> Vec<(String, String)> {
        vec![
            ("Data folder".into(), "C:/fake/data".into()),
            ("Supervisor log".into(), LONG_PATH.into()),
        ]
    }

    fn config_files(&self, kind: ServiceKind) -> Vec<ConfigEntry> {
        vec![
            ConfigEntry {
                label: "settings.conf",
                path: PathBuf::from(format!("C:/fake/{kind}/settings.conf")),
                folder: false,
            },
            ConfigEntry {
                label: "Install folder",
                path: PathBuf::from(format!("C:/fake/{kind}")),
                folder: true,
            },
        ]
    }

    fn document_root(&self) -> Option<RootInfo> {
        let root = self.root.lock().unwrap().clone();
        Some(RootInfo {
            origin: if root.is_some() {
                Origin::EnvFile
            } else {
                Origin::Default
            },
            path: PathBuf::from(root.unwrap_or_else(|| "C:/www".into())),
            default: PathBuf::from("C:/www"),
            env_file: PathBuf::from("C:/fake/data/.env"),
            exists: true,
        })
    }

    fn set_document_root(&self, path: Option<&str>) -> Result<Done, Error> {
        self.call(format!("document root {path:?}"));
        *self.root.lock().unwrap() = path.map(str::to_owned);
        Ok(Done::new(format!(
            "The document root is now {}.",
            path.unwrap_or("C:/www")
        )))
    }

    fn act(&self, kind: ServiceKind, action: Action, r: &dyn Reporter) -> Result<Done, Error> {
        self.call(format!("{action:?} {kind}"));
        r.step(&format!("{} {}", action.label(), kind.display_name()));
        if let Some(gate) = self.gate.lock().unwrap().take() {
            let _ = gate.recv();
        }
        if action != Action::Stop && self.broken == Some(kind) {
            return Err(
                Error::new(format!("{} failed to start.", kind.display_name()))
                    .hint("Free the port, then try again"),
            );
        }
        let mut running = self.running.lock().unwrap();
        running.retain(|k| *k != kind);
        if action != Action::Stop {
            running.push(kind);
        }
        Ok(Done::new(format!(
            "{} {}ed.",
            kind.display_name(),
            action.label().to_lowercase()
        )))
    }

    fn test_nginx(&self) -> Result<String, Error> {
        self.call("test nginx");
        Ok("nginx: configuration file test is successful".into())
    }

    fn log_files(&self, kind: ServiceKind) -> Vec<LogFile> {
        vec![LogFile {
            service: kind,
            name: format!("{kind}.log"),
            path: PathBuf::from(format!("C:/fake/{kind}.log")),
        }]
    }

    fn tail(&self, path: &Path) -> std::io::Result<Tail> {
        Ok(Tail {
            text: format!("first line of {}\nlast line", path.display()),
            len: 42,
            modified: None,
            truncated: false,
        })
    }

    fn versions(&self) -> Result<Vec<StackVersions>, Error> {
        Ok(ServiceKind::ALL
            .iter()
            .map(|&k| StackVersions {
                stack: k,
                name: k.stack_name(),
                base_path: PathBuf::from("C:/fake"),
                install_path: PathBuf::from("C:/fake/default"),
                active: Some("2.0.0".into()),
                active_state: ActiveState::Listed,
                default: Some("2.0.0".into()),
                system: false,
                versions: vec![
                    VersionEntry {
                        version: "3.0.0".into(),
                        installed: false,
                        in_catalog: true,
                        default: false,
                        active: false,
                        system_copy: false,
                    },
                    VersionEntry {
                        version: "2.0.0".into(),
                        installed: true,
                        in_catalog: true,
                        default: true,
                        active: true,
                        system_copy: false,
                    },
                    VersionEntry {
                        version: "1.0.0".into(),
                        installed: true,
                        in_catalog: false,
                        default: false,
                        active: false,
                        system_copy: false,
                    },
                ],
            })
            .collect())
    }

    fn install(&self, kind: ServiceKind, version: &str, r: &dyn Reporter) -> Result<Done, Error> {
        self.call(format!("install {kind} {version}"));
        r.progress_start("download", Some(100));
        r.progress_advance(100);
        r.progress_end();
        Ok(Done::new(format!(
            "{} {version} installed.",
            kind.stack_name()
        )))
    }

    fn install_only(
        &self,
        kind: ServiceKind,
        version: &str,
        _: &dyn Reporter,
    ) -> Result<Done, Error> {
        self.call(format!("install-only {kind} {version}"));
        Ok(Done::new(format!(
            "{} {version} downloaded.",
            kind.stack_name()
        )))
    }

    fn php_versions(&self) -> Vec<PhpChoice> {
        [
            ("8.6", "8.6.0", true),
            ("8.4", "8.4.28", false),
            ("8.3", "8.3.37", false),
        ]
        .into_iter()
        .map(|(m, v, active)| PhpChoice {
            php: Minor::parse(m).unwrap(),
            version: v.into(),
            active,
        })
        .collect()
    }

    fn set_php(&self, name: &str, php: Option<Minor>, _: &dyn Reporter) -> Result<Done, Error> {
        let what = php.map_or_else(|| "default".to_owned(), |m| m.to_string());
        self.call(format!("php {name} {what}"));
        Ok(Done::new(format!("{name} runs on PHP {what}.")))
    }

    fn use_version(
        &self,
        kind: ServiceKind,
        version: &str,
        _: &dyn Reporter,
    ) -> Result<Done, Error> {
        self.call(format!("use {kind} {version}"));
        Ok(Done::new(format!(
            "{} {version} is active.",
            kind.stack_name()
        )))
    }

    fn upgrade_warning(&self, kind: ServiceKind, version: &str) -> Option<UpgradeWarning> {
        (kind == ServiceKind::Mysql && version == "3.0.0").then(|| UpgradeWarning {
            from: Some("2.0.0".into()),
            to: version.into(),
            points: vec!["Going back loses what changed since.".into()],
            backup_command: "mysqldump --all-databases".into(),
        })
    }

    fn sites(&self) -> Result<(String, Vec<SiteSummary>), Error> {
        let made = self.made.lock().unwrap().clone();
        if self.unlisted && !made.is_empty() {
            return Err(Error::new("The sites can't be read."));
        }
        let made = made.into_iter().map(|name| SiteSummary {
            kind: SiteKind::WordPress,
            path: PathBuf::from(format!("C:/www/{name}")),
            url: format!("http://{name}.local"),
            domain: format!("{name}.local"),
            https: false,
            folder: None,
            exists: true,
            php: None,
            php_version: Some("8.6.0".into()),
            name,
        });
        let mut list = vec![
            SiteSummary {
                name: "blog".into(),
                kind: SiteKind::WordPress,
                path: PathBuf::from("C:/www/blog"),
                url: "http://blog.local".into(),
                domain: "blog.local".into(),
                https: false,
                folder: None,
                exists: true,
                php: None,
                php_version: Some("8.6.0".into()),
            },
            SiteSummary {
                name: "shop".into(),
                kind: SiteKind::WordPress,
                path: PathBuf::from("D:/Projects/shop"),
                url: "https://shop.test".into(),
                domain: "shop.test".into(),
                https: true,
                folder: Some(FolderOrigin::Existing),
                exists: true,
                php: Minor::parse("8.3"),
                php_version: Some("8.3.37".into()),
            },
        ];
        list.extend(made);
        Ok(("C:/www".into(), list))
    }

    fn has_root_password(&self) -> bool {
        self.has_password
    }

    fn password_state(&self) -> PasswordState {
        PasswordState {
            stored: self.has_password,
            env: false,
        }
    }

    fn set_mysql_password(&self, new: &str, current: Option<&str>) -> Result<Done, Error> {
        self.call(format!("store password {new:?} current={current:?}"));
        if new == "wrong" {
            return Err(Error::new(
                "MySQL rejects this password, and the current root password is unknown.",
            )
            .hint("Give the current root password too, so wsv can change it."));
        }
        Ok(Done::new("MySQL root password stored."))
    }

    fn forget_mysql_password(&self) -> Result<Done, Error> {
        self.call("forget password");
        Ok(Done::new("Stored MySQL root password deleted."))
    }

    /// Made, not trusted until `trust_ca(true)`.
    fn ca_status(&self) -> Result<CaStatus, Error> {
        let trusted = self.calls().iter().any(|c| c == "trust ca true");
        Ok(CaStatus {
            exists: true,
            cert: PathBuf::from("C:/fake/ca.pem"),
            key: PathBuf::from("C:/fake/ca.key"),
            name: Some("wsv local CA".into()),
            expires: Some("2036-11-30T09:15:02.000Z".into()),
            sha256: Some("ab:cd".into()),
            trusted: Some(trusted),
            store: "Windows (current user, Root)",
            browser_note: String::new(),
        })
    }

    fn trust_ca(&self, trust: bool) -> Result<Done, Error> {
        self.call(format!("trust ca {trust}"));
        Ok(Done::new(if trust {
            "The local CA is trusted."
        } else {
            "The local CA is no longer trusted."
        }))
    }

    fn site_info(&self, name: &str) -> Result<SiteDetails, Error> {
        self.call(format!("info {name}"));
        Ok(SiteDetails {
            name: name.into(),
            kind: SiteKind::WordPress,
            path: PathBuf::from(format!("C:/www/{name}")),
            url: format!("http://{name}.local"),
            domain: format!("{name}.local"),
            https: false,
            certificate: None,
            title: Some("My blog".into()),
            folder: Some(FolderOrigin::Created),
            record: None,
            exists: true,
            created: Some("2026-11-20T08:00:00.000Z".into()),
            modified: None,
            created_at: None,
            modified_at: None,
            db_name: format!("wp_{name}"),
            db_user: format!("wp_{name}_user"),
            nginx_config: Some(format!("C:/fake/sites/{name}.conf")),
            nginx_config_content: None,
            wordpress_version: Some("7.1.5".into()),
            file_access: site::FileAccess::All,
            hosts_entry: Some(true),
            php: None,
            php_version: Some("8.6.0".into()),
        })
    }

    fn wordpress_releases(&self) -> Result<Vec<Release>, Error> {
        let release = |v: &str, latest| Release {
            version: v.into(),
            latest,
        };
        Ok(vec![
            release("7.1.5", true),
            release("7.0.9", false),
            release("6.9.12", false),
        ])
    }

    /// Like the real one for the two sites above: "blog" and "shop" are
    /// taken, so are their folders and domains; a folder named "full" isn't
    /// empty, one named "mine" exists (empty).
    fn check_site(&self, name: &str, path: Option<&str>, domain: Option<&str>) -> SiteCheck {
        let taken = ["blog", "shop"];
        let path = path.map_or_else(|| format!("C:/www/{name}"), str::to_owned);
        let domain = match domain {
            Some(d) => site::validate_domain(d).map_err(|e| e.message),
            None => Ok(site::default_domain(name)),
        };
        SiteCheck {
            name: taken
                .contains(&name)
                .then(|| format!("Site {name} already exists.")),
            path: if path.ends_with("/full") {
                Err(format!("Folder is not empty: {path}"))
            } else {
                Ok((path.clone(), path.ends_with("/mine")))
            },
            domain: domain.and_then(|d| {
                if ["blog.local", "shop.test"].contains(&d.as_str()) {
                    Err(format!("Another site already uses the domain {d}."))
                } else {
                    Ok(d)
                }
            }),
        }
    }

    /// A WordPress folder at D:/Old/blog (with its dump), a zip with its
    /// dump, a zip without one; anything else holds no WordPress.
    fn check_source(&self, s: &StartFrom) -> Result<SourceInfo, String> {
        let dump = |found: &str| Some(s.sql.clone().unwrap_or_else(|| found.to_owned()));
        match s.from.as_str() {
            "D:/Old/blog" => Ok(SourceInfo {
                archive: false,
                wpress: false,
                dump: dump("D:/Old/blog/backup.sql"),
                version: Some("6.9.1".into()),
            }),
            "D:/Backups/site.zip" => Ok(SourceInfo {
                archive: true,
                wpress: false,
                dump: dump("database.sql"),
                version: None,
            }),
            "D:/Backups/files.zip" if s.sql.is_some() => Ok(SourceInfo {
                archive: true,
                wpress: false,
                dump: s.sql.clone(),
                version: None,
            }),
            "D:/Backups/site.wpress" => Ok(SourceInfo {
                archive: true,
                wpress: true,
                dump: dump("database.sql"),
                version: Some("6.8.3".into()),
            }),
            "D:/Backups/files.zip" => {
                Err("No database dump (.sql or .sql.gz) in D:/Backups/files.zip.".into())
            }
            other => Err(format!("No WordPress in {other}.")),
        }
    }

    fn create_site(&self, s: &NewSite, _: &dyn Reporter) -> Result<Done, Error> {
        if let Some(src) = &s.source {
            self.call(format!(
                "create {} from={} sql={:?} install={}",
                s.name,
                src.from,
                src.sql,
                s.install.is_some()
            ));
            return Ok(Done::new(format!("Site {} created.", s.name)));
        }
        let install = s.install.as_ref();
        if let Some(m) = s.php {
            self.call(format!("create {} php={m}", s.name));
        }
        if s.https {
            self.call(format!("create {} https", s.name));
        }
        if s.path.is_some() || s.domain.is_some() {
            self.call(format!(
                "create {} path={:?} domain={:?}",
                s.name, s.path, s.domain
            ));
        }
        self.call(format!(
            "create {} install={} hosts={} password={:?} wp={} access={} title={:?} admin_password={}",
            s.name,
            install.is_some(),
            s.add_hosts,
            s.root_password,
            s.wp_version,
            s.file_access.id(),
            install.map(|i| i.title.as_str()),
            install.map_or(0, |i| i.admin_password.chars().count()),
        ));
        self.made.lock().unwrap().push(s.name.clone());
        Ok(Done {
            login: install.filter(|_| s.generated_password).map(|i| NewLogin {
                user: i.admin_user.clone(),
                password: format!("generated:{}", i.admin_password.chars().count()),
            }),
            ..Done::new(format!("Site {} created.", s.name))
        })
    }

    fn delete_site(
        &self,
        name: &str,
        root_password: Option<&str>,
        remove_hosts: bool,
        _: &dyn Reporter,
    ) -> Result<Done, Error> {
        self.call(format!(
            "delete {name} hosts={remove_hosts} password={root_password:?}"
        ));
        self.made.lock().unwrap().retain(|n| n != name);
        Ok(Done::new(format!("Site {name} deleted.")))
    }

    fn set_https(
        &self,
        name: &str,
        on: bool,
        root_password: Option<&str>,
        _: &dyn Reporter,
    ) -> Result<Done, Error> {
        let state = if on { "on" } else { "off" };
        self.call(format!("https {name} {state} password={root_password:?}"));
        Ok(Done::new(format!("HTTPS {state} for {name}.")))
    }
}

/// The release check and the updater, as the fake's fields say.
impl Fake {
    fn freshness(kind: ServiceKind) -> Freshness {
        let (install, upstream) = match kind {
            ServiceKind::Nginx => (Some("2.0.0".to_owned()), Vec::new()),
            ServiceKind::Php => (None, vec!["3.1.0".to_owned()]),
            _ => (None, Vec::new()),
        };
        Freshness {
            stack: kind,
            name: kind.display_name(),
            active: Some("1.0.0".into()),
            catalog: Some("2.0.0".into()),
            install,
            upstream,
            source: Some("https://example.org/releases".into()),
            error: None,
        }
    }
}

fn start(fake: Arc<Fake>) -> Headless {
    start_with(fake, None)
}

/// The app, on `clock` (`None`: the system's).
fn start_with(fake: Arc<Fake>, clock: Option<Clock>) -> Headless {
    let props = AppProps::new(fake);
    let mut config = EngineConfig {
        viewport: Size::new(Points(1400.0), Points(900.0)),
        // Drawn as the app is: its theme, always dark.
        ..EngineConfig::new(
            Root::new::<App>(move || props.clone())
                .tokens(wsv_gui::tokens())
                .appearance(wsv_gui::APPEARANCE),
        )
    };
    if let Some(clock) = clock {
        config.clock = clock;
    }
    let mut app = Headless::start(config).expect("the engine starts");
    app.wait_for("text:Overview").unwrap();
    // The first status and the sites are in.
    app.wait_for("id:side-svc-nginx").unwrap();
    app.wait_for("id:side-site-blog").unwrap();
    app
}

fn wait_for_call(app: &mut Headless, fake: &Fake, call: &str) {
    app.wait_until(call, WAIT, |_| fake.calls().iter().any(|c| c == call))
        .unwrap_or_else(|e| panic!("no call `{call}` (calls: {:?}): {e}", fake.calls()));
}

#[test]
fn dashboard_shows_status_and_starts_a_service() {
    let fake = Arc::new(Fake {
        running: Mutex::new(vec![
            ServiceKind::Nginx,
            ServiceKind::Mysql,
            ServiceKind::Redis,
        ]),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    // The Services table: running ones offer Stop, stopped ones Start.
    app.wait_for("id:svc-row-nginx").unwrap();
    app.wait_for("id:stop-nginx").unwrap();
    app.wait_for("text:3 of 6 running").unwrap();
    app.press("id:start-php").unwrap();
    wait_for_call(&mut app, &fake, "Start php");
    app.wait_for("text:PHP FastCGI started.").unwrap();
    app.wait_for_gone("id:start-php", WAIT).unwrap();
    app.wait_for("id:stop-php").unwrap();
    // A success goes away by itself; its line stays in Activity.
    app.wait_for_gone("id:toast-1", Duration::from_secs(8))
        .unwrap();
    app.wait_for("text:PHP FastCGI started.").unwrap();
}

#[test]
fn the_sidebar_lists_every_service_and_site() {
    let fake = Arc::new(Fake {
        running: Mutex::new(vec![ServiceKind::Nginx]),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    for kind in ServiceKind::ALL {
        app.wait_for(&format!("id:side-svc-{}", kind.id())).unwrap();
    }
    app.wait_for("text:1 of 6").unwrap();
    // Mailpit and Valkey aren't installed: said in place of a version.
    // (in the sidebar and in the Services table's Up column).
    assert_eq!(app.screen().count("text:not installed"), Ok(4));
    app.wait_for("id:side-site-blog").unwrap();
    app.wait_for("id:side-site-shop").unwrap();
    // A site opens its own page.
    app.press("id:side-site-blog").unwrap();
    app.wait_for("id:site-card").unwrap();
    app.wait_for("text:http://blog.local").unwrap();
    // A service too.
    app.press("id:side-svc-mysql").unwrap();
    app.wait_for("id:versions-mysql").unwrap();
    app.press("id:side-overview").unwrap();
    app.wait_for("id:svc-row-nginx").unwrap();
}

#[test]
fn a_narrow_window_keeps_every_action() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.set_viewport(Size::new(Points(1000.0), Points(800.0)))
        .unwrap();
    // The header keeps its primary and a menu; Start all moves to the
    // Services card.
    app.wait_for_gone("id:test-nginx", WAIT).unwrap();
    app.wait_for("id:header-primary").unwrap();
    app.wait_for("id:start-all").unwrap();
    // No versions in the narrower sidebar; its groups keep their count
    // and their +.
    app.wait_for_gone("text:not installed", WAIT).unwrap();
    app.wait_for("text:/^\\d of 6$/").unwrap();
    app.wait_for("id:side-new-site").unwrap();
    app.press("id:overview-menu").unwrap();
    app.press("id:menu-test-nginx").unwrap();
    wait_for_call(&mut app, &fake, "test nginx");
    // One column: Activity under Services.
    let services = app.screen().layout("id:services").unwrap().unwrap().bounds;
    let activity = app.screen().layout("id:activity").unwrap().unwrap().bounds;
    assert!(activity.origin.y > services.origin.y);
    assert_eq!(activity.origin.x, services.origin.x);
}

#[test]
fn a_running_job_does_not_move_the_layout() {
    let (tx, rx) = mpsc::channel();
    let fake = Arc::new(Fake {
        gate: Mutex::new(Some(rx)),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("id:start-php").unwrap();
    let before = app.screen().layout("id:services").unwrap().unwrap().bounds;
    app.press("id:start-php").unwrap();
    // In the header while it runs.
    app.wait_for("id:job").unwrap();
    let during = app.screen().layout("id:services").unwrap().unwrap().bounds;
    assert_eq!(before, during);
    tx.send(()).unwrap();
    app.wait_for_gone("id:job", WAIT).unwrap();
    app.wait_for("text:PHP FastCGI started.").unwrap();
}

#[test]
fn stop_all_goes_in_dependency_order() {
    let fake = Arc::new(Fake {
        running: Mutex::new(vec![
            ServiceKind::Nginx,
            ServiceKind::Php,
            ServiceKind::Mysql,
            ServiceKind::Redis,
        ]),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("id:stop-php").unwrap();
    app.press("id:stop-all").unwrap();
    wait_for_call(&mut app, &fake, "Stop mysql");
    // Mailpit isn't installed, so "all" leaves it out.
    assert_eq!(
        fake.calls(),
        ["Stop nginx", "Stop php", "Stop redis", "Stop mysql"]
    );
    app.wait_for("text:Stop all services: done.").unwrap();
}

#[test]
fn start_all_takes_valkey_over_redis() {
    let fake = Arc::new(Fake {
        valkey: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("id:start-valkey").unwrap();
    app.wait_for("id:start-redis").unwrap();
    app.press("id:start-all").unwrap();
    wait_for_call(&mut app, &fake, "Start nginx");
    // Both serve port 6379: only Valkey starts.
    assert_eq!(
        fake.calls(),
        ["Start mysql", "Start valkey", "Start php", "Start nginx"]
    );
    app.wait_for("text:Start all services: done.").unwrap();
}

#[test]
fn optional_services_appear_once_installed() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.wait_for("id:start-redis").unwrap();
    // Listed, to install from their pages.
    app.wait_for("id:install-valkey").unwrap();
    app.wait_for("id:install-mailpit").unwrap();
    app.wait_for_gone("id:start-valkey", WAIT).unwrap();
    app.wait_for_gone("id:start-mailpit", WAIT).unwrap();
    app.press("id:install-mailpit").unwrap();
    app.wait_for("id:versions-mailpit").unwrap();
    // The catalog's default release, not a newer line (MySQL 9.7 beside 8.4).
    app.wait_for("text:Install 2.0.0").unwrap();
    drop(app);

    let fake = Arc::new(Fake {
        mailpit: true,
        running: Mutex::new(vec![ServiceKind::Mailpit]),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("id:stop-mailpit").unwrap();
    // Its web interface, while it runs.
    app.wait_for("id:open-mailpit").unwrap();
    app.wait_for("text:1025").unwrap();
}

#[test]
fn a_failure_shows_its_fix() {
    let fake = Arc::new(Fake {
        broken: Some(ServiceKind::Mysql),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("id:start-mysql").unwrap();
    app.press("id:start-mysql").unwrap();
    app.wait_for("text:MySQL failed to start.").unwrap();
    app.wait_for("text:fix: Free the port, then try again")
        .unwrap();
    // In the toast and in Activity.
    assert_eq!(app.screen().count("text:MySQL failed to start."), Ok(2));
    // An error stays; it offers to try again and the logs.
    app.wait_for("id:toast-1-retry-mysql").unwrap();
    app.press("id:toast-1-logs-mysql").unwrap();
    app.wait_for("text:first line of C:/fake/mysql.log\nlast line")
        .unwrap();
}

#[test]
fn nginx_config_test() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:test-nginx").unwrap();
    // A toast, with the output, and a line in Activity.
    app.wait_for("id:toast-1").unwrap();
    app.wait_for("text:nginx: configuration file test is successful")
        .unwrap();
    assert_eq!(
        app.screen().count("text:Nginx configuration is valid"),
        Ok(2)
    );
    app.press("id:dismiss-1").unwrap();
    app.wait_for_gone("id:toast-1", WAIT).unwrap();
    assert_eq!(
        app.screen().count("text:Nginx configuration is valid"),
        Ok(1)
    );
}

#[test]
fn versions_install_and_activate() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-svc-nginx").unwrap();
    // One service at a time: Nginx first.
    app.wait_for("id:versions-nginx").unwrap();
    app.wait_for_gone("id:install-php-3.0.0", Duration::from_millis(1))
        .unwrap();
    app.press("id:side-svc-php").unwrap();
    app.wait_for("id:install-php-3.0.0").unwrap();
    app.wait_for("text:installed, not in catalog").unwrap();
    app.press("id:install-php-3.0.0").unwrap();
    wait_for_call(&mut app, &fake, "install php 3.0.0");
    app.wait_for("text:PHP 3.0.0 installed.").unwrap();
    app.press("id:side-svc-mysql").unwrap();
    app.press("id:activate-mysql-1.0.0").unwrap();
    wait_for_call(&mut app, &fake, "use mysql 1.0.0");
    app.wait_for("text:MySQL 1.0.0 is active.").unwrap();
}

#[test]
fn a_mysql_upgrade_that_cannot_be_undone_asks_first() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-svc-mysql").unwrap();
    app.press("id:install-mysql-3.0.0").unwrap();
    app.wait_for("text:MySQL 2.0.0 -> 3.0.0 can't be undone in place.")
        .unwrap();
    app.wait_for("text:mysqldump --all-databases").unwrap();
    app.press("id:cancel-upgrade").unwrap();
    app.wait_for_gone("id:upgrade-question", WAIT).unwrap();
    assert!(fake.calls().iter().all(|c| !c.starts_with("install")));
    app.press("id:install-mysql-3.0.0").unwrap();
    app.press("id:confirm-upgrade").unwrap();
    wait_for_call(&mut app, &fake, "install mysql 3.0.0");
}

#[test]
fn versions_say_whether_a_newer_release_exists() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-svc-nginx").unwrap();
    // 2.0.0 is installed already: activated, not downloaded again.
    app.wait_for("text:2.0.0 is installed: activate it below.")
        .unwrap();
    app.press("id:side-svc-php").unwrap();
    app.wait_for("text:Upstream has 3.1.0, not in this wsv's catalog yet: it comes with the next wsv update (Settings).")
        .unwrap();
    app.press("id:side-svc-mysql").unwrap();
    app.wait_for("text:Up to date: the newest release.")
        .unwrap();
}

#[test]
fn a_newer_wsv_installs_from_the_sidebar() {
    let fake = Arc::new(Fake {
        newer: Mutex::new(Some("9.9.9")),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("text:Update & restart").unwrap();
    app.wait_for("text:9.9.9").unwrap();
    app.press("id:update-available").unwrap();
    wait_for_call(&mut app, &fake, "update 9.9.9");
    app.wait_for("text:wsv 9.9.9 is installed: restarting.")
        .unwrap();
}

#[test]
fn a_copy_that_cannot_update_itself_says_why_in_settings() {
    let fake = Arc::new(Fake {
        newer: Mutex::new(Some("9.9.9")),
        fixed: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("text:Update available").unwrap();
    app.press("id:update-available").unwrap();
    app.wait_for("text:This copy was not installed from a release.")
        .unwrap();
    assert!(!fake.calls().iter().any(|c| c.starts_with("update ")));
}

#[test]
fn a_newer_wsv_shows_and_installs_from_settings() {
    let fake = Arc::new(Fake {
        newer: Mutex::new(Some("9.9.9")),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    // The check runs at launch.
    app.wait_for("id:update-available").unwrap();
    app.press("id:side-settings").unwrap();
    app.wait_for("text:Update available").unwrap();
    app.wait_for("id:install-update").unwrap();
    app.wait_for("text:Install 9.9.9 and restart").unwrap();
    app.press("id:install-update").unwrap();
    wait_for_call(&mut app, &fake, "update 9.9.9");
    app.wait_for("text:wsv 9.9.9 is installed: restarting.")
        .unwrap();
}

#[test]
fn a_skipped_version_stays_quiet_until_the_next_one() {
    let fake = Arc::new(Fake {
        newer: Mutex::new(Some("9.9.9")),
        ..Fake::default()
    });
    let mut app = start_with(fake.clone(), Some(Clock::manual(SystemTime::now())));
    app.wait_for("id:update-available").unwrap();
    app.press("id:side-settings").unwrap();
    app.press("id:skip-update").unwrap();
    app.wait_for_gone("id:update-available", WAIT).unwrap();
    wait_for_call(&mut app, &fake, "save auto_start=false restart=true");
    assert_eq!(
        fake.settings.lock().unwrap().updates.skipped.as_deref(),
        Some("9.9.9")
    );
    // Check now still shows it, with the way back.
    app.press("id:check-update").unwrap();
    wait_for_checks(&mut app, &fake, 2);
    app.wait_for("text:Skipped").unwrap();
    app.wait_for("text:Install 9.9.9 and restart").unwrap();
    assert!(!app.shows("Update & restart"));
    app.press("id:unskip-update").unwrap();
    app.wait_for("id:update-available").unwrap();

    // Skipped again; the next release is offered as usual.
    app.press("id:skip-update").unwrap();
    app.wait_for_gone("id:update-available", WAIT).unwrap();
    *fake.newer.lock().unwrap() = Some("9.9.10");
    app.fast_forward(Duration::from_secs(60 * 60)).unwrap();
    app.wait_for("id:update-available").unwrap();
    app.wait_for("text:9.9.10").unwrap();
}

#[test]
fn a_newer_version_downloads_in_the_background() {
    let fake = Arc::new(Fake {
        newer: Mutex::new(Some("9.9.9")),
        ..Fake::default()
    });
    let prepared = |fake: &Fake| fake.prepared.lock().unwrap().clone();
    let mut app = start(fake.clone());
    app.press("id:side-settings").unwrap();
    app.wait_for("text:/^wsv 9.9.9 is available and downloaded/")
        .unwrap();
    assert_eq!(prepared(&fake).as_deref(), Some("9.9.9"));
    // Never installed without a click.
    assert!(!fake.calls().iter().any(|c| c.starts_with("update ")));

    // Skipped: the download goes. Undone: it comes back.
    app.press("id:skip-update").unwrap();
    app.wait_for("text:Skipped").unwrap();
    app.wait_until("the download", WAIT, |_| prepared(&fake).is_none())
        .unwrap();
    app.press("id:unskip-update").unwrap();
    app.wait_until("the download", WAIT, |_| prepared(&fake).is_some())
        .unwrap();

    // Switched off: not downloaded, still offered.
    app.press("id:download-updates").unwrap();
    app.wait_until("the download", WAIT, |_| prepared(&fake).is_none())
        .unwrap();
    app.wait_for("text:/^wsv 9.9.9 is available \\(this/")
        .unwrap();
    app.wait_for("id:install-update").unwrap();
}

#[test]
fn a_version_skipped_earlier_is_quiet_at_launch() {
    let fake = Arc::new(Fake {
        newer: Mutex::new(Some("9.9.9")),
        ..Fake::default()
    });
    fake.settings.lock().unwrap().updates.skipped = Some("9.9.9".into());
    let mut app = start(fake.clone());
    wait_for_checks(&mut app, &fake, 1);
    app.press("id:side-settings").unwrap();
    app.wait_for("text:Skipped").unwrap();
    assert!(!app.shows("Update & restart"));
}

/// The app lives in the tray for weeks: a release published after launch
/// is found by the hourly check, and a check that fails in the background
/// (offline) keeps the offer instead of reporting an error.
#[test]
fn a_release_published_later_is_found_in_the_background() {
    let fake = Arc::new(Fake::default());
    let mut app = start_with(fake.clone(), Some(Clock::manual(SystemTime::now())));
    wait_for_checks(&mut app, &fake, 1);
    app.press("id:side-settings").unwrap();
    app.wait_for("text:Up to date").unwrap();

    *fake.newer.lock().unwrap() = Some("9.9.9");
    app.fast_forward(Duration::from_secs(60 * 60)).unwrap();
    wait_for_checks(&mut app, &fake, 2);
    app.wait_for("text:Update & restart").unwrap();
    app.wait_for("text:Update available").unwrap();

    *fake.offline.lock().unwrap() = true;
    app.fast_forward(Duration::from_secs(60 * 60)).unwrap();
    wait_for_checks(&mut app, &fake, 3);
    assert!(app.shows("Update & restart"));
    assert!(app.shows("Update available"));
    assert!(!app.shows("Couldn't check"));

    // Check now does report it.
    app.press("id:check-update").unwrap();
    wait_for_checks(&mut app, &fake, 4);
    app.wait_for("text:Couldn't check").unwrap();
}

fn wait_for_checks(app: &mut Headless, fake: &Fake, n: usize) {
    let count = || *fake.checks.lock().unwrap();
    app.wait_until("update checks", WAIT, |_| count() >= n)
        .unwrap_or_else(|e| panic!("{} update checks, not {n}: {e}", count()));
    app.settle();
}

#[test]
fn logs_show_the_tail() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-logs").unwrap();
    app.wait_for("text:first line of C:/fake/nginx.log\nlast line")
        .unwrap();
    app.press("id:logs-mysql").unwrap();
    app.wait_for("text:first line of C:/fake/mysql.log\nlast line")
        .unwrap();
}

#[test]
fn logs_of_the_supervisor() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-logs").unwrap();
    app.press("id:logs-wsvd").unwrap();
    app.wait_for("text:first line of C:/fake/wsvd.log\nlast line")
        .unwrap();
}

#[test]
fn settings_change_the_document_root() {
    let fake = Arc::new(Fake::default());
    *fake.root.lock().unwrap() = Some("D:/sites".into());
    let mut app = start(fake.clone());
    app.press("id:side-settings").unwrap();
    app.wait_for("text:D:/sites").unwrap();
    app.wait_for("id:change-document-root").unwrap();
    // Back to the default: a job, after which the row reads it again.
    app.press("id:reset-document-root").unwrap();
    wait_for_call(&mut app, &fake, "document root None");
    app.wait_for("text:The document root is now C:/www.")
        .unwrap();
    app.wait_for("text:C:/www").unwrap();
    // The default has nothing to go back to.
    app.wait_for_gone("id:reset-document-root", WAIT).unwrap();
}

#[test]
fn stack_mysql_stores_and_forgets_the_root_password() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    // From MySQL's row in the sidebar to its page.
    app.wait_for("id:side-svc-mysql").unwrap();
    app.press("id:side-svc-mysql").unwrap();
    app.wait_for("text:Not set").unwrap();
    // Nothing stored: nothing to forget.
    app.wait_for_gone("id:forget-mysql-password", WAIT).unwrap();
    // MySQL takes neither: the error says what to give.
    app.type_text("id:new-mysql-password", "wrong").unwrap();
    app.press("id:store-mysql-password").unwrap();
    wait_for_call(&mut app, &fake, r#"store password "wrong" current=None"#);
    app.wait_for("text:fix: Give the current root password too, so wsv can change it.")
        .unwrap();
    // With the current one too.
    app.type_text("id:new-mysql-password", "n3w").unwrap();
    app.type_text("id:current-mysql-password", "old").unwrap();
    app.press("id:store-mysql-password").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"store password "n3w" current=Some("old")"#,
    );
    app.wait_for("text:MySQL root password stored.").unwrap();
    drop(app);

    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-svc-mysql").unwrap();
    app.wait_for("text:Stored").unwrap();
    // Asks first.
    app.press("id:forget-mysql-password").unwrap();
    app.press("id:confirm-forget-mysql-password").unwrap();
    wait_for_call(&mut app, &fake, "forget password");
    app.wait_for("text:Stored MySQL root password deleted.")
        .unwrap();
}

#[test]
fn settings_trust_the_local_ca() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-settings").unwrap();
    app.wait_for("text:Not trusted").unwrap();
    app.wait_for("text:2036-11-30 09:15 UTC").unwrap();
    app.press("id:trust-ca").unwrap();
    wait_for_call(&mut app, &fake, "trust ca true");
    app.wait_for("text:The local CA is trusted.").unwrap();
    // Read again after the job: now it can be untrusted.
    app.press("id:untrust-ca").unwrap();
    wait_for_call(&mut app, &fake, "trust ca false");
}

#[test]
fn a_sites_page_shows_its_details() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-site-blog").unwrap();
    wait_for_call(&mut app, &fake, "info blog");
    app.wait_for("id:site-details-blog").unwrap();
    app.wait_for("text:My blog").unwrap();
    app.wait_for("text:C:/fake/sites/blog.conf").unwrap();
    app.wait_for("text:blog.local → 127.0.0.1").unwrap();
    app.wait_for("text:All files").unwrap();
    // What serves it.
    app.wait_for("id:served-logs-nginx").unwrap();
    app.press("id:served-logs-php").unwrap();
    app.wait_for("text:first line of C:/fake/php.log\nlast line")
        .unwrap();
}

#[test]
fn settings_save_options_and_control_the_supervisor() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-settings").unwrap();
    app.wait_for(
        "text:Not running. The services work as usual, but nothing restarts one that stops.",
    )
    .unwrap();
    app.wait_for("text:C:/fake/data").unwrap();
    // Reading the settings saves nothing; ticking a box saves it.
    app.press("id:auto-start").unwrap();
    wait_for_call(&mut app, &fake, "save auto_start=true restart=true");
    app.press("id:restart-crashed").unwrap();
    wait_for_call(&mut app, &fake, "save auto_start=true restart=false");
    assert_eq!(
        fake.calls(),
        [
            "save auto_start=true restart=true",
            "save auto_start=true restart=false"
        ]
    );

    app.press("id:start-wsvd").unwrap();
    wait_for_call(&mut app, &fake, "supervisor start");
    app.wait_for("text:wsvd started (PID 7).").unwrap();
    app.wait_for(&format!("text:PID 7 · up 1m · v{}", wsv_core::VERSION))
        .unwrap();
    app.wait_for("text:Nginx stopped unexpectedly; restarting it.")
        .unwrap();
    app.press("id:stop-wsvd").unwrap();
    wait_for_call(&mut app, &fake, "supervisor stop");
    app.wait_for(
        "text:Not running. The services work as usual, but nothing restarts one that stops.",
    )
    .unwrap();
}

#[test]
fn settings_fold_the_recent_activity() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-settings").unwrap();
    app.wait_for("text:wsvd isn't running, so nothing is recorded.")
        .unwrap();
    // Only what can be done now: nothing to stop, restart or fold.
    for id in ["stop-wsvd", "restart-wsvd", "toggle-activity"] {
        assert_eq!(app.screen().count(&format!("id:{id}")).unwrap(), 0, "{id}");
    }
    app.press("id:start-wsvd").unwrap();
    app.wait_for("text:Nginx stopped unexpectedly; restarting it.")
        .unwrap();
    app.wait_for("id:restart-wsvd").unwrap();
    app.wait_for_gone("id:start-wsvd", WAIT).unwrap();
    app.press("id:toggle-activity").unwrap();
    app.wait_for_gone("text:Nginx stopped unexpectedly; restarting it.", WAIT)
        .unwrap();
    app.press("id:toggle-activity").unwrap();
    app.wait_for("text:Nginx stopped unexpectedly; restarting it.")
        .unwrap();
}

/// A group's name is in its card. At every width the cards line up and hold
/// their rows.
#[test]
fn settings_fit_every_width() {
    let fake = Arc::new(Fake::default());
    *fake.root.lock().unwrap() = Some(LONG_PATH.into());
    let mut app = start(fake.clone());
    app.press("id:side-settings").unwrap();
    app.wait_for("id:reset-document-root").unwrap();
    app.wait_for("text:2036-11-30 09:15 UTC").unwrap();
    app.wait_for("text:Data folder").unwrap();
    for width in [1920.0, 1400.0, 1000.0, 700.0] {
        app.set_viewport(Size::new(Points(width), Points(900.0)))
            .unwrap();
        app.settle();
        let at = |id: &str| app.screen().layout(id).unwrap().unwrap().bounds;
        let (name, rows) = (at("text:Supervisor (wsvd)"), at("id:supervisor"));
        let card = at("id:settings-supervisor");
        for id in ["general", "https", "files"] {
            let other = at(&format!("id:settings-{id}"));
            assert_eq!(other.origin.x, card.origin.x, "{id} at {width}");
            assert_eq!(other.size.width, card.size.width, "{id} at {width}");
        }
        assert_eq!(name.origin.x, rows.origin.x, "{width}");
        assert!(name.origin.x > card.origin.x, "{width}");
        assert!(name.origin.y > card.origin.y, "{width}");
        assert!(name.origin.y < rows.origin.y, "{width}");
        let end = |b: nsh_engine::Bounds<Points>| b.origin.x.0 + b.size.width.0;
        for id in [
            "check-update",
            "change-document-root",
            "reset-document-root",
            "document-root",
            "start-wsvd",
            "auto-start",
            "restart-crashed",
            "wsvd-log",
            "trust-ca",
            "locations",
        ] {
            let b = at(&format!("id:{id}"));
            assert!(
                end(b) <= end(rows) + 0.5,
                "{id} at {width}: {b:?} in {rows:?}"
            );
        }
        // Paths stay on one line.
        assert!(at("id:document-root").size.height.0 < 24.0, "{width}");
    }
}

#[test]
fn the_supervisor_pushes_status() {
    let (tx, rx) = mpsc::channel();
    let fake = Arc::new(Fake {
        feed: Mutex::new(Some(rx)),
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.wait_for("id:supervisor-state").unwrap();
    app.wait_for("text:off").unwrap();
    // Nginx up and kept; MySQL down and given up on.
    let services = ServiceKind::ALL
        .iter()
        .map(|&k| {
            let optional = matches!(k, ServiceKind::Mailpit | ServiceKind::Valkey);
            status(k, k == ServiceKind::Nginx, !optional)
        })
        .collect();
    tx.send(Update {
        services,
        supervisor: sup_info(true),
    })
    .unwrap();
    app.wait_for("text:keeping 1").unwrap();
    // Under MySQL's row.
    app.wait_for("text:wsvd stopped restarting it: it kept stopping. Start it to try again.")
        .unwrap();
    // Its event, in Activity.
    app.wait_for("text:wsvd: Nginx stopped unexpectedly; restarting it.")
        .unwrap();
    // Nginx's page says it is kept.
    app.press("id:side-svc-nginx").unwrap();
    app.wait_for("text:keeps it running").unwrap();
    app.press("id:side-overview").unwrap();
    // The supervisor went away: back to polling.
    drop(tx);
    app.wait_for("text:off").unwrap();
}

#[test]
fn create_a_site_with_a_password_for_the_session() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.wait_for("text:The MySQL root password is needed to create or delete sites.")
        .unwrap();
    app.type_text("text:MySQL root password", "s3cret").unwrap();
    app.press("id:use-password").unwrap();
    app.wait_for_gone(
        "text:The MySQL root password is needed to create or delete sites.",
        WAIT,
    )
    .unwrap();
    app.type_text("id:site-name", "store").unwrap();
    app.press("id:create-site").unwrap();
    // The admin password was generated (20 characters) when the form opened.
    wait_for_call(
        &mut app,
        &fake,
        r#"create store install=true hosts=true password=Some("s3cret") wp=latest access=all title=Some("store") admin_password=20"#,
    );
    app.wait_for("text:Site store created.").unwrap();
    // The form is gone: the site's page shows the password it generated.
    app.wait_for("id:new-password").unwrap();
    app.wait_for("text:generated:20").unwrap();
}

/// Create "store" with the password the form generated.
fn create_store(unlisted: bool) -> Headless {
    let mut app = start(Arc::new(Fake {
        has_password: true,
        unlisted,
        ..Fake::default()
    }));
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "store").unwrap();
    app.press("id:create-site").unwrap();
    app.wait_for("id:new-user").unwrap();
    app.wait_for("text:generated:20").unwrap();
    app
}

#[test]
fn a_generated_login_stays_on_the_site_page_until_saved() {
    let mut app = create_store(false);
    // More results than toasts fit, another page, and the toasts' end.
    for _ in 0..4 {
        app.press("id:copy-password").unwrap();
    }
    app.press("id:side-site-blog").unwrap();
    app.wait_for_gone("id:new-login", WAIT).unwrap();
    app.wait_for_gone("text:The password copied.", Duration::from_secs(8))
        .unwrap();
    app.press("id:side-site-store").unwrap();
    app.wait_for("text:generated:20").unwrap();
    app.press("id:login-saved").unwrap();
    app.wait_for_gone("id:new-login", WAIT).unwrap();
}

#[test]
fn a_generated_login_shows_even_if_the_sites_cannot_be_read() {
    let mut app = create_store(true);
    app.wait_for_gone("id:side-site-blog", WAIT).unwrap();
    app.wait_for("text:generated:20").unwrap();
}

#[test]
fn deleting_a_site_forgets_its_generated_login() {
    let mut app = create_store(false);
    app.wait_for("id:delete-store").unwrap();
    app.press("id:delete-store").unwrap();
    app.press("id:confirm-delete-store").unwrap();
    app.wait_for_gone("id:side-site-store", WAIT).unwrap();
    // The same name again, with a password of the user's own.
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "store").unwrap();
    app.clear("id:admin-password").unwrap();
    app.type_text("id:admin-password", "my own").unwrap();
    app.press("id:create-site").unwrap();
    app.wait_for("id:side-site-store").unwrap();
    app.wait_for("id:delete-store").unwrap();
    app.wait_for_gone("id:new-login", Duration::from_millis(1))
        .unwrap();
}
#[test]
fn a_typed_admin_password_is_not_shown_again_and_names_are_lower_case() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "WP").unwrap();
    app.wait_for("text:Opens at http://wp.local").unwrap();
    app.clear("id:admin-password").unwrap();
    app.type_text("id:admin-password", "my own").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"create wp install=true hosts=true password=None wp=latest access=all title=Some("WP") admin_password=6"#,
    );
    app.wait_for("text:Site wp created.").unwrap();
    app.wait_for_gone("id:new-password", WAIT).unwrap();
}

#[test]
fn a_free_form_name_an_older_wordpress_and_site_only_files() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "My Café").unwrap();
    app.wait_for("text:Opens at http://my-cafe.local").unwrap();
    // The releases from wordpress.org become choices.
    app.wait_for("text:Latest (7.1.5)").unwrap();
    app.press("id:wp-7.0.9").unwrap();
    app.wait_for("text:Core auto-updates stay off, to keep this version.")
        .unwrap();
    app.press("id:access-site").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"create my-cafe install=true hosts=true password=None wp=7.0.9 access=site title=Some("My Café") admin_password=20"#,
    );
}

#[test]
fn any_wordpress_version_can_be_typed() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "old").unwrap();
    app.press("id:wp-other").unwrap();
    app.type_text("id:wp-other-version", "6.x").unwrap();
    app.wait_for("text:/^Invalid WordPress version: 6.x/")
        .unwrap();
    // Create stays disabled until the version is a valid one.
    assert!(app.press("id:create-site").is_err());
    assert!(fake.calls().is_empty());
    app.clear("id:wp-other-version").unwrap();
    app.type_text("id:wp-other-version", "6.8").unwrap();
    app.wait_for_gone("text:/^Invalid WordPress version/", WAIT)
        .unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"create old install=true hosts=true password=None wp=6.8 access=all title=Some("old") admin_password=20"#,
    );
}

#[test]
fn the_create_form_checks_the_name_as_you_type_and_cancels() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "store").unwrap();
    app.wait_for("text:Opens at http://store.local").unwrap();
    // A name with nothing to make a host name of.
    app.clear("id:site-name").unwrap();
    app.type_text("id:site-name", "!!").unwrap();
    app.wait_for("text:Site name needs at least one letter or number.")
        .unwrap();
    app.press("id:cancel-create").unwrap();
    app.wait_for_gone("id:create-form", WAIT).unwrap();
    app.wait_for("id:svc-row-nginx").unwrap();
    assert!(fake.calls().is_empty());
}

#[test]
fn a_site_in_its_own_folder_at_its_own_domain() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "news").unwrap();
    // The folder follows the name until it is edited.
    app.wait_for("text:In the document root. Any new or empty folder works.")
        .unwrap();
    app.wait_for("text:C:/www/news").unwrap();
    app.clear("id:site-path").unwrap();
    app.type_text("id:site-path", "D:/Sites/news").unwrap();
    app.wait_for("text:A new folder is created there.").unwrap();
    // The domain is under Advanced.
    app.wait_for_gone("id:site-domain", Duration::from_millis(1))
        .unwrap();
    app.press("id:advanced").unwrap();
    app.wait_for("text:Empty: news.local").unwrap();
    app.type_text("id:site-domain", "News.Test").unwrap();
    app.wait_for("text:Opens at http://news.test").unwrap();
    app.wait_for("text:127.0.0.1 news.test").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"create news path=Some("D:/Sites/news") domain=Some("News.Test")"#,
    );
}

#[test]
fn taken_names_folders_and_domains_block_create() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "blog").unwrap();
    app.wait_for("text:Site blog already exists.").unwrap();
    assert!(app.press("id:create-site").is_err());
    app.clear("id:site-name").unwrap();
    app.type_text("id:site-name", "news").unwrap();
    app.wait_for_gone("text:Site blog already exists.", WAIT)
        .unwrap();

    app.clear("id:site-path").unwrap();
    app.type_text("id:site-path", "D:/x/full").unwrap();
    app.wait_for("text:Folder is not empty: D:/x/full").unwrap();
    assert!(app.press("id:create-site").is_err());
    app.clear("id:site-path").unwrap();
    app.type_text("id:site-path", "D:/x/mine").unwrap();
    app.wait_for("text:/^An empty folder of yours/").unwrap();

    app.press("id:advanced").unwrap();
    app.type_text("id:site-domain", "shop.test").unwrap();
    app.wait_for("text:Another site already uses the domain shop.test.")
        .unwrap();
    assert!(app.press("id:create-site").is_err());
    app.clear("id:site-domain").unwrap();
    app.type_text("id:site-domain", "no_dots").unwrap();
    app.wait_for("text:/^Invalid domain \"no_dots\"/").unwrap();
    assert!(app.press("id:create-site").is_err());
    app.clear("id:site-domain").unwrap();
    app.type_text("id:site-domain", "news.test").unwrap();
    app.wait_for("text:Opens at http://news.test").unwrap();
    assert!(fake.calls().is_empty());
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"create news path=Some("D:/x/mine") domain=Some("news.test")"#,
    );
}

#[test]
fn a_site_in_a_folder_of_its_own_keeps_it_on_delete() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-site-shop").unwrap();
    app.wait_for("text:D:/Projects/shop").unwrap();
    app.wait_for("text:https://shop.test").unwrap();
    app.press("id:delete-shop").unwrap();
    app.wait_for("text:/empties the folder \\(kept: it existed before the site\\)/")
        .unwrap();
    app.wait_for("text:Remove shop.test from the hosts file")
        .unwrap();
    app.press("id:confirm-delete-shop").unwrap();
    wait_for_call(&mut app, &fake, "delete shop hosts=true password=None");
}

#[test]
fn a_site_over_https() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "secure").unwrap();
    app.wait_for("text:Opens at http://secure.local").unwrap();
    // HTTPS is under Advanced, off by default.
    app.wait_for_gone("id:https-on", Duration::from_millis(1))
        .unwrap();
    app.press("id:advanced").unwrap();
    app.wait_for("text:/^Plain http:\\/\\//").unwrap();
    app.press("id:https-on").unwrap();
    app.wait_for("text:Opens at https://secure.local").unwrap();
    app.wait_for("text:/^Certified by wsv's local CA/").unwrap();
    app.wait_for("text:/Windows may ask to trust it/").unwrap();
    // The summary's address follows.
    app.wait_for("text:https://secure.local").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(&mut app, &fake, "create secure https");
}

#[test]
fn https_turns_on_and_off_from_a_sites_row() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-site-shop").unwrap();
    // shop is on HTTPS: its switch is on.
    app.wait_for("text:On: certified by wsv's local CA")
        .unwrap();
    app.press("id:https-shop").unwrap();
    wait_for_call(&mut app, &fake, "https shop off password=None");
    app.press("id:side-site-blog").unwrap();
    app.wait_for("text:Off: plain http://").unwrap();
    app.press("id:https-blog").unwrap();
    wait_for_call(&mut app, &fake, "https blog on password=None");
    app.wait_for("text:HTTPS on for blog.").unwrap();
}

#[test]
fn delete_asks_first() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-site-blog").unwrap();
    wait_for_call(&mut app, &fake, "info blog");
    // From the ⋯ menu: a question first, nothing deleted yet.
    app.press("id:site-menu").unwrap();
    app.wait_for("id:site-menu-delete").unwrap();
    app.wait_for("text:Ctrl O").unwrap();
    app.press("id:site-menu-delete").unwrap();
    app.wait_for("text:/^Delete blog\\? This drops the database/")
        .unwrap();
    assert!(fake.calls().iter().all(|c| !c.starts_with("delete")));
    app.press("id:confirm-delete-blog").unwrap();
    wait_for_call(&mut app, &fake, "delete blog hosts=true password=None");
    app.wait_for("text:Site blog deleted.").unwrap();
    // Back to the Overview.
    app.wait_for("id:svc-row-nginx").unwrap();
}

#[test]
fn a_sites_menu_copies_and_opens() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-site-blog").unwrap();
    app.press("id:copy-address").unwrap();
    app.wait_for("text:The address copied.").unwrap();
    assert_eq!(app.screen().clipboard(), Some("http://blog.local"));
    app.press("id:site-menu").unwrap();
    app.press("id:site-menu-db").unwrap();
    app.wait_for("text:The database credentials copied.")
        .unwrap();
}

#[test]
fn a_site_started_from_a_wordpress_folder() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "copy").unwrap();
    app.wait_for("id:wp-latest").unwrap();
    app.press("id:start-folder").unwrap();
    // The installer and the version belong to a fresh WordPress only.
    app.wait_for_gone("id:wp-latest", WAIT).unwrap();
    app.wait_for_gone("text:Run the WordPress installer now", WAIT)
        .unwrap();
    app.wait_for("text:Type a path or press Change….").unwrap();
    assert!(app.press("id:create-site").is_err());
    app.type_text("id:source-path", "D:/Elsewhere").unwrap();
    app.wait_for("text:No WordPress in D:/Elsewhere.").unwrap();
    assert!(app.press("id:create-site").is_err());
    app.clear("id:source-path").unwrap();
    app.type_text("id:source-path", "D:/Old/blog").unwrap();
    app.wait_for("text:WordPress 6.9.1; database dump: D:/Old/blog/backup.sql")
        .unwrap();
    app.wait_for("text:from the folder (6.9.1)").unwrap();
    app.wait_for("text:/becomes http:\\/\\/copy.local throughout the database/")
        .unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        "create copy from=D:/Old/blog sql=None install=false",
    );
}

#[test]
fn a_site_started_from_a_backup_and_its_dump() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "restored").unwrap();
    app.press("id:start-backup").unwrap();
    // A folder is no backup.
    app.type_text("id:source-path", "D:/Old/blog").unwrap();
    app.wait_for("text:This is a folder: choose Folder to start from it.")
        .unwrap();
    assert!(app.press("id:create-site").is_err());
    app.clear("id:source-path").unwrap();
    app.type_text("id:source-path", "D:/Backups/files.zip")
        .unwrap();
    app.wait_for("text:/^No database dump/").unwrap();
    assert!(app.press("id:create-site").is_err());
    app.type_text("id:source-sql", "D:/dumps/db.sql").unwrap();
    app.wait_for("text:WordPress; database dump: D:/dumps/db.sql")
        .unwrap();
    app.wait_for("text:from the backup").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        r#"create restored from=D:/Backups/files.zip sql=Some("D:/dumps/db.sql") install=false"#,
    );
    assert!(fake.calls().iter().all(|c| !c.contains("install=true")));
}

#[test]
fn a_site_started_from_a_wpress_backup() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "migrated").unwrap();
    app.press("id:start-backup").unwrap();
    app.type_text("id:source-path", "D:/Backups/site.wpress")
        .unwrap();
    app.wait_for("text:/^All-in-One WP Migration backup: WordPress 6.8.3 is downloaded/")
        .unwrap();
    app.wait_for("text:6.8.3 (downloaded)").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(
        &mut app,
        &fake,
        "create migrated from=D:/Backups/site.wpress sql=None install=false",
    );
}

#[test]
fn a_site_on_a_pinned_php_version() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-new-site").unwrap();
    app.type_text("id:site-name", "legacy").unwrap();
    // The summary shows the active version until another is picked.
    app.wait_for("text:8.6.0 (active)").unwrap();
    app.press("id:advanced").unwrap();
    app.wait_for("text:Default (8.6)").unwrap();
    app.wait_for("text:/^The active version \\(PHP 8.6.0\\)/")
        .unwrap();
    app.press("id:php-8.3").unwrap();
    app.wait_for("text:/^PHP 8.3.37, in a pool of its own \\(ports 18300\\+\\)/")
        .unwrap();
    app.wait_for("text:8.3.37 (pinned)").unwrap();
    // The active version, pinned: it stays when another is activated.
    app.press("id:php-8.6").unwrap();
    app.wait_for("text:/the site stays on 8.6 when another is activated/")
        .unwrap();
    app.press("id:php-8.3").unwrap();
    app.press("id:create-site").unwrap();
    wait_for_call(&mut app, &fake, "create legacy php=8.3");
}

#[test]
fn php_version_switches_from_a_sites_row() {
    let fake = Arc::new(Fake {
        has_password: true,
        ..Fake::default()
    });
    let mut app = start(fake.clone());
    app.press("id:side-site-blog").unwrap();
    app.wait_for("id:php-panel-blog").unwrap();
    // Pressing its current choice does nothing.
    app.press("id:site-php-blog-default").unwrap();
    app.press("id:site-php-blog-8.4").unwrap();
    wait_for_call(&mut app, &fake, "php blog 8.4");
    assert!(fake.calls().iter().all(|c| c != "php blog default"));
    app.wait_for("text:blog runs on PHP 8.4.").unwrap();
    // shop is pinned to 8.3.
    app.press("id:side-site-shop").unwrap();
    app.wait_for("text:/^PHP 8.3.37, in a pool of its own/")
        .unwrap();
    app.press("id:site-php-shop-default").unwrap();
    wait_for_call(&mut app, &fake, "php shop default");
}

#[test]
fn stack_shows_a_services_config_files_and_leads_to_its_logs() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    // Once installed (the first status says so).
    app.wait_for("id:side-svc-redis").unwrap();
    app.press("id:side-svc-redis").unwrap();
    app.wait_for("id:config-redis").unwrap();
    app.wait_for("text:C:/fake/redis/settings.conf").unwrap();
    app.wait_for("id:open-config-settings.conf").unwrap();
    // The root password belongs to MySQL's page only.
    app.wait_for_gone("id:mysql-password", Duration::from_millis(1))
        .unwrap();
    // Its logs: the Logs page opens on the same service.
    app.press("id:logs-of-redis").unwrap();
    app.wait_for("text:first line of C:/fake/redis.log\nlast line")
        .unwrap();
}

#[test]
fn php_versions_can_be_installed_without_activating() {
    let fake = Arc::new(Fake::default());
    let mut app = start(fake.clone());
    app.press("id:side-svc-php").unwrap();
    app.wait_for("id:install-only-php-3.0.0").unwrap();
    // PHP only: other stacks have one active version and nothing pinned.
    app.wait_for_gone("id:install-only-nginx-3.0.0", Duration::from_millis(1))
        .unwrap();
    app.press("id:install-only-php-3.0.0").unwrap();
    wait_for_call(&mut app, &fake, "install-only php 3.0.0");
    app.wait_for("text:PHP 3.0.0 downloaded.").unwrap();
}
