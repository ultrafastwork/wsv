//! PHP FastCGI: a pool of php-cgi workers on consecutive ports, kept alive by
//! the watchdog (`wsv php-watchdog`). The default pool runs the active
//! version; each pinned PHP version that isn't the active one runs a pool of
//! its own from its versioned folder, with its own watchdog (`php_pool`).
//! Reference: `src/utils/php-util.js`, `src/commands/{start,stop}/*-php.js`.

use super::php_pool::{self, Plan, Pool};
use super::watchdog::WatchdogArgs;
use super::{
    Outcome, OutcomeKind, PoolStatus, PortStatus, Reporter, Service, ServiceKind, ServiceStatus,
    State, base_status, describe_all, port_owners,
};
use crate::config::{Config, LISTEN_ADDRESS, PHP_BASE_PORT};
use crate::error::{Context, Error, Result};
use crate::platform;
use crate::process::{self, PHP_CGI_EXE, Snapshot};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// One pool to launch: where php-cgi lives, its ports and its log.
struct Target {
    label: String,
    dir: PathBuf,
    base_port: u16,
    log: PathBuf,
}

pub struct Php<'a> {
    cfg: &'a Config,
}

impl<'a> Php<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        Self { cfg }
    }

    fn dir(&self) -> &Path {
        &self.cfg.php().install
    }

    pub fn php_cgi(&self) -> PathBuf {
        self.dir().join(platform::exe_name(PHP_CGI_EXE))
    }

    pub fn log_file(&self) -> PathBuf {
        self.cfg.logs_dir().join("php-watchdog.log")
    }

    fn port_range(&self, base: u16) -> String {
        let last = base + self.cfg.php_workers - 1;
        if last == base {
            format!("{LISTEN_ADDRESS}:{base}")
        } else {
            format!("{LISTEN_ADDRESS}:{base}-{last}")
        }
    }

    fn default_target(&self) -> Target {
        Target {
            label: "PHP FastCGI".into(),
            dir: self.dir().to_path_buf(),
            base_port: PHP_BASE_PORT,
            log: self.log_file(),
        }
    }

    fn pool_target(&self, pool: &Pool) -> Option<Target> {
        Some(Target {
            label: pool.label(),
            dir: pool.dir.clone()?,
            base_port: pool.base_port(),
            log: pool.log_file(self.cfg),
        })
    }

    /// The watchdog runs from its own copy of wsv, so a long-running
    /// watchdog never locks the `wsv` binary against upgrades or rebuilds.
    fn watchdog_exe(&self) -> Result<PathBuf> {
        let me = std::env::current_exe().context(|| "Could not find the wsv executable".into())?;
        let copy = self
            .cfg
            .data_dir
            .join("bin")
            .join(platform::exe_name(process::WATCHDOG_EXE));
        // A running watchdog locks the copy: use it as it is, then.
        if copy.is_file() && running_watchdog_copy(&copy) {
            return Ok(copy);
        }
        let copied = copy
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::copy(&me, &copy));
        // If the copy is locked (an old watchdog still runs), use wsv itself.
        Ok(if copied.is_ok() { copy } else { me })
    }

    /// Start a watchdog and wait until every worker accepts connections.
    fn launch(&self, t: &Target) -> Result<u32> {
        let php_cgi = t.dir.join(platform::exe_name(PHP_CGI_EXE));
        if !php_cgi.is_file() {
            return Err(
                Error::new(format!("php-cgi.exe not found at: {}", php_cgi.display()))
                    .hint("Install PHP with: wsv stack install php"),
            );
        }
        // An open port would make the readiness check pass without our workers.
        let ports = php_pool::pool_ports(t.base_port, self.cfg.php_workers);
        if let Some(owners) = port_owners(&ports)? {
            return Err(Error::new(format!(
                "Port(s) {owners} already in use, so {} can't start.",
                t.label
            ))
            .hint("Stop that program (or set PHP_WORKERS lower), then run: wsv stack start php"));
        }

        let exe = self.watchdog_exe()?;
        let args = crate::internal::watchdog_command(&WatchdogArgs {
            php_cgi: php_cgi.clone(),
            host: LISTEN_ADDRESS,
            base_port: t.base_port,
            workers: self.cfg.php_workers,
            log_file: t.log.clone(),
        });
        let mut child = platform::spawn_background(
            Command::new(&exe)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .context(|| format!("Failed to start the watchdog of {}", t.label))?;
        let pid = child.id();

        let mut exited = None;
        let ready =
            process::wait_until(Duration::from_secs(10), Duration::from_millis(100), || {
                if let Ok(Some(status)) = child.try_wait() {
                    exited = Some(status);
                    return true;
                }
                platform::listening_sockets()
                    .is_ok_and(|ls| ports.iter().all(|p| ls.iter().any(|l| l.port == *p)))
            });
        let hint = format!("See {}", t.log.display());
        if let Some(status) = exited {
            return Err(Error::new(format!(
                "The watchdog of {} exited during startup ({status}).",
                t.label
            ))
            .hint(hint));
        }
        if !ready {
            return Err(Error::new(format!(
                "{} did not start listening on {}.",
                t.label,
                self.port_range(t.base_port)
            ))
            .hint(hint));
        }
        Ok(pid)
    }

    /// Whether a pool runs from `dir` (workers or its watchdog).
    fn runs(snap: &Snapshot, dir: &Path) -> bool {
        !snap.managed(PHP_CGI_EXE, dir).is_empty() || !snap.php_watchdogs(dir).is_empty()
    }

    /// Stop the pool in `dir`: watchdogs first, so they can't restart the
    /// workers, then the workers. Returns whether anything ran.
    fn stop_dir(dir: &Path) -> Result<bool> {
        let snap = Snapshot::capture()?;
        let watchdogs: Vec<u32> = snap.php_watchdogs(dir).iter().map(|p| p.pid).collect();
        if snap.managed(PHP_CGI_EXE, dir).is_empty() && watchdogs.is_empty() {
            return Ok(false);
        }
        let killed: Vec<u32> = watchdogs
            .into_iter()
            .filter(|&p| platform::kill(p))
            .collect();
        if !process::wait_for_exit(&killed, Duration::from_secs(5)) {
            return Err(Error::new("Failed to stop the PHP watchdog.")
                .hint(platform::elevated_retry("wsv stack stop php")));
        }
        // Always kill this install's workers too: the Node watchdog doesn't
        // take them down with it, and one may have just been respawned.
        let killed = process::kill_in_dir(PHP_CGI_EXE, dir)?;
        process::wait_for_exit(&killed, Duration::from_secs(5));
        if !Snapshot::capture()?.managed(PHP_CGI_EXE, dir).is_empty() {
            return Err(Error::new(format!(
                "php-cgi.exe is still running in {} (could not be stopped; it may run elevated).",
                dir.display()
            ))
            .hint(platform::elevated_retry("wsv stack stop php")));
        }
        Ok(true)
    }

    /// Start the pools of pinned versions that should run and don't
    /// (`stop: false`), or stop pools nobody needs any more (`stop: true`).
    /// Only while the default pool runs: a stopped PHP starts them all with
    /// `wsv stack start php`. Returns a line per change.
    pub fn sync_pools(&self, stop: bool, r: &dyn Reporter) -> Result<Vec<String>> {
        let snap = Snapshot::capture()?;
        if !Self::runs(&snap, self.dir()) {
            return Ok(Vec::new());
        }
        let plan = Plan::load(self.cfg);
        if stop {
            self.stop_unused(&plan, &snap, r)
        } else {
            self.start_pools(&plan, &snap, r)
        }
    }

    /// Start every needed pool that isn't running. A pool that fails is
    /// reported, the rest still start.
    fn start_pools(&self, plan: &Plan, snap: &Snapshot, r: &dyn Reporter) -> Result<Vec<String>> {
        let mut done = Vec::new();
        let mut failed = Vec::new();
        for pool in plan.pools() {
            let Some(t) = self.pool_target(&pool) else {
                r.warn(&missing_pool_message(&pool));
                continue;
            };
            if Self::runs(snap, &t.dir) {
                continue;
            }
            r.step(&format!(
                "Starting {} for {}",
                t.label,
                pool.sites.join(", ")
            ));
            for note in super::php_ini::prepare_pool_ini(self.cfg, &t.dir, &pool) {
                r.note(&note);
            }
            match self.launch(&t) {
                Ok(pid) => done.push(format!(
                    "{} started on {} (watchdog PID {pid}).",
                    t.label,
                    self.port_range(t.base_port)
                )),
                Err(e) => {
                    r.warn(&format!(
                        "{}{}",
                        e.message,
                        e.hint.map(|h| format!("\n{h}")).unwrap_or_default()
                    ));
                    failed.push(t.label);
                }
            }
        }
        if !failed.is_empty() && done.is_empty() && failed.len() == plan.pools().len() {
            return Err(Error::new(format!("{} did not start.", failed.join(", ")))
                .hint("wsv stack status php"));
        }
        Ok(done)
    }

    /// Stop pools running from a versioned folder that no pinned site needs.
    fn stop_unused(&self, plan: &Plan, snap: &Snapshot, r: &dyn Reporter) -> Result<Vec<String>> {
        let needed: Vec<PathBuf> = plan.pools().into_iter().filter_map(|p| p.dir).collect();
        let mut done = Vec::new();
        for inst in &plan.installed {
            if needed.iter().any(|d| d == &inst.path) || !Self::runs(snap, &inst.path) {
                continue;
            }
            r.step(&format!("Stopping PHP {} (no site uses it)", inst.version));
            if Self::stop_dir(&inst.path)? {
                done.push(format!("PHP {} stopped: no site uses it.", inst.version));
            }
        }
        Ok(done)
    }

    fn pool_status(&self, pool: &Pool, snap: &Snapshot) -> PoolStatus {
        let mut st = PoolStatus {
            php: pool.php,
            version: pool.version.clone(),
            install_path: pool.dir.clone(),
            state: State::Stopped,
            pids: Vec::new(),
            watchdog_pids: None,
            ports: Vec::new(),
            uptime_secs: None,
            sites: pool.sites.clone(),
            issues: Vec::new(),
        };
        let Some(dir) = &pool.dir else {
            st.issues.push(missing_pool_message(pool));
            return st;
        };
        let workers = snap.managed(PHP_CGI_EXE, dir);
        let watchdogs = snap.php_watchdogs(dir);
        st.pids = workers.iter().map(|p| p.pid).collect();
        st.watchdog_pids = Some(watchdogs.iter().map(|p| p.pid).collect());
        st.uptime_secs = super::uptime(watchdogs.iter().filter_map(|p| p.started));
        st.ports = port_statuses(snap, &pool.ports);
        fill_pool_state(&mut st);
        st
    }
}

