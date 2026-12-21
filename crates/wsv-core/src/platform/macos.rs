//! macOS: processes and sockets through libproc (`proc_pidinfo`), command
//! lines through `sysctl(KERN_PROCARGS2)`, credentials in the login
//! keychain. The POSIX parts (signals, spawning, sudo) are in `unix`.
//!
//! What macOS lets a normal user see: every process's name, state, owner
//! and executable path, but only their own processes' sockets, start times
//! and command lines.

use super::{Listener, OsService, RawProcess, ServiceAction, ServiceControlError};
use std::ffi::{OsString, c_int};
use std::io;
use std::mem::{offset_of, size_of};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `p_comm` holds at most this many bytes of the program's file name.
const COMM_LEN: usize = libc::MAXCOMLEN;

/// The size libproc writes for a flavor, as its `int` size argument.
fn c_size<T>() -> c_int {
    c_int::try_from(size_of::<T>()).unwrap_or(c_int::MAX)
}

/// Every process ID (without the kernel's 0).
fn all_pids() -> io::Result<Vec<c_int>> {
    // SAFETY: a null buffer only asks for the (estimated) count.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(n) = usize::try_from(n) else {
        return Err(io::Error::last_os_error());
    };
    // Room for processes started in between
    let mut pids = vec![0 as c_int; n + 64];
    let bytes = c_int::try_from(pids.len() * size_of::<c_int>()).unwrap_or(c_int::MAX);
    // SAFETY: the buffer holds `bytes` bytes; the call returns a count of PIDs.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let Ok(got) = usize::try_from(got) else {
        return Err(io::Error::last_os_error());
    };
    pids.truncate(got.min(pids.len()));
    pids.retain(|&p| p > 0);
    Ok(pids)
}

/// Name, state and owner of any process (not limited to this user's).
fn short_info(pid: c_int) -> Option<libc::proc_bsdshortinfo> {
    // SAFETY: zeroed plain-data struct as an out-buffer.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = c_size::<libc::proc_bsdshortinfo>();
    // SAFETY: the buffer is exactly `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    (n == size).then_some(info)
}

/// When the process started; only readable for this user's processes.
fn start_time(pid: c_int) -> Option<SystemTime> {
    // SAFETY: zeroed plain-data struct as an out-buffer.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = c_size::<libc::proc_bsdinfo>();
    // SAFETY: the buffer is exactly `size` bytes.
    let n =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (n == size).then(|| {
        UNIX_EPOCH
            + Duration::from_secs(info.pbi_start_tvsec)
            + Duration::from_micros(info.pbi_start_tvusec)
    })
}

/// A fixed-size C name, up to its first NUL.
fn c_name(raw: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = raw
        .iter()
        .map(|&c| c.to_ne_bytes()[0])
        .take_while(|&b| b != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn is_zombie(info: &libc::proc_bsdshortinfo) -> bool {
    info.pbsi_status == libc::SZOMB
}

fn exe_path(pid: c_int) -> Option<PathBuf> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    // SAFETY: the buffer holds `len` bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), len) };
    let n = usize::try_from(n).ok().filter(|&n| n > 0)?;
    buf.truncate(n.min(buf.len()));
    Some(PathBuf::from(OsString::from_vec(buf)))
}

fn euid() -> libc::uid_t {
    // SAFETY: geteuid has no failure mode.
    unsafe { libc::geteuid() }
}

/// Runs as another user than wsv (as root, wsv may look at and stop
/// anything). Only consulted when the path can't be read.
fn is_other_user(info: &libc::proc_bsdshortinfo) -> bool {
    let me = euid();
    me != 0 && info.pbsi_uid != me
}

/// `kern.argmax`: the largest argument area of a process.
fn arg_max() -> usize {
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    let mut value: c_int = 0;
    let mut len = size_of::<c_int>();
    // SAFETY: valid MIB and out-buffer of `len` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&raw mut value).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 {
        usize::try_from(value).unwrap_or(0).max(4096)
    } else {
        // The documented default
        256 * 1024
    }
}

