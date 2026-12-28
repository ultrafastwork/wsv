//! Internal commands: the core re-runs the current executable for work that
//! must happen in another process.
//!
//! - `php-watchdog ...`: the PHP FastCGI watchdog, a long-running background
//!   process (from a copy of the executable, see `service::php`).
//! - `hosts-helper ...`: the hosts-file edit, started elevated through UAC.
//! - `wsvd`: the supervisor, a long-running background process (from a
//!   copy of the executable, see `supervisor`).
//!
//! The executable is `wsv` or `wsv-gui`, whichever started the work, so both
//! call [`dispatch`] first thing in `main`. The arguments are built and
//! parsed here, in one place, so the two sides can't drift apart.

use crate::hosts::{self, Action};
use crate::service::watchdog::{self, WatchdogArgs};
use std::ffi::{OsStr, OsString};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

pub const PHP_WATCHDOG: &str = "php-watchdog";
pub const HOSTS_HELPER: &str = "hosts-helper";
/// The supervisor takes no arguments: its configuration is the
/// environment it inherits (and `.env`), as for any wsv command.
pub const SUPERVISOR: &str = "wsvd";

/// Exit code for internal arguments that don't parse.
pub const EXIT_USAGE: i32 = 2;

#[derive(Debug, Clone, PartialEq)]
pub enum Internal {
    PhpWatchdog(WatchdogArgs),
    HostsHelper {
        action: Action,
        hosts: Vec<String>,
        file: PathBuf,
    },
    Supervisor,
}

/// Arguments that start the watchdog: `php-watchdog --php-cgi <path> ...`.
pub fn watchdog_command(a: &WatchdogArgs) -> Vec<OsString> {
    vec![
        PHP_WATCHDOG.into(),
        "--php-cgi".into(),
        a.php_cgi.clone().into_os_string(),
        "--host".into(),
        a.host.to_string().into(),
        "--base-port".into(),
        a.base_port.to_string().into(),
        "--workers".into(),
        a.workers.to_string().into(),
        "--log".into(),
        a.log_file.clone().into_os_string(),
    ]
}

/// Arguments of the elevated hosts edit:
/// `hosts-helper add <host>... --file <path>`.
pub fn hosts_helper_command(action: Action, hosts: &[&str], file: &Path) -> Vec<String> {
    let verb = match action {
        Action::Add => "add",
        Action::Remove => "remove",
    };
    let mut args: Vec<String> = vec![HOSTS_HELPER.into(), verb.into()];
    args.extend(hosts.iter().map(|&h| h.to_owned()));
    args.extend(["--file".into(), file.to_string_lossy().into_owned()]);
    args
}

/// The internal command in `args` (without the program name), `None` when
/// the first argument names none, or why its arguments are wrong.
pub fn parse(args: &[OsString]) -> Option<Result<Internal, String>> {
    let (first, rest) = args.split_first()?;
    match first.to_str()? {
        PHP_WATCHDOG => Some(parse_watchdog(rest).map(Internal::PhpWatchdog)),
        HOSTS_HELPER => Some(parse_hosts_helper(rest)),
        SUPERVISOR if rest.is_empty() => Some(Ok(Internal::Supervisor)),
        SUPERVISOR => Some(Err("wsvd takes no arguments".into())),
        _ => None,
    }
}

/// `--name value` pairs, each name at most once.
fn options<'a>(
    args: &'a [OsString],
    known: &[&'static str],
) -> Result<Vec<(&'static str, &'a OsStr)>, String> {
    let mut out: Vec<(&'static str, &OsStr)> = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let name = arg
            .to_str()
            .and_then(|a| a.strip_prefix("--"))
            .and_then(|a| known.iter().copied().find(|k| *k == a))
            .ok_or_else(|| format!("unexpected argument: {}", arg.to_string_lossy()))?;
        let value = it.next().ok_or_else(|| format!("--{name} needs a value"))?;
        if out.iter().any(|(n, _)| *n == name) {
            return Err(format!("--{name} given twice"));
        }
        out.push((name, value.as_os_str()));
    }
    Ok(out)
}