/// "PHP 8.2 is not installed, so a, b don't work." with the fix.
pub(crate) fn missing_pool_message(pool: &Pool) -> String {
    format!(
        "PHP {} is not installed, so {} can't run. Install it: wsv stack install php --version {} --no-activate",
        pool.php,
        pool.sites.join(", "),
        pool.php
    )
}

/// Whether some watchdog runs from the copy at `copy` (so it is locked).
fn running_watchdog_copy(copy: &Path) -> bool {
    Snapshot::capture().is_ok_and(|snap| {
        snap.processes.iter().any(|p| {
            p.path
                .as_deref()
                .is_some_and(|path| process::normalize_path(path) == process::normalize_path(copy))
        })
    })
}

pub(crate) fn port_statuses(snap: &Snapshot, ports: &[u16]) -> Vec<PortStatus> {
    ports
        .iter()
        .map(|&port| {
            let pids = snap.listener_pids(port);
            PortStatus {
                port,
                listening: !pids.is_empty(),
                pids,
            }
        })
        .collect()
}

/// A pool's state from its processes and ports, with issues.
pub(crate) fn fill_pool_state(st: &mut PoolStatus) {
    let all_open = st.ports.iter().all(|p| p.listening);
    let watchdog = st.watchdog_pids.as_ref().is_some_and(|w| !w.is_empty());
    st.state = match (st.pids.is_empty() && !watchdog, all_open) {
        (true, _) => State::Stopped,
        (false, true) if !st.pids.is_empty() => State::Running,
        _ => State::Degraded,
    };
    if st.state != State::Stopped {
        for port in st.ports.iter().filter(|p| !p.listening) {
            st.issues
                .push(format!("Port {} is not listening.", port.port));
        }
    }
    if st.sites.is_empty() && st.state != State::Stopped {
        st.issues
            .push("No site uses it any more; it stops with the next site change or stop.".into());
    }
}

