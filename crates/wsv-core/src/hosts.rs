//! Hosts-file entries (`127.0.0.1 <site>.local`, plus `::1 <site>.local` on
//! macOS, see `platform::HOSTS_IPV6_LOOPBACK`).
//! Reference: `src/utils/hosts-util.js`.
//!
//! wsv first writes the file directly (works when elevated, or for a writable
//! file such as a sandbox copy). If that is denied it can re-run itself
//! elevated (`wsv hosts-helper`, one UAC prompt) to make just that edit. The
//! hosts file is `WSV_HOSTS_FILE` if set, else the system one.

use crate::config::Config;
use crate::error::{Error, Result};
use crate::platform::{self, ElevateError};
use serde::Serialize;
use std::io;
use std::path::{Path, PathBuf};

pub const HOSTS_FILE_ENV: &str = "WSV_HOSTS_FILE";
const LOOPBACK: &str = "127.0.0.1";
const LOOPBACK_V6: &str = "::1";

/// The addresses a site's name maps to.
fn addresses() -> &'static [&'static str] {
    if platform::HOSTS_IPV6_LOOPBACK {
        &[LOOPBACK, LOOPBACK_V6]
    } else {
        &[LOOPBACK]
    }
}

/// The hosts file wsv edits.
pub fn hosts_path(cfg: &Config) -> PathBuf {
    cfg.var(HOSTS_FILE_ENV)
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(platform::hosts_file)
}

/// The line(s) wsv adds for `host`.
pub fn entry(host: &str) -> String {
    entry_in(addresses(), host)
}

