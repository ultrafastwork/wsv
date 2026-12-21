//! Linux: processes and sockets from `/proc`, credentials in the Secret
//! Service. The POSIX parts (signals, spawning, elevation) are in `unix`.

use super::{Listener, OsService, RawProcess, ServiceAction, ServiceControlError};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `/proc/<pid>/comm` holds at most this many bytes of the name.
const COMM_LEN: usize = 15;

/// The fields of `/proc/<pid>/stat` wsv uses.
struct Stat {
    comm: String,
    state: char,
    /// Clock ticks after boot.
    start_ticks: u64,
}

/// Parse `/proc/<pid>/stat`: `pid (comm) state ppid ... starttime ...`.
/// The name may itself contain spaces and parentheses, so it ends at the
/// last `)`.
fn parse_stat(s: &str) -> Option<Stat> {
    let open = s.find('(')?;
    let close = s.rfind(')')?;
    let comm = s.get(open + 1..close)?.to_owned();
    let mut rest = s.get(close + 1..)?.split_ascii_whitespace();
    let state = rest.next()?.chars().next()?;
    // starttime is field 22; state is field 3, so 19 more after it
    let start_ticks = rest.nth(18)?.parse().ok()?;
    Some(Stat {
        comm,
        state,
        start_ticks,
    })
}

fn read_stat(pid: u32) -> Option<Stat> {
    parse_stat(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// Exited but not yet reaped (zombie) or dead: not running.
fn is_gone(state: char) -> bool {
    matches!(state, 'Z' | 'X' | 'x')
}

/// Boot time and clock ticks per second, to turn start ticks into a time.
fn boot_clock() -> Option<(SystemTime, u64)> {
    static CLOCK: OnceLock<Option<(SystemTime, u64)>> = OnceLock::new();
    *CLOCK.get_or_init(|| {
        let stat = fs::read_to_string("/proc/stat").ok()?;
        let btime: u64 = stat
            .lines()
            .find_map(|l| l.strip_prefix("btime "))?
            .trim()
            .parse()
            .ok()?;
        // SAFETY: sysconf has no memory effects.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let hz = u64::try_from(hz).ok().filter(|&h| h > 0)?;
        Some((UNIX_EPOCH + Duration::from_secs(btime), hz))
    })
}

fn start_time(ticks: u64) -> Option<SystemTime> {
    let (boot, hz) = boot_clock()?;
    Some(boot + Duration::from_millis(ticks.saturating_mul(1000) / hz))
}

/// The executable of a process; `None` for another user's process.
fn exe_path(pid: u32) -> Option<PathBuf> {
    let p = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    // A binary replaced on disk reads as "/path (deleted)"
    let s = p.to_string_lossy();
    Some(match s.strip_suffix(" (deleted)") {
        Some(base) => PathBuf::from(base),
        None => p,
    })
}

/// Whether the process runs as another user than wsv (as root, wsv may
/// look at and stop anything, so nothing counts as another user's).
fn is_other_user(pid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no failure mode.
    let me = unsafe { libc::geteuid() };
    me != 0 && fs::metadata(format!("/proc/{pid}")).is_ok_and(|m| m.uid() != me)
}

fn cmdline(pid: u32) -> Option<String> {
    let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args: Vec<String> = raw
        .split(|&b| b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| {
            let a = String::from_utf8_lossy(a);
            if a.contains([' ', '\t']) {
                format!("\"{a}\"")
            } else {
                a.into_owned()
            }
        })
        .collect();
    (!args.is_empty()).then(|| args.join(" "))
}

/// Whether a process named `comm` (cut to 15 bytes by the kernel) may be
/// the program `name`.
fn comm_matches(comm: &str, name: &str) -> bool {
    comm == name || (comm.len() == COMM_LEN && name.len() > COMM_LEN && name.starts_with(comm))
}

fn pids() -> io::Result<impl Iterator<Item = u32>> {
    Ok(fs::read_dir("/proc")?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok()))
}

/// Running processes whose program is one of `names` (file names, e.g.
/// "nginx"). Command lines are read only for those in `cmdline_for`.
pub fn list_processes(names: &[&str], cmdline_for: &[&str]) -> io::Result<Vec<RawProcess>> {
    let mut out = Vec::new();
    for pid in pids()? {
        // Gone since the directory was listed: skip it
        let Some(stat) = read_stat(pid) else { continue };
        if is_gone(stat.state) {
            continue;
        }
        let Some(&wanted) = names.iter().find(|n| comm_matches(&stat.comm, n)) else {
            continue;
        };
        let path = exe_path(pid);
        // When the path is readable, the file name decides (comm can be
        // changed by the program itself).
        let name = match path.as_deref().and_then(Path::file_name) {
            Some(f) => f.to_string_lossy().into_owned(),
            None => wanted.to_owned(),
        };
        if !names.contains(&name.as_str()) {
            continue;
        }
        let cmdline = cmdline_for
            .contains(&name.as_str())
            .then(|| cmdline(pid))
            .flatten();
        out.push(RawProcess {
            pid,
            name,
            other_user: path.is_none() && is_other_user(pid),
            path,
            cmdline,
            started: start_time(stat.start_ticks),
        });
    }
    Ok(out)
}

/// Look up any process by PID.
pub fn describe_pid(pid: u32) -> RawProcess {
    let stat = read_stat(pid);
    let path = exe_path(pid);
    let name = path
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| stat.as_ref().map(|s| s.comm.clone()))
        .unwrap_or_else(|| "process".into());
    RawProcess {
        pid,
        name,
        other_user: path.is_none() && is_other_user(pid),
        path,
        cmdline: None,
        started: stat.and_then(|s| start_time(s.start_ticks)),
    }
}

