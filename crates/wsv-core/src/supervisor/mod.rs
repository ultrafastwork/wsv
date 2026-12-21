//! The supervisor, `wsvd`: a small background process that keeps the
//! services someone started running. It checks them every 2 s (every
//! second while a GUI listens), restarts one that went down (see
//! [`policy`]), logs what it did (`logs/wsvd.log`) and pushes status to
//! subscribers (the GUI).
//!
//! The clients (`wsv`, `wsv-gui`) still start and stop services themselves,
//! so elevation, prompts and progress work as before; they tell the
//! supervisor what should run ([`want`]) and hold a service while working
//! on it ([`hold`]), so it never restarts one under them. Without a
//! supervisor, both calls do nothing and everything works as without one.
//!
//! The channel is a named pipe on Windows and a Unix socket elsewhere
//! (`platform::ipc_*`), for the current user only. Each data folder has its
//! own supervisor (a sandbox never meets the real one).
//!
//! It runs from a copy of the executable (`bin/wsvd[.exe]` in the data
//! folder, like the PHP watchdog), so it never locks `wsv` against an
//! upgrade; after one, `wsv supervisor restart` runs the new code.

mod daemon;
pub mod policy;
pub mod protocol;

pub use daemon::run;

use crate::config::Config;
use crate::error::{Context, Error, Result};
use crate::platform::{self, IpcStream};
use crate::process;
use crate::service::{self, Outcome, Reporter, ServiceKind, ServiceStatus};
use crate::settings::Settings;
use protocol::{Reply, Request};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Replies to quick requests (hello, want) come within this.
const QUICK: Duration = Duration::from_secs(3);
/// A hold waits for a restart of its service that is under way (a MySQL
/// start may take half a minute).
const HOLD_WAIT: Duration = Duration::from_secs(60);
/// How long a new supervisor may take to answer, and an old one to go.
const START_WAIT: Duration = Duration::from_secs(5);

/// A running supervisor, as it describes itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub pid: u32,
    /// wsv's version it runs (an older copy keeps running after an upgrade).
    pub version: String,
    pub exe: Option<PathBuf>,
    /// When it started (UTC, `2026-11-27T10:04:05.123Z`).
    pub started: String,
    pub uptime_secs: u64,
    /// The setting: restart services that go down (else only report).
    pub restart_crashed: bool,
    /// The services it keeps or watches, in [`ServiceKind::ALL`] order.
    pub services: Vec<Watch>,
    /// What happened lately, oldest first.
    pub events: Vec<Event>,
}

impl Info {
    pub fn watch(&self, kind: ServiceKind) -> Option<&Watch> {
        self.services.iter().find(|w| w.service == kind)
    }

    /// The services it keeps running.
    pub fn kept(&self) -> Vec<ServiceKind> {
        self.services
            .iter()
            .filter(|w| w.wanted && !w.gave_up)
            .map(|w| w.service)
            .collect()
    }
}

/// One service as the supervisor keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    pub service: ServiceKind,
    /// It is kept running.
    pub wanted: bool,
    /// A client is working on it right now.
    pub held: bool,
    /// It went down too often: no longer restarted until started again.
    pub gave_up: bool,
    /// Restarts in the last ten minutes.
    pub restarts: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// UTC, `2026-11-27T10:04:05.123Z`.
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ServiceKind>,
    pub level: Level,
    pub message: String,
}

/// What a subscriber gets: every service's status, and the supervisor's.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update {
    pub services: Vec<ServiceStatus>,
    pub supervisor: Info,
}

/// The supervisor's log file.
pub fn log_file(cfg: &Config) -> PathBuf {
    cfg.logs_dir().join("wsvd.log")
}

/// Where this data folder's supervisor listens.
pub fn endpoint(cfg: &Config) -> String {
    let digest = Sha256::digest(process::normalize_path(&cfg.data_dir).as_bytes());
    let key: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    platform::ipc_endpoint(&cfg.data_dir, &key)
}

/// A connection, or `None` when no supervisor runs.
fn connect(cfg: &Config) -> Option<IpcStream> {
    platform::ipc_connect(&endpoint(cfg)).ok()
}

/// Send `req` and read the reply on another thread, so a supervisor that
/// hangs can't hang the client. Gives the connection back for requests
/// that keep it.
fn exchange(stream: IpcStream, req: Request, timeout: Duration) -> io::Result<(Reply, IpcStream)> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            protocol::send(&stream, &req)?;
            let reply = protocol::recv::<Reply>(&mut BufReader::new(&stream))?
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "no reply"))?;
            Ok((reply, stream))
        })();
        let _ = tx.send(result);
    });
    rx.recv_timeout(timeout).unwrap_or_else(|_| {
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the supervisor did not answer",
        ))
    })
}

