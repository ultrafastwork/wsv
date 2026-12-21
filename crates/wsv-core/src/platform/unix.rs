//! POSIX parts shared by Linux and macOS: signals, detached spawning,
//! elevation through sudo (or the system's password dialog), local time,
//! paths.

use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CASE_INSENSITIVE_PATHS: bool = false;

/// PHP runs as php-fpm, which keeps its own workers alive (the Linux and
/// macOS PHP builds have no php-cgi, and need no watchdog).
pub const PHP_FPM: bool = true;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// An XDG base folder: `$var` if set to an absolute path, else `~/<fallback>`.
fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Per user, no root needed: stacks in `~/.local/share/wsv/<stack>`,
/// shared config in `~/.config/wsv/<stack>`, sites in `~/www`.
pub fn default_paths() -> super::DefaultPaths {
    super::DefaultPaths {
        tools: text(&xdg("XDG_DATA_HOME", ".local/share").join("wsv")),
        config: text(&xdg("XDG_CONFIG_HOME", ".config").join("wsv")),
        document_root: text(&home().join("www")),
    }
}

/// `~/.local/share/wsv` (logs, `.env`).
pub fn default_data_dir() -> Option<PathBuf> {
    Some(xdg("XDG_DATA_HOME", ".local/share").join("wsv"))
}

pub fn elevated_retry(cmd: &str) -> String {
    format!("It may run as another user (e.g. root). Stop it as that user, then: {cmd}")
}

fn signal(pid: u32, sig: libc::c_int) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // Never signal a process group (0, negative) or init
    if pid <= 1 {
        return false;
    }
    // SAFETY: plain system call with a checked, positive PID.
    unsafe { libc::kill(pid, sig) == 0 }
}

/// Force-terminate a process (SIGKILL). False if it is gone or not ours.
pub fn kill(pid: u32) -> bool {
    signal(pid, libc::SIGKILL)
}

/// Ask a process to exit cleanly (SIGTERM).
pub fn request_stop(pid: u32) -> bool {
    signal(pid, libc::SIGTERM)
}

/// Start a long-running background service in its own session (no
/// controlling terminal, so closing the terminal doesn't send it SIGHUP).
/// Rust opens every file descriptor close-on-exec, so the service inherits
/// only the stdio the caller set (wsv's callers pass null).
pub fn spawn_background(cmd: &mut Command) -> io::Result<Child> {
    // SAFETY: setsid is async-signal-safe and touches no memory.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.spawn()
}

/// Recreate the symbolic link `from` at `to` (same target text).
pub fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
}

/// Nothing to hide: console programs open no window here.
pub fn hide_window(cmd: &mut Command) -> &mut Command {
    cmd
}

/// The PHP watchdog's job object is Windows-only (Unix runs php-fpm).
pub struct KillOnCloseJob;

impl KillOnCloseJob {
    pub fn new() -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "job objects exist only on Windows",
        ))
    }

    pub fn assign(&self, _child: &Child) -> io::Result<()> {
        Ok(())
    }
}

/// Seconds east of UTC at time `t` in the local time zone.
pub fn utc_offset_secs(t: SystemTime) -> Option<i64> {
    // time_t, inferred: naming it is deprecated on musl (its width changes there)
    let secs = t
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs()
        .try_into()
        .ok()?;
    // SAFETY: zeroed tm is a valid out-buffer; localtime_r is thread-safe.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: valid pointers to a time_t and a tm.
    let ok = unsafe { !libc::localtime_r(&secs, &mut tm).is_null() };
    // c_long: i64 on 64-bit targets, i32 on 32-bit ones
    #[allow(clippy::unnecessary_cast)]
    let offset = tm.tm_gmtoff as i64;
    ok.then_some(offset)
}

/// Write `data` to a file only the current user may read (a private key).
pub fn write_private_file(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    // A file that already existed keeps its mode unless it is set again.
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(data)
}

