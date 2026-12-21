//! MySQL: my.ini loopback binding, Windows service control, clean shutdown.
//! Reference: `src/utils/mysql-util.js`, `src/commands/{start,stop}/*-mysql.js`.

use super::mysql_client::run_sql;
use super::{
    Outcome, OutcomeKind, Reporter, Service, ServiceKind, ServiceStatus, State, base_status,
    describe_all, port_owners,
};
use crate::config::{Config, MYSQL_DEFAULT_PORT};
use crate::error::{Context, Error, Result};
use crate::platform::{self, ServiceAction, ServiceControlError};
use crate::process::{self, MYSQLD_EXE, Snapshot, normalize_path};
use crate::secrets;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const START_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);
const SERVICE_TIMEOUT: Duration = Duration::from_secs(60);

pub struct Mysql<'a> {
    cfg: &'a Config,
}

/// An OS service that runs some mysqld.
#[derive(Debug, Clone)]
struct MysqlService {
    name: String,
    running: bool,
    path: String,
    /// Runs the wsv-managed install (mysql-default).
    managed: bool,
}

impl<'a> Mysql<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        Self { cfg }
    }

    fn dir(&self) -> &Path {
        &self.cfg.mysql().install
    }

    pub fn mysqld(&self) -> PathBuf {
        self.dir().join("bin").join(platform::exe_name(MYSQLD_EXE))
    }

    pub fn my_ini(&self) -> PathBuf {
        self.dir().join("my.ini")
    }

    fn ini(&self) -> Option<String> {
        std::fs::read_to_string(self.my_ini()).ok()
    }

    /// The port from my.ini `[mysqld]`, else 3306.
    pub fn port(&self) -> u16 {
        self.ini()
            .and_then(|ini| mysqld_option(&ini, "port"))
            .and_then(|p| p.parse().ok())
            .unwrap_or(MYSQL_DEFAULT_PORT)
    }

    fn error_log_hint(&self) -> String {
        let datadir = self
            .ini()
            .and_then(|ini| mysqld_option(&ini, "datadir"))
            .map(PathBuf::from)
            .unwrap_or_else(|| self.dir().join("data"));
        format!("Check the MySQL error log (*.err) in {}", datadir.display())
    }

    /// OS services whose command line runs mysqld. Reading a service's
    /// command line costs a round-trip, so only services named like MySQL or
    /// running a mysqld we can see are checked (all ~300 would take 0.2 s).
    fn services(&self, snap: &Snapshot) -> Vec<MysqlService> {
        let dir = format!("{}/", normalize_path(self.dir()));
        let mysqld_pids: Vec<u32> = snap
            .processes
            .iter()
            .filter(|p| p.name == platform::exe_name(MYSQLD_EXE))
            .map(|p| p.pid)
            .collect();
        let candidate = |s: &platform::OsService| {
            let named = |t: &str| t.to_lowercase().contains("mysql");
            named(&s.name) || named(&s.display_name) || (s.pid != 0 && mysqld_pids.contains(&s.pid))
        };
        platform::list_services(candidate)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|s| {
                let path = s.binary_path?;
                let norm = normalize_path(Path::new(path.trim_matches('"')));
                norm.contains("mysqld").then(|| MysqlService {
                    name: s.name,
                    running: s.running,
                    managed: format!("{}/", normalize_path(Path::new(&path.replace('"', ""))))
                        .contains(&dir),
                    path,
                })
            })
            .collect()
    }

    fn control(&self, svc: &str, action: ServiceAction) -> Result<()> {
        let verb = match action {
            ServiceAction::Start => "start",
            ServiceAction::Stop => "stop",
        };
        platform::control_service(svc, action, SERVICE_TIMEOUT).map_err(|e| match e {
            ServiceControlError::AccessDenied => Error::new(format!(
                "Administrator privileges are required to {verb} the \"{svc}\" Windows service."
            ))
            .hint(format!(
                "Run your terminal as administrator, or run: net {verb} {svc}"
            )),
            ServiceControlError::Timeout => Error::new(format!(
                "The \"{svc}\" Windows service did not {verb} within {}s.",
                SERVICE_TIMEOUT.as_secs()
            ))
            .hint(self.error_log_hint()),
            ServiceControlError::Other(msg) => Error::new(format!(
                "Failed to {verb} the \"{svc}\" Windows service: {msg}"
            ))
            .hint(self.error_log_hint()),
        })
    }

    fn launch(&self, r: &dyn Reporter) -> Result<u32> {
        let mysqld = self.mysqld();
        if !mysqld.is_file() {
            return Err(Error::new(format!(
                "{} not found at: {}",
                platform::exe_name(MYSQLD_EXE),
                mysqld.display()
            ))
            .hint("Install MySQL with: wsv stack install mysql"));
        }
        let ini_path = self.my_ini();
        let Some(ini) = self.ini() else {
            return Err(
                Error::new(format!("my.ini not found at: {}", ini_path.display()))
                    .hint("Create it (wsv stack install mysql writes one), then retry."),
            );
        };
        if let Some((updated, added)) = ensure_loopback(&ini) {
            std::fs::write(&ini_path, updated)
                .context(|| format!("Could not update {}", ini_path.display()))?;
            for setting in added {
                r.warn(&format!(
                    "Added to my.ini (keeps MySQL off the network): {setting}"
                ));
            }
        }

        let port = self.port();
        let mut child = platform::spawn_background(
            Command::new(&mysqld)
                .arg(format!("--defaults-file={}", ini_path.display()))
                .current_dir(self.dir())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .context(|| format!("Failed to start {}", mysqld.display()))?;
        let pid = child.id();

        // Ready means accepting connections: a mysqld that fails during
        // startup (e.g. an uninitialized data dir) shows up briefly, then exits.
        let mut exited = None;
        let ready = process::wait_until(START_TIMEOUT, Duration::from_millis(100), || {
            if let Ok(Some(status)) = child.try_wait() {
                exited = Some(status);
                return true;
            }
            process::port_listening(port)
        });
        if let Some(status) = exited {
            return Err(
                Error::new(format!("mysqld exited during startup ({status})."))
                    .hint(self.error_log_hint()),
            );
        }
        if !ready {
            return Err(Error::new(format!(
                "MySQL did not start listening on port {port} within {}s.",
                START_TIMEOUT.as_secs()
            ))
            .hint(self.error_log_hint()));
        }
        Ok(pid)
    }
}