/// Whether a process exists (a zombie counts as exited).
pub fn pid_alive(pid: u32) -> bool {
    read_stat(pid).is_some_and(|s| !is_gone(s.state))
}

/// Parse a `/proc/net/tcp{,6}` address: `0100007F:1F90` (IPv4) or 32 hex
/// digits (IPv6), each 32-bit word in the host's byte order.
fn parse_addr(s: &str) -> Option<(IpAddr, u16)> {
    let (ip, port) = s.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let word = |i: usize| -> Option<[u8; 4]> {
        let w = u32::from_str_radix(ip.get(i * 8..i * 8 + 8)?, 16).ok()?;
        Some(w.to_ne_bytes())
    };
    let addr = match ip.len() {
        8 => IpAddr::V4(Ipv4Addr::from(word(0)?)),
        32 => {
            let mut b = [0u8; 16];
            for i in 0..4 {
                b[i * 4..i * 4 + 4].copy_from_slice(&word(i)?);
            }
            IpAddr::V6(Ipv6Addr::from(b))
        }
        _ => return None,
    };
    Some((addr, port))
}

/// The listening sockets in one `/proc/net/tcp` table: (address, port, inode).
fn parse_tcp_table(table: &str) -> Vec<(IpAddr, u16, u64)> {
    const LISTEN: &str = "0A";
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_ascii_whitespace().collect();
            if f.get(3) != Some(&LISTEN) {
                return None;
            }
            let (addr, port) = parse_addr(f.get(1)?)?;
            let inode = f.get(9)?.parse().ok()?;
            Some((addr, port, inode))
        })
        .collect()
}

/// Which process owns each socket inode, as far as we may look (another
/// user's file descriptors can't be read).
fn socket_owners(inodes: &HashSet<u64>) -> HashMap<u64, u32> {
    let mut owners = HashMap::new();
    let Ok(all) = pids() else { return owners };
    for pid in all {
        let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else {
                continue;
            };
            let t = target.to_string_lossy();
            let Some(inode) = t
                .strip_prefix("socket:[")
                .and_then(|r| r.strip_suffix(']'))
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            if inodes.contains(&inode) {
                owners.entry(inode).or_insert(pid);
            }
        }
        if owners.len() == inodes.len() {
            break;
        }
    }
    owners
}

/// TCP sockets in the LISTEN state (IPv4 and IPv6). A socket whose owner
/// can't be seen gets PID 0.
pub fn listening_sockets() -> io::Result<Vec<Listener>> {
    let mut found = parse_tcp_table(&fs::read_to_string("/proc/net/tcp")?);
    // No IPv6 in this kernel is fine
    if let Ok(t6) = fs::read_to_string("/proc/net/tcp6") {
        found.extend(parse_tcp_table(&t6));
    }
    let inodes: HashSet<u64> = found
        .iter()
        .map(|&(_, _, i)| i)
        .filter(|&i| i != 0)
        .collect();
    let owners = if inodes.is_empty() {
        HashMap::new()
    } else {
        socket_owners(&inodes)
    };
    Ok(found
        .into_iter()
        .map(|(addr, port, inode)| Listener {
            addr,
            port,
            pid: owners.get(&inode).copied().unwrap_or(0),
        })
        .collect())
}