/// The system hosts file.
pub fn hosts_file() -> PathBuf {
    PathBuf::from("/etc/hosts")
}

/// Whether this process runs as root.
pub fn is_elevated() -> bool {
    // SAFETY: geteuid has no failure mode.
    unsafe { libc::geteuid() == 0 }
}

#[derive(Debug)]
pub enum ElevateError {
    Cancelled,
    Failed(io::Error),
}

/// Whether `program` is on `PATH`.
pub fn find_on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|p| p.is_file())
}

/// `cmd` (program, arguments, working folder) wrapped to run as root:
/// through `sudo` when wsv runs in a terminal (it asks for the password
/// there, then remembers it for a few minutes), else through the system's
/// password dialog (`pkexec` on Linux, `osascript` on macOS). `reason` is
/// shown in the prompt. Output and exit status are the wrapped program's.
pub fn root_command(cmd: &Command, reason: &str) -> io::Result<Command> {
    if is_elevated() {
        let mut c = Command::new(cmd.get_program());
        c.args(cmd.get_args());
        if let Some(dir) = cmd.get_current_dir() {
            c.current_dir(dir);
        }
        return Ok(c);
    }
    if io::stdin().is_terminal() && find_on_path("sudo").is_some() {
        let mut c = Command::new("sudo");
        // sudo expands %-escapes in its prompt
        c.arg("-p")
            .arg(format!(
                "[wsv] {}. Password for %u: ",
                reason.replace('%', "%%")
            ))
            .arg("--")
            .arg(cmd.get_program())
            .args(cmd.get_args());
        if let Some(dir) = cmd.get_current_dir() {
            c.current_dir(dir);
        }
        return Ok(c);
    }
    // No terminal, but sudo needs no password (NOPASSWD, e.g. CI runners)
    if sudo_without_password() {
        let mut c = Command::new("sudo");
        c.arg("-n")
            .arg("--")
            .arg(cmd.get_program())
            .args(cmd.get_args());
        if let Some(dir) = cmd.get_current_dir() {
            c.current_dir(dir);
        }
        return Ok(c);
    }
    super::dialog_root_command(cmd, reason)
}