fn entry_in(addrs: &[&str], host: &str) -> String {
    addrs
        .iter()
        .map(|a| format!("{a} {host}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A valid DNS name: labels of letters, digits and hyphens, joined by dots.
pub fn is_valid_hostname(host: &str) -> bool {
    host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

struct Line<'a> {
    address: &'a str,
    names: Vec<&'a str>,
    comment: &'a str,
}

fn parse_line(line: &str) -> Line<'_> {
    let (body, comment) = match line.find('#') {
        Some(i) => (&line[..i], &line[i..]),
        None => (line, ""),
    };
    let mut tokens = body.split_whitespace();
    Line {
        address: tokens.next().unwrap_or(""),
        names: tokens.collect(),
        comment,
    }
}

fn maps_host(line: &Line<'_>, host: &str, addrs: &[&str]) -> bool {
    addrs.contains(&line.address) && line.names.iter().any(|n| n.eq_ignore_ascii_case(host))
}

fn split_lines(content: &str) -> impl Iterator<Item = &str> {
    content
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
}

fn maps_to(content: &str, host: &str, addr: &str) -> bool {
    split_lines(content).any(|l| maps_host(&parse_line(l), host, &[addr]))
}

/// Whether `host` maps to every loopback address wsv uses (names compare
/// case-insensitively).
pub fn has_host(content: &str, host: &str) -> bool {
    has_host_in(content, host, addresses())
}

fn has_host_in(content: &str, host: &str, addrs: &[&str]) -> bool {
    addrs.iter().all(|a| maps_to(content, host, a))
}

/// Whether `host` maps to any of them (something left to remove).
fn has_any_host(content: &str, host: &str) -> bool {
    addresses().iter().any(|a| maps_to(content, host, a))
}

/// `content` plus a line for each loopback address `host` doesn't map to
/// yet, in the file's line ending.
pub fn add_host(content: &str, host: &str) -> String {
    add_host_in(content, host, addresses())
}

fn add_host_in(content: &str, host: &str, addrs: &[&str]) -> String {
    let eol = if content.contains('\n') && !content.contains("\r\n") {
        "\n"
    } else {
        "\r\n"
    };
    let sep = if content.is_empty() || content.ends_with('\n') {
        ""
    } else {
        eol
    };
    let lines: String = addrs
        .iter()
        .filter(|a| !maps_to(content, host, a))
        .map(|a| format!("{a} {host}{eol}"))
        .collect();
    format!("{content}{sep}{lines}")
}

/// Remove `host` from every loopback line. A line with other names left
/// keeps them (and its comment); a line with none left is dropped.
pub fn remove_host(content: &str, host: &str) -> String {
    remove_host_in(content, host, addresses())
}

fn remove_host_in(content: &str, host: &str, addrs: &[&str]) -> String {
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut kept = Vec::new();
    for line in split_lines(content) {
        let parsed = parse_line(line);
        if !maps_host(&parsed, host, addrs) {
            kept.push(line.to_owned());
            continue;
        }
        let rest: Vec<&str> = parsed
            .names
            .iter()
            .copied()
            .filter(|n| !n.eq_ignore_ascii_case(host))
            .collect();
        if !rest.is_empty() {
            let comment = if parsed.comment.is_empty() {
                String::new()
            } else {
                format!(" {}", parsed.comment)
            };
            kept.push(format!("{} {}{comment}", parsed.address, rest.join(" ")));
        }
    }
    kept.join(eol)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    AlreadyPresent,
    Removed,
    NotPresent,
}

impl Change {
    pub fn message(self, host: &str) -> String {
        match self {
            Self::Added => format!("Hosts entry added: {}", entry(host)),
            Self::AlreadyPresent => format!("Hosts entry for {host} already exists."),
            Self::Removed => format!("Hosts entry removed: {host}"),
            Self::NotPresent => format!("Hosts entry for {host} does not exist."),
        }
    }
}

/// Why an edit didn't happen.
#[derive(Debug)]
pub enum HostsError {
    /// Writing needs administrator rights and elevation wasn't allowed.
    NeedsAdmin,
    /// The UAC prompt was declined.
    Cancelled,
    Failed(Error),
}

impl HostsError {
    /// A user-facing error, with the manual fix.
    pub fn into_error(self, action: Action, host: &str, path: &Path) -> Error {
        let manual = match action {
            Action::Add => format!(
                "Add this line to {} as administrator: {}",
                path.display(),
                entry(host)
            ),
            Action::Remove => format!("Remove {host} from {} as administrator.", path.display()),
        };
        match self {
            Self::NeedsAdmin => {
                Error::new("Administrator privileges are required to edit the hosts file.")
                    .hint(manual)
            }
            Self::Cancelled => Error::new("The UAC prompt was cancelled.").hint(manual),
            Self::Failed(e) => Error::new(e.message).hint(manual),
        }
    }
}

fn read(path: &Path) -> Result<String> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| {
            Error::new(format!(
                "{} is not valid UTF-8, so wsv won't edit it.",
                path.display()
            ))
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(Error::new(format!(
            "Could not read {}: {e}",
            path.display()
        ))),
    }
}

/// Whether `path` currently maps `host` to the loopback address(es).
pub fn exists(path: &Path, host: &str) -> Result<bool> {
    Ok(has_host(&read(path)?, host))
}

/// Whether `content` is already as `action` wants it.
fn is_done(content: &str, host: &str, action: Action) -> bool {
    match action {
        Action::Add => has_host(content, host),
        Action::Remove => !has_any_host(content, host),
    }
}

/// Whether the edit has to run elevated: something must change and wsv
/// can't open the file for writing. (Opening it changes nothing.)
pub fn needs_elevation(cfg: &Config, host: &str, action: Action) -> bool {
    let path = hosts_path(cfg);
    if read(&path).is_ok_and(|c| is_done(&c, host, action)) {
        return false;
    }
    matches!(
        std::fs::OpenOptions::new().append(true).open(&path),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied
    )
}

/// Make the edit in-process. `Err(PermissionDenied)` means elevation is needed.
pub fn apply_direct(path: &Path, host: &str, action: Action) -> io::Result<Change> {
    let content = read(path).map_err(|e| io::Error::other(e.message))?;
    if is_done(&content, host, action) {
        return Ok(match action {
            Action::Add => Change::AlreadyPresent,
            Action::Remove => Change::NotPresent,
        });
    }
    let updated = match action {
        Action::Add => add_host(&content, host),
        Action::Remove => remove_host(&content, host),
    };
    std::fs::write(path, updated)?;
    Ok(match action {
        Action::Add => Change::Added,
        Action::Remove => Change::Removed,
    })
}

/// Add or remove `host`, elevating (one UAC prompt) if needed and allowed.
pub fn edit(
    cfg: &Config,
    host: &str,
    action: Action,
    allow_elevation: bool,
) -> Result<Change, HostsError> {
    if !is_valid_hostname(host) {
        return Err(HostsError::Failed(Error::new(format!(
            "Invalid host name: {host}"
        ))));
    }
    let path = hosts_path(cfg);
    let fail = |e: io::Error| {
        HostsError::Failed(Error::new(format!(
            "Could not update {}: {e}",
            path.display()
        )))
    };
    let change = match apply_direct(&path, host, action) {
        Ok(change) => change,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            if !allow_elevation {
                return Err(HostsError::NeedsAdmin);
            }
            elevate(&path, &[host], action)?;
            match action {
                Action::Add => Change::Added,
                Action::Remove => Change::Removed,
            }
        }
        Err(e) => return Err(fail(e)),
    };
    // Verify, as the Node version does.
    let content = read(&path).map_err(HostsError::Failed)?;
    if !is_done(&content, host, action) {
        return Err(HostsError::Failed(Error::new(format!(
            "The hosts file changed, but {host} is still {}.",
            if action == Action::Add {
                "missing"
            } else {
                "listed"
            }
        ))));
    }
    Ok(change)
}

