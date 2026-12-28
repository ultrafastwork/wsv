//! The only OS-specific code in wsv. Everything else calls these functions.
//!
//! Windows, Linux and macOS are implemented (Linux and macOS share their
//! POSIX parts through `unix`). Any other system gets the `other` module,
//! which compiles but reports "unsupported".

use std::net::IpAddr;
use std::path::PathBuf;
use std::time::SystemTime;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
#[cfg(windows)]
mod windows_install;
#[cfg(windows)]
pub use windows_install::*;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod other;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub use other::*;

/// macOS lets any user listen on a port below 1024 only on the wildcard
/// address; on `127.0.0.1:80` it takes root. wsv then runs Nginx through
/// sudo (the workers run as the user).
pub const LOOPBACK_LOW_PORTS_NEED_ROOT: bool = cfg!(target_os = "macos");

/// macOS shows a socket only to its owner (and root), so a root Nginx's
/// port 80 is missing from `listening_sockets`. Callers then probe the
/// ports they care about with a loopback connect.
pub const OTHER_USERS_SOCKETS_HIDDEN: bool = cfg!(target_os = "macos");

/// macOS also asks mDNS about `.local` names; with only an IPv4 hosts
/// entry, the IPv6 lookup waits ~5 s. Sites there get a `::1` entry too
/// (and Nginx listens on `[::1]:80`).
pub const HOSTS_IPV6_LOOPBACK: bool = cfg!(target_os = "macos");

/// What separates the folders of a path list (`PATH`, PHP's `open_basedir`).
pub const PATH_LIST_SEPARATOR: char = if cfg!(windows) { ';' } else { ':' };

/// A running process, as far as we may see it.
#[derive(Debug, Clone)]
pub struct RawProcess {
    pub pid: u32,
    /// Image name (lower case on Windows), e.g. "nginx.exe" or "nginx".
    pub name: String,
    /// `None` if it can't be read (e.g. a protected process, or another
    /// user's on Linux).
    pub path: Option<PathBuf>,
    /// Only read for the image names the caller asked for.
    pub cmdline: Option<String>,
    pub started: Option<SystemTime>,
    /// Runs as another user, so wsv (running as this one) never started it
    /// (Linux: e.g. a distribution's nginx as root). Always false on Windows,
    /// where a process whose path can't be read may still be wsv's.
    pub other_user: bool,
}

/// A TCP socket in the LISTEN state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listener {
    pub addr: IpAddr,
    pub port: u16,
    /// 0 when the owner can't be seen (another user's process on Linux).
    pub pid: u32,
}

/// An OS service (Windows service, later launchd/systemd unit).
#[derive(Debug, Clone)]
pub struct OsService {
    pub name: String,
    pub display_name: String,
    pub running: bool,
    pub state: &'static str,
    /// Process ID when running, else 0.
    pub pid: u32,
    /// Command line of the service binary, when requested.
    pub binary_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceAction {
    Start,
    Stop,
}

#[derive(Debug)]
pub enum ServiceControlError {
    AccessDenied,
    Timeout,
    Other(String),
}

/// Default locations. A service's folders are these joined with the folder
/// names in its definition (`service::def`).
pub struct DefaultPaths {
    /// Holds one folder per stack, e.g. `C:/tools` → `C:/tools/php`.
    pub tools: String,
    /// Holds shared config, e.g. `C:/ProgramData` → `C:/ProgramData/nginx`.
    pub config: String,
    pub document_root: String,
}

/// Why the local CA could not be added to (or removed from) the trust store.
#[derive(Debug)]
pub enum TrustError {
    /// The user said no (Windows' warning, the password dialog).
    Cancelled,
    /// Not possible here; the message says how to do it by hand.
    Unsupported(String),
    Failed(String),
}

/// File name of an executable: "nginx" → "nginx.exe" on Windows.
pub fn exe_name(stem: &str) -> String {
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}
