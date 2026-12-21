//! Systems other than Windows, Linux and macOS (e.g. the BSDs): not
//! supported. Everything compiles and reports "unsupported" so the rest of
//! the core stays platform-neutral.

use super::{DefaultPaths, Listener, OsService, RawProcess, ServiceAction, ServiceControlError};
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

fn unsupported<T>() -> io::Result<T> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "wsv supports Windows, Linux and macOS only",
    ))
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/tmp".into())
}

pub fn default_paths() -> DefaultPaths {
    let home = home();
    DefaultPaths {
        tools: format!("{home}/.local/share/wsv"),
        config: format!("{home}/.config/wsv"),
        document_root: format!("{home}/www"),
    }
}

pub fn default_data_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/wsv"))
}

pub const CASE_INSENSITIVE_PATHS: bool = false;

pub const PHP_FPM: bool = true;

pub fn elevated_retry(cmd: &str) -> String {
    format!("It may run as another user (e.g. root). Stop it as that user, then: {cmd}")
}

pub fn request_stop(_pid: u32) -> bool {
    false
}

pub fn copy_symlink(_from: &std::path::Path, _to: &std::path::Path) -> io::Result<()> {
    unsupported()
}

pub fn alias_renamed_library(
    _dir: &std::path::Path,
    _name: &str,
    _renamed: &str,
) -> io::Result<Option<String>> {
    Ok(None)
}

pub fn low_port_problem(_exe: &std::path::Path, _port: u16) -> Option<String> {
    None
}

/// Unknown until Phase 7b-2: times are shown in UTC.
pub fn utc_offset_secs(_t: std::time::SystemTime) -> Option<i64> {
    None
}

pub fn list_processes(_names: &[&str], _cmdline_for: &[&str]) -> io::Result<Vec<RawProcess>> {
    unsupported()
}

pub fn describe_pid(pid: u32) -> RawProcess {
    RawProcess {
        pid,
        name: "process".into(),
        path: None,
        cmdline: None,
        started: None,
        other_user: false,
    }
}

pub fn pid_alive(_pid: u32) -> bool {
    false
}

pub fn kill(_pid: u32) -> bool {
    false
}

pub fn spawn_background(_cmd: &mut Command) -> io::Result<Child> {
    unsupported()
}

pub fn hide_window(cmd: &mut Command) -> &mut Command {
    cmd
}

pub struct KillOnCloseJob;

impl KillOnCloseJob {
    pub fn new() -> io::Result<Self> {
        unsupported()
    }

    pub fn assign(&self, _child: &Child) -> io::Result<()> {
        unsupported()
    }
}

pub fn listening_sockets() -> io::Result<Vec<Listener>> {
    unsupported()
}

pub fn list_services(_want_path: impl Fn(&OsService) -> bool) -> io::Result<Vec<OsService>> {
    Ok(Vec::new())
}

pub fn control_service(
    _name: &str,
    _action: ServiceAction,
    _timeout: Duration,
) -> Result<(), ServiceControlError> {
    Err(ServiceControlError::Other("unsupported".into()))
}

pub fn credential_store() -> io::Result<std::sync::Arc<keyring_core::CredentialStore>> {
    unsupported()
}

pub fn credential_modifiers(target: &str) -> Vec<(&'static str, String)> {
    vec![("target", target.to_owned())]
}

pub fn hosts_file() -> PathBuf {
    PathBuf::from("/etc/hosts")
}

pub fn is_elevated() -> bool {
    false
}

#[derive(Debug)]
pub enum ElevateError {
    Cancelled,
    Failed(io::Error),
}

pub fn run_elevated(_exe: &std::path::Path, _args: &[&str]) -> Result<u32, ElevateError> {
    Err(ElevateError::Failed(io::Error::new(
        io::ErrorKind::Unsupported,
        "elevation is not supported on this platform yet",
    )))
}

pub fn copy_to_clipboard(_text: &str) -> bool {
    false
}

pub fn root_command(_cmd: &Command, _reason: &str) -> io::Result<Command> {
    unsupported()
}

pub fn kill_as_root(_pids: &[u32], _reason: &str) -> bool {
    false
}

pub fn user_and_group() -> Option<(String, String)> {
    None
}

pub fn write_private_file(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    std::fs::write(path, data)
}

pub type IpcStream = std::fs::File;

pub fn ipc_endpoint(data_dir: &std::path::Path, _key: &str) -> String {
    data_dir.join("wsvd.sock").to_string_lossy().into_owned()
}

pub struct IpcListener;

impl IpcListener {
    pub fn bind(_endpoint: &str) -> io::Result<Self> {
        unsupported()
    }

    pub fn accept(&self) -> io::Result<IpcStream> {
        unsupported()
    }
}

pub fn ipc_connect(_endpoint: &str) -> io::Result<IpcStream> {
    unsupported()
}

pub const TRUST_STORE: &str = "the system trust store";

pub const BROWSER_TRUST_NOTE: &str = "Import the CA in your browser's certificate settings.";

pub fn root_cert_trusted(_der: &[u8], _pem: &std::path::Path) -> Option<bool> {
    None
}

pub fn trust_root_cert(_der: &[u8], pem: &std::path::Path) -> Result<(), super::TrustError> {
    Err(super::TrustError::Unsupported(format!(
        "wsv can't change this system's trust store. Add {} to it by hand.",
        pem.display()
    )))
}

pub fn untrust_root_cert(_der: &[u8], pem: &std::path::Path) -> Result<(), super::TrustError> {
    trust_root_cert(&[], pem)
}
