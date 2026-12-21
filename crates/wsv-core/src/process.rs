//! Which processes and ports belong to wsv, and waiting for them.
//!
//! A process is **managed** when its executable lives inside the install
//! folder wsv controls (e.g. `C:/tools/nginx/nginx-default`). The same
//! program running from anywhere else is **foreign** and is never stopped.
//! A process whose path can't be read counts as managed for "is it running?"
//! (treating it as stopped could start a second copy) but is never killed.
//! Processes that have already exited but still linger in the process list
//! are dropped by the platform layer, so they never count as running.

use crate::error::{Context, Result};
use crate::platform::{self, Listener, RawProcess};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    #[serde(skip)]
    pub cmdline: Option<String>,
    #[serde(skip)]
    pub started: Option<SystemTime>,
    /// Runs as another user (Linux), so it is never wsv's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub other_user: bool,
}

impl From<RawProcess> for ProcessInfo {
    fn from(p: RawProcess) -> Self {
        Self {
            pid: p.pid,
            name: p.name,
            path: p.path,
            cmdline: p.cmdline,
            started: p.started,
            other_user: p.other_user,
        }
    }
}

impl ProcessInfo {
    /// e.g. "nginx.exe (PID 12) C:\other\nginx.exe"
    pub fn describe(&self) -> String {
        match &self.path {
            Some(p) => format!("{} (PID {}) {}", self.name, self.pid, p.display()),
            None if self.other_user => {
                format!("{} (PID {}, another user's)", self.name, self.pid)
            }
            None => format!("{} (PID {})", self.name, self.pid),
        }
    }

    /// Whether it may belong to the install in `dir`: its executable is
    /// inside, or (same user) its path can't be read.
    fn may_be_in(&self, dir: &Path) -> bool {
        !self.other_user
            && self
                .path
                .as_deref()
                .is_none_or(|path| is_path_inside(path, dir))
    }
}

/// Image names wsv looks at.
pub const NGINX_EXE: &str = "nginx";
pub const PHP_CGI_EXE: &str = "php-cgi";
pub const MYSQLD_EXE: &str = "mysqld";
/// The copy of wsv that runs the PHP watchdog.
pub const WATCHDOG_EXE: &str = "wsv-php-watchdog";
/// The desktop app, which runs the watchdog too when it starts PHP.
pub const GUI_EXE: &str = "wsv-gui";
/// The copy of wsv that runs the supervisor (it may run a watchdog itself
/// when the watchdog's copy is locked).
pub const SUPERVISOR_EXE: &str = "wsvd";

/// Everything wsv needs to know about running processes and listening ports,
/// captured once per command (about a millisecond on Windows).
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub processes: Vec<ProcessInfo>,
    pub listeners: Vec<Listener>,
}

impl Snapshot {
    pub fn capture() -> Result<Self> {
        // The program of every service (nginx, php-cgi, mysqld, redis-server, ...).
        let images: Vec<String> = crate::service::def::DEFS
            .iter()
            .map(|d| platform::exe_name(d.process_stem()))
            .collect();
        // Command lines are only needed to recognize PHP watchdogs: a wsv
        // binary (`wsv php-watchdog`, its copy, or the GUI's when it started
        // PHP; any of them may run one when the copy was locked) and the Node
        // version's php-watchdog.js.
        let mut with_cmdline = vec![
            own_image_name(),
            platform::exe_name("wsv"),
            platform::exe_name(GUI_EXE),
            platform::exe_name("node"),
            platform::exe_name(WATCHDOG_EXE),
            platform::exe_name(SUPERVISOR_EXE),
        ];
        with_cmdline.sort_unstable();
        with_cmdline.dedup();
        let with_cmdline: Vec<&str> = with_cmdline.iter().map(String::as_str).collect();
        let mut names: Vec<&str> = images.iter().map(String::as_str).collect();
        names.extend(&with_cmdline);
        let processes = platform::list_processes(&names, &with_cmdline)
            // Never guess "not running": that could start a second copy.
            .context(|| "Could not list running processes".into())?
            .into_iter()
            .map(ProcessInfo::from)
            .collect();
        let listeners = listeners().context(|| "Could not read the TCP port table".into())?;
        Ok(Self {
            processes,
            listeners,
        })
    }