fn utf8<'a>(name: &str, v: &'a OsStr) -> Result<&'a str, String> {
    v.to_str()
        .ok_or_else(|| format!("--{name} is not valid text"))
}

fn parse_watchdog(args: &[OsString]) -> Result<WatchdogArgs, String> {
    let opts = options(args, &["php-cgi", "host", "base-port", "workers", "log"])?;
    let get = |name: &str| opts.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let php_cgi = get("php-cgi").ok_or("--php-cgi is required")?;
    let log = get("log").ok_or("--log is required")?;
    let host = match get("host") {
        Some(v) => utf8("host", v)?
            .parse::<Ipv4Addr>()
            .map_err(|e| format!("--host: {e}"))?,
        None => crate::config::LISTEN_ADDRESS,
    };
    let base_port = match get("base-port") {
        Some(v) => utf8("base-port", v)?
            .parse::<u16>()
            .map_err(|e| format!("--base-port: {e}"))?,
        None => crate::config::PHP_BASE_PORT,
    };
    let workers = match get("workers") {
        Some(v) => utf8("workers", v)?
            .parse::<u16>()
            .ok()
            .filter(|w| (1..=crate::config::PHP_MAX_WORKERS).contains(w))
            .ok_or_else(|| format!("--workers must be 1 to {}", crate::config::PHP_MAX_WORKERS))?,
        None => crate::config::PHP_DEFAULT_WORKERS,
    };
    if base_port.checked_add(workers - 1).is_none() {
        return Err("--base-port plus --workers is past port 65535".into());
    }
    Ok(WatchdogArgs {
        php_cgi: PathBuf::from(php_cgi),
        host,
        base_port,
        workers,
        log_file: PathBuf::from(log),
    })
}

fn parse_hosts_helper(args: &[OsString]) -> Result<Internal, String> {
    let names = args
        .iter()
        .skip(1)
        .take_while(|a| !a.to_string_lossy().starts_with("--"))
        .count();
    let ([verb, rest @ ..], 1..) = (args, names) else {
        return Err("usage: hosts-helper <add|remove> <host>... --file <path>".into());
    };
    let (hosts, rest) = rest.split_at(names);
    let action = match verb.to_str() {
        Some("add") => Action::Add,
        Some("remove") => Action::Remove,
        _ => return Err(format!("unknown action: {}", verb.to_string_lossy())),
    };
    let hosts = hosts
        .iter()
        .map(|h| h.to_str().map(str::to_owned))
        .collect::<Option<Vec<String>>>()
        .ok_or("a host name is not valid text")?;
    let opts = options(rest, &["file"])?;
    let file = opts
        .iter()
        .find(|(n, _)| *n == "file")
        .map(|(_, v)| PathBuf::from(v))
        .ok_or("--file is required")?;
    Ok(Internal::HostsHelper {
        action,
        hosts,
        file,
    })
}

/// Run an internal command; returns the process exit code.
pub fn run(cmd: &Internal) -> i32 {
    match cmd {
        Internal::PhpWatchdog(a) => watchdog::run(a),
        Internal::Supervisor => crate::supervisor::run(),
        Internal::HostsHelper {
            action,
            hosts,
            file,
        } => match hosts::run_helper(file, hosts, *action) {
            Ok(_) => 0,
            Err(e) => {
                eprintln!("{e}");
                EXIT_USAGE
            }
        },
    }
}

