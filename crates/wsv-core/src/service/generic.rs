//! A service run entirely from its definition ([`super::def`]): Redis,
//! Mailpit, and whatever is added the same way. Start = write a missing
//! config, create folders, spawn in the background, wait for the ports and
//! the health check; stop = the definition's method, then force.

use super::def::{self, Health, RunSpec, ServiceDef, StopMethod};
use super::probe;
use super::{
    Outcome, OutcomeKind, Reporter, Service, ServiceKind, ServiceStatus, State, base_status,
    describe_all, port_owners,
};
use crate::config::{Config, LISTEN_ADDRESS};
use crate::error::{Context, Error, Result};
use crate::platform;
use crate::process::{self, Snapshot};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const STOP_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Generic<'a> {
    cfg: &'a Config,
    def: &'static ServiceDef,
    run: &'static RunSpec,
}

impl<'a> Generic<'a> {
    /// `None` if the kind has custom code instead of a run spec.
    pub fn new(cfg: &'a Config, kind: ServiceKind) -> Option<Self> {
        let def = kind.def();
        Some(Self {
            cfg,
            def,
            run: def.run.as_ref()?,
        })
    }

    fn dir(&self) -> &Path {
        &self.cfg.stack(self.def.kind).install
    }

    pub fn exe(&self) -> PathBuf {
        self.dir().join(self.def.process_path())
    }