impl Service for Mysql<'_> {
    fn kind(&self) -> ServiceKind {
        ServiceKind::Mysql
    }

    fn status(&self, snap: &Snapshot) -> ServiceStatus {
        let port = self.port();
        let mut st = base_status(
            ServiceKind::Mysql,
            self.dir(),
            &self.mysqld(),
            MYSQLD_EXE,
            &[port],
            snap,
        );
        if st.state != State::Stopped && st.ports.iter().all(|p| p.listening) {
            match probe_greeting(port) {
                Ok(version) => st.server_version = Some(version),
                Err(Probe::Refused(msg)) => st
                    .issues
                    .push(format!("MySQL answered with an error: {msg}")),
                Err(Probe::Failed(msg)) => {
                    st.state = State::Degraded;
                    st.issues.push(format!(
                        "Port {port} is open but MySQL did not greet: {msg}"
                    ));
                }
            }
        }
        if !st.pids.is_empty() {
            st.os_service = platform::list_services(|_| false)
                .unwrap_or_default()
                .into_iter()
                .find(|s| s.pid != 0 && st.pids.contains(&s.pid))
                .map(|s| s.name);
        }
        st
    }

    fn start(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        if !snap.managed(MYSQLD_EXE, self.dir()).is_empty() {
            let services = self.services(&snap);
            if let Some(f) = services.iter().find(|s| !s.managed && s.running) {
                return Err(Error::new(format!(
                    "A different MySQL is running as Windows service \"{}\" (not managed by wsv):\n{}",
                    f.name, f.path
                ))
                .hint(format!(
                    "Stop and disable it from an administrator terminal, then retry:\n  net stop {0}\n  sc config {0} start= disabled",
                    f.name
                )));
            }
            return Ok(Outcome::new(
                OutcomeKind::AlreadyRunning,
                "MySQL is already running.",
            ));
        }

        // Something else holds the port: ours would fail to bind.
        let port = self.port();
        if let Some(owners) = port_owners(&[port])? {
            let foreign = snap.foreign(MYSQLD_EXE, self.dir());
            let mut msg = format!("Port {owners} is already in use, so MySQL can't start.");
            if !foreign.is_empty() {
                msg.push_str(&format!(
                    "\nOther mysqld.exe running (not managed by wsv):\n{}",
                    describe_all(&foreign)
                ));
            }
            return Err(Error::new(msg).hint("Stop that program, then run: wsv stack start mysql"));
        }

        r.step("Starting MySQL");
        if let Some(svc) = self.services(&snap).into_iter().find(|s| s.managed) {
            self.control(&svc.name, ServiceAction::Start)?;
            return Ok(Outcome::new(
                OutcomeKind::Started,
                format!("MySQL started (Windows service \"{}\").", svc.name),
            ));
        }
        let pid = self.launch(r)?;
        Ok(Outcome::new(
            OutcomeKind::Started,
            format!("MySQL started on 127.0.0.1:{port} (PID {pid})."),
        ))
    }

    fn stop(&self, r: &dyn Reporter) -> Result<Outcome> {
        let snap = Snapshot::capture()?;
        let pids: Vec<u32> = snap
            .managed(MYSQLD_EXE, self.dir())
            .iter()
            .map(|p| p.pid)
            .collect();
        if pids.is_empty() {
            let foreign = snap.foreign(MYSQLD_EXE, self.dir());
            let mut msg = String::from("MySQL is not running.");
            if !foreign.is_empty() {
                msg.push_str(&format!(
                    "\nmysqld.exe from another install is running (not managed by wsv):\n{}",
                    describe_all(&foreign)
                ));
            }
            return Ok(Outcome::new(OutcomeKind::NotRunning, msg));
        }

        r.step("Stopping MySQL");
        let services = self.services(&snap);
        if let Some(svc) = services.iter().find(|s| s.managed && s.running) {
            self.control(&svc.name, ServiceAction::Stop)?;
            return Ok(Outcome::new(
                OutcomeKind::Stopped,
                format!("MySQL stopped (Windows service \"{}\").", svc.name),
            ));
        }
        if let Some(f) = services.iter().find(|s| !s.managed && s.running) {
            return Err(Error::new(format!(
                "The running MySQL is Windows service \"{}\", which is not managed by wsv.",
                f.name
            ))
            .hint(format!(
                "Stop it from an administrator terminal: net stop {}",
                f.name
            )));
        }

        // Clean shutdown (flushes InnoDB) with the stored/env root password.
        match secrets::mysql_root_password(self.cfg) {
            Some(pw) => match run_sql(self.cfg, "SHUTDOWN;", &pw) {
                Ok(_) if process::wait_for_exit(&pids, STOP_TIMEOUT) => {
                    return Ok(Outcome::new(OutcomeKind::Stopped, "MySQL stopped."));
                }
                Ok(_) => r.warn("MySQL did not stop in time."),
                Err(e) => r.warn(&format!("SHUTDOWN failed: {e}")),
            },
            // A fresh install (--initialize-insecure) has an empty root password.
            None => match run_sql(self.cfg, "SHUTDOWN;", "") {
                Ok(_) if process::wait_for_exit(&pids, STOP_TIMEOUT) => {
                    return Ok(Outcome::new(OutcomeKind::Stopped, "MySQL stopped."));
                }
                _ => r.warn(&format!(
                    "No MySQL root password stored (wsv config mysql-password) or set ({}), so a clean shutdown isn't possible.",
                    secrets::MYSQL_ROOT_ENV
                )),
            },
        }

        r.warn("Force-stopping MySQL (InnoDB will run crash recovery on next start).");
        let killed = process::kill_in_dir(MYSQLD_EXE, self.dir())?;
        if !killed.is_empty() && process::wait_for_exit(&killed, Duration::from_secs(10)) {
            return Ok(Outcome::new(OutcomeKind::Stopped, "MySQL stopped."));
        }
        Err(if killed.is_empty() {
            Error::new("Could not stop mysqld.exe (its path can't be read, so it may run elevated or as a service).")
                .hint(platform::elevated_retry("wsv stack stop mysql"))
        } else {
            Error::new("Failed to stop MySQL.")
                .hint(platform::elevated_retry("wsv stack stop mysql"))
        })
    }
}