/// If this process was started for an internal command, run it and return
/// the exit code; `None` means a normal start. Call it first in `main`.
pub fn dispatch() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args)? {
        Ok(cmd) => Some(run(&cmd)),
        Err(e) => {
            eprintln!("wsv {}: {e}", args[0].to_string_lossy());
            Some(EXIT_USAGE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn watchdog_round_trip() {
        let a = WatchdogArgs {
            php_cgi: PathBuf::from(r"C:\tools\php\php-default\php-cgi.exe"),
            host: Ipv4Addr::LOCALHOST,
            base_port: 9000,
            workers: 4,
            log_file: PathBuf::from(r"C:\Users\me\AppData\Local\wsv\logs\php-watchdog.log"),
        };
        let parsed = parse(&watchdog_command(&a)).unwrap().unwrap();
        assert_eq!(parsed, Internal::PhpWatchdog(a));
    }

    #[test]
    fn hosts_helper_round_trip() {
        let file = Path::new(r"C:\Windows\System32\drivers\etc\hosts");
        for action in [Action::Add, Action::Remove] {
            let args: Vec<OsString> = hosts_helper_command(action, &["blog.test", "a.test"], file)
                .into_iter()
                .map(OsString::from)
                .collect();
            assert_eq!(
                parse(&args).unwrap().unwrap(),
                Internal::HostsHelper {
                    action,
                    hosts: vec!["blog.test".into(), "a.test".into()],
                    file: file.to_path_buf(),
                }
            );
        }
    }

    #[test]
    fn other_commands_are_not_internal() {
        assert!(parse(&[]).is_none());
        assert!(parse(&os(&["stack", "status"])).is_none());
        assert!(parse(&os(&["--php-watchdog"])).is_none());
        // The public command is `wsv supervisor`; the internal one `wsvd`.
        assert!(parse(&os(&["supervisor", "start"])).is_none());
    }

    #[test]
    fn supervisor_takes_no_arguments() {
        assert_eq!(parse(&os(&["wsvd"])).unwrap(), Ok(Internal::Supervisor));
        assert!(parse(&os(&["wsvd", "--x"])).unwrap().is_err());
    }

    #[test]
    fn watchdog_defaults_and_errors() {
        let ok = parse(&os(&["php-watchdog", "--php-cgi", "p", "--log", "l"]))
            .unwrap()
            .unwrap();
        let Internal::PhpWatchdog(a) = ok else {
            panic!("not a watchdog")
        };
        assert_eq!((a.base_port, a.workers), (9000, 4));
        assert_eq!(a.host, Ipv4Addr::LOCALHOST);

        for bad in [
            &["php-watchdog", "--log", "l"][..],
            &[
                "php-watchdog",
                "--php-cgi",
                "p",
                "--log",
                "l",
                "--workers",
                "0",
            ],
            &[
                "php-watchdog",
                "--php-cgi",
                "p",
                "--log",
                "l",
                "--workers",
                "33",
            ],
            &[
                "php-watchdog",
                "--php-cgi",
                "p",
                "--log",
                "l",
                "--host",
                "::1",
            ],
            &[
                "php-watchdog",
                "--php-cgi",
                "p",
                "--log",
                "l",
                "--base-port",
                "65535",
                "--workers",
                "2",
            ],
            &[
                "php-watchdog",
                "--php-cgi",
                "p",
                "--php-cgi",
                "q",
                "--log",
                "l",
            ],
            &["php-watchdog", "--php-cgi", "p", "--log"],
            &[
                "php-watchdog",
                "--php-cgi",
                "p",
                "--log",
                "l",
                "--file",
                "x",
            ],
            &["php-watchdog", "extra"],
        ] {
            assert!(parse(&os(bad)).unwrap().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn hosts_helper_errors() {
        for bad in [
            &["hosts-helper"][..],
            &["hosts-helper", "add"],
            &["hosts-helper", "add", "--file", "hosts"],
            &["hosts-helper", "edit", "a.test", "--file", "hosts"],
            &["hosts-helper", "add", "a.test"],
            &["hosts-helper", "add", "a.test", "--log", "x"],
        ] {
            assert!(parse(&os(bad)).unwrap().is_err(), "{bad:?}");
        }
    }
}