/// Whether `sudo -n true` succeeds: sudo would run without asking.
fn sudo_without_password() -> bool {
    find_on_path("sudo").is_some()
        && Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// SIGKILL processes that run as root, through `root_command`. True if
/// `kill` succeeded.
pub fn kill_as_root(pids: &[u32], reason: &str) -> bool {
    let mut kill = Command::new("/bin/kill");
    kill.arg("-KILL")
        .args(pids.iter().filter(|&&p| p > 1).map(u32::to_string));
    root_command(&kill, reason).is_ok_and(|mut cmd| {
        cmd.stdin(Stdio::null())
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// Run `exe args...` as root and wait for its exit code (see `root_command`).
pub fn run_elevated(exe: &Path, args: &[&str]) -> Result<u32, ElevateError> {
    let mut base = Command::new(exe);
    base.args(args.iter().map(OsStr::new));
    let mut cmd = root_command(
        &base,
        "wsv needs administrator rights to edit the hosts file",
    )
    .map_err(ElevateError::Failed)?;
    let program = cmd.get_program().to_owned();
    let program = Path::new(&program)
        .file_name()
        .unwrap_or_default()
        .to_owned();
    if program == "osascript" {
        // The dialog's answer comes back as an AppleScript error
        let out = cmd.output().map_err(ElevateError::Failed)?;
        if out.status.success() {
            return Ok(0);
        }
        return if super::dialog_cancelled(&String::from_utf8_lossy(&out.stderr)) {
            Err(ElevateError::Cancelled)
        } else {
            Ok(u32::try_from(out.status.code().unwrap_or(1)).unwrap_or(1))
        };
    }
    let status = cmd.status().map_err(ElevateError::Failed)?;
    match status.code() {
        // pkexec: 126 = dialog dismissed, 127 = not authorized
        Some(126 | 127) if program == "pkexec" => Err(ElevateError::Cancelled),
        Some(code) => Ok(u32::try_from(code).unwrap_or(1)),
        None => Err(ElevateError::Cancelled),
    }
}

/// The user wsv acts for, and their primary group, e.g. ("ana", "staff").
/// Under sudo that is the user who ran sudo (`SUDO_UID`), not root.
pub fn user_and_group() -> Option<(String, String)> {
    use std::ffi::CStr;
    let sudo_uid = is_elevated()
        .then(|| std::env::var("SUDO_UID").ok()?.parse::<libc::uid_t>().ok())
        .flatten();
    // SAFETY: getuid has no failure mode.
    let uid = sudo_uid.unwrap_or_else(|| unsafe { libc::getuid() });
    let mut buf = vec![0 as libc::c_char; 16 * 1024];

    // SAFETY: zeroed passwd is a valid out-buffer; `buf` outlives `pw`'s
    // string pointers, which are read before it is reused.
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found = std::ptr::null_mut();
    // SAFETY: valid pointers and the buffer's true length.
    let rc = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut found) };
    if rc != 0 || found.is_null() || pw.pw_name.is_null() {
        return None;
    }
    // SAFETY: getpwuid_r succeeded, so pw_name is a C string inside `buf`.
    let user = unsafe { CStr::from_ptr(pw.pw_name) }
        .to_string_lossy()
        .into_owned();
    let gid = pw.pw_gid;

    // SAFETY: as above, for the group.
    let mut gr: libc::group = unsafe { std::mem::zeroed() };
    let mut found = std::ptr::null_mut();
    // SAFETY: valid pointers and the buffer's true length.
    let rc = unsafe { libc::getgrgid_r(gid, &mut gr, buf.as_mut_ptr(), buf.len(), &mut found) };
    if rc != 0 || found.is_null() || gr.gr_name.is_null() {
        return None;
    }
    // SAFETY: getgrgid_r succeeded, so gr_name is a C string inside `buf`.
    let group = unsafe { CStr::from_ptr(gr.gr_name) }
        .to_string_lossy()
        .into_owned();
    Some((user, group))
}

// ---------------------------------------------------------------------------
// Local IPC: the supervisor's Unix socket

/// One connection on the supervisor's channel.
pub type IpcStream = std::os::unix::net::UnixStream;

/// The socket's path: in wsv's data folder (per user; a sandbox has its own).
pub fn ipc_endpoint(data_dir: &Path, _key: &str) -> String {
    text(&data_dir.join("wsvd.sock"))
}

/// The server side: a socket only the current user may open (mode 0600).
pub struct IpcListener(std::os::unix::net::UnixListener);

impl IpcListener {
    pub fn bind(endpoint: &str) -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::{UnixListener, UnixStream};
        let path = Path::new(endpoint);
        if path.exists() {
            // A supervisor answers there: it's taken. Otherwise a stale file.
            if UnixStream::connect(path).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "the supervisor's socket is taken",
                ));
            }
            std::fs::remove_file(path)?;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let listener = UnixListener::bind(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Self(listener))
    }

    pub fn accept(&self) -> io::Result<IpcStream> {
        self.0.accept().map(|(stream, _)| stream)
    }
}

/// Connect to the supervisor's socket. `NotFound`/`ConnectionRefused` when
/// no supervisor runs.
pub fn ipc_connect(endpoint: &str) -> io::Result<IpcStream> {
    std::os::unix::net::UnixStream::connect(endpoint)
}

/// Feed `text` to `program args...` on stdin; true if it exited cleanly.
pub(super) fn pipe_to(program: &str, args: &[&str], text: &str) -> bool {
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut s| s.write_all(text.as_bytes()).is_ok());
    wrote && child.wait().is_ok_and(|s| s.success())
}