// ---------------------------------------------------------------------------
// my.ini

fn trim_ws(s: &str) -> &str {
    s.trim_start_matches([' ', '\t'])
}

fn split_eol(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

/// Lines of the first `[mysqld]` section (without the header).
fn mysqld_section(ini: &str) -> impl Iterator<Item = &str> {
    ini.lines()
        .skip_while(|l| l.trim() != "[mysqld]")
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
}

/// A value from my.ini's `[mysqld]` section (`port`, `datadir`, ...).
pub fn mysqld_option(ini: &str, key: &str) -> Option<String> {
    mysqld_section(ini).find_map(|line| {
        let rest = line.trim_start().strip_prefix(key)?;
        let value = rest.trim_start().strip_prefix('=')?.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        let value = if key == "port" {
            let digits = value.bytes().take_while(u8::is_ascii_digit).count();
            &value[..digits]
        } else {
            value
        };
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// Whether a line sets a key whose parts may be joined by `-` or `_`.
fn line_sets(line: &str, parts: &[&str]) -> bool {
    let mut s = trim_ws(line);
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            match s.strip_prefix(['-', '_']) {
                Some(r) => s = r,
                None => return false,
            }
        }
        match s.strip_prefix(part) {
            Some(r) => s = r,
            None => return false,
        }
    }
    trim_ws(s).starts_with('=')
}

/// Make sure `[mysqld]` keeps MySQL on loopback: `bind-address` covers the
/// classic port; the X Protocol port (33060) needs `mysqlx-bind-address`.
/// Returns the new content and the settings added, or `None` if nothing to do.
pub fn ensure_loopback(content: &str) -> Option<(String, Vec<&'static str>)> {
    let mut offset = 0;
    let mut header = None;
    for line in content.split_inclusive('\n') {
        let (body, eol) = split_eol(line);
        if body.trim_matches([' ', '\t']) == "[mysqld]" {
            header = Some((offset + line.len(), !eol.is_empty()));
            break;
        }
        offset += line.len();
    }
    let (section_start, header_has_break) = header?;
    let section: Vec<&str> = content[section_start..]
        .split_inclusive('\n')
        .take_while(|l| !trim_ws(l).starts_with('['))
        .collect();

    let mut added = Vec::new();
    for (setting, parts) in [
        ("bind-address=127.0.0.1", &["bind", "address"][..]),
        (
            "mysqlx-bind-address=127.0.0.1",
            &["mysqlx", "bind", "address"][..],
        ),
    ] {
        if !section.iter().any(|l| line_sets(l, parts)) {
            added.push(setting);
        }
    }
    if added.is_empty() {
        return None;
    }
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::with_capacity(content.len() + 64);
    out.push_str(&content[..section_start]);
    if !header_has_break {
        out.push_str(eol);
    }
    out.push_str(&added.join(eol));
    out.push_str(eol);
    out.push_str(&content[section_start..]);
    Some((out, added))
}

// ---------------------------------------------------------------------------
// Protocol greeting

enum Probe {
    /// The server answered with an error packet (it is alive).
    Refused(String),
    /// No valid greeting.
    Failed(String),
}

fn probe_greeting(port: u16) -> Result<String, Probe> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = Duration::from_millis(500);
    let mut s =
        TcpStream::connect_timeout(&addr, timeout).map_err(|e| Probe::Failed(e.to_string()))?;
    s.set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(|e| Probe::Failed(e.to_string()))?;
    let mut header = [0u8; 4];
    s.read_exact(&mut header)
        .map_err(|e| Probe::Failed(e.to_string()))?;
    let len = usize::from(header[0]) | usize::from(header[1]) << 8 | usize::from(header[2]) << 16;
    let mut payload = vec![0u8; len.min(4096)];
    s.read_exact(&mut payload)
        .map_err(|e| Probe::Failed(e.to_string()))?;
    parse_greeting(&payload).map_err(|e| match e {
        Greeting::Error(msg) => Probe::Refused(msg),
        Greeting::Invalid => Probe::Failed("not a MySQL server".into()),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Greeting {
    /// An ERR packet, e.g. "Host '...' is not allowed to connect".
    Error(String),
    Invalid,
}

/// Parse the server's first packet payload: protocol 10 handshake → version.
pub fn parse_greeting(payload: &[u8]) -> Result<String, Greeting> {
    match payload.first() {
        Some(0x0a) => {
            let rest = &payload[1..];
            let end = rest.iter().position(|&b| b == 0).ok_or(Greeting::Invalid)?;
            Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
        }
        Some(0xff) if payload.len() >= 3 => {
            let mut msg = &payload[3..];
            if msg.first() == Some(&b'#') && msg.len() >= 6 {
                msg = &msg[6..];
            }
            Err(Greeting::Error(String::from_utf8_lossy(msg).into_owned()))
        }
        _ => Err(Greeting::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_options() {
        let ini = "[client]\nport=1111\n[mysqld]\r\nbasedir=C:/m\r\n port = 3307 \r\ndatadir = \"C:/data dir\"\r\n[mysqldump]\nport=9\n";
        assert_eq!(mysqld_option(ini, "port").as_deref(), Some("3307"));
        assert_eq!(
            mysqld_option(ini, "datadir").as_deref(),
            Some("C:/data dir")
        );
        assert_eq!(mysqld_option(ini, "socket"), None);
        assert_eq!(
            mysqld_option("[mysqld]\nport_open_timeout=5\n", "port"),
            None
        );
        assert_eq!(mysqld_option("port=1\n", "port"), None);
    }

    #[test]
    fn adds_loopback_settings() {
        let ini = "[client]\nport=3306\n\n[mysqld]\nport=3306\n\n[mysql]\nbind-address=0.0.0.0\n";
        let (out, added) = ensure_loopback(ini).unwrap();
        assert_eq!(
            added,
            ["bind-address=127.0.0.1", "mysqlx-bind-address=127.0.0.1"]
        );
        assert_eq!(
            out,
            "[client]\nport=3306\n\n[mysqld]\nbind-address=127.0.0.1\nmysqlx-bind-address=127.0.0.1\nport=3306\n\n[mysql]\nbind-address=0.0.0.0\n"
        );
        assert!(ensure_loopback(&out).is_none());
    }

    #[test]
    fn adds_only_missing_and_keeps_crlf() {
        let ini = "[mysqld]\r\nbind_address = 127.0.0.1\r\n";
        let (out, added) = ensure_loopback(ini).unwrap();
        assert_eq!(added, ["mysqlx-bind-address=127.0.0.1"]);
        assert_eq!(
            out,
            "[mysqld]\r\nmysqlx-bind-address=127.0.0.1\r\nbind_address = 127.0.0.1\r\n"
        );
    }

    #[test]
    fn header_at_end_of_file() {
        let (out, _) = ensure_loopback("[mysqld]").unwrap();
        assert_eq!(
            out,
            "[mysqld]\nbind-address=127.0.0.1\nmysqlx-bind-address=127.0.0.1\n"
        );
        assert!(ensure_loopback("[client]\nport=1\n").is_none());
    }

    #[test]
    fn parses_greetings() {
        let mut ok = vec![0x0a];
        ok.extend_from_slice(b"8.4.13\0rest");
        assert_eq!(parse_greeting(&ok).unwrap(), "8.4.13");
        let mut err = vec![0xff, 0x6a, 0x04];
        err.extend_from_slice(b"Host 'x' is not allowed");
        assert_eq!(
            parse_greeting(&err),
            Err(Greeting::Error("Host 'x' is not allowed".into()))
        );
        let mut err41 = vec![0xff, 0x10, 0x04];
        err41.extend_from_slice(b"#08S01Too many connections");
        assert_eq!(
            parse_greeting(&err41),
            Err(Greeting::Error("Too many connections".into()))
        );
        assert_eq!(parse_greeting(b"HTTP/1.1"), Err(Greeting::Invalid));
        assert_eq!(parse_greeting(&[0x0a, b'8']), Err(Greeting::Invalid));
    }
}