/// Fold the pools into PHP's status: a needed pool that is down degrades a
/// running PHP; a pool still up while PHP is stopped is reported too.
pub(crate) fn merge_pools(st: &mut ServiceStatus, pools: Vec<PoolStatus>) {
    for pool in &pools {
        let needed = !pool.sites.is_empty();
        match (st.state, pool.state) {
            (State::Running | State::Degraded, State::Stopped) if needed => {
                st.state = State::Degraded;
                if pool.version.is_some() {
                    st.issues.push(format!(
                        "PHP {} ({}) is not running. Start it: wsv stack start php",
                        pool.php,
                        pool.sites.join(", ")
                    ));
                }
            }
            (State::Running, State::Degraded) => st.state = State::Degraded,
            (State::Stopped, State::Running | State::Degraded) => {
                st.state = State::Degraded;
                st.issues.push(format!(
                    "PHP {}'s pool runs while the default one is stopped. Stop it: wsv stack stop php",
                    pool.php
                ));
            }
            _ => {}
        }
        if pool.version.is_none() && needed {
            st.issues.extend(pool.issues.iter().cloned());
        }
    }
    st.pools = pools;
}

/// The pools to show: the needed ones, plus leftovers still running from
/// another versioned folder.
pub(crate) fn shown_pools(plan: &Plan, runs: impl Fn(&Path) -> bool) -> Vec<Pool> {
    let mut pools = plan.pools();
    for inst in &plan.installed {
        if pools
            .iter()
            .any(|p| p.dir.as_deref() == Some(inst.path.as_path()))
        {
            continue;
        }
        if inst.path != PathBuf::new()
            && runs(&inst.path)
            && let Some(php) = php_pool::Minor::parse(&inst.version)
        {
            pools.push(Pool {
                php,
                version: Some(inst.version.clone()),
                dir: Some(inst.path.clone()),
                ports: php.ports(plan.workers),
                sites: Vec::new(),
            });
        }
    }
    pools
}