/// The command line of one of this user's processes.
fn cmdline(pid: c_int) -> Option<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut buf = vec![0u8; arg_max()];
    let mut len = buf.len();
    // SAFETY: valid MIB and out-buffer of `len` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    buf.truncate(len.min(buf.len()));
    parse_procargs(&buf)
}

/// `KERN_PROCARGS2`: `argc` (int), the executable path, NUL padding, then
/// `argc` NUL-terminated arguments (then the environment, ignored).
fn parse_procargs(buf: &[u8]) -> Option<String> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    let argc = usize::try_from(argc).ok()?;
    let rest = buf.get(4..)?;
    let rest = &rest[rest.iter().position(|&b| b == 0)?..];
    let rest = &rest[rest.iter().position(|&b| b != 0)?..];
    let args: Vec<String> = rest
        .split(|&b| b == 0)
        .take(argc)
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

/// Whether a process named `comm` may be the program `name`. The kernel
/// keeps at most 16 bytes of the name and the short info can end one
/// earlier (15 seen on macOS 15), so a name that long may be cut: the
/// executable path decides afterwards.
fn comm_matches(comm: &str, name: &str) -> bool {
    comm == name
        || (comm.len() >= COMM_LEN - 1 && name.len() > comm.len() && name.starts_with(comm))
}

/// Running processes whose program is one of `names` (file names, e.g.
/// "nginx"). Command lines are read only for those in `cmdline_for`.
pub fn list_processes(names: &[&str], cmdline_for: &[&str]) -> io::Result<Vec<RawProcess>> {
    let mut out = Vec::new();
    for pid in all_pids()? {
        // Gone since the list was taken: skip it
        let Some(info) = short_info(pid) else {
            continue;
        };
        if is_zombie(&info) {
            continue;
        }
        let comm = c_name(&info.pbsi_comm);
        let Some(&wanted) = names.iter().find(|n| comm_matches(&comm, n)) else {
            continue;
        };
        let path = exe_path(pid);
        // When the path is readable, the file name decides.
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
            pid: pid.unsigned_abs(),
            name,
            other_user: path.is_none() && is_other_user(&info),
            path,
            cmdline,
            started: start_time(pid),
        });
    }
    Ok(out)
}

/// Look up any process by PID.
pub fn describe_pid(pid: u32) -> RawProcess {
    let id = c_int::try_from(pid).unwrap_or(0);
    let info = (id > 0).then(|| short_info(id)).flatten();
    let path = (id > 0).then(|| exe_path(id)).flatten();
    let name = path
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| info.as_ref().map(|i| c_name(&i.pbsi_comm)))
        .unwrap_or_else(|| "process".into());
    RawProcess {
        pid,
        name,
        other_user: path.is_none() && info.as_ref().is_some_and(is_other_user),
        path,
        cmdline: None,
        started: (id > 0).then(|| start_time(id)).flatten(),
    }
}

/// Whether a process exists (a zombie counts as exited).
pub fn pid_alive(pid: u32) -> bool {
    c_int::try_from(pid)
        .ok()
        .filter(|&p| p > 0)
        .and_then(short_info)
        .is_some_and(|i| !is_zombie(&i))
}

// ---------------------------------------------------------------------------
// Sockets: `struct socket_fdinfo` from XNU's <sys/proc_info.h>. The libc
// crate doesn't define it; the layout is checked below against the sizes
// and offsets the C compiler gives (sizeof(struct socket_fdinfo) == 792).

const PROC_PIDFDSOCKETINFO: c_int = 3;
const SOCKINFO_TCP: c_int = 2;
const TSI_S_LISTEN: c_int = 1;
const INI_IPV4: u8 = 0x1;
const INI_IPV6: u8 = 0x2;