fn elevate(path: &Path, hosts: &[&str], action: Action) -> Result<(), HostsError> {
    let exe = std::env::current_exe().map_err(|e| {
        HostsError::Failed(Error::new(format!(
            "Could not find the wsv executable: {e}"
        )))
    })?;
    let args = crate::internal::hosts_helper_command(action, hosts, path);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match platform::run_elevated(&exe, &args) {
        Ok(0) => Ok(()),
        Ok(code) => Err(HostsError::Failed(Error::new(format!(
            "The elevated hosts edit failed (exit code {code})."
        )))),
        Err(ElevateError::Cancelled) => Err(HostsError::Cancelled),
        Err(ElevateError::Failed(e)) => Err(HostsError::Failed(Error::new(format!(
            "Could not start the elevated hosts edit: {e}"
        )))),
    }
}

/// Leaves in `names` the ones the hosts file maps (to any of wsv's addresses).
pub fn keep_listed(cfg: &Config, names: &mut Vec<String>) {
    let content = read(&hosts_path(cfg)).unwrap_or_default();
    names.retain(|n| is_valid_hostname(n) && has_any_host(&content, n));
}

/// Remove several hosts at once, with one UAC prompt if it takes one.
pub fn remove_many(cfg: &Config, hosts: &[String]) -> Result<()> {
    let path = hosts_path(cfg);
    let names: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let by_hand = || {
        format!(
            "Remove {} from {} as administrator.",
            names.join(", "),
            path.display()
        )
    };
    if let Some(bad) = names.iter().find(|h| !is_valid_hostname(h)) {
        return Err(Error::new(format!("Invalid host name: {bad}")));
    }
    let direct = names
        .iter()
        .try_for_each(|h| apply_direct(&path, h, Action::Remove).map(|_| ()));
    match direct {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            elevate(&path, &names, Action::Remove).map_err(|e| {
                Error::new(e.into_error(Action::Remove, "", &path).message).hint(by_hand())
            })?;
        }
        Err(e) => {
            return Err(
                Error::new(format!("Could not update {}: {e}", path.display())).hint(by_hand()),
            );
        }
    }
    let content = read(&path)?;
    match names.iter().find(|h| has_any_host(&content, h)) {
        Some(left) => Err(Error::new(format!(
            "The hosts file changed, but {left} is still listed."
        ))
        .hint(by_hand())),
        None => Ok(()),
    }
}