impl Service for Php<'_> {
    fn kind(&self) -> ServiceKind {
        ServiceKind::Php
    }

    fn status(&self, snap: &Snapshot) -> ServiceStatus {
        let mut st = base_status(
            ServiceKind::Php,
            self.dir(),
            &self.php_cgi(),
            PHP_CGI_EXE,
            &self.cfg.php_ports(),
            snap,
        );
        let plan = Plan::load(self.cfg);
        // Pools of pinned versions run from versioned folders: not foreign.
        st.foreign.retain(|p| {
            !p.path
                .as_deref()
                .is_some_and(|path| php_pool::in_versioned_folder(&plan, path))
        });
        let watchdogs: Vec<u32> = snap
            .php_watchdogs(self.dir())
            .iter()
            .map(|p| p.pid)
            .collect();
        if !st.pids.is_empty() && watchdogs.is_empty() {
            st.issues
                .push("The watchdog is not running, so crashed workers won't be restarted.".into());
        }
        if st.pids.is_empty() && !watchdogs.is_empty() {
            st.state = State::Degraded;
            st.issues.push(
                "No php-cgi workers are running; the watchdog may be restarting them.".into(),
            );
        }
        // The watchdog started first, so its age is the service's uptime.
        if let Some(started) = snap
            .php_watchdogs(self.dir())
            .iter()
            .filter_map(|p| p.started)
            .min()
        {
            st.uptime_secs = super::uptime(std::iter::once(started));
        }
        st.watchdog_pids = Some(watchdogs);
        let pools = shown_pools(&plan, |dir| Self::runs(snap, dir))
            .iter()
            .map(|p| self.pool_status(p, snap))
            .collect();
        merge_pools(&mut st, pools);
        st
    }

    fn start(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        let plan = Plan::load(self.cfg);
        let default_up = Self::runs(&snap, self.dir());
        let mut lines = Vec::new();
        if default_up {
            // PHP might have crashed while the watchdog is restarting it.
            if snap.managed(PHP_CGI_EXE, self.dir()).is_empty() {
                lines.push("PHP watchdog is already running. PHP will auto-restart.".to_owned());
            }
        } else {
            r.step(&format!(
                "Starting PHP FastCGI ({} worker(s))",
                self.cfg.php_workers
            ));
            let pid = self.launch(&self.default_target())?;
            lines.push(format!(
                "PHP FastCGI started on {} ({} worker(s), watchdog PID {pid}), with auto-restart.",
                self.port_range(PHP_BASE_PORT),
                self.cfg.php_workers
            ));
        }
        let stopped = self.stop_unused(&plan, &snap, r)?;
        let started = self.start_pools(&plan, &snap, r)?;
        let changed = !default_up || !started.is_empty();
        lines.extend(started);
        lines.extend(stopped);
        if !changed {
            let msg = if lines.is_empty() {
                "PHP FastCGI is already running.".to_owned()
            } else {
                lines.join("\n")
            };
            return Ok(Outcome::new(OutcomeKind::AlreadyRunning, msg));
        }
        Ok(Outcome::new(OutcomeKind::Started, lines.join("\n")))
    }

    fn stop(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        let plan = Plan::load(self.cfg);
        let pool_dirs: Vec<&Path> = plan
            .installed
            .iter()
            .map(|i| i.path.as_path())
            .filter(|d| Self::runs(&snap, d))
            .collect();
        if !Self::runs(&snap, self.dir()) && pool_dirs.is_empty() {
            let foreign: Vec<_> = snap
                .foreign(PHP_CGI_EXE, self.dir())
                .into_iter()
                .filter(|p| {
                    !p.path
                        .as_deref()
                        .is_some_and(|path| php_pool::in_versioned_folder(&plan, path))
                })
                .collect();
            let mut msg = String::from("PHP FastCGI is not running.");
            if !foreign.is_empty() {
                msg.push_str(&format!(
                    "\nphp-cgi.exe from another PHP install is running (not managed by wsv):\n{}",
                    describe_all(&foreign)
                ));
            }
            return Ok(Outcome::new(OutcomeKind::NotRunning, msg));
        }
        r.step("Stopping PHP FastCGI");
        Self::stop_dir(self.dir())?;
        let mut stopped = Vec::new();
        for dir in pool_dirs {
            if Self::stop_dir(dir)? {
                stopped.push(
                    crate::service::read_version_marker(dir)
                        .map(|v| format!("PHP {v}"))
                        .unwrap_or_else(|| dir.display().to_string()),
                );
            }
        }
        let mut msg = String::from("PHP FastCGI stopped.");
        if !stopped.is_empty() {
            msg.push_str(&format!(" Also stopped: {}.", stopped.join(", ")));
        }
        Ok(Outcome::new(OutcomeKind::Stopped, msg))
    }
}