    fn named<'a>(&'a self, stem: &str) -> impl Iterator<Item = &'a ProcessInfo> {
        let image = platform::exe_name(stem);
        self.processes.iter().filter(move |p| p.name == image)
    }

    /// Processes of `stem` that belong to the install in `dir` (or whose path
    /// can't be read).
    pub fn managed(&self, stem: &str, dir: &Path) -> Vec<&ProcessInfo> {
        self.named(stem).filter(|p| p.may_be_in(dir)).collect()
    }

    /// Processes of `stem` running from another install (or as another user).
    pub fn foreign(&self, stem: &str, dir: &Path) -> Vec<&ProcessInfo> {
        self.named(stem).filter(|p| !p.may_be_in(dir)).collect()
    }

    pub fn by_pid(&self, pid: u32) -> Option<&ProcessInfo> {
        self.processes.iter().find(|p| p.pid == pid)
    }

    pub fn is_listening(&self, port: u16) -> bool {
        self.listeners.iter().any(|l| l.port == port)
    }

    /// PIDs listening on `port`.
    pub fn listener_pids(&self, port: u16) -> Vec<u32> {
        let mut pids: Vec<u32> = self
            .listeners
            .iter()
            .filter(|l| l.port == port)
            .map(|l| l.pid)
            .collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }

    /// Processes running wsv's PHP watchdog for the PHP install in `php_dir`:
    /// `wsv php-watchdog ...` or the Node version's `php-watchdog.js`.
    pub fn php_watchdogs(&self, php_dir: &Path) -> Vec<&ProcessInfo> {
        let dir = format!("{}/", normalize_path(php_dir));
        self.processes
            .iter()
            .filter(|p| p.pid != std::process::id())
            .filter(|p| {
                p.cmdline.as_deref().is_some_and(|cmd| {
                    let cmd = normalize_text(cmd);
                    cmd.contains("php-watchdog") && cmd.contains(&dir)
                })
            })
            .collect()
    }
}

fn own_image_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_else(|| platform::exe_name("wsv"))
}

fn normalize_text(s: &str) -> String {
    let s = s.replace('\\', "/");
    if platform::CASE_INSENSITIVE_PATHS {
        s.to_lowercase()
    } else {
        s
    }
}

/// An absolute, slash-separated path for comparison (lower case on Windows).
pub fn normalize_path(p: &Path) -> String {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let s = normalize_text(&abs.to_string_lossy().replace('"', ""));
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    s.trim_end_matches('/').to_owned()
}

/// Whether `child` is inside directory `dir`.
pub fn is_path_inside(child: &Path, dir: &Path) -> bool {
    normalize_path(child).starts_with(&format!("{}/", normalize_path(dir)))
}

/// Poll `pred` until it is true or the timeout expires.
pub fn wait_until(timeout: Duration, interval: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if pred() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(interval);
    }
}

/// Wait until all given processes have exited.
pub fn wait_for_exit(pids: &[u32], timeout: Duration) -> bool {
    wait_until(timeout, Duration::from_millis(50), || {
        !pids.iter().any(|&p| platform::pid_alive(p))
    })
}

/// Force-kill the processes of `stem` whose executable is provably inside
/// `dir`. Other installs of the same program are left alone.
pub fn kill_in_dir(stem: &str, dir: &Path) -> Result<Vec<u32>> {
    let snap = Snapshot::capture()?;
    Ok(snap
        .managed(stem, dir)
        .into_iter()
        .filter(|p| p.path.is_some())
        .map(|p| p.pid)
        .filter(|&pid| platform::kill(pid))
        .collect())
}

/// Listening TCP sockets. Where the OS hides other users' sockets (macOS:
/// e.g. a root Nginx's port 80), each service port missing from the list
/// gets a loopback connect probe (a closed port answers at once); one that
/// answers is added with PID 0 (owner unknown).
pub fn listeners() -> std::io::Result<Vec<Listener>> {
    let mut found = platform::listening_sockets()?;
    if platform::OTHER_USERS_SOCKETS_HIDDEN {
        let mut ports: Vec<u16> = crate::service::def::DEFS
            .iter()
            .flat_map(|d| d.ports.iter().copied())
            .collect();
        ports.sort_unstable();
        ports.dedup();
        ports.retain(|p| !found.iter().any(|l| l.port == *p));
        found.extend(hidden_listeners(&ports));
    }
    Ok(found)
}