#[repr(C)]
struct ProcFileInfo {
    fi_openflags: u32,
    fi_status: u32,
    fi_offset: i64,
    fi_type: i32,
    fi_guardflags: u32,
}

#[repr(C)]
struct SockbufInfo {
    sbi_cc: u32,
    sbi_hiwat: u32,
    sbi_mbcnt: u32,
    sbi_mbmax: u32,
    sbi_lowat: u32,
    sbi_flags: i16,
    sbi_timeo: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct In4In6Addr {
    i46a_pad32: [u32; 3],
    /// `struct in_addr`, in network byte order.
    i46a_addr4: [u8; 4],
}

/// `struct in6_addr` is a union of byte/u16/u32 arrays: 4-byte aligned.
#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct In6Addr([u8; 16]);

#[repr(C)]
#[derive(Clone, Copy)]
union InAddr {
    ina_46: In4In6Addr,
    ina_6: In6Addr,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct InSockInfoV6 {
    in6_hlim: u8,
    in6_cksum: i32,
    in6_ifindex: u16,
    in6_hops: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct InSockInfo {
    insi_fport: i32,
    /// The port in network byte order, widened to an int.
    insi_lport: i32,
    insi_gencnt: u64,
    insi_flags: u32,
    insi_flow: u32,
    insi_vflag: u8,
    insi_ip_ttl: u8,
    rfu_1: u32,
    insi_faddr: InAddr,
    insi_laddr: InAddr,
    insi_v4: u8,
    insi_v6: InSockInfoV6,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TcpSockInfo {
    tcpsi_ini: InSockInfo,
    tcpsi_state: i32,
    tcpsi_timer: [i32; 4],
    tcpsi_mss: i32,
    tcpsi_flags: u32,
    rfu_1: u32,
    tcpsi_tp: u64,
}

/// The protocol union; its largest member (`un_sockinfo`) is 528 bytes.
#[repr(C)]
union SocketProto {
    pri_tcp: TcpSockInfo,
    size: [u64; 66],
}

#[repr(C)]
struct SocketInfo {
    soi_stat: libc::vinfo_stat,
    soi_so: u64,
    soi_pcb: u64,
    soi_type: i32,
    soi_protocol: i32,
    soi_family: i32,
    soi_options: i16,
    soi_linger: i16,
    soi_state: i16,
    soi_qlen: i16,
    soi_incqlen: i16,
    soi_qlimit: i16,
    soi_timeo: i16,
    soi_error: u16,
    soi_oobmark: u32,
    soi_rcv: SockbufInfo,
    soi_snd: SockbufInfo,
    soi_kind: i32,
    rfu_1: u32,
    soi_proto: SocketProto,
}

#[repr(C)]
struct SocketFdInfo {
    pfi: ProcFileInfo,
    psi: SocketInfo,
}

const _: () = {
    assert!(size_of::<libc::vinfo_stat>() == 136);
    assert!(size_of::<ProcFileInfo>() == 24);
    assert!(size_of::<SockbufInfo>() == 24);
    assert!(size_of::<InAddr>() == 16);
    assert!(offset_of!(InSockInfo, insi_vflag) == 24);
    assert!(offset_of!(InSockInfo, insi_laddr) == 48);
    assert!(size_of::<InSockInfo>() == 80);
    assert!(offset_of!(TcpSockInfo, tcpsi_state) == 80);
    assert!(size_of::<TcpSockInfo>() == 120);
    assert!(size_of::<SocketProto>() == 528);
    assert!(offset_of!(SocketInfo, soi_kind) == 232);
    assert!(offset_of!(SocketInfo, soi_proto) == 240);
    assert!(size_of::<SocketFdInfo>() == 792);
};

/// The open file descriptors of one of this user's processes.
fn list_fds(pid: c_int) -> Option<Vec<libc::proc_fdinfo>> {
    // SAFETY: a null buffer only asks for the size in bytes.
    let need =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    let need = usize::try_from(need).ok().filter(|&n| n > 0)?;
    let cap = need / size_of::<libc::proc_fdinfo>() + 16;
    let fd = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut fds = vec![fd; cap];
    let bytes = c_int::try_from(cap * size_of::<libc::proc_fdinfo>()).ok()?;
    // SAFETY: the buffer holds `bytes` bytes; the call returns bytes written.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            bytes,
        )
    };
    let got = usize::try_from(got).ok().filter(|&n| n > 0)?;
    fds.truncate((got / size_of::<libc::proc_fdinfo>()).min(cap));
    Some(fds)
}

/// The address and port of a listening TCP socket, if `fd` is one.
fn tcp_listener(pid: c_int, fd: c_int) -> Option<(IpAddr, u16)> {
    // SAFETY: zeroed plain-data struct (unions included) as an out-buffer.
    let mut info: SocketFdInfo = unsafe { std::mem::zeroed() };
    let size = c_size::<SocketFdInfo>();
    // SAFETY: the buffer is exactly `size` bytes.
    let n = unsafe {
        libc::proc_pidfdinfo(pid, fd, PROC_PIDFDSOCKETINFO, (&raw mut info).cast(), size)
    };
    if n != size || info.psi.soi_kind != SOCKINFO_TCP {
        return None;
    }
    // SAFETY: soi_kind says the union holds tcp_sockinfo.
    let tcp = unsafe { info.psi.soi_proto.pri_tcp };
    if tcp.tcpsi_state != TSI_S_LISTEN {
        return None;
    }
    let ini = tcp.tcpsi_ini;
    // The low 16 bits hold the port in network byte order.
    let port = u16::from_be(u16::try_from(ini.insi_lport & 0xffff).ok()?);
    let addr = if ini.insi_vflag & INI_IPV4 != 0 {
        // SAFETY: an IPv4 socket keeps its address in the 4-in-6 form.
        IpAddr::V4(Ipv4Addr::from(unsafe { ini.insi_laddr.ina_46.i46a_addr4 }))
    } else if ini.insi_vflag & INI_IPV6 != 0 {
        // SAFETY: an IPv6 socket keeps its address as in6_addr.
        IpAddr::V6(Ipv6Addr::from(unsafe { ini.insi_laddr.ina_6.0 }))
    } else {
        return None;
    };
    Some((addr, port))
}

/// TCP sockets in the LISTEN state (IPv4 and IPv6) of the processes wsv
/// may look into: this user's (all, as root). Another user's sockets, e.g.
/// a root Nginx's, are missing (see `OTHER_USERS_SOCKETS_HIDDEN`).
pub fn listening_sockets() -> io::Result<Vec<Listener>> {
    let me = euid();
    let mut out = Vec::new();
    for pid in all_pids()? {
        // Another user's file descriptors can't be read: don't ask
        if me != 0 && short_info(pid).is_none_or(|i| i.pbsi_uid != me) {
            continue;
        }
        let Some(fds) = list_fds(pid) else { continue };
        for fd in fds {
            if fd.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
                continue;
            }
            if let Some((addr, port)) = tcp_listener(pid, fd.proc_fd) {
                out.push(Listener {
                    addr,
                    port,
                    pid: pid.unsigned_abs(),
                });
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------

/// Libraries come with the program or from Homebrew: nothing to alias.
pub fn alias_renamed_library(
    _dir: &Path,
    _name: &str,
    _renamed: &str,
) -> io::Result<Option<String>> {
    Ok(None)
}

/// Nginx gets root through sudo for port 80 (`LOOPBACK_LOW_PORTS_NEED_ROOT`);
/// nothing to set on the program itself.
pub fn low_port_problem(_exe: &Path, _port: u16) -> Option<String> {
    None
}

/// launchd jobs (e.g. `brew services`) are not inspected: a Homebrew MySQL
/// shows up as a foreign process instead.
pub fn list_services(_want_path: impl Fn(&OsService) -> bool) -> io::Result<Vec<OsService>> {
    Ok(Vec::new())
}

pub fn control_service(
    name: &str,
    _action: ServiceAction,
    _timeout: Duration,
) -> Result<(), ServiceControlError> {
    Err(ServiceControlError::Other(format!(
        "wsv does not control launchd services on macOS; use: brew services stop {name}"
    )))
}

/// The login keychain (generic password items).
pub fn credential_store() -> io::Result<std::sync::Arc<keyring_core::CredentialStore>> {
    apple_native_keyring_store::keychain::Store::new()
        .map(|s| s as std::sync::Arc<keyring_core::CredentialStore>)
        .map_err(|e| io::Error::other(e.to_string()))
}

/// Keychain items are named by service and user only (the store takes no
/// label), so a different target name doesn't change the item.
pub fn credential_modifiers(_target: &str) -> Vec<(&'static str, String)> {
    Vec::new()
}

/// `'text'` for /bin/sh.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `"text"` for AppleScript.
fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The shell command `osascript` runs as root for `cmd`.
fn shell_line(cmd: &Command) -> String {
    let mut sh = String::new();
    if let Some(dir) = cmd.get_current_dir() {
        sh.push_str(&format!("cd {} && ", sh_quote(&dir.to_string_lossy())));
    }
    sh.push_str(&sh_quote(&cmd.get_program().to_string_lossy()));
    for arg in cmd.get_args() {
        sh.push(' ');
        sh.push_str(&sh_quote(&arg.to_string_lossy()));
    }
    // `do shell script` returns stdout; errors carry stderr. Keep both.
    sh.push_str(" 2>&1");
    sh
}

/// Without a terminal: the macOS administrator password dialog
/// (`do shell script ... with administrator privileges`). Each argument is
/// quoted for the shell, the whole line for AppleScript.
pub(super) fn dialog_root_command(cmd: &Command, reason: &str) -> io::Result<Command> {
    let script = format!(
        "do shell script {} with prompt {} with administrator privileges",
        applescript_string(&shell_line(cmd)),
        applescript_string(reason)
    );
    let mut c = Command::new("/usr/bin/osascript");
    c.arg("-e").arg(script);
    Ok(c)
}

/// AppleScript error -128: the user pressed Cancel in the password dialog.
pub(super) fn dialog_cancelled(stderr: &str) -> bool {
    stderr.contains("(-128)")
}

// ---------------------------------------------------------------------------
// The trusted root (the local CA for HTTPS sites)

pub const TRUST_STORE: &str = "the login keychain";

pub const BROWSER_TRUST_NOTE: &str = "Safari and Chrome use the keychain. Firefox does too while security.enterprise_roots.enabled is on (its default); otherwise import the CA in Firefox: Settings > Privacy & Security > Certificates > View Certificates > Authorities > Import.";

const SECURITY: &str = "/usr/bin/security";

fn login_keychain() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Keychains/login.keychain-db"))
}

/// Run `security` as this user. It asks for the password itself (a
/// dialog) before it changes trust settings.
fn security(args: &[&std::ffi::OsStr]) -> Result<(), super::TrustError> {
    use super::TrustError;
    let out = Command::new(SECURITY)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| TrustError::Failed(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    Err(
        if stderr.contains("canceled") || stderr.contains("cancelled") {
            TrustError::Cancelled
        } else {
            TrustError::Failed(if stderr.is_empty() {
                out.status.to_string()
            } else {
                stderr
            })
        },
    )
}

/// Whether macOS trusts the CA for this user (`security verify-cert`
/// evaluates the trust settings; `-L`: no network).
pub fn root_cert_trusted(_der: &[u8], pem: &Path) -> Option<bool> {
    let out = Command::new(SECURITY)
        .args(["verify-cert", "-q", "-L", "-c"])
        .arg(pem)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    Some(out.status.success())
}

/// Add the CA to the login keychain as a trusted root.
pub fn trust_root_cert(_der: &[u8], pem: &Path) -> Result<(), super::TrustError> {
    let keychain =
        login_keychain().ok_or_else(|| super::TrustError::Failed("HOME is not set".into()))?;
    security(&[
        "add-trusted-cert".as_ref(),
        "-r".as_ref(),
        "trustRoot".as_ref(),
        "-k".as_ref(),
        keychain.as_os_str(),
        pem.as_os_str(),
    ])
}

/// Remove its trust setting, then the certificate from the login keychain.
pub fn untrust_root_cert(der: &[u8], pem: &Path) -> Result<(), super::TrustError> {
    use sha1::Digest;
    security(&["remove-trusted-cert".as_ref(), pem.as_os_str()])?;
    let sha1: String = sha1::Sha1::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    let keychain =
        login_keychain().ok_or_else(|| super::TrustError::Failed("HOME is not set".into()))?;
    // Already gone from the keychain is fine: the trust setting was the point.
    let _ = security(&[
        "delete-certificate".as_ref(),
        "-Z".as_ref(),
        sha1.as_ref(),
        keychain.as_os_str(),
    ]);
    Ok(())
}

/// Put text on the clipboard through `pbcopy`.
pub fn copy_to_clipboard(text: &str) -> bool {
    super::unix::pipe_to("/usr/bin/pbcopy", &[], text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procargs() {
        let mut buf = 3i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/usr/local/bin/wsv\0\0\0\0wsv\0php-watchdog\0a b\0HOME=/Users/x\0");
        assert_eq!(
            parse_procargs(&buf).as_deref(),
            Some("wsv php-watchdog \"a b\"")
        );
        assert!(parse_procargs(b"\x01").is_none());
    }

    #[test]
    fn comm_names() {
        assert!(comm_matches("nginx", "nginx"));
        assert!(comm_matches("wsv-php-watchdog", "wsv-php-watchdog"));
        assert!(comm_matches("abcdefghijklmnop", "abcdefghijklmnopq"));
        assert!(comm_matches("wsv-php-watchdo", "wsv-php-watchdog"));
        assert!(comm_matches(
            "wsv_core-60d2483",
            "wsv_core-60d24836d03063af"
        ));
        assert!(!comm_matches("wsv-php", "wsv-php-watchdog"));
    }

    #[test]
    fn osascript_quoting() {
        let mut cmd = Command::new("/opt/x y/nginx");
        cmd.args(["-p", "it's/", "-g", "user a \"b\";"])
            .current_dir("/tmp/d");
        let line = shell_line(&cmd);
        assert_eq!(
            line,
            r#"cd '/tmp/d' && '/opt/x y/nginx' '-p' 'it'\''s/' '-g' 'user a "b";' 2>&1"#
        );
        assert_eq!(
            applescript_string(&line),
            r#""cd '/tmp/d' && '/opt/x y/nginx' '-p' 'it'\\''s/' '-g' 'user a \"b\";' 2>&1""#
        );
        assert!(dialog_cancelled("execution error: User canceled. (-128)"));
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
        // launchd: root's, but its path is readable
        assert!(describe_pid(1).path.is_some());
    }

    #[test]
    fn sees_a_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let all = listening_sockets().unwrap();
        let mine = all.iter().find(|s| s.port == port).unwrap();
        assert_eq!(mine.pid, std::process::id());
        assert_eq!(mine.addr, IpAddr::V4(Ipv4Addr::LOCALHOST));
        let l6 = std::net::TcpListener::bind("[::1]:0").unwrap();
        let port6 = l6.local_addr().unwrap().port();
        let all = listening_sockets().unwrap();
        assert!(
            all.iter()
                .any(|s| s.port == port6 && s.addr == IpAddr::V6(Ipv6Addr::LOCALHOST))
        );
    }
}