    fn stem(&self) -> &'static str {
        self.def.process_stem()
    }

    pub fn ports(&self) -> &'static [u16] {
        self.def.ports
    }

    /// The web interface, e.g. `http://127.0.0.1:8025`.
    pub fn url(&self) -> Option<String> {
        self.run
            .web_port
            .map(|i| format!("http://{LISTEN_ADDRESS}:{}", self.ports()[i]))
    }

    /// "127.0.0.1:6379" or "127.0.0.1:1025, 8025".
    fn address(&self) -> String {
        let ports: Vec<String> = self.ports().iter().map(u16::to_string).collect();
        format!("{LISTEN_ADDRESS}:{}", ports.join(", "))
    }

    fn args(&self) -> Vec<String> {
        let listen = LISTEN_ADDRESS.to_string();
        let install = std::path::absolute(self.dir()).unwrap_or_else(|_| self.dir().to_path_buf());
        let install = crate::config::slash_path(&install);
        self.run
            .args
            .iter()
            .map(|a| def::expand(a, &listen, &install, self.ports()))
            .collect()
    }

    fn log_hint(&self) -> String {
        match self.def.logs.first() {
            Some(log) => format!(
                "See {}",
                log.split('/')
                    .fold(self.dir().to_path_buf(), |p, part| p.join(part))
                    .display()
            ),
            None => format!("Run {} by hand to see why", self.exe().display()),
        }
    }

    fn health(&self) -> std::result::Result<(), String> {
        match self.run.health {
            Health::Listening => Ok(()),
            Health::RedisPing { port } => probe::redis_ping(self.ports()[port]),
            Health::Http { port, path } => probe::http_ok(self.ports()[port], path),
        }
    }

    fn require_exe(&self) -> Result<PathBuf> {
        let exe = self.exe();
        if exe.is_file() {
            Ok(exe)
        } else {
            Err(Error::new(format!(
                "{} not found at: {}",
                platform::exe_name(self.stem()),
                exe.display()
            ))
            .hint(format!(
                "Install {} with: wsv stack install {}",
                self.def.stack_name, self.def.id
            )))
        }
    }

    /// Write the config file from its template if it's missing. Returns
    /// whether it was written.
    pub fn ensure_config(&self) -> Result<bool> {
        let Some(conf) = &self.run.config else {
            return Ok(false);
        };
        let path = self.dir().join(conf.file);
        if path.exists() {
            return Ok(false);
        }
        std::fs::write(&path, conf.template)
            .context(|| format!("Could not write {}", path.display()))?;
        Ok(true)
    }

    fn launch(&self, r: &dyn Reporter) -> Result<u32> {
        let exe = self.require_exe()?;
        let name = self.def.display_name;
        if let Some(owners) = port_owners(self.ports())? {
            return Err(Error::new(format!(
                "Port {owners} is already in use, so {name} can't start."
            ))
            .hint(format!(
                "Stop that program, then run: wsv stack start {}",
                self.def.id
            )));
        }
        if self.ensure_config()?
            && let Some(conf) = &self.run.config
        {
            r.warn(&format!(
                "{} was missing; wrote a default one.",
                self.dir().join(conf.file).display()
            ));
        }
        for d in self.run.dirs {
            let path = self.dir().join(d);
            std::fs::create_dir_all(&path)
                .context(|| format!("Could not create {}", path.display()))?;
        }

        let mut child = platform::spawn_background(
            Command::new(&exe)
                .args(self.args())
                .current_dir(self.dir())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .context(|| format!("Failed to start {}", exe.display()))?;
        let pid = child.id();

        let timeout = Duration::from_secs(self.run.start_timeout_secs);
        let mut exited = None;
        let ready = process::wait_until(timeout, Duration::from_millis(50), || {
            if let Ok(Some(status)) = child.try_wait() {
                exited = Some(status);
                return true;
            }
            process::listeners()
                .is_ok_and(|ls| self.ports().iter().all(|p| ls.iter().any(|l| l.port == *p)))
        });
        if let Some(status) = exited {
            return Err(
                Error::new(format!("{name} exited during startup ({status})."))
                    .hint(self.log_hint()),
            );
        }
        if !ready {
            // Don't leave a half-started process behind.
            let _ = child.kill();
            return Err(Error::new(format!(
                "{name} did not start listening on {} within {}s.",
                self.address(),
                timeout.as_secs()
            ))
            .hint(self.log_hint()));
        }
        // Ports open; give the service a moment to answer its health check.
        let mut last = Ok(());
        let healthy =
            process::wait_until(Duration::from_secs(3), Duration::from_millis(100), || {
                last = self.health();
                last.is_ok()
            });
        if !healthy && let Err(e) = last {
            r.warn(&format!(
                "{name} is listening but its health check failed: {e}"
            ));
        }
        Ok(pid)
    }

    fn shutdown(&self, pids: &[u32], r: &dyn Reporter) -> Result<()> {
        let name = self.def.display_name;
        if let StopMethod::RedisShutdown { port } = self.run.stop {
            match probe::redis_shutdown(self.ports()[port]) {
                Ok(()) if process::wait_for_exit(pids, STOP_TIMEOUT) => return Ok(()),
                Ok(()) => r.warn(&format!("{name} did not stop in time; force-stopping it.")),
                Err(e) => r.warn(&format!(
                    "{name} refused SHUTDOWN ({e}); force-stopping it."
                )),
            }
        }
        let killed = process::kill_in_dir(self.stem(), self.dir())?;
        let all: Vec<u32> = pids.iter().chain(&killed).copied().collect();
        if process::wait_for_exit(&all, Duration::from_secs(5)) {
            return Ok(());
        }
        Err(Error::new(format!(
            "{name} is still running and could not be stopped (it may run elevated)."
        ))
        .hint(platform::elevated_retry(&format!(
            "wsv stack stop {}",
            self.def.id
        ))))
    }

    fn managed_pids(&self, snap: &Snapshot) -> Vec<u32> {
        snap.managed(self.stem(), self.dir())
            .iter()
            .map(|p| p.pid)
            .collect()
    }
}