/// Loopback connect probes of `ports`, in parallel.
fn hidden_listeners(ports: &[u16]) -> Vec<Listener> {
    let addr = std::net::IpAddr::V4(crate::config::LISTEN_ADDRESS);
    std::thread::scope(|s| {
        let probes: Vec<_> = ports
            .iter()
            .map(|&port| {
                s.spawn(move || {
                    let target = std::net::SocketAddr::new(addr, port);
                    std::net::TcpStream::connect_timeout(&target, Duration::from_millis(200))
                        .is_ok()
                        .then_some(Listener { addr, port, pid: 0 })
                })
            })
            .collect();
        probes
            .into_iter()
            .filter_map(|p| p.join().ok().flatten())
            .collect()
    })
}

/// Whether anything listens on `port` right now.
pub fn port_listening(port: u16) -> bool {
    listeners().is_ok_and(|ls| ls.iter().any(|l| l.port == port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_inside() {
        let dir = Path::new("C:/tools/nginx/nginx-default");
        assert!(is_path_inside(
            Path::new("C:\\tools\\nginx\\nginx-default\\nginx.exe"),
            dir
        ));
        assert!(!is_path_inside(
            Path::new("C:/tools/nginx/nginx-default"),
            dir
        ));
        assert!(!is_path_inside(
            Path::new("C:/tools/nginx/nginx-default2/nginx.exe"),
            dir
        ));
        assert!(!is_path_inside(
            Path::new("D:/laragon/bin/nginx/nginx.exe"),
            dir
        ));
        #[cfg(windows)]
        assert!(is_path_inside(
            Path::new("c:/TOOLS/Nginx/NGINX-default/nginx.exe"),
            dir
        ));
    }

    fn proc(pid: u32, name: &str, path: Option<&str>, cmd: Option<&str>) -> ProcessInfo {
        ProcessInfo {
            pid,
            name: name.into(),
            path: path.map(PathBuf::from),
            cmdline: cmd.map(Into::into),
            started: None,
            other_user: false,
        }
    }

    #[test]
    fn managed_and_foreign() {
        let exe = platform::exe_name(NGINX_EXE);
        let snap = Snapshot {
            processes: vec![
                proc(
                    1,
                    &exe,
                    Some("C:/tools/nginx/nginx-default/nginx.exe"),
                    None,
                ),
                proc(2, &exe, Some("D:/other/nginx.exe"), None),
                proc(3, &exe, None, None),
                // Another user's: never ours, even though its path is unknown
                ProcessInfo {
                    other_user: true,
                    ..proc(4, &exe, None, None)
                },
            ],
            listeners: vec![],
        };
        let dir = Path::new("C:/tools/nginx/nginx-default");
        let managed: Vec<u32> = snap.managed(NGINX_EXE, dir).iter().map(|p| p.pid).collect();
        let foreign: Vec<u32> = snap.foreign(NGINX_EXE, dir).iter().map(|p| p.pid).collect();
        assert_eq!(managed, [1, 3]);
        assert_eq!(foreign, [2, 4]);
        assert!(snap.processes[3].describe().contains("another user"));
    }

    /// The watchdog runs on Windows only (Linux/macOS run php-fpm).
    #[cfg(windows)]
    #[test]
    fn finds_watchdogs() {
        let snap = Snapshot {
            processes: vec![
                proc(
                    10,
                    "wsv.exe",
                    None,
                    Some(
                        r#""C:\x\wsv.exe" php-watchdog --php-cgi "C:\tools\php\php-default\php-cgi.exe" --workers 4"#,
                    ),
                ),
                proc(
                    11,
                    "node.exe",
                    None,
                    Some(
                        r#""node.exe" C:\tools\wsv\src\utils\php-watchdog.js C:\tools\php\php-default\php-cgi.exe 127.0.0.1 9000 4"#,
                    ),
                ),
                proc(
                    12,
                    "node.exe",
                    None,
                    Some(r#"node.exe php-watchdog.js D:\other\php\php-cgi.exe"#),
                ),
                proc(13, "node.exe", None, Some("node.exe server.js")),
            ],
            listeners: vec![],
        };
        let pids: Vec<u32> = snap
            .php_watchdogs(Path::new("C:/tools/php/php-default"))
            .iter()
            .map(|p| p.pid)
            .collect();
        assert_eq!(pids, [10, 11]);
    }
}
