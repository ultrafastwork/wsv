//! Nginx: shared config, config migration, `nginx -t`, start/stop/restart.
//! Reference: `src/utils/nginx-util.js`, `src/commands/{start,stop,restart}/*-nginx.js`.

use super::nginx_conf::{
    ServerBlock, Tls, add_include, has_user_directive, migrate_site_config, remove_include,
    restrict_listen, server_block,
};
use super::php_pool::{self, Minor};
use super::{
    Outcome, OutcomeKind, Reporter, Service, ServiceKind, ServiceStatus, base_status, describe_all,
    port_owners,
};
use crate::certs::{self, SiteCertFiles};
use crate::config::{Config, LISTEN_ADDRESS, NGINX_PORT, NGINX_TLS_PORT, slash_path};
use crate::error::{Context, Error, Result};
use crate::platform;
use crate::process::{self, NGINX_EXE, Snapshot};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub struct Nginx<'a> {
    cfg: &'a Config,
}

impl<'a> Nginx<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        Self { cfg }
    }

    fn dir(&self) -> &Path {
        &self.cfg.nginx().install
    }

    pub fn exe(&self) -> PathBuf {
        self.dir().join(platform::exe_name(NGINX_EXE))
    }

    fn listen(&self) -> String {
        format!("{LISTEN_ADDRESS}:{NGINX_PORT}")
    }

    /// The IPv6 loopback listen address, where sites get a `::1` hosts
    /// entry too (macOS).
    fn listen_v6(&self) -> Option<String> {
        platform::HOSTS_IPV6_LOOPBACK.then(|| format!("[::1]:{NGINX_PORT}"))
    }

    fn listen_tls(&self) -> String {
        format!("{LISTEN_ADDRESS}:{NGINX_TLS_PORT}")
    }

    fn listen_tls_v6(&self) -> Option<String> {
        platform::HOSTS_IPV6_LOOPBACK.then(|| format!("[::1]:{NGINX_TLS_PORT}"))
    }

    /// A site's certificate and key, next to its server block.
    pub fn site_cert_files(&self, site: &str) -> SiteCertFiles {
        let dir = self.site_config_dir(site);
        SiteCertFiles {
            cert: PathBuf::from(format!("{dir}/{site}.crt")),
            key: PathBuf::from(format!("{dir}/{site}.key")),
        }
    }

    /// The sites served over HTTPS: those with a certificate.
    pub fn https_sites(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.sites_base()) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|site| self.site_cert_files(site).cert.is_file())
            .collect()
    }

    /// The ports Nginx listens on: 80, plus 443 once a site uses HTTPS.
    pub fn ports(&self) -> Vec<u16> {
        if self.https_sites().is_empty() {
            vec![NGINX_PORT]
        } else {
            vec![NGINX_PORT, NGINX_TLS_PORT]
        }
    }

    /// Renew the certificates of HTTPS sites that expire within 30 days or
    /// come from another CA. A missing CA is made again (then it must be
    /// trusted again: a warning says how).
    fn renew_certs(&self, r: &dyn Reporter) -> Result<()> {
        // The records say which sites use HTTPS (a certificate may be gone).
        let (records, _) = crate::site::record::all(self.cfg);
        let mut ca = None;
        for rec in records {
            let site = rec.name.as_str();
            if !rec.https || !Path::new(&self.site_config_path(site)).is_file() {
                continue;
            }
            if ca.is_none() {
                let (loaded, created) = certs::ensure_ca(self.cfg)?;
                if created {
                    r.warn("A new local certificate authority was made for HTTPS sites; trust it with: wsv config ca --trust");
                }
                ca = Some(loaded);
            }
            let Some(ca) = &ca else { continue };
            if certs::ensure_site_cert(ca, &rec.domain, &self.site_cert_files(site))? {
                r.note(&format!(
                    "Renewed the HTTPS certificate of {site} ({}).",
                    rec.domain
                ));
            }
        }
        Ok(())
    }

    /// Whether the Nginx master runs as root (macOS: only root may listen
    /// on 127.0.0.1:80). Every nginx command then runs through sudo (or the
    /// password dialog), and the workers run as this user.
    fn as_root(&self) -> bool {
        platform::LOOPBACK_LOW_PORTS_NEED_ROOT && NGINX_PORT < 1024
    }

    /// `user <name> <group>;` for a root master, so the workers can read
    /// the sites in the user's home and temp files stay the user's. None
    /// when nginx.conf sets `user` itself (a second one is an error).
    fn user_directive(&self) -> Option<String> {
        let conf =
            std::fs::read_to_string(self.dir().join("conf").join("nginx.conf")).unwrap_or_default();
        if has_user_directive(&conf) {
            return None;
        }
        let (user, group) = platform::user_and_group()?;
        let plain = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        };
        (plain(&user) && plain(&group)).then(|| format!("user {user} {group};"))
    }

    /// A command running this install's nginx with its prefix, config and
    /// startup error log spelled out, so a binary built for another layout
    /// (a Linux distribution's `/etc/nginx`, `/var/log/nginx`) uses ours.
    fn command(&self, exe: &Path) -> Command {
        let mut prefix =
            slash_path(&std::path::absolute(self.dir()).unwrap_or_else(|_| self.dir().into()));
        prefix.push('/');
        let mut cmd = Command::new(exe);
        cmd.args([
            "-p",
            &prefix,
            "-c",
            "conf/nginx.conf",
            "-e",
            "logs/error.log",
        ]);
        if self.as_root()
            && let Some(user) = self.user_directive()
        {
            cmd.args(["-g", &user]);
        }
        cmd.current_dir(self.dir()).stdin(Stdio::null());
        platform::hide_window(&mut cmd);
        cmd
    }

    /// Run nginx with `args` and wait for it, through sudo when the master
    /// runs as root.
    fn run(&self, exe: &Path, args: &[&str]) -> Result<std::process::Output> {
        let mut cmd = self.command(exe);
        cmd.args(args);
        if self.as_root() {
            cmd = platform::root_command(
                &cmd,
                &format!("Nginx needs root to listen on {}", self.listen()),
            )
            .context(|| "Could not run Nginx as root".into())?;
            cmd.stdin(Stdio::null());
        }
        cmd.output()
            .context(|| format!("Could not run {}", exe.display()))
    }

    /// Before a root master starts: create the log files as this user, so
    /// they stay readable and removable without root (the master opens
    /// existing files as they are).
    fn prepare_root_files(&self) -> Result<()> {
        let logs = self.dir().join("logs");
        std::fs::create_dir_all(&logs)
            .context(|| format!("Could not create {}", logs.display()))?;
        for name in ["error.log", "access.log"] {
            let file = logs.join(name);
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)
                .context(|| format!("Could not create {}", file.display()))?;
        }
        Ok(())
    }

    /// The master's PID from `logs/nginx.pid` (wsv's nginx.conf puts it there).
    fn master_pid(&self) -> Option<u32> {
        std::fs::read_to_string(self.dir().join("logs").join("nginx.pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    /// Config folder as Nginx sees it: forward slashes.
    fn conf_dir(&self) -> String {
        slash_path(&self.cfg.nginx().config_dir)
    }

    fn sites_base(&self) -> String {
        format!("{}/sites", self.conf_dir())
    }

    /// The file nginx.conf includes to load every site, e.g. `C:/ProgramData/nginx/sites.conf`.
    pub fn sites_conf(&self) -> String {
        format!("{}/sites.conf", self.conf_dir())
    }

    fn upstream_conf(&self) -> String {
        format!("{}/php-upstream.conf", self.conf_dir())
    }

    pub fn site_config_path(&self, site: &str) -> String {
        format!("{}/{site}/{site}.conf", self.sites_base())
    }

    fn site_config_dir(&self, site: &str) -> String {
        format!("{}/{site}", self.sites_base())
    }

    /// Whether this install's nginx.exe is running.
    pub fn is_running(&self) -> Result<bool> {
        Ok(!Snapshot::capture()?
            .managed(NGINX_EXE, self.dir())
            .is_empty())
    }

    /// Write a site's server block (serving `root` at `domain`) and include
    /// it from sites.conf. With `https`, its certificate must already be in
    /// [`Self::site_cert_files`]. `php`: the site's pinned PHP version.
    pub fn create_site_config(
        &self,
        site: &str,
        root: &Path,
        domain: &str,
        wordpress: bool,
        https: bool,
        php: Option<Minor>,
    ) -> Result<String> {
        self.ensure_shared_config()?;
        let dir = self.site_config_dir(site);
        std::fs::create_dir_all(&dir).context(|| format!("Could not create {dir}"))?;
        let file = self.site_config_path(site);
        let listen_v6 = self.listen_v6();
        let (listen_tls, listen_tls_v6) = (self.listen_tls(), self.listen_tls_v6());
        let certs = self.site_cert_files(site);
        let (cert, key) = (slash_path(&certs.cert), slash_path(&certs.key));
        let upstream = php.map(Minor::upstream);
        let block = server_block(&ServerBlock {
            php: upstream.as_deref(),
            site,
            server_name: domain,
            listen: &self.listen(),
            listen_v6: listen_v6.as_deref(),
            root: &slash_path(root),
            conf_dir: &self.conf_dir(),
            wordpress,
            tls: https.then(|| Tls {
                listen: &listen_tls,
                listen_v6: listen_tls_v6.as_deref(),
                cert: &cert,
                key: &key,
            }),
        });
        std::fs::write(&file, block).context(|| format!("Could not write {file}"))?;
        let sites_conf = self.sites_conf();
        let current = std::fs::read_to_string(&sites_conf).unwrap_or_default();
        if let Some(updated) = add_include(&current, &format!("include {file};")) {
            std::fs::write(&sites_conf, updated)
                .context(|| format!("Could not write {sites_conf}"))?;
        }
        Ok(file)
    }

    /// Remove a site's config folder and its include line.
    pub fn delete_site_config(&self, site: &str) -> Result<()> {
        let dir = self.site_config_dir(site);
        crate::fsutil::remove_all(Path::new(&dir)).context(|| format!("Could not delete {dir}"))?;
        let sites_conf = self.sites_conf();
        let Ok(current) = std::fs::read_to_string(&sites_conf) else {
            return Ok(());
        };
        let updated = remove_include(&current, &self.site_config_path(site));
        if updated != current {
            std::fs::write(&sites_conf, updated)
                .context(|| format!("Could not write {sites_conf}"))?;
        }
        Ok(())
    }

    /// Apply configuration changes: validate, then reload a running Nginx
    /// gracefully (no downtime), or start it if it isn't running. A broken
    /// config leaves the running Nginx untouched.
    pub fn reload(&self, r: &dyn Reporter) -> Result<String> {
        let exe = self.require_exe()?;
        if !self.is_running()? {
            let pid = self.launch(false, r)?;
            return Ok(format!("Nginx started on {} (PID {pid}).", self.listen()));
        }
        self.prepare_config(r).map_err(|e| {
            let hint = e.hint.clone().unwrap_or_default();
            Error::new(format!("{e}\n(Running Nginx left unchanged.)")).hint(hint)
        })?;
        let before = self.pids();
        let out = self.run(&exe, &["-s", "reload"])?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(Error::new(format!(
                "nginx -s reload failed: {}",
                if msg.is_empty() {
                    out.status.to_string()
                } else {
                    msg
                }
            ))
            .hint("wsv stack restart nginx"));
        }
        // The master applies it in the background, and the old workers keep
        // taking requests (with the old config) until they exit; on Windows
        // they accept new connections until then. Wait for them, so what
        // comes next (stopping a PHP pool no site routes to now) doesn't
        // race them. Capped: a worker holding a keep-alive connection
        // lingers up to keepalive_timeout.
        let master = self.master_pid();
        let old: Vec<u32> = before.into_iter().filter(|p| Some(*p) != master).collect();
        process::wait_until(Duration::from_secs(3), Duration::from_millis(25), || {
            let now = self.pids();
            now.iter().any(|p| !old.contains(p) && Some(*p) != master)
                && !old.iter().any(|p| now.contains(p))
        });
        Ok("Nginx configuration reloaded.".into())
    }

    /// The PIDs of this install's running nginx processes.
    fn pids(&self) -> Vec<u32> {
        Snapshot::capture()
            .map(|s| {
                s.managed(NGINX_EXE, self.dir())
                    .iter()
                    .map(|p| p.pid)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn require_exe(&self) -> Result<PathBuf> {
        let exe = self.exe();
        if exe.is_file() {
            Ok(exe)
        } else {
            Err(Error::new(format!(
                "{} not found at: {}",
                platform::exe_name(NGINX_EXE),
                exe.display()
            ))
            .hint("Install it with: wsv stack install nginx"))
        }
    }

    /// Make sure the PHP upstream file matches the worker count, the active
    /// PHP version and the sites' pinned versions, and that sites.conf
    /// includes it before any site.
    pub fn ensure_shared_config(&self) -> Result<()> {
        let sites = self.sites_base();
        std::fs::create_dir_all(&sites).context(|| format!("Could not create {sites}"))?;

        let upstream = php_pool::Plan::load(self.cfg).upstream_conf();
        let path = self.upstream_conf();
        if std::fs::read_to_string(&path).unwrap_or_default() != upstream {
            std::fs::write(&path, &upstream).context(|| format!("Could not write {path}"))?;
        }

        let include = format!("include {};", self.upstream_conf());
        let path = self.sites_conf();
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        if !current.contains(&include) {
            let rest = current.trim();
            let body = if rest.is_empty() {
                format!("{include}\n")
            } else {
                format!("{include}\n{rest}\n")
            };
            std::fs::write(&path, body).context(|| format!("Could not write {path}"))?;
        }
        Ok(())
    }

    /// Apply security/performance updates to existing configs: loopback-only
    /// `listen`, the PHP worker upstream, `try_files` for PHP locations.
    /// Returns the files that changed.
    pub fn migrate_config(&self) -> Result<Vec<PathBuf>> {
        self.ensure_shared_config()?;
        let mut changed = Vec::new();
        let listen = self.listen();

        let main = self.dir().join("conf").join("nginx.conf");
        if let Ok(content) = std::fs::read_to_string(&main) {
            let updated = restrict_listen(&content, &listen, NGINX_PORT);
            if updated != content {
                std::fs::write(&main, updated)
                    .context(|| format!("Could not write {}", main.display()))?;
                changed.push(main);
            }
        }

        let Ok(entries) = std::fs::read_dir(self.sites_base()) else {
            return Ok(changed);
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let file = PathBuf::from(self.site_config_path(&entry.file_name().to_string_lossy()));
            let Ok(content) = std::fs::read_to_string(&file) else {
                continue;
            };
            let updated = migrate_site_config(&content, &listen, NGINX_PORT);
            if updated != content {
                std::fs::write(&file, updated)
                    .context(|| format!("Could not write {}", file.display()))?;
                changed.push(file);
            }
        }
        Ok(changed)
    }

    /// Run `nginx -t`. `Err` carries Nginx's output.
    pub fn test_config(&self) -> Result<String> {
        let exe = self.require_exe()?;
        if self.as_root() {
            // As root, `nginx -t` would create missing log files as root
            self.prepare_root_files()?;
        }
        let out = self.run(&exe, &["-t"])?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        )
        .trim()
        .to_owned();
        if out.status.success() {
            Ok(text)
        } else if let Some(hint) = text
            .contains("(13: Permission denied)")
            .then(|| platform::low_port_problem(&exe, NGINX_PORT))
            .flatten()
        {
            // `nginx -t` binds the ports too: on Linux a low port fails here.
            Err(Error::new(format!(
                "Nginx may not listen on port {NGINX_PORT} as this user."
            ))
            .hint(hint))
        } else {
            Err(
                Error::new(format!("Nginx configuration is invalid:\n{text}"))
                    .hint("Fix the file named above, then check it with: wsv stack restart nginx"),
            )
        }
    }

    /// Migrate, renew HTTPS certificates, then validate the configuration.
    pub fn prepare_config(&self, r: &dyn Reporter) -> Result<()> {
        let changed = self
            .migrate_config()
            .map_err(|e| Error::new(format!("Failed to update Nginx config: {e}")))?;
        for file in changed {
            r.warn(&format!("Updated {}", file.display()));
        }
        self.renew_certs(r).map_err(|e| {
            Error::new(format!("Failed to renew HTTPS certificates: {}", e.message))
                .hint(e.hint.unwrap_or_default())
        })?;
        self.test_config().map(drop)
    }

    fn launch(&self, validated: bool, r: &dyn Reporter) -> Result<u32> {
        let exe = self.require_exe()?;
        if !validated {
            self.prepare_config(r)?;
        }
        // If the port is taken, our Nginx would fail while the check passes.
        if let Some(owners) = port_owners(&self.ports())? {
            return Err(Error::new(format!(
                "Port {owners} is already in use, so Nginx can't start."
            ))
            .hint("Stop that program, then run: wsv stack start nginx"));
        }
        if let Some(hint) = platform::low_port_problem(&exe, NGINX_PORT) {
            return Err(Error::new(format!(
                "Nginx may not listen on port {NGINX_PORT} as this user."
            ))
            .hint(hint));
        }
        if self.as_root() {
            return self.launch_as_root(&exe);
        }

        // Nginx resolves conf/, logs/ and temp/ from its prefix (-p).
        let mut child = platform::spawn_background(
            self.command(&exe)
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .context(|| format!("Failed to start {}", exe.display()))?;
        let pid = child.id();
        let log = self.dir().join("logs").join("error.log");

        let mut exited = None;
        let ready = process::wait_until(Duration::from_secs(5), Duration::from_millis(50), || {
            if let Ok(Some(status)) = child.try_wait() {
                exited = Some(status);
                return true;
            }
            process::port_listening(NGINX_PORT)
        });
        if let Some(status) = exited {
            return Err(
                Error::new(format!("Nginx exited during startup ({status})."))
                    .hint(format!("See {}", log.display())),
            );
        }
        if !ready {
            return Err(Error::new(format!(
                "Nginx did not start listening on {}.",
                self.listen()
            ))
            .hint(format!("See {}", log.display())));
        }
        Ok(pid)
    }

    /// Start a root master through sudo. Nginx daemonizes, so sudo returns
    /// once the master runs; then wait for the port.
    fn launch_as_root(&self, exe: &Path) -> Result<u32> {
        self.prepare_root_files()?;
        let log = self.dir().join("logs").join("error.log");
        let out = self.run(exe, &[])?;
        if !out.status.success() {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stderr),
                String::from_utf8_lossy(&out.stdout)
            );
            return Err(Error::new(format!(
                "Nginx did not start as root ({}): {}",
                out.status,
                text.trim()
            ))
            .hint(format!("See {}", log.display())));
        }
        let ready = process::wait_until(Duration::from_secs(5), Duration::from_millis(50), || {
            process::port_listening(NGINX_PORT)
        });
        if !ready {
            return Err(Error::new(format!(
                "Nginx did not start listening on {}.",
                self.listen()
            ))
            .hint(format!("See {}", log.display())));
        }
        Ok(self.master_pid().unwrap_or(0))
    }

    /// Force-stop a root master: SIGKILL through sudo, only for the given
    /// PIDs that provably run this install's nginx.
    fn kill_as_root(&self, pids: &[u32]) {
        let Ok(snap) = Snapshot::capture() else {
            return;
        };
        let ours: Vec<u32> = snap
            .managed(NGINX_EXE, self.dir())
            .iter()
            .filter(|p| p.path.is_some() && pids.contains(&p.pid))
            .map(|p| p.pid)
            .collect();
        if !ours.is_empty() {
            platform::kill_as_root(&ours, "Nginx runs as root and did not quit");
        }
    }

    /// Stop gracefully (`nginx -s quit`), force-killing only this install's
    /// nginx.exe if it doesn't exit in time.
    fn shutdown(&self, pids: &[u32], r: &dyn Reporter) -> Result<()> {
        let exe = self.exe();
        if exe.is_file() {
            let _ = self.run(&exe, &["-s", "quit"]);
            if process::wait_for_exit(pids, Duration::from_secs(5)) {
                return Ok(());
            }
            r.warn("Nginx did not quit in time; force-stopping it.");
        }
        if self.as_root() {
            self.kill_as_root(pids);
            if process::wait_for_exit(pids, Duration::from_secs(3)) {
                return Ok(());
            }
        }
        let killed = process::kill_in_dir(NGINX_EXE, self.dir())?;
        let all: Vec<u32> = pids.iter().chain(&killed).copied().collect();
        if process::wait_for_exit(&all, Duration::from_secs(3)) {
            return Ok(());
        }
        Err(
            Error::new("Nginx is still running and could not be stopped (it may run elevated).")
                .hint(platform::elevated_retry("wsv stack stop nginx")),
        )
    }
}

impl Service for Nginx<'_> {
    fn kind(&self) -> ServiceKind {
        ServiceKind::Nginx
    }

    fn status(&self, snap: &Snapshot) -> ServiceStatus {
        base_status(
            ServiceKind::Nginx,
            self.dir(),
            &self.exe(),
            NGINX_EXE,
            &self.ports(),
            snap,
        )
    }

    fn start(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        if !snap.managed(NGINX_EXE, self.dir()).is_empty() {
            return Ok(Outcome::new(
                OutcomeKind::AlreadyRunning,
                "Nginx is already running.",
            ));
        }
        self.require_exe()?;
        r.step("Starting Nginx");
        let pid = self.launch(false, r)?;
        Ok(Outcome::new(
            OutcomeKind::Started,
            format!("Nginx started on {} (PID {pid}).", self.listen()),
        ))
    }

    fn stop(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        let pids: Vec<u32> = snap
            .managed(NGINX_EXE, self.dir())
            .iter()
            .map(|p| p.pid)
            .collect();
        if pids.is_empty() {
            return Ok(not_running(&snap, self.dir()));
        }
        r.step("Stopping Nginx");
        self.shutdown(&pids, r)?;
        Ok(Outcome::new(OutcomeKind::Stopped, "Nginx stopped."))
    }

    fn restart(&self, r: &dyn Reporter) -> Result<Outcome> {
        self.require_exe()?;
        r.step("Restarting Nginx");
        // Validate first, so a broken config doesn't turn a restart into an outage.
        self.prepare_config(r).map_err(|e| {
            let hint = e.hint.clone().unwrap_or_default();
            Error::new(format!("{e}\nNginx was not restarted.")).hint(hint)
        })?;
        let snap = Snapshot::capture()?;
        let pids: Vec<u32> = snap
            .managed(NGINX_EXE, self.dir())
            .iter()
            .map(|p| p.pid)
            .collect();
        if !pids.is_empty() {
            self.shutdown(&pids, r)?;
        }
        let pid = self.launch(true, r)?;
        Ok(Outcome::new(
            OutcomeKind::Restarted,
            format!("Nginx restarted on {} (PID {pid}).", self.listen()),
        ))
    }
}

fn not_running(snap: &Snapshot, dir: &Path) -> Outcome {
    let foreign = snap.foreign(NGINX_EXE, dir);
    let mut msg = String::from("Nginx is not running.");
    if !foreign.is_empty() {
        msg.push_str(&format!(
            "\nnginx.exe from another install is running (not managed by wsv):\n{}",
            describe_all(&foreign)
        ));
    }
    Outcome::new(OutcomeKind::NotRunning, msg)
}