impl Service for Generic<'_> {
    fn kind(&self) -> ServiceKind {
        self.def.kind
    }

    fn status(&self, snap: &Snapshot) -> ServiceStatus {
        let mut st = base_status(
            self.def.kind,
            self.dir(),
            &self.exe(),
            self.stem(),
            self.ports(),
            snap,
        );
        st.url = self.url();
        if st.state == State::Running
            && let Err(e) = self.health()
        {
            st.state = State::Degraded;
            st.issues.push(format!(
                "{} is listening but not answering: {e}",
                self.def.display_name
            ));
        }
        st
    }

    fn start(&self, r: &dyn Reporter) -> Result<Outcome> {
        let name = self.def.display_name;
        let snap = Snapshot::capture()?;
        if !self.managed_pids(&snap).is_empty() {
            return Ok(Outcome::new(
                OutcomeKind::AlreadyRunning,
                format!("{name} is already running."),
            ));
        }
        self.require_exe()?;
        r.step(&format!("Starting {name}"));
        let pid = self.launch(r)?;
        let mut msg = format!("{name} started on {} (PID {pid}).", self.address());
        if let Some(url) = self.url() {
            msg.push_str(&format!("\nWeb interface: {url}"));
        }
        Ok(Outcome::new(OutcomeKind::Started, msg))
    }

    fn stop(&self, r: &dyn Reporter) -> Result<Outcome> {
        let name = self.def.display_name;
        let snap = Snapshot::capture()?;
        let pids = self.managed_pids(&snap);
        if pids.is_empty() {
            let foreign = snap.foreign(self.stem(), self.dir());
            let mut msg = format!("{name} is not running.");
            if !foreign.is_empty() {
                msg.push_str(&format!(
                    "\n{} from another install is running (not managed by wsv):\n{}",
                    platform::exe_name(self.stem()),
                    describe_all(&foreign)
                ));
            }
            return Ok(Outcome::new(OutcomeKind::NotRunning, msg));
        }
        r.step(&format!("Stopping {name}"));
        self.shutdown(&pids, r)?;
        Ok(Outcome::new(
            OutcomeKind::Stopped,
            format!("{name} stopped."),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn arguments_and_url() {
        let cfg = Config::from_lookup(HashMap::new(), |_| None);
        assert!(Generic::new(&cfg, ServiceKind::Nginx).is_none());
        let mailpit = Generic::new(&cfg, ServiceKind::Mailpit).unwrap();
        let args = mailpit.args();
        assert_eq!(
            args[..4],
            ["--smtp", "127.0.0.1:1025", "--listen", "127.0.0.1:8025"]
        );
        assert_eq!(mailpit.url().as_deref(), Some("http://127.0.0.1:8025"));
        assert_eq!(mailpit.address(), "127.0.0.1:1025, 8025");
        let redis = Generic::new(&cfg, ServiceKind::Redis).unwrap();
        let args = redis.args();
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].clone();
        assert_eq!(after("--bind"), "127.0.0.1");
        assert_eq!(after("--port"), "6379");
        assert_eq!(after("--protected-mode"), "yes");
        // Absolute, slash-separated: Redis changes into --dir while parsing.
        let log = after("--logfile");
        assert!(log.ends_with("/redis-default/logs/redis.log"), "{log}");
        assert!(std::path::Path::new(&log).is_absolute() && !log.contains('\\'));
        assert!(after("--dir").ends_with("/redis-default/data"));
        assert_eq!(redis.url(), None);
    }

    #[test]
    fn writes_a_missing_config_only() {
        let base = std::env::temp_dir().join(format!("wsv-generic-{}", std::process::id()));
        let install = base.join("redis-default");
        std::fs::create_dir_all(&install).unwrap();
        let b = base.display().to_string();
        let cfg = Config::from_lookup(HashMap::new(), move |k| {
            (k == "REDIS_PATH").then(|| b.clone())
        });
        let redis = Generic::new(&cfg, ServiceKind::Redis).unwrap();
        assert!(redis.ensure_config().unwrap());
        let conf = install.join("redis.conf");
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), def::REDIS_CONF);
        std::fs::write(&conf, "port 1\n").unwrap();
        assert!(!redis.ensure_config().unwrap());
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), "port 1\n");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
