//! Windows implementation, straight on the Win32 API: no PowerShell, WMI or
//! helper scripts, so a process list or port table costs about a millisecond.

use super::{DefaultPaths, Listener, OsService, RawProcess, ServiceAction, ServiceControlError};
use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::mem::{size_of, zeroed};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessCommandLineInformation,
};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA,
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_NOT_ACTIVE, FILETIME, GetLastError, GlobalFree,
    HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, NO_ERROR, STILL_ACTIVE, SYSTEMTIME,
    SetHandleInformation, UNICODE_STRING, WAIT_TIMEOUT,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_FIND_SHA1_HASH, CERT_STORE_ADD_USE_EXISTING, CERT_STORE_PROV_SYSTEM_W,
    CERT_SYSTEM_STORE_CURRENT_USER, CRYPT_INTEGER_BLOB, HCERTSTORE, X509_ASN_ENCODING,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_ELEVATION, TOKEN_QUERY,
    TOKEN_USER, TokenElevation, TokenUser,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ControlService, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW,
    OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatus,
    SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE,
    SERVICE_CONTROL_STOP, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_START, SERVICE_STATE_ALL, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED, SERVICE_WIN32,
    StartServiceW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, GetCurrentProcess,
    GetExitCodeProcess, GetProcessTimes, INFINITE, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub fn default_paths() -> DefaultPaths {
    DefaultPaths {
        tools: "C:/tools".into(),
        config: "C:/ProgramData".into(),
        document_root: "C:/www".into(),
    }
}

/// PHP runs as a pool of php-cgi workers kept alive by wsv's watchdog
/// (Windows PHP builds have no php-fpm).
pub const PHP_FPM: bool = false;

/// How to retry something that failed because another account owns it.
pub fn elevated_retry(cmd: &str) -> String {
    format!("Run the terminal as administrator, then: {cmd}")
}

/// Windows releases have no symbolic links, and creating one needs a
/// privilege, so a link found in a stack folder is not copied.
pub fn copy_symlink(_from: &std::path::Path, _to: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

/// Libraries come with each program on Windows: nothing to alias.
pub fn alias_renamed_library(
    _dir: &std::path::Path,
    _name: &str,
    _renamed: &str,
) -> std::io::Result<Option<String>> {
    Ok(None)
}

/// Any program may listen on any port here (until another one holds it).
pub fn low_port_problem(_exe: &std::path::Path, _port: u16) -> Option<String> {
    None
}

/// Services never need root here (see `LOOPBACK_LOW_PORTS_NEED_ROOT`);
/// elevated edits go through `run_elevated` (UAC).
pub fn root_command(
    _cmd: &std::process::Command,
    _reason: &str,
) -> std::io::Result<std::process::Command> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "running a command as root is not supported on Windows",
    ))
}

/// Unix only (a root Nginx master on macOS).
pub fn kill_as_root(_pids: &[u32], _reason: &str) -> bool {
    false
}

/// Unix only (Nginx's `user` directive).
pub fn user_and_group() -> Option<(String, String)> {
    None
}

/// Ask a process to exit cleanly. Windows has no signal for that, so
/// callers fall back to their own method (`nginx -s quit`, SHUTDOWN, kill).
pub fn request_stop(_pid: u32) -> bool {
    false
}

/// `%LOCALAPPDATA%\wsv`
pub fn default_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("wsv"))
}

/// Paths on Windows compare case-insensitively.
pub const CASE_INSENSITIVE_PATHS: bool = true;

// ---------------------------------------------------------------------------
// Handles and strings

struct Handle(HANDLE);