/// Folders the dynamic loader searches by default.
fn lib_dirs() -> [PathBuf; 6] {
    let multiarch = format!("{}-linux-gnu", std::env::consts::ARCH);
    [
        PathBuf::from("/lib"),
        PathBuf::from("/lib64"),
        PathBuf::from("/usr/lib"),
        PathBuf::from("/usr/lib64"),
        Path::new("/usr/lib").join(&multiarch),
        Path::new("/lib").join(&multiarch),
    ]
}

/// When the system lacks the library `name` but has it as `renamed` (Debian
/// and Ubuntu renamed `libaio.so.1` to `libaio.so.1t64` in their 64-bit
/// time_t transition, same ABI on 64-bit systems), link `dir/name` to it;
/// `dir` is in the program's RUNPATH. Returns what was done, if anything.
pub fn alias_renamed_library(dir: &Path, name: &str, renamed: &str) -> io::Result<Option<String>> {
    let dirs = lib_dirs();
    let find = |file: &str| dirs.iter().map(|d| d.join(file)).find(|p| p.exists());
    let link = dir.join(name);
    if find(name).is_some() || fs::symlink_metadata(&link).is_ok() || !dir.is_dir() {
        return Ok(None);
    }
    let Some(target) = find(renamed) else {
        return Ok(None);
    };
    std::os::unix::fs::symlink(&target, &link)?;
    Ok(Some(format!(
        "Linked {} to {} (this system ships {renamed} instead of {name}).",
        link.display(),
        target.display()
    )))
}

/// Whether the file carries capabilities (`setcap`), e.g. the right to
/// bind low ports.
fn has_file_capabilities(exe: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(exe.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: valid C strings; a null buffer of size 0 only asks for the size.
    let n = unsafe {
        libc::getxattr(
            path.as_ptr(),
            c"security.capability".as_ptr(),
            std::ptr::null_mut(),
            0,
        )
    };
    n > 0
}

/// Why `exe` can't listen on `port` as this user, with the fix: Linux
/// reserves ports below `net.ipv4.ip_unprivileged_port_start` (1024) for
/// root and programs given `cap_net_bind_service`.
pub fn low_port_problem(exe: &Path, port: u16) -> Option<String> {
    if super::unix::is_elevated() {
        return None;
    }
    let start: u16 = fs::read_to_string("/proc/sys/net/ipv4/ip_unprivileged_port_start")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(1024);
    if port >= start || has_file_capabilities(exe) {
        return None;
    }
    Some(format!(
        "Linux lets only root use ports below {start}. Allow this program once (again after each install or switch of it):\n  sudo setcap cap_net_bind_service=+ep {}\nor let every program use port {port} and up:\n  sudo sysctl -w net.ipv4.ip_unprivileged_port_start={port}",
        exe.display()
    ))
}

/// Without a terminal: `pkexec` (a desktop password dialog). It runs the
/// program in `/`, so callers pass absolute paths.
pub(super) fn dialog_root_command(
    cmd: &std::process::Command,
    _reason: &str,
) -> io::Result<std::process::Command> {
    if super::unix::find_on_path("pkexec").is_none() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "neither sudo (in a terminal) nor pkexec is available",
        ));
    }
    let mut c = std::process::Command::new("pkexec");
    c.arg(cmd.get_program()).args(cmd.get_args());
    if let Some(dir) = cmd.get_current_dir() {
        c.current_dir(dir);
    }
    Ok(c)
}

/// pkexec reports a dismissed dialog through its exit code instead.
pub(super) fn dialog_cancelled(_stderr: &str) -> bool {
    false
}

