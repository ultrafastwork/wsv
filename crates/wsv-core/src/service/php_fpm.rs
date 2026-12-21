//! PHP on Linux and macOS: one php-fpm master on 127.0.0.1:9000 with
//! `PHP_WORKERS` workers. php-fpm restarts crashed workers itself, so there
//! is no watchdog. (Windows runs php-cgi workers instead: `php.rs`.)
//! Each pinned PHP version that isn't the active one runs a php-fpm master
//! of its own from its versioned folder (`php_pool`), with a pool config
//! wsv writes there ([`POOL_CONF`]).

use super::php::{fill_pool_state, merge_pools, missing_pool_message, port_statuses, shown_pools};
use super::php_pool::{Plan, Pool};
use super::{
    Outcome, OutcomeKind, PoolStatus, Reporter, Service, ServiceKind, ServiceStatus, base_status,
    describe_all, port_owners,
};
use crate::config::{Config, LISTEN_ADDRESS, PHP_BASE_PORT};
use crate::error::{Context, Error, Result};
use crate::platform;
use crate::process::{self, Snapshot};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// php-fpm's own configuration, kept across versions.
pub const FPM_CONF: &str = "php-fpm.conf";
/// The config of a pinned version's pool, written by wsv on each start
/// (its port is wsv's choice). Not a preserved file: a version activated
/// later uses the user's php-fpm.conf.
pub const POOL_CONF: &str = "wsv-pool.conf";
/// The environment variable the pool reads its worker count from.
const WORKERS_ENV: &str = "WSV_PHP_WORKERS";

/// php-fpm.conf as wsv writes it. Relative paths are relative to the
/// install folder (php-fpm's prefix, `-p`).
pub fn fpm_conf_template() -> String {
    conf_template(
        "php-fpm configuration, written by wsv because none was found.",
        PHP_BASE_PORT,
    )
}

/// The pool config of a pinned version, listening on `port`.
pub fn pool_conf_template(port: u16) -> String {
    conf_template(
        "php-fpm configuration of a pinned PHP version's pool, written by wsv on\n; every start (changes here are replaced).",
        port,
    )
}

fn conf_template(title: &str, port: u16) -> String {
    format!(
        "\
; {title}
; wsv starts php-fpm in the foreground with -p <this folder>, and sets
; {WORKERS_ENV} from PHP_WORKERS.
[global]
pid = logs/php-fpm.pid
error_log = logs/php-fpm.log
daemonize = no

[www]
; Loopback only: not reachable from the network
listen = {LISTEN_ADDRESS}:{port}
listen.allowed_clients = {LISTEN_ADDRESS}
pm = static
pm.max_children = ${{{WORKERS_ENV}}}
catch_workers_output = yes
"
    )
}

/// php.ini for PHP builds that ship none (the static Linux/macOS builds
/// have their extensions built in, so it loads none).
pub fn php_ini_template(install: &str) -> String {
    format!(
        "\
; php.ini written by wsv: this PHP build ships none. Its extensions are
; built in, so it loads none.
memory_limit = 512M
upload_max_filesize = 1024M
post_max_size = 1024M
max_execution_time = 300
max_input_time = 300
max_input_vars = 5000
display_errors = Off
log_errors = On
error_log = \"{install}/logs/php-error.log\"
opcache.enable = 1
opcache.memory_consumption = 128
opcache.validate_timestamps = 1
opcache.revalidate_freq = 0
"
    )
}

/// One php-fpm master to run: its folder, config file and port.
struct Target {
    label: String,
    dir: PathBuf,
    conf: &'static str,
    port: u16,
}

pub struct PhpFpm<'a> {
    cfg: &'a Config,
}