impl Handle {
    fn open_process(access: u32, pid: u32) -> Option<Self> {
        // SAFETY: plain FFI call; a null result means failure.
        let h = unsafe { OpenProcess(access, 0, pid) };
        // Lazy `then`, not `then_some`: building a Handle from a null result
        // would drop it at once, and CloseHandle(NULL) overwrites the error
        // code callers check (ERROR_ACCESS_DENIED) with ERROR_INVALID_HANDLE.
        (!h.is_null()).then(|| Self(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: we own this handle and close it exactly once.
        unsafe { CloseHandle(self.0) };
    }
}

struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: we own this handle and close it exactly once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

pub(super) fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Read a NUL-terminated UTF-16 string from a fixed buffer.
pub(super) fn from_wide_buf(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Read a NUL-terminated UTF-16 string from a pointer.
///
/// # Safety
/// `p` must be null or point to a NUL-terminated UTF-16 string.
unsafe fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: guaranteed NUL-terminated by the caller.
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` elements were just read.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
}

fn last_error() -> u32 {
    // SAFETY: plain FFI call.
    unsafe { GetLastError() }
}

/// A byte buffer with 8-byte alignment, for Win32 structures returned in a blob.
fn aligned_buffer(bytes: usize) -> Vec<u64> {
    vec![0u64; bytes.div_ceil(8).max(1)]
}

// ---------------------------------------------------------------------------
// Processes

/// List processes whose image name (lower case) is in `names`. Command lines
/// are read only for the names in `cmdline_for`.
pub fn list_processes(names: &[&str], cmdline_for: &[&str]) -> io::Result<Vec<RawProcess>> {
    // SAFETY: plain FFI call; checked for INVALID_HANDLE_VALUE below.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snap = Handle(snap);

    // SAFETY: PROCESSENTRY32W is plain data; all-zero is valid.
    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut out = Vec::new();
    // SAFETY: valid snapshot handle and correctly sized entry.
    let mut ok = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
    while ok {
        let name = from_wide_buf(&entry.szExeFile).to_lowercase();
        let pid = entry.th32ProcessID;
        if pid != 0 && names.contains(&name.as_str()) {
            let want_cmdline = cmdline_for.contains(&name.as_str());
            if let Some(p) = describe_listed_process(pid, name, want_cmdline) {
                out.push(p);
            }
        }
        // SAFETY: as above.
        ok = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
    }
    Ok(out)
}

/// Look up any process by PID (name taken from its executable path).
pub fn describe_pid(pid: u32) -> RawProcess {
    let mut p = describe_process(pid, String::new(), false);
    p.name = p
        .path
        .as_deref()
        .and_then(|path| path.file_name())
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "process".into());
    p
}

/// Like [`describe_process`], but `None` for a process that has already
/// exited (or vanished since the snapshot was taken). A process that is
/// still exiting can stay in the snapshot for a moment while its image path
/// can no longer be read; counting it as running made `start` report
/// "already running" right after a stop.
fn describe_listed_process(pid: u32, name: String, want_cmdline: bool) -> Option<RawProcess> {
    let Some(h) = Handle::open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid) else {
        // Gone already: skip it. Access denied: it exists, keep it (path unknown).
        return (last_error() == ERROR_ACCESS_DENIED).then_some(RawProcess {
            pid,
            name,
            path: None,
            cmdline: None,
            started: None,
            other_user: false,
        });
    };
    let mut code = 0u32;
    // SAFETY: valid handle and out-pointer.
    let ok = unsafe { GetExitCodeProcess(h.0, &mut code) } != 0;
    if ok && code != STILL_ACTIVE as u32 {
        return None;
    }
    Some(fill_process(&h, pid, name, want_cmdline))
}

fn fill_process(h: &Handle, pid: u32, name: String, want_cmdline: bool) -> RawProcess {
    RawProcess {
        pid,
        name,
        path: image_path(h),
        started: creation_time(h),
        cmdline: if want_cmdline { command_line(h) } else { None },
        other_user: false,
    }
}

fn describe_process(pid: u32, name: String, want_cmdline: bool) -> RawProcess {
    match Handle::open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid) {
        Some(h) => fill_process(&h, pid, name, want_cmdline),
        None => RawProcess {
            pid,
            name,
            path: None,
            cmdline: None,
            started: None,
            other_user: false,
        },
    }
}

fn image_path(h: &Handle) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32 * 1024];
    let mut len = buf.len() as u32;
    // SAFETY: buffer and length match.
    let ok = unsafe { QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| PathBuf::from(OsString::from_wide(&buf[..len as usize])))
}

fn creation_time(h: &Handle) -> Option<SystemTime> {
    // SAFETY: FILETIME is plain data.
    let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) =
        unsafe { (zeroed(), zeroed(), zeroed(), zeroed()) };
    // SAFETY: valid handle and out-pointers.
    if unsafe { GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) } == 0 {
        return None;
    }
    filetime_to_system_time(c)
}

/// 100 ns ticks between 1601-01-01 (FILETIME) and 1970-01-01 (Unix).
const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;

/// How far local time is ahead of UTC at `t`, in seconds, with the
/// daylight-saving rule that applied on that date.
pub fn utc_offset_secs(t: SystemTime) -> Option<i64> {
    let ticks =
        u64::try_from(t.duration_since(UNIX_EPOCH).ok()?.as_nanos() / 100).ok()? + EPOCH_DIFF_100NS;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: plain data structures and valid out-pointers; a null time
    // zone means the current one.
    unsafe {
        let mut utc: SYSTEMTIME = zeroed();
        let mut local: SYSTEMTIME = zeroed();
        let mut local_ft: FILETIME = zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
            || SystemTimeToFileTime(&local, &mut local_ft) == 0
        {
            return None;
        }
        let local_ticks =
            (u64::from(local_ft.dwHighDateTime) << 32) | u64::from(local_ft.dwLowDateTime);
        // Both values are below 2^63, so the casts can't wrap. SYSTEMTIME
        // drops sub-millisecond ticks, so round to whole minutes (every time
        // zone offset is a whole number of minutes).
        const MINUTE: i64 = 600_000_000;
        let diff = local_ticks as i64 - ticks as i64;
        Some((diff + MINUTE / 2).div_euclid(MINUTE) * 60)
    }
}

fn filetime_to_system_time(ft: FILETIME) -> Option<SystemTime> {
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    let since_unix = ticks.checked_sub(EPOCH_DIFF_100NS)?;
    Some(UNIX_EPOCH + Duration::from_nanos(since_unix.saturating_mul(100)))
}

fn command_line(h: &Handle) -> Option<String> {
    let mut needed = 0u32;
    // SAFETY: a zero-length query only reports the needed size.
    unsafe {
        NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            null_mut(),
            0,
            &mut needed,
        )
    };
    if needed == 0 {
        return None;
    }
    let mut buf = aligned_buffer(needed as usize);
    // SAFETY: buffer is at least `needed` bytes and 8-byte aligned.
    let status = unsafe {
        NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    };
    if status < 0 {
        return None;
    }
    // SAFETY: on success the buffer starts with a UNICODE_STRING whose Buffer
    // points into the same allocation.
    unsafe {
        let us = &*(buf.as_ptr() as *const UNICODE_STRING);
        if us.Buffer.is_null() {
            return Some(String::new());
        }
        let chars = std::slice::from_raw_parts(us.Buffer, usize::from(us.Length) / 2);
        Some(String::from_utf16_lossy(chars))
    }
}

/// Whether a process exists. Access denied means it exists but isn't ours to touch.
pub fn pid_alive(pid: u32) -> bool {
    if let Some(h) = Handle::open_process(PROCESS_SYNCHRONIZE, pid) {
        // SAFETY: valid handle; a zero timeout only polls.
        return unsafe { WaitForSingleObject(h.0, 0) } == WAIT_TIMEOUT;
    }
    if last_error() != ERROR_ACCESS_DENIED {
        return false;
    }
    match Handle::open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid) {
        Some(h) => {
            let mut code = 0u32;
            // SAFETY: valid handle and out-pointer.
            let ok = unsafe { GetExitCodeProcess(h.0, &mut code) } != 0;
            !ok || code == STILL_ACTIVE as u32
        }
        None => true,
    }
}

/// Force-terminate a process. False if it is gone or can't be opened.
pub fn kill(pid: u32) -> bool {
    match Handle::open_process(PROCESS_TERMINATE, pid) {
        // SAFETY: valid handle with PROCESS_TERMINATE access.
        Some(h) => (unsafe { TerminateProcess(h.0, 1) }) != 0,
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Spawning

/// Start a long-running background service: no console window, its own
/// process group, outside the terminal's job object, so closing the terminal
/// doesn't take the service with it.
pub fn spawn_background(cmd: &mut Command) -> io::Result<Child> {
    // std creates children with handle inheritance on. A long-lived service
    // must not inherit our stdout/stderr: if they are a pipe (e.g.
    // `wsv stack start --json | ConvertFrom-Json`), the reader would wait for
    // EOF until the service exits. `Stdio::inherit` still works afterwards:
    // std duplicates the handle as inheritable for that one child.
    stop_inheriting_std_handles();
    // A hidden console, not DETACHED_PROCESS: with no console at all, any
    // console child the service starts (mysqld 8.4 runs its server as a
    // child of the process we start) gets a brand-new visible console window,
    // and closing that window kills the server.
    let base = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    match cmd.creation_flags(base | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        // The terminal's job may not allow breakaway; then stay in it.
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {
            cmd.creation_flags(base).spawn()
        }
        other => other,
    }
}

fn stop_inheriting_std_handles() {
    for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: plain FFI calls on our own standard handles.
        unsafe {
            let h = GetStdHandle(id);
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

/// Run a short-lived console tool without flashing a window.
pub fn hide_window(cmd: &mut Command) -> &mut Command {
    cmd.creation_flags(CREATE_NO_WINDOW)
}

/// A job object that kills its processes when the job handle closes, i.e.
/// when the owning process exits for any reason (including being killed).
pub struct KillOnCloseJob(Handle);

// SAFETY: a job handle may be used from any thread.
unsafe impl Send for KillOnCloseJob {}
// SAFETY: AssignProcessToJobObject is thread-safe.
unsafe impl Sync for KillOnCloseJob {}

impl KillOnCloseJob {
    pub fn new() -> io::Result<Self> {
        // SAFETY: anonymous job with default security.
        let h = unsafe { CreateJobObjectW(null(), null()) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(Handle(h));
        // SAFETY: plain data; zero is valid.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: pointer and size describe `info`.
        let ok = unsafe {
            SetInformationJobObject(
                job.0.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    pub fn assign(&self, child: &Child) -> io::Result<()> {
        // SAFETY: both handles are valid for the duration of the call.
        let ok = unsafe { AssignProcessToJobObject(self.0.0, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Network

/// All TCP sockets in the LISTEN state (IPv4 and IPv6), with owning PIDs.
/// Unlike a connect probe, this never waits on a timeout.
pub fn listening_sockets() -> io::Result<Vec<Listener>> {
    let mut out = Vec::new();
    for family in [AF_INET, AF_INET6] {
        let buf = tcp_table(u32::from(family))?;
        let base = buf.as_ptr().cast::<u8>();
        // SAFETY: the table starts with a u32 entry count, followed (at the
        // row type's alignment) by that many rows, all inside `buf`.
        unsafe {
            let count = *(base as *const u32) as usize;
            if family == AF_INET {
                let rows = base.add(4).cast::<MIB_TCPROW_OWNER_PID>();
                for row in std::slice::from_raw_parts(rows, count) {
                    out.push(Listener {
                        addr: IpAddr::V4(Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes())),
                        port: port_from(row.dwLocalPort),
                        pid: row.dwOwningPid,
                    });
                }
            } else {
                let rows = base.add(4).cast::<MIB_TCP6ROW_OWNER_PID>();
                for row in std::slice::from_raw_parts(rows, count) {
                    out.push(Listener {
                        addr: IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)),
                        port: port_from(row.dwLocalPort),
                        pid: row.dwOwningPid,
                    });
                }
            }
        }
    }
    Ok(out)
}

fn port_from(dw: u32) -> u16 {
    let b = dw.to_ne_bytes();
    u16::from_be_bytes([b[0], b[1]])
}

fn tcp_table(family: u32) -> io::Result<Vec<u64>> {
    let mut size = 0u32;
    let mut buf = aligned_buffer(16 * 1024);
    for _ in 0..5 {
        size = size.max((buf.len() * 8) as u32);
        // SAFETY: buffer holds `size` bytes.
        let rc = unsafe {
            GetExtendedTcpTable(
                buf.as_mut_ptr().cast(),
                &mut size,
                0,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match rc {
            NO_ERROR => return Ok(buf),
            ERROR_INSUFFICIENT_BUFFER => buf = aligned_buffer(size as usize + 1024),
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
    Err(io::Error::other("TCP table kept growing"))
}

// ---------------------------------------------------------------------------
// Windows services

fn open_scm(access: u32) -> io::Result<ScHandle> {
    // SAFETY: local machine, default database.
    let h = unsafe { OpenSCManagerW(null(), null(), access) };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(ScHandle(h))
}

fn service_state_name(state: u32) -> &'static str {
    match state {
        1 => "Stopped",
        2 => "Start Pending",
        3 => "Stop Pending",
        4 => "Running",
        5 => "Continue Pending",
        6 => "Pause Pending",
        7 => "Paused",
        _ => "Unknown",
    }
}

/// Win32 services. Binary paths are read only for services `want_path` accepts
/// (reading one costs a round-trip to the service manager).
pub fn list_services(want_path: impl Fn(&OsService) -> bool) -> io::Result<Vec<OsService>> {
    let scm = open_scm(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE)?;
    let mut out = Vec::new();
    let mut resume = 0u32;
    let mut buf = aligned_buffer(64 * 1024);
    loop {
        let (mut needed, mut returned) = (0u32, 0u32);
        // SAFETY: buffer holds buf.len()*8 bytes.
        let ok = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut needed,
                &mut returned,
                &mut resume,
                null(),
            )
        };
        let more = ok == 0 && last_error() == ERROR_MORE_DATA;
        if ok == 0 && !more {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the buffer starts with `returned` entries whose strings
        // point into the same buffer.
        let entries = unsafe {
            std::slice::from_raw_parts(
                buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                returned as usize,
            )
        };
        for e in entries {
            let st = e.ServiceStatusProcess;
            let mut svc = OsService {
                // SAFETY: NUL-terminated strings inside `buf`.
                name: unsafe { from_wide_ptr(e.lpServiceName) },
                // SAFETY: as above.
                display_name: unsafe { from_wide_ptr(e.lpDisplayName) },
                running: st.dwCurrentState == SERVICE_RUNNING,
                state: service_state_name(st.dwCurrentState),
                pid: st.dwProcessId,
                binary_path: None,
            };
            if want_path(&svc) {
                svc.binary_path = service_binary_path(&scm, &svc.name);
            }
            out.push(svc);
        }
        if !more {
            return Ok(out);
        }
        if returned == 0 {
            buf = aligned_buffer(needed as usize + 4096);
        }
    }
}

fn service_binary_path(scm: &ScHandle, name: &str) -> Option<String> {
    let wname = wide(OsStr::new(name));
    // SAFETY: valid SCM handle and NUL-terminated name.
    let h = unsafe { OpenServiceW(scm.0, wname.as_ptr(), SERVICE_QUERY_CONFIG) };
    if h.is_null() {
        return None;
    }
    let svc = ScHandle(h);
    let mut needed = 0u32;
    // SAFETY: a zero-size query only reports the size.
    unsafe { QueryServiceConfigW(svc.0, null_mut(), 0, &mut needed) };
    if needed == 0 {
        return None;
    }
    let mut buf = aligned_buffer(needed as usize);
    // SAFETY: buffer holds at least `needed` bytes.
    let ok = unsafe {
        QueryServiceConfigW(
            svc.0,
            buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return None;
    }
    // SAFETY: on success the buffer holds a QUERY_SERVICE_CONFIGW whose
    // strings point into the same buffer.
    unsafe {
        let cfg = &*(buf.as_ptr().cast::<QUERY_SERVICE_CONFIGW>());
        Some(from_wide_ptr(cfg.lpBinaryPathName))
    }
}

/// Start or stop a Windows service and wait until it is running or stopped.
pub fn control_service(
    name: &str,
    action: ServiceAction,
    timeout: Duration,
) -> Result<(), ServiceControlError> {
    let other = |e: io::Error| ServiceControlError::Other(e.to_string());
    let scm = open_scm(SC_MANAGER_CONNECT).map_err(other)?;
    let wname = wide(OsStr::new(name));
    let access = SERVICE_QUERY_STATUS
        | match action {
            ServiceAction::Start => SERVICE_START,
            ServiceAction::Stop => SERVICE_STOP,
        };
    // SAFETY: valid SCM handle and NUL-terminated name.
    let h = unsafe { OpenServiceW(scm.0, wname.as_ptr(), access) };
    if h.is_null() {
        return Err(match last_error() {
            ERROR_ACCESS_DENIED => ServiceControlError::AccessDenied,
            _ => other(io::Error::last_os_error()),
        });
    }
    let svc = ScHandle(h);
    // SAFETY: plain data.
    let mut status: SERVICE_STATUS = unsafe { zeroed() };
    let (ok, ignorable, target) = match action {
        // SAFETY: valid service handle, no arguments.
        ServiceAction::Start => (
            unsafe { StartServiceW(svc.0, 0, null()) },
            ERROR_SERVICE_ALREADY_RUNNING,
            SERVICE_RUNNING,
        ),
        // SAFETY: valid service handle and status out-pointer.
        ServiceAction::Stop => (
            unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut status) },
            ERROR_SERVICE_NOT_ACTIVE,
            SERVICE_STOPPED,
        ),
    };
    if ok == 0 {
        match last_error() {
            e if e == ignorable => {}
            ERROR_ACCESS_DENIED => return Err(ServiceControlError::AccessDenied),
            _ => return Err(other(io::Error::last_os_error())),
        }
    }
    let deadline = Instant::now() + timeout;
    loop {
        // SAFETY: valid service handle and status out-pointer.
        if unsafe { QueryServiceStatus(svc.0, &mut status) } == 0 {
            return Err(other(io::Error::last_os_error()));
        }
        if status.dwCurrentState == target {
            return Ok(());
        }
        if action == ServiceAction::Start && status.dwCurrentState == SERVICE_STOPPED {
            return Err(ServiceControlError::Other(format!(
                "the service stopped again (exit code {})",
                status.dwWin32ExitCode
            )));
        }
        if Instant::now() >= deadline {
            return Err(ServiceControlError::Timeout);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

// ---------------------------------------------------------------------------
// Credentials

/// Windows Credential Manager (generic credentials, secrets stored as
/// UTF-16, the same format wsv's Node version and `cmdkey` use).
pub fn credential_store() -> io::Result<Arc<keyring_core::CredentialStore>> {
    windows_native_keyring_store::Store::new()
        .map(|s| s as Arc<keyring_core::CredentialStore>)
        .map_err(io::Error::other)
}

/// Modifiers for a credential entry: the exact target name (so the entry
/// Node wrote, `wsv:mysql-root`, is found) and "local machine" persistence.
pub fn credential_modifiers(target: &str) -> Vec<(&'static str, String)> {
    vec![
        ("target", target.to_owned()),
        ("persistence", "Local".to_owned()),
    ]
}

// ---------------------------------------------------------------------------
// Elevation, clipboard, hosts file

/// The system hosts file.
pub fn hosts_file() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root)
        .join("System32")
        .join("drivers")
        .join("etc")
        .join("hosts")
}

/// Whether this process runs elevated (as administrator).
pub fn is_elevated() -> bool {
    let mut token: HANDLE = null_mut();
    // SAFETY: pseudo handle of our own process and a valid out-pointer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let token = Handle(token);
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut len = 0u32;
    // SAFETY: buffer and size describe `elevation`.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    };
    ok != 0 && elevation.TokenIsElevated != 0
}

#[derive(Debug)]
pub enum ElevateError {
    /// The user said no to the UAC prompt.
    Cancelled,
    Failed(io::Error),
}

/// Quote one argument for the Windows command line (CommandLineToArgvW rules).
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// A function from a system DLL, loaded on first use. shell32 and user32
/// are linked this way because importing them statically makes every wsv
/// start ~2 ms slower, for features (UAC, clipboard) that are rarely used.
///
/// # Safety
/// `F` must be the function's exact `extern "system"` signature.
pub(super) unsafe fn system_fn<F: Copy>(dll: &str, name: &std::ffi::CStr) -> Option<F> {
    debug_assert_eq!(size_of::<F>(), size_of::<usize>());
    let wdll = wide(OsStr::new(dll));
    // SAFETY: NUL-terminated name; System32 DLLs only.
    let module = unsafe { LoadLibraryExW(wdll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return None;
    }
    // SAFETY: valid module and NUL-terminated name. The DLL stays loaded
    // for the rest of the process, so the pointer stays valid.
    let f = unsafe { GetProcAddress(module, name.as_ptr().cast()) }?;
    // SAFETY: the caller guarantees `F` is this function's signature.
    Some(unsafe { std::mem::transmute_copy(&f) })
}

type ShellExecuteExWFn = unsafe extern "system" fn(*mut SHELLEXECUTEINFOW) -> i32;
type OpenClipboardFn = unsafe extern "system" fn(*mut c_void) -> i32;
type NoArgFn = unsafe extern "system" fn() -> i32;
type SetClipboardDataFn = unsafe extern "system" fn(u32, HANDLE) -> HANDLE;

/// Run `exe args...` elevated (UAC prompt), hidden, and wait for its exit code.
pub fn run_elevated(exe: &std::path::Path, args: &[&str]) -> Result<u32, ElevateError> {
    // SAFETY: the signature of ShellExecuteExW.
    let shell_execute: ShellExecuteExWFn = unsafe { system_fn("shell32.dll", c"ShellExecuteExW") }
        .ok_or_else(|| ElevateError::Failed(io::Error::other("shell32.dll is not available")))?;
    let file = wide(exe.as_os_str());
    let params: Vec<String> = args.iter().map(|a| quote_arg(a)).collect();
    let params = wide(OsStr::new(&params.join(" ")));
    let verb = wide(OsStr::new("runas"));
    // SAFETY: plain data; zero is valid for every field.
    let mut info: SHELLEXECUTEINFOW = unsafe { zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: `info` and the strings it points to outlive the call.
    if unsafe { shell_execute(&mut info) } == 0 {
        return Err(match last_error() {
            ERROR_CANCELLED => ElevateError::Cancelled,
            _ => ElevateError::Failed(io::Error::last_os_error()),
        });
    }
    if info.hProcess.is_null() {
        return Err(ElevateError::Failed(io::Error::other(
            "the elevated process did not start",
        )));
    }
    let process = Handle(info.hProcess);
    // SAFETY: valid process handle.
    unsafe { WaitForSingleObject(process.0, INFINITE) };
    let mut code = 0u32;
    // SAFETY: valid process handle and out-pointer.
    if unsafe { GetExitCodeProcess(process.0, &mut code) } == 0 {
        return Err(ElevateError::Failed(io::Error::last_os_error()));
    }
    Ok(code)
}

/// Put text on the clipboard. False if the clipboard is busy or unavailable.
pub fn copy_to_clipboard(text: &str) -> bool {
    // SAFETY: the signatures of these user32 functions.
    let fns = unsafe {
        (
            system_fn::<OpenClipboardFn>("user32.dll", c"OpenClipboard"),
            system_fn::<NoArgFn>("user32.dll", c"EmptyClipboard"),
            system_fn::<SetClipboardDataFn>("user32.dll", c"SetClipboardData"),
            system_fn::<NoArgFn>("user32.dll", c"CloseClipboard"),
        )
    };
    let (
        Some(open_clipboard),
        Some(empty_clipboard),
        Some(set_clipboard_data),
        Some(close_clipboard),
    ) = fns
    else {
        return false;
    };
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * 2;
    // SAFETY: standard clipboard sequence; the memory handed to
    // SetClipboardData belongs to the system afterwards.
    unsafe {
        if open_clipboard(null_mut()) == 0 {
            return false;
        }
        let ok = (|| {
            if empty_clipboard() == 0 {
                return false;
            }
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if mem.is_null() {
                return false;
            }
            let dst = GlobalLock(mem).cast::<u16>();
            if dst.is_null() {
                GlobalFree(mem);
                return false;
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
            GlobalUnlock(mem);
            if set_clipboard_data(u32::from(CF_UNICODETEXT), mem).is_null() {
                GlobalFree(mem);
                return false;
            }
            true
        })();
        close_clipboard();
        ok
    }
}

// ---------------------------------------------------------------------------
// Private files and the trusted root (the local CA for HTTPS sites)

/// Write `data` to a file only the current user may open (a private key):
/// created empty and locked down before the secret goes in.
pub fn write_private_file(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    std::fs::File::create(path)?;
    restrict_to_user(path)?;
    std::fs::write(path, data)
}

/// The current user's SID, e.g. `S-1-5-21-...-1001`.
fn current_user_sid() -> io::Result<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: pseudo handle of our own process and a valid out-pointer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Handle(token);
    let mut buf = aligned_buffer(512);
    let mut len = 0u32;
    // SAFETY: the buffer and its true size; TOKEN_USER fits in 512 bytes.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut len,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetTokenInformation filled an aligned TOKEN_USER (its SID
    // points into the same buffer, which outlives this use).
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text: *mut u16 = null_mut();
    // SAFETY: a valid SID and out-pointer; freed with LocalFree below.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ConvertSidToStringSidW returned a NUL-terminated string.
    let s = unsafe { from_wide_ptr(text) };
    // SAFETY: allocated by ConvertSidToStringSidW.
    unsafe { LocalFree(text.cast()) };
    Ok(s)
}

/// Give only the current user access to `path` (no inherited entries).
fn restrict_to_user(path: &std::path::Path) -> io::Result<()> {
    let sid = current_user_sid()?;
    // P: protected (ignores the folder's entries); FA: full access.
    let sddl = wide(OsStr::new(&format!("D:P(A;;FA;;;{sid})")));
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: NUL-terminated SDDL and a valid out-pointer; freed below.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = (|| {
        let (mut present, mut defaulted) = (0, 0);
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: a valid descriptor and out-pointers; the DACL lives in it.
        if unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let name = wide(path.as_os_str());
        // SAFETY: NUL-terminated path and a valid DACL.
        let rc = unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                dacl,
                null(),
            )
        };
        if rc == NO_ERROR {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(rc as i32))
        }
    })();
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(sd) };
    result
}

/// Where the local CA is trusted. No administrator rights are needed.
pub const TRUST_STORE: &str =
    "the Windows certificate store (Current User > Trusted Root Certification Authorities)";

/// How browsers that don't use the store above can trust the CA.
pub const BROWSER_TRUST_NOTE: &str = "Chrome and Edge use the Windows store. Firefox does too while security.enterprise_roots.enabled is on (its default); otherwise import the CA in Firefox: Settings > Privacy & Security > Certificates > View Certificates > Authorities > Import.";

type CertOpenStoreFn =
    unsafe extern "system" fn(*const u8, u32, usize, u32, *const c_void) -> HCERTSTORE;
type CertCloseStoreFn = unsafe extern "system" fn(HCERTSTORE, u32) -> i32;
type CertAddEncodedFn =
    unsafe extern "system" fn(HCERTSTORE, u32, *const u8, u32, u32, *mut *mut CERT_CONTEXT) -> i32;
type CertFindFn = unsafe extern "system" fn(
    HCERTSTORE,
    u32,
    u32,
    u32,
    *const c_void,
    *const CERT_CONTEXT,
) -> *mut CERT_CONTEXT;
/// CertDeleteCertificateFromStore and CertFreeCertificateContext.
type CertContextFn = unsafe extern "system" fn(*const CERT_CONTEXT) -> i32;

/// crypt32's certificate store functions, loaded on first use (see `system_fn`).
struct Crypt32 {
    open: CertOpenStoreFn,
    close: CertCloseStoreFn,
    add: CertAddEncodedFn,
    find: CertFindFn,
    delete: CertContextFn,
    free: CertContextFn,
}

fn crypt32() -> io::Result<Crypt32> {
    const DLL: &str = "crypt32.dll";
    // SAFETY: each type above is the function's exact signature.
    let api = unsafe {
        (|| {
            Some(Crypt32 {
                open: system_fn(DLL, c"CertOpenStore")?,
                close: system_fn(DLL, c"CertCloseStore")?,
                add: system_fn(DLL, c"CertAddEncodedCertificateToStore")?,
                find: system_fn(DLL, c"CertFindCertificateInStore")?,
                delete: system_fn(DLL, c"CertDeleteCertificateFromStore")?,
                free: system_fn(DLL, c"CertFreeCertificateContext")?,
            })
        })()
    };
    api.ok_or_else(|| io::Error::other("crypt32.dll is not available"))
}

/// The current user's trusted root store.
struct RootStore {
    api: Crypt32,
    handle: HCERTSTORE,
}

impl RootStore {
    fn open() -> io::Result<Self> {
        let api = crypt32()?;
        let name = wide(OsStr::new("Root"));
        // SAFETY: NUL-terminated store name; closed in Drop.
        let handle = unsafe {
            (api.open)(
                CERT_STORE_PROV_SYSTEM_W,
                0,
                0,
                CERT_SYSTEM_STORE_CURRENT_USER,
                name.as_ptr().cast(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { api, handle })
    }

    /// The store's copy of `der` (free it with `api.free`), or null.
    fn find(&self, der: &[u8]) -> *mut CERT_CONTEXT {
        use sha1::Digest;
        let hash = sha1::Sha1::digest(der);
        let blob = CRYPT_INTEGER_BLOB {
            cbData: hash.len() as u32,
            pbData: hash.as_ptr().cast_mut(),
        };
        // SAFETY: an open store; the blob points at the hash for the call.
        unsafe {
            (self.api.find)(
                self.handle,
                X509_ASN_ENCODING,
                0,
                CERT_FIND_SHA1_HASH,
                (&raw const blob).cast(),
                null(),
            )
        }
    }
}

impl Drop for RootStore {
    fn drop(&mut self) {
        // SAFETY: we own this store handle and close it exactly once.
        unsafe { (self.api.close)(self.handle, 0) };
    }
}

/// The user said no to Windows' warning (as a Win32 code or an HRESULT).
fn store_cancelled(code: u32) -> bool {
    code == ERROR_CANCELLED || code == 0x8007_0000 | ERROR_CANCELLED
}

/// Whether the store has the certificate `der`.
pub fn root_cert_trusted(der: &[u8], _pem: &std::path::Path) -> Option<bool> {
    let store = RootStore::open().ok()?;
    let found = store.find(der);
    if found.is_null() {
        return Some(false);
    }
    // SAFETY: a context returned by CertFindCertificateInStore.
    unsafe { (store.api.free)(found) };
    Some(true)
}

/// Add `der` to the store. Windows may ask the user first (its own
/// warning); a "No" there is `Cancelled`.
pub fn trust_root_cert(der: &[u8], _pem: &std::path::Path) -> Result<(), super::TrustError> {
    let store = RootStore::open().map_err(|e| super::TrustError::Failed(e.to_string()))?;
    // SAFETY: an open store and the certificate's bytes.
    let ok = unsafe {
        (store.api.add)(
            store.handle,
            X509_ASN_ENCODING,
            der.as_ptr(),
            der.len() as u32,
            CERT_STORE_ADD_USE_EXISTING,
            null_mut(),
        )
    };
    if ok != 0 {
        return Ok(());
    }
    let code = last_error();
    Err(if store_cancelled(code) {
        super::TrustError::Cancelled
    } else {
        super::TrustError::Failed(io::Error::from_raw_os_error(code as i32).to_string())
    })
}

/// Remove `der` from the store (Windows may ask the user first).
pub fn untrust_root_cert(der: &[u8], _pem: &std::path::Path) -> Result<(), super::TrustError> {
    let store = RootStore::open().map_err(|e| super::TrustError::Failed(e.to_string()))?;
    let found = store.find(der);
    if found.is_null() {
        return Ok(());
    }
    // SAFETY: a context from this store; the call frees it either way.
    if unsafe { (store.api.delete)(found) } != 0 {
        return Ok(());
    }
    let code = last_error();
    Err(if store_cancelled(code) {
        super::TrustError::Cancelled
    } else {
        super::TrustError::Failed(io::Error::from_raw_os_error(code as i32).to_string())
    })
}

// ---------------------------------------------------------------------------
// Local IPC: the supervisor's named pipe

/// One connection on the supervisor's channel. Synchronous I/O on a pipe is
/// serialized per handle, so each side only reads or only writes at a time
/// (the protocol is request, then answer).
pub type IpcStream = std::fs::File;

/// The pipe's name for a key (a hash of wsv's data folder, so a sandbox
/// supervisor never meets the real one).
pub fn ipc_endpoint(_data_dir: &std::path::Path, key: &str) -> String {
    format!(r"\\.\pipe\wsv-wsvd-{key}")
}

/// The server side of the supervisor's pipe. Only the current user may open
/// it (protected DACL), never from another computer, and only one server
/// can own the name (the first instance's flag: a second supervisor, or a
/// program squatting on the name, fails to bind).
pub struct IpcListener {
    name: Vec<u16>,
    sddl: Vec<u16>,
    /// The instance waiting for the next client.
    pending: std::sync::Mutex<Option<Handle>>,
}

// SAFETY: pipe handles may be used from any thread; `pending` is behind a lock.
unsafe impl Send for IpcListener {}
// SAFETY: as above.
unsafe impl Sync for IpcListener {}

impl IpcListener {
    pub fn bind(endpoint: &str) -> io::Result<Self> {
        let sid = current_user_sid()?;
        let listener = Self {
            name: wide(OsStr::new(endpoint)),
            // P: protected; GA: generic all, for this user only.
            sddl: wide(OsStr::new(&format!("D:P(A;;GA;;;{sid})"))),
            pending: std::sync::Mutex::new(None),
        };
        let first = listener.instance(true).map_err(|e| {
            if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
                io::Error::new(io::ErrorKind::AddrInUse, "the supervisor's pipe is taken")
            } else {
                e
            }
        })?;
        *listener.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(first);
        Ok(listener)
    }

    fn instance(&self, first: bool) -> io::Result<Handle> {
        use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
        };
        use windows_sys::Win32::System::Pipes::{
            CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
            PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        };
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: NUL-terminated SDDL and a valid out-pointer; freed below.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                self.sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let flags = if first {
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            PIPE_ACCESS_DUPLEX
        };
        // SAFETY: NUL-terminated name and valid security attributes.
        let h = unsafe {
            CreateNamedPipeW(
                self.name.as_ptr(),
                flags,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                &sa,
            )
        };
        let err = io::Error::last_os_error();
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(sd) };
        if h == INVALID_HANDLE_VALUE {
            return Err(err);
        }
        Ok(Handle(h))
    }

    /// Wait for the next client. A new instance is made at once, so other
    /// clients find one while this connection is served.
    pub fn accept(&self) -> io::Result<IpcStream> {
        use std::os::windows::io::{FromRawHandle, RawHandle};
        use windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED;
        use windows_sys::Win32::System::Pipes::ConnectNamedPipe;
        let taken = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let h = match taken {
            Some(h) => h,
            None => self.instance(false)?,
        };
        // SAFETY: a valid pipe handle; no overlapped I/O (blocks until a client).
        let ok = unsafe { ConnectNamedPipe(h.0, null_mut()) } != 0;
        if !ok && last_error() != ERROR_PIPE_CONNECTED {
            return Err(io::Error::last_os_error());
        }
        if let Ok(next) = self.instance(false) {
            *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(next);
        }
        let raw = h.0;
        std::mem::forget(h);
        // SAFETY: we own the handle (forgotten above, so it closes once).
        Ok(unsafe { std::fs::File::from_raw_handle(raw as RawHandle) })
    }
}

/// Connect to the supervisor's pipe. `NotFound` when no supervisor runs.
/// The client allows the server to identify it, never to impersonate it.
pub fn ipc_connect(endpoint: &str) -> io::Result<IpcStream> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
    use windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;
    use windows_sys::Win32::System::Pipes::WaitNamedPipeW;
    let name = wide(OsStr::new(endpoint));
    for _ in 0..3 {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(endpoint)
        {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                // Every instance is taken for a moment: wait for one.
                // SAFETY: NUL-terminated name.
                unsafe { WaitNamedPipeW(name.as_ptr(), 500) };
            }
            other => return other,
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "the supervisor's pipe stayed busy",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process we can't open (a SYSTEM service seen from a normal
    /// terminal) is still listed, without a path. wininit.exe always runs.
    #[test]
    fn lists_processes_it_cannot_open() {
        let procs = list_processes(&["wininit.exe"], &[]).unwrap();
        assert!(!procs.is_empty(), "wininit.exe not listed");
        if !is_elevated() {
            assert!(procs.iter().all(|p| p.path.is_none()));
            // ...and counts as alive (access denied is not "gone").
            assert!(procs.iter().all(|p| pid_alive(p.pid)));
        }
    }

    #[test]
    fn utc_offset_is_whole_minutes() {
        let t = UNIX_EPOCH + Duration::from_nanos(1_795_000_000_123_456_789);
        let off = utc_offset_secs(t).unwrap();
        assert_eq!(off % 60, 0);
        assert!(off.abs() <= 14 * 3600);
    }

    /// A failed open keeps its error code for the caller.
    #[test]
    fn failed_open_keeps_error_code() {
        assert!(Handle::open_process(PROCESS_QUERY_LIMITED_INFORMATION, u32::MAX - 3).is_none());
        assert_eq!(last_error(), 87); // ERROR_INVALID_PARAMETER: no such process
    }

    #[test]
    fn sees_own_process() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().to_lowercase();
        let procs = list_processes(&[&name], &[&name]).unwrap();
        let me = procs.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert_eq!(me.path.as_deref(), Some(exe.as_path()));
        assert!(
            me.cmdline
                .as_deref()
                .unwrap()
                .to_lowercase()
                .contains(&name)
        );
        assert!(me.started.unwrap() <= SystemTime::now());
        assert!(pid_alive(std::process::id()));
    }

    #[test]
    fn sees_a_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let all = listening_sockets().unwrap();
        assert!(
            all.iter()
                .any(|s| s.port == port && s.pid == std::process::id())
        );
    }

    #[test]
    fn lists_services() {
        let svcs = list_services(|s| s.name.eq_ignore_ascii_case("EventLog")).unwrap();
        let ev = svcs
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case("EventLog"))
            .unwrap();
        assert!(ev.running);
        assert!(
            ev.binary_path
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains("svchost")
        );
    }

    #[test]
    fn loads_system_functions_lazily() {
        // SAFETY: the signature of CloseClipboard.
        let f = unsafe { system_fn::<NoArgFn>("user32.dll", c"CloseClipboard") };
        assert!(f.is_some());
        // SAFETY: never called.
        assert!(unsafe { system_fn::<NoArgFn>("user32.dll", c"NoSuchFunction") }.is_none());
        // SAFETY: the signature of ShellExecuteExW; never called.
        assert!(
            unsafe { system_fn::<ShellExecuteExWFn>("shell32.dll", c"ShellExecuteExW") }.is_some()
        );
    }

    #[test]
    fn quotes_arguments() {
        assert_eq!(quote_arg("add"), "add");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("C:\\a b\\hosts"), "\"C:\\a b\\hosts\"");
        assert_eq!(quote_arg("C:\\a b\\"), "\"C:\\a b\\\\\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote_arg("C:\\no\\space"), "C:\\no\\space");
    }
}