/// Put text on the clipboard through `wl-copy` (Wayland) or `xclip`/`xsel` (X11).
pub fn copy_to_clipboard(text: &str) -> bool {
    let tools: [(&str, &[&str]); 3] = [
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    tools.iter().any(|(tool, args)| {
        super::unix::find_on_path(tool).is_some() && super::unix::pipe_to(tool, args, text)
    })
}

// ---------------------------------------------------------------------------
// The trusted root (the local CA for HTTPS sites)

pub const TRUST_STORE: &str = "the system trust store";

pub const BROWSER_TRUST_NOTE: &str = "Firefox and Chrome on Linux keep their own store (NSS): import the CA there, e.g. `certutil -d sql:$HOME/.pki/nssdb -A -t C,, -n wsv -i <CA file>` (package libnss3-tools or nss-tools), or in Firefox: Settings > Privacy & Security > Certificates > View Certificates > Authorities > Import.";

/// The CA's file name in the distribution's folder of extra roots (Debian's
/// tool only reads `.crt` files).
const CA_ANCHOR_FILE: &str = "wsv-local-ca.crt";

/// Where each distribution family takes extra roots, and the commands that
/// rebuild its bundle after one is added and after one is removed.
const ANCHORS: [(&str, &[&str], &[&str]); 4] = [
    // Debian, Ubuntu: a plain run only adds; removing needs a full rebuild
    // (otherwise the links and the bundle keep the old root).
    (
        "/usr/local/share/ca-certificates",
        &["update-ca-certificates"],
        &["update-ca-certificates", "--fresh"],
    ),
    // Fedora, RHEL
    (
        "/etc/pki/ca-trust/source/anchors",
        &["update-ca-trust", "extract"],
        &["update-ca-trust", "extract"],
    ),
    // Arch
    (
        "/etc/ca-certificates/trust-source/anchors",
        &["trust", "extract-compat"],
        &["trust", "extract-compat"],
    ),
    // openSUSE
    (
        "/etc/pki/trust/anchors",
        &["update-ca-certificates"],
        &["update-ca-certificates"],
    ),
];

/// A program on PATH or in the usual system folders (sbin is often missing
/// from a user's PATH).
fn system_program(name: &str) -> Option<PathBuf> {
    super::unix::find_on_path(name).or_else(|| {
        ["/usr/sbin", "/usr/bin", "/sbin", "/bin"]
            .iter()
            .map(|d| Path::new(d).join(name))
            .find(|p| p.is_file())
    })
}

/// This system's anchor file and the command that rebuilds its bundle
/// after adding (or, with `removing`, after removing) a root.
fn anchor(removing: bool) -> Option<(PathBuf, Vec<std::ffi::OsString>)> {
    ANCHORS.iter().find_map(|(dir, add, remove)| {
        let update = if removing { remove } else { add };
        let program = system_program(update[0])?;
        Path::new(dir).is_dir().then(|| {
            let mut cmd = vec![program.into_os_string()];
            cmd.extend(update[1..].iter().map(Into::into));
            (Path::new(dir).join(CA_ANCHOR_FILE), cmd)
        })
    })
}

/// Run `cmd` as root (sudo in a terminal, else pkexec) for a trust store
/// change.
fn run_trust_command(cmd: &std::process::Command, reason: &str) -> Result<(), super::TrustError> {
    use super::TrustError;
    let mut c =
        super::unix::root_command(cmd, reason).map_err(|e| TrustError::Failed(e.to_string()))?;
    let program = Path::new(c.get_program())
        .file_name()
        .unwrap_or_default()
        .to_owned();
    let out = c
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| TrustError::Failed(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    match out.status.code() {
        // pkexec: 126 = dialog dismissed, 127 = not authorized
        Some(126 | 127) if program == "pkexec" => Err(TrustError::Cancelled),
        _ => Err(TrustError::Failed(if stderr.is_empty() {
            out.status.to_string()
        } else {
            stderr
        })),
    }
}

fn no_anchor(pem: &Path) -> super::TrustError {
    super::TrustError::Unsupported(format!(
        "no known system trust store was found. Add {} to it by hand.",
        pem.display()
    ))
}

/// Whether the anchor folder holds this CA file.
pub fn root_cert_trusted(_der: &[u8], pem: &Path) -> Option<bool> {
    let (dest, _) = anchor(false)?;
    match (fs::read(&dest), fs::read(pem)) {
        (Ok(a), Ok(b)) => Some(a == b),
        (Err(e), _) if e.kind() == io::ErrorKind::NotFound => Some(false),
        _ => None,
    }
}

/// Copy the CA into the anchor folder and rebuild the bundle, as root (one
/// password prompt).
pub fn trust_root_cert(_der: &[u8], pem: &Path) -> Result<(), super::TrustError> {
    let (dest, update) = anchor(false).ok_or_else(|| no_anchor(pem))?;
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args([
        "-c",
        r#"install -m 644 -- "$1" "$2" && shift 2 && exec "$@""#,
        "sh",
    ])
    .arg(pem)
    .arg(&dest)
    .args(update);
    run_trust_command(
        &cmd,
        "wsv adds its local certificate authority to the system trust store",
    )
}

/// Remove the CA from the anchor folder and rebuild the bundle, as root.
pub fn untrust_root_cert(_der: &[u8], pem: &Path) -> Result<(), super::TrustError> {
    let (dest, update) = anchor(true).ok_or_else(|| no_anchor(pem))?;
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", r#"rm -f -- "$1" && shift && exec "$@""#, "sh"])
        .arg(&dest)
        .args(update);
    run_trust_command(
        &cmd,
        "wsv removes its local certificate authority from the system trust store",
    )
}

/// systemd units are not inspected (yet): a distribution's MySQL shows up
/// as a foreign process instead.
pub fn list_services(_want_path: impl Fn(&OsService) -> bool) -> io::Result<Vec<OsService>> {
    Ok(Vec::new())
}

pub fn control_service(
    name: &str,
    _action: ServiceAction,
    _timeout: Duration,
) -> Result<(), ServiceControlError> {
    Err(ServiceControlError::Other(format!(
        "wsv does not control system services on Linux; use: sudo systemctl stop {name}"
    )))
}

/// The Secret Service (GNOME Keyring, KWallet) over D-Bus.
pub fn credential_store() -> io::Result<std::sync::Arc<keyring_core::CredentialStore>> {
    zbus_secret_service_keyring_store::Store::new()
        .map(|s| s as std::sync::Arc<keyring_core::CredentialStore>)
        .map_err(|e| io::Error::other(e.to_string()))
}

/// The item goes into the user's default (login) collection, labelled
/// with the target name. (A `target` modifier would make the Secret
/// Service create a collection of that name.)
pub fn credential_modifiers(target: &str) -> Vec<(&'static str, String)> {
    vec![("label", target.to_owned())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_line() {
        let s = parse_stat(
            "1234 (php-fpm: pool (www)) S 1 1234 1234 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 98765 1000 200 18446744073709551615",
        )
        .unwrap();
        assert_eq!(s.comm, "php-fpm: pool (www)");
        assert_eq!(s.state, 'S');
        assert_eq!(s.start_ticks, 98765);
        assert!(is_gone(
            parse_stat("7 (x) Z 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 5")
                .unwrap()
                .state
        ));
        assert!(parse_stat("garbage").is_none());
    }

    #[test]
    fn comm_names() {
        assert!(comm_matches("nginx", "nginx"));
        assert!(!comm_matches("nginx", "nginx2"));
        assert!(comm_matches("wsv-php-watchdo", "wsv-php-watchdog"));
        assert!(!comm_matches("wsv-php", "wsv-php-watchdog"));
    }

    #[test]
    fn tcp_tables() {
        let v4 = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:0050 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4242 1 0 100 0 0 10 0
   1: 0100007F:0050 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 4343 1 0 100 0 0 10 0
   2: 00000000:0CEA 00000000:0000 0A 00000000:00000000 00:00000000 00000000   999        0 5555 1 0 100 0 0 10 0";
        let got = parse_tcp_table(v4);
        assert_eq!(got.len(), 2);
        if cfg!(target_endian = "little") {
            assert_eq!(got[0], (IpAddr::V4(Ipv4Addr::LOCALHOST), 80, 4242));
            assert_eq!(got[1], (IpAddr::V4(Ipv4Addr::UNSPECIFIED), 3306, 5555));
        }
        let v6 = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000001000000:18EB 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 777 1 0 100 0 0 10 0";
        let got = parse_tcp_table(v6);
        if cfg!(target_endian = "little") {
            assert_eq!(got, [(IpAddr::V6(Ipv6Addr::LOCALHOST), 6379, 777)]);
        }
    }

    #[test]
    fn sees_itself() {
        let me = std::process::id();
        assert!(pid_alive(me));
        let p = describe_pid(me);
        assert!(p.path.is_some() && p.started.is_some());
        let name = p.name.clone();
        let found = list_processes(&[&name], &[&name]).unwrap();
        let mine = found.iter().find(|p| p.pid == me).unwrap();
        assert!(mine.cmdline.is_some());
    }

    #[test]
    fn sees_a_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let all = listening_sockets().unwrap();
        let mine = all.iter().find(|s| s.port == port).unwrap();
        assert_eq!(mine.pid, std::process::id());
        assert_eq!(mine.addr, IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
}