/// Entry point of the elevated `wsv hosts-helper`. Only edits a file named
/// `hosts`, and only the lines for valid host names.
pub fn run_helper(path: &Path, hosts: &[String], action: Action) -> Result<()> {
    if let Some(bad) = hosts.iter().find(|h| !is_valid_hostname(h)) {
        return Err(Error::new(format!("Invalid host name: {bad}")));
    }
    if !path
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("hosts"))
    {
        return Err(Error::new(format!("Not a hosts file: {}", path.display())));
    }
    for host in hosts {
        apply_direct(path, host, action)
            .map_err(|e| Error::new(format!("Could not update {}: {e}", path.display())))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_hostnames() {
        assert!(is_valid_hostname("blog.local"));
        assert!(is_valid_hostname("my-site.local"));
        assert!(!is_valid_hostname("my_site.local"));
        assert!(!is_valid_hostname("-a.local"));
        assert!(!is_valid_hostname("a..local"));
        assert!(!is_valid_hostname("a b.local"));
        assert!(!is_valid_hostname("a.local\r\n127.0.0.1 evil"));
    }

    const V4: &[&str] = &[LOOPBACK];
    const BOTH: &[&str] = &[LOOPBACK, LOOPBACK_V6];

    #[test]
    fn detects_entries() {
        let c = "# 127.0.0.1 commented.local\r\n127.0.0.1   a.local b.local # note\r\n::1 c.local\r\n10.0.0.1 d.local\r\n";
        assert!(has_host_in(c, "a.local", V4));
        assert!(has_host_in(c, "B.LOCAL", V4));
        assert!(!has_host_in(c, "commented.local", V4));
        assert!(!has_host_in(c, "c.local", V4));
        assert!(!has_host_in(c, "d.local", V4));
        // Both addresses needed
        assert!(!has_host_in(c, "a.local", BOTH));
        assert!(has_host_in(
            "127.0.0.1 e.local\n::1 e.local\n",
            "e.local",
            BOTH
        ));
    }

    #[test]
    fn adds_entries() {
        assert_eq!(add_host_in("", "a.local", V4), "127.0.0.1 a.local\r\n");
        assert_eq!(
            add_host_in("x\r\ny", "a.local", V4),
            "x\r\ny\r\n127.0.0.1 a.local\r\n"
        );
        assert_eq!(
            add_host_in("x\ny\n", "a.local", V4),
            "x\ny\n127.0.0.1 a.local\n"
        );
        assert_eq!(
            add_host_in("x", "a.local", V4),
            "x\r\n127.0.0.1 a.local\r\n"
        );
        assert_eq!(
            add_host_in("x\n", "a.local", BOTH),
            "x\n127.0.0.1 a.local\n::1 a.local\n"
        );
        // Only the missing address
        assert_eq!(
            add_host_in("127.0.0.1 a.local\n", "a.local", BOTH),
            "127.0.0.1 a.local\n::1 a.local\n"
        );
        assert_eq!(entry_in(BOTH, "a.local"), "127.0.0.1 a.local\n::1 a.local");
    }

    #[test]
    fn removes_entries() {
        let c = "# keep\r\n127.0.0.1 a.local\r\n127.0.0.1 b.local A.local c.local # mine\r\n10.0.0.1 a.local\r\n";
        assert_eq!(
            remove_host_in(c, "a.local", V4),
            "# keep\r\n127.0.0.1 b.local c.local # mine\r\n10.0.0.1 a.local\r\n"
        );
        let lf = "127.0.0.1 a.local\n127.0.0.1 z.local\n";
        assert_eq!(remove_host_in(lf, "a.local", V4), "127.0.0.1 z.local\n");
        // Round trip
        let added = add_host_in("127.0.0.1 localhost\r\n", "s.local", V4);
        assert_eq!(
            remove_host_in(&added, "s.local", V4),
            "127.0.0.1 localhost\r\n"
        );
        let added = add_host_in("::1 localhost\n", "s.local", BOTH);
        assert_eq!(remove_host_in(&added, "s.local", BOTH), "::1 localhost\n");
        // Windows/Linux leave a ::1 line alone
        assert_eq!(
            remove_host_in("::1 s.local\n", "s.local", V4),
            "::1 s.local\n"
        );
    }

    #[test]
    fn edits_a_file() {
        let dir = std::env::temp_dir().join(format!("wsv-hosts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hosts");
        std::fs::write(&path, "127.0.0.1 localhost\r\n").unwrap();
        assert_eq!(
            apply_direct(&path, "s.local", Action::Add).unwrap(),
            Change::Added
        );
        assert_eq!(
            apply_direct(&path, "s.local", Action::Add).unwrap(),
            Change::AlreadyPresent
        );
        assert!(exists(&path, "s.local").unwrap());
        let one = |h: &str| vec![h.to_owned()];
        let two = ["s.local".to_owned(), "t.local".to_owned()];
        run_helper(&path, &two, Action::Add).unwrap();
        assert!(exists(&path, "t.local").unwrap());
        run_helper(&path, &two, Action::Remove).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "127.0.0.1 localhost\r\n"
        );
        assert!(run_helper(&dir.join("other"), &one("s.local"), Action::Add).is_err());
        assert!(run_helper(&path, &one("bad name"), Action::Add).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