impl<'a> PhpFpm<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        Self { cfg }
    }

    fn dir(&self) -> &Path {
        &self.cfg.php().install
    }

    fn stem() -> &'static str {
        ServiceKind::Php.def().process_stem()
    }

    pub fn exe(&self) -> PathBuf {
        self.dir().join(ServiceKind::Php.def().process_path())
    }

    pub fn log_file(&self) -> PathBuf {
        self.dir().join("logs").join("php-fpm.log")
    }

    fn default_target(&self) -> Target {
        Target {
            label: "PHP FastCGI".into(),
            dir: self.dir().to_path_buf(),
            conf: FPM_CONF,
            port: PHP_BASE_PORT,
        }
    }

    fn pool_target(pool: &Pool) -> Option<Target> {
        Some(Target {
            label: pool.label(),
            dir: pool.dir.clone()?,
            conf: POOL_CONF,
            port: pool.base_port(),
        })
    }

    /// Write a missing php-fpm.conf or php.ini. Returns the files written.
    pub fn ensure_config(&self) -> Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        let install = crate::config::slash_path(
            &std::path::absolute(self.dir()).unwrap_or_else(|_| self.dir().to_path_buf()),
        );
        for (file, content) in [
            (FPM_CONF, fpm_conf_template()),
            ("php.ini", php_ini_template(&install)),
        ] {
            let path = self.dir().join(file);
            if !path.exists() {
                std::fs::write(&path, content)
                    .context(|| format!("Could not write {}", path.display()))?;
                written.push(path);
            }
        }
        let logs = self.dir().join("logs");
        std::fs::create_dir_all(&logs)
            .context(|| format!("Could not create {}", logs.display()))?;
        Ok(written)
    }

    /// A pool's config (always rewritten), its php.ini (made once) and logs/.
    fn ensure_pool_config(&self, t: &Target, pool: &Pool, r: &dyn Reporter) -> Result<()> {
        let conf = t.dir.join(POOL_CONF);
        let text = pool_conf_template(t.port);
        if std::fs::read_to_string(&conf).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&conf, text)
                .context(|| format!("Could not write {}", conf.display()))?;
        }
        for note in super::php_ini::prepare_pool_ini(self.cfg, &t.dir, pool) {
            r.note(&note);
        }
        let logs = t.dir.join("logs");
        std::fs::create_dir_all(&logs).context(|| format!("Could not create {}", logs.display()))
    }

    fn command(&self, t: &Target) -> Command {
        let mut prefix = crate::config::slash_path(
            &std::path::absolute(&t.dir).unwrap_or_else(|_| t.dir.clone()),
        );
        prefix.push('/');
        let mut cmd = Command::new(t.dir.join(ServiceKind::Php.def().process_path()));
        cmd.args(["-p", &prefix, "-y", t.conf, "-c", "php.ini"])
            .env(WORKERS_ENV, self.cfg.php_workers.to_string())
            .current_dir(&t.dir)
            .stdin(Stdio::null());
        cmd
    }

    /// `php-fpm -t`: check the configuration.
    fn test_config(&self, t: &Target) -> Result<()> {
        let exe = t.dir.join(ServiceKind::Php.def().process_path());
        let out = self
            .command(t)
            .arg("-t")
            .output()
            .context(|| format!("Could not run {} -t", exe.display()))?;
        if out.status.success() {
            return Ok(());
        }
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
        Err(Error::new(format!(
            "The php-fpm configuration is invalid:\n{}",
            text.trim()
        ))
        .hint(format!(
            "Fix {} (or delete it to get the default), then: wsv stack start php",
            t.dir.join(t.conf).display()
        )))
    }

    fn launch(&self, t: &Target) -> Result<u32> {
        let exe = t.dir.join(ServiceKind::Php.def().process_path());
        if !exe.is_file() {
            return Err(
                Error::new(format!("php-fpm not found at: {}", exe.display()))
                    .hint("Install PHP with: wsv stack install php"),
            );
        }
        if let Some(owners) = port_owners(&[t.port])? {
            return Err(Error::new(format!(
                "Port {owners} is already in use, so {} can't start.",
                t.label
            ))
            .hint("Stop that program, then run: wsv stack start php"));
        }
        self.test_config(t)?;

        let mut child = platform::spawn_background(
            self.command(t)
                // Foreground: the PID we get is the master's
                .arg("--nodaemonize")
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .context(|| format!("Failed to start {}", exe.display()))?;
        let pid = child.id();
        let mut exited = None;
        let ready = process::wait_until(Duration::from_secs(10), Duration::from_millis(50), || {
            if let Ok(Some(status)) = child.try_wait() {
                exited = Some(status);
                return true;
            }
            process::port_listening(t.port)
        });
        let hint = format!("See {}", t.dir.join("logs").join("php-fpm.log").display());
        if let Some(status) = exited {
            return Err(
                Error::new(format!("php-fpm exited during startup ({status}).")).hint(hint),
            );
        }
        if !ready {
            let _ = child.kill();
            return Err(Error::new(format!(
                "{} did not start listening on {LISTEN_ADDRESS}:{}.",
                t.label, t.port
            ))
            .hint(hint));
        }
        Ok(pid)
    }

    fn managed(snap: &Snapshot, dir: &Path) -> Vec<u32> {
        snap.managed(Self::stem(), dir)
            .iter()
            .map(|p| p.pid)
            .collect()
    }

    /// Stop the php-fpm master (and its workers) running from `dir`.
    /// Returns whether one ran.
    fn stop_dir(dir: &Path, r: &dyn Reporter) -> Result<bool> {
        let pids = Self::managed(&Snapshot::capture()?, dir);
        if pids.is_empty() {
            return Ok(false);
        }
        // SIGTERM to the master ends its workers too
        for &pid in &pids {
            platform::request_stop(pid);
        }
        if !process::wait_for_exit(&pids, Duration::from_secs(5)) {
            r.warn("php-fpm did not stop in time; force-stopping it.");
            let killed = process::kill_in_dir(Self::stem(), dir)?;
            process::wait_for_exit(&killed, Duration::from_secs(5));
        }
        if !Self::managed(&Snapshot::capture()?, dir).is_empty() {
            return Err(
                Error::new("php-fpm is still running and could not be stopped.")
                    .hint(platform::elevated_retry("wsv stack stop php")),
            );
        }
        Ok(true)
    }

    /// See `Php::sync_pools`.
    pub fn sync_pools(&self, stop: bool, r: &dyn Reporter) -> Result<Vec<String>> {
        let snap = Snapshot::capture()?;
        if Self::managed(&snap, self.dir()).is_empty() {
            return Ok(Vec::new());
        }
        let plan = Plan::load(self.cfg);
        if stop {
            self.stop_unused(&plan, &snap, r)
        } else {
            self.start_pools(&plan, &snap, r)
        }
    }

    fn start_pools(&self, plan: &Plan, snap: &Snapshot, r: &dyn Reporter) -> Result<Vec<String>> {
        let mut done = Vec::new();
        for pool in plan.pools() {
            let Some(t) = Self::pool_target(&pool) else {
                r.warn(&missing_pool_message(&pool));
                continue;
            };
            if !Self::managed(snap, &t.dir).is_empty() {
                continue;
            }
            r.step(&format!(
                "Starting {} for {}",
                t.label,
                pool.sites.join(", ")
            ));
            let started = self
                .ensure_pool_config(&t, &pool, r)
                .and_then(|()| self.launch(&t));
            match started {
                Ok(pid) => done.push(format!(
                    "{} started on {LISTEN_ADDRESS}:{} (php-fpm PID {pid}).",
                    t.label, t.port
                )),
                Err(e) => r.warn(&format!(
                    "{}{}",
                    e.message,
                    e.hint.map(|h| format!("\n{h}")).unwrap_or_default()
                )),
            }
        }
        Ok(done)
    }

    fn stop_unused(&self, plan: &Plan, snap: &Snapshot, r: &dyn Reporter) -> Result<Vec<String>> {
        let needed: Vec<PathBuf> = plan.pools().into_iter().filter_map(|p| p.dir).collect();
        let mut done = Vec::new();
        for inst in &plan.installed {
            if needed.contains(&inst.path) || Self::managed(snap, &inst.path).is_empty() {
                continue;
            }
            r.step(&format!("Stopping PHP {} (no site uses it)", inst.version));
            if Self::stop_dir(&inst.path, r)? {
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
            state: super::State::Stopped,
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
        let managed = snap.managed(Self::stem(), dir);
        st.pids = managed.iter().map(|p| p.pid).collect();
        st.uptime_secs = super::uptime(managed.iter().filter_map(|p| p.started));
        st.ports = port_statuses(snap, &pool.ports);
        fill_pool_state(&mut st);
        st
    }
}

impl Service for PhpFpm<'_> {
    fn kind(&self) -> ServiceKind {
        ServiceKind::Php
    }

    fn status(&self, snap: &Snapshot) -> ServiceStatus {
        let mut st = base_status(
            ServiceKind::Php,
            self.dir(),
            &self.exe(),
            Self::stem(),
            &[PHP_BASE_PORT],
            snap,
        );
        let plan = Plan::load(self.cfg);
        st.foreign.retain(|p| {
            !p.path
                .as_deref()
                .is_some_and(|path| super::php_pool::in_versioned_folder(&plan, path))
        });
        let pools = shown_pools(&plan, |dir| !Self::managed(snap, dir).is_empty())
            .iter()
            .map(|p| self.pool_status(p, snap))
            .collect();
        merge_pools(&mut st, pools);
        st
    }

    fn start(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        let plan = Plan::load(self.cfg);
        let default_up = !Self::managed(&snap, self.dir()).is_empty();
        let mut lines = Vec::new();
        if !default_up {
            r.step(&format!(
                "Starting PHP FastCGI (php-fpm, {} worker(s))",
                self.cfg.php_workers
            ));
            for file in self.ensure_config()? {
                r.warn(&format!(
                    "{} was missing; wrote a default one.",
                    file.display()
                ));
            }
            let pid = self.launch(&self.default_target())?;
            lines.push(format!(
                "PHP FastCGI started on {LISTEN_ADDRESS}:{PHP_BASE_PORT} (php-fpm PID {pid}, {} worker(s)).",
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
            .filter(|d| !Self::managed(&snap, d).is_empty())
            .collect();
        if Self::managed(&snap, self.dir()).is_empty() && pool_dirs.is_empty() {
            let foreign: Vec<_> = snap
                .foreign(Self::stem(), self.dir())
                .into_iter()
                .filter(|p| {
                    !p.path
                        .as_deref()
                        .is_some_and(|path| super::php_pool::in_versioned_folder(&plan, path))
                })
                .collect();
            let mut msg = String::from("PHP FastCGI is not running.");
            if !foreign.is_empty() {
                msg.push_str(&format!(
                    "\nphp-fpm from another PHP install is running (not managed by wsv):\n{}",
                    describe_all(&foreign)
                ));
            }
            return Ok(Outcome::new(OutcomeKind::NotRunning, msg));
        }
        r.step("Stopping PHP FastCGI");
        Self::stop_dir(self.dir(), r)?;
        let mut stopped = Vec::new();
        for dir in pool_dirs {
            if Self::stop_dir(dir, r)? {
                stopped.push(
                    super::read_version_marker(dir)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_bind_loopback() {
        let conf = fpm_conf_template();
        assert!(conf.contains("listen = 127.0.0.1:9000\n"));
        assert!(conf.contains("pm.max_children = ${WSV_PHP_WORKERS}\n"));
        assert!(conf.contains("daemonize = no"));
        assert!(pool_conf_template(18300).contains("listen = 127.0.0.1:18300\n"));
        let ini = php_ini_template("/home/u/.local/share/wsv/php/php-default");
        assert!(ini.contains(
            "error_log = \"/home/u/.local/share/wsv/php/php-default/logs/php-error.log\""
        ));
        assert!(!ini.contains("extension="));
    }
}