/// One request on a connection of its own.
fn call(cfg: &Config, req: Request, timeout: Duration) -> Option<Reply> {
    exchange(connect(cfg)?, req, timeout).ok().map(|(r, _)| r)
}

/// The running supervisor, if any.
pub fn info(cfg: &Config) -> Option<Info> {
    call(cfg, Request::Hello, QUICK)?.info
}

/// Tell the supervisor (if one runs) that these services were started
/// (`running`) or stopped by hand. Never fails: without a supervisor
/// there is no one to tell.
pub fn want(cfg: &Config, services: &[ServiceKind], running: bool) {
    if services.is_empty() {
        return;
    }
    let _ = call(
        cfg,
        Request::Want {
            services: services.to_vec(),
            running,
        },
        QUICK,
    );
}

/// Ask the supervisor to read the settings again.
pub fn reload(cfg: &Config) {
    let _ = call(cfg, Request::Reload, QUICK);
}

/// While this lives, the supervisor leaves its services alone.
#[must_use = "the hold ends when it is dropped"]
pub struct Hold(#[allow(dead_code)] Option<IpcStream>);

/// Hold `services` while working on them (a start, stop or install). Waits
/// for a restart of theirs that is under way. Without a supervisor (or if
/// it doesn't answer) the hold is empty.
pub fn hold(cfg: &Config, services: &[ServiceKind]) -> Hold {
    let Some(stream) = connect(cfg) else {
        return Hold(None);
    };
    let req = Request::Hold {
        services: services.to_vec(),
    };
    Hold(
        exchange(stream, req, HOLD_WAIT)
            .ok()
            .filter(|(r, _)| r.ok)
            .map(|(_, s)| s),
    )
}

/// Status pushed by the supervisor as it changes.
pub struct Subscription(BufReader<IpcStream>);

impl Subscription {
    /// The next update; `None` once the supervisor is gone.
    pub fn next_update(&mut self) -> Option<Update> {
        protocol::recv::<Update>(&mut self.0).ok().flatten()
    }
}

/// Subscribe to the running supervisor's updates, if one runs.
pub fn subscribe(cfg: &Config) -> Option<Subscription> {
    let (reply, stream) = exchange(connect(cfg)?, Request::Subscribe, QUICK).ok()?;
    reply.ok.then(|| Subscription(BufReader::new(stream)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartOutcome {
    Started,
    AlreadyRunning,
}

/// Start the supervisor unless one runs. Returns its info once it answers.
pub fn start(cfg: &Config) -> Result<(StartOutcome, Info)> {
    if let Some(info) = info(cfg) {
        return Ok((StartOutcome::AlreadyRunning, info));
    }
    let exe = daemon_exe(cfg)?;
    let mut child = platform::spawn_background(
        Command::new(&exe)
            .arg(crate::internal::SUPERVISOR)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
    .context(|| "Could not start the supervisor (wsvd)".into())?;
    let mut found = None;
    let mut exited = None;
    process::wait_until(START_WAIT, Duration::from_millis(50), || {
        if let Ok(Some(status)) = child.try_wait() {
            exited = Some(status);
            // Another one may have won the race: then it answers.
        }
        found = info(cfg);
        found.is_some() || exited.is_some()
    });
    match (found.or_else(|| info(cfg)), exited) {
        (Some(info), _) => Ok((StartOutcome::Started, info)),
        (None, Some(status)) => Err(Error::new(format!(
            "The supervisor (wsvd) exited during startup ({status})."
        ))
        .hint(format!("See {}", log_file(cfg).display()))),
        (None, None) => Err(Error::new("The supervisor (wsvd) did not answer.")
            .hint(format!("See {}", log_file(cfg).display()))),
    }
}

/// Start the supervisor if the settings say so and none runs. `Some` when
/// one was started (or failed to).
pub fn auto_start(cfg: &Config) -> Option<Result<Info>> {
    if !Settings::load(cfg).supervisor.auto_start || info(cfg).is_some() {
        return None;
    }
    Some(start(cfg).map(|(_, info)| info))
}

/// Stop the running supervisor (the services keep running). Returns its
/// PID, or `None` when none ran.
pub fn stop(cfg: &Config) -> Result<Option<u32>> {
    let Some(old) = info(cfg) else {
        return Ok(None);
    };
    let _ = call(cfg, Request::Shutdown, QUICK);
    let gone = process::wait_until(START_WAIT, Duration::from_millis(50), || {
        !platform::pid_alive(old.pid) && connect(cfg).is_none()
    });
    if !gone {
        return Err(
            Error::new(format!("The supervisor (PID {}) did not exit.", old.pid))
                .hint(platform::elevated_retry("wsv supervisor stop")),
        );
    }
    Ok(Some(old.pid))
}

/// The copy of this executable the supervisor runs from (see the module
/// docs). If the copy can't be written (a supervisor still exits from it),
/// this executable itself.
fn daemon_exe(cfg: &Config) -> Result<PathBuf> {
    let me = std::env::current_exe().context(|| "Could not find the wsv executable".into())?;
    let copy = cfg
        .data_dir
        .join("bin")
        .join(platform::exe_name(process::SUPERVISOR_EXE));
    let copied = copy
        .parent()
        .map(std::fs::create_dir_all)
        .transpose()
        .and_then(|_| std::fs::copy(&me, &copy));
    Ok(if copied.is_ok() { copy } else { me })
}

/// What a client does to a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Start,
    Stop,
    Restart,
}

/// Start, stop or restart a service as a client of the supervisor: hold it
/// meanwhile, and tell the supervisor whether to keep it running. Without
/// a supervisor this is just the start, stop or restart.
pub fn control(
    cfg: &Config,
    kind: ServiceKind,
    action: Control,
    r: &dyn Reporter,
) -> Result<Outcome> {
    // Stopping: no longer kept, before it goes down (else it'd come back).
    if action == Control::Stop {
        want(cfg, &[kind], false);
    }
    let held = hold(cfg, &[kind]);
    let svc = service::get(kind, cfg);
    let result = match action {
        Control::Start => svc.start(r),
        Control::Stop => svc.stop(r),
        Control::Restart => svc.restart(r),
    };
    if action != Control::Stop && result.is_ok() {
        want(cfg, &[kind], true);
    }
    drop(held);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(dir: &str) -> Config {
        let d = dir.to_owned();
        Config::from_lookup(HashMap::new(), move |k| {
            (k == "WSV_DATA_DIR").then(|| d.clone())
        })
    }

    #[test]
    fn each_data_folder_has_its_own_endpoint() {
        let a = endpoint(&cfg("C:/tools/wsv-sandbox/data"));
        let b = endpoint(&cfg("C:/Users/me/AppData/Local/wsv"));
        assert_ne!(a, b);
        assert_eq!(a, endpoint(&cfg("C:/tools/wsv-sandbox/data")));
        #[cfg(windows)]
        {
            assert!(a.starts_with(r"\\.\pipe\wsv-wsvd-"), "{a}");
            // Case and separators don't make another supervisor.
            assert_eq!(a, endpoint(&cfg(r"c:\TOOLS\wsv-sandbox\data")));
        }
        #[cfg(unix)]
        assert!(a.ends_with("wsvd.sock"));
    }

    /// The real channel: one owner per endpoint, requests and replies.
    #[test]
    fn channel_round_trip_and_single_owner() {
        let dir = std::env::temp_dir().join(format!("wsv-ipc-{}", std::process::id()));
        let c = cfg(&dir.to_string_lossy());
        let ep = endpoint(&c);
        let listener = platform::IpcListener::bind(&ep).unwrap();
        let second = platform::IpcListener::bind(&ep);
        assert!(
            matches!(&second, Err(e) if e.kind() == io::ErrorKind::AddrInUse),
            "{:?}",
            second.err()
        );
        let server = std::thread::spawn(move || {
            let mut served = 0;
            while served < 3 {
                let s = listener.accept().unwrap();
                // Unix: the second bind's probe arrives as an empty connection.
                let Some(req) = protocol::recv::<Request>(&mut BufReader::new(&s)).unwrap() else {
                    continue;
                };
                protocol::send(&s, &Reply::error(format!("{req:?}"))).unwrap();
                served += 1;
            }
        });
        for _ in 0..3 {
            let reply = call(&c, Request::Reload, QUICK).unwrap();
            assert_eq!(reply.error.as_deref(), Some("Reload"));
        }
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_supervisor_means_nothing_to_tell() {
        let dir = std::env::temp_dir().join(format!("wsv-nosup-{}", std::process::id()));
        let c = cfg(&dir.to_string_lossy());
        assert!(info(&c).is_none());
        want(&c, &[ServiceKind::Nginx], true);
        let h = hold(&c, &[ServiceKind::Nginx]);
        assert!(h.0.is_none());
        assert!(subscribe(&c).is_none());
        assert_eq!(stop(&c).unwrap(), None);
    }
}
