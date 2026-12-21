//! What wsv knows about each service, as data: names, folders, environment
//! overrides, executables, ports, the files kept across versions, logs and,
//! for services without custom code, how to run, check and stop them.
//!
//! Nginx, PHP and MySQL keep their own code (`nginx -t`, the PHP watchdog,
//! MySQL's clean shutdown and Windows services), but read their data from
//! here. A service with a [`RunSpec`] needs no code at all: the generic
//! service ([`super::generic`]) runs it from its definition.

use super::ServiceKind;
use crate::platform;
use std::path::PathBuf;

/// How a service is told to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopMethod {
    /// End the process (for services with crash-safe storage).
    Kill,
    /// Send Redis's `SHUTDOWN` (saves the dataset if configured) to the port
    /// at this index of [`ServiceDef::ports`]; kill if that fails.
    RedisShutdown { port: usize },
}

/// What proves a running service actually works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Every port accepts connections.
    Listening,
    /// Redis answers `PING` on the port at this index.
    RedisPing { port: usize },
    /// An HTTP `GET` of `path` on the port at this index returns 2xx.
    Http { port: usize, path: &'static str },
}

/// A config file the service reads, written from `template` when missing.
#[derive(Debug, Clone, Copy)]
pub struct ConfigTemplate {
    /// Relative to the install folder.
    pub file: &'static str,
    pub template: &'static str,
}

/// How the generic service runs a program.
#[derive(Debug, Clone, Copy)]
pub struct RunSpec {
    /// Arguments. `{listen}` becomes the loopback address, `{port0}`,
    /// `{port1}`, ... the service's ports, `{install}` the absolute install
    /// folder with forward slashes. Relative paths are relative to the
    /// install folder, which is the working directory.
    pub args: &'static [&'static str],
    /// Folders (relative to the install) created before starting.
    pub dirs: &'static [&'static str],
    pub config: Option<ConfigTemplate>,
    pub health: Health,
    pub stop: StopMethod,
    /// Seconds to wait for the ports to open.
    pub start_timeout_secs: u64,
    /// A web interface on the port at this index (`http://127.0.0.1:<port>`).
    pub web_port: Option<usize>,
}

#[derive(Debug)]
pub struct ServiceDef {
    pub kind: ServiceKind,
    /// Command line and folder prefix: "nginx".
    pub id: &'static str,
    /// The running service: "PHP FastCGI".
    pub display_name: &'static str,
    /// The installed software: "PHP".
    pub stack_name: &'static str,
    /// Part of "all services" even when not installed. Optional services
    /// join "all" only once installed.
    pub core: bool,
    /// Environment variable overriding the folder holding all versions.
    pub path_var: &'static str,
    /// Environment variable overriding the shared config folder.
    pub config_var: &'static str,
    /// Default folder name under the platform's tools folder ("C:/tools").
    pub folder: &'static str,
    /// Default folder name under the platform's config folder ("C:/ProgramData").
    pub config_folder: &'static str,
    /// The running program, relative to the install folder; the last part
    /// is the file stem ("bin", "mysqld" → `bin/mysqld.exe`).
    pub process: &'static [&'static str],
    /// The program whose presence makes a versioned folder count as
    /// installed (PHP: `php`, though `php-cgi` is what runs).
    pub marker: &'static [&'static str],
    /// The user's config and data, carried over from the previous install
    /// on an upgrade or switch.
    pub preserved: &'static [&'static str],
    /// Default TCP ports (PHP: the first worker's; MySQL: unless my.ini says).
    pub ports: &'static [u16],
    /// Log files relative to the install folder (services with dynamic
    /// log locations find theirs in `logs.rs`).
    pub logs: &'static [&'static str],
    /// `Some` for services the generic service runs.
    pub run: Option<RunSpec>,
    /// Another service that offers the same on the same ports (Redis →
    /// Valkey). With both installed, starting "all" starts only that one;
    /// this one still starts when named.
    pub yields_to: Option<ServiceKind>,
}

impl ServiceDef {
    /// File stem of the running program: "mysqld".
    pub fn process_stem(&self) -> &'static str {
        self.process.last().copied().unwrap_or(self.id)
    }

    /// The running program relative to an install folder: `bin/mysqld.exe`.
    pub fn process_path(&self) -> PathBuf {
        exe_path(self.process)
    }

    /// The program that marks a versioned folder as installed.
    pub fn marker_path(&self) -> PathBuf {
        exe_path(self.marker)
    }
}

fn exe_path(parts: &[&str]) -> PathBuf {
    let mut p = PathBuf::new();
    if let Some((stem, dirs)) = parts.split_last() {
        p.extend(dirs);
        p.push(platform::exe_name(stem));
    }
    p
}

pub const REDIS_CONF: &str = "\
# Redis configuration, written by wsv because none was found.
# wsv starts Redis with --bind, --port, --protected-mode, --dir and
# --logfile, which override the same settings here (loopback only).
save 3600 1 300 100 60 10000
appendonly no
";

pub const VALKEY_CONF: &str = "\
# Valkey configuration, written by wsv because none was found.
# wsv starts Valkey with --bind, --port, --protected-mode, --dir and
# --logfile, which override the same settings here (loopback only).
save 3600 1 300 100 60 10000
appendonly no
";

/// Every service, in [`ServiceKind`] order.
pub static DEFS: [ServiceDef; ServiceKind::COUNT] = [
    ServiceDef {
        kind: ServiceKind::Nginx,
        id: "nginx",
        display_name: "Nginx",
        stack_name: "Nginx",
        core: true,
        path_var: "NGINX_PATH",
        config_var: "NGINX_CONFIG_PATH",
        folder: "nginx",
        config_folder: "nginx",
        process: &["nginx"],
        marker: &["nginx"],
        preserved: &["conf"],
        // 443 only while an HTTPS site exists (see `Nginx::ports`).
        ports: &[80, 443],
        logs: &["logs/error.log", "logs/access.log"],
        run: None,
        yields_to: None,
    },
    ServiceDef {
        kind: ServiceKind::Php,
        id: "php",
        display_name: "PHP FastCGI",
        stack_name: "PHP",
        core: true,
        path_var: "PHP_PATH",
        config_var: "PHP_CONFIG_PATH",
        folder: "php",
        config_folder: "php",
        // Windows: php-cgi workers. Linux/macOS: php-fpm (no php-cgi builds).
        process: if platform::PHP_FPM {
            &["php-fpm"]
        } else {
            &["php-cgi"]
        },
        marker: if platform::PHP_FPM {
            &["php-fpm"]
        } else {
            &["php"]
        },
        preserved: if platform::PHP_FPM {
            &["php.ini", "php-fpm.conf"]
        } else {
            &["php.ini"]
        },
        ports: &[9000],
        logs: &[],
        run: None,
        yields_to: None,
    },
    ServiceDef {
        kind: ServiceKind::Mysql,
        id: "mysql",
        display_name: "MySQL",
        stack_name: "MySQL",
        core: true,
        path_var: "MYSQL_PATH",
        config_var: "MYSQL_CONFIG_PATH",
        folder: "mysql",
        // C:/ProgramData/MySQL, as MySQL's own installer names it; lower
        // case like every other folder elsewhere.
        config_folder: if cfg!(windows) { "MySQL" } else { "mysql" },
        process: &["bin", "mysqld"],
        marker: &["bin", "mysqld"],
        preserved: &["my.ini", "data"],
        ports: &[3306],
        logs: &[],
        run: None,
        yields_to: None,
    },
    ServiceDef {
        kind: ServiceKind::Redis,
        id: "redis",
        display_name: "Redis",
        stack_name: "Redis",
        core: false,
        path_var: "REDIS_PATH",
        config_var: "REDIS_CONFIG_PATH",
        folder: "redis",
        config_folder: "redis",
        process: &["redis-server"],
        marker: &["redis-server"],
        preserved: &["redis.conf", "data"],
        ports: &[6379],
        logs: &["logs/redis.log"],
        run: Some(RunSpec {
            args: &[
                "redis.conf",
                "--bind",
                "{listen}",
                "--port",
                "{port0}",
                "--protected-mode",
                "yes",
                "--daemonize",
                "no",
                // Absolute: Redis changes into --dir while it reads its
                // options, so a relative log path would land in data/.
                "--logfile",
                "{install}/logs/redis.log",
                "--dir",
                "{install}/data",
            ],
            dirs: &["data", "logs"],
            config: Some(ConfigTemplate {
                file: "redis.conf",
                template: REDIS_CONF,
            }),
            health: Health::RedisPing { port: 0 },
            stop: StopMethod::RedisShutdown { port: 0 },
            start_timeout_secs: 15,
            web_port: None,
        }),
        // Valkey is the drop-in, BSD-licensed fork on the same port.
        yields_to: Some(ServiceKind::Valkey),
    },
    ServiceDef {
        kind: ServiceKind::Valkey,
        id: "valkey",
        display_name: "Valkey",
        stack_name: "Valkey",
        core: false,
        path_var: "VALKEY_PATH",
        config_var: "VALKEY_CONFIG_PATH",
        folder: "valkey",
        config_folder: "valkey",
        process: &["valkey-server"],
        marker: &["valkey-server"],
        preserved: &["valkey.conf", "data"],
        // Redis's port: clients and WordPress cache plugins work unchanged.
        ports: &[6379],
        logs: &["logs/valkey.log"],
        run: Some(RunSpec {
            args: &[
                "valkey.conf",
                "--bind",
                "{listen}",
                "--port",
                "{port0}",
                "--protected-mode",
                "yes",
                "--daemonize",
                "no",
                // Absolute: like Redis, Valkey changes into --dir while it
                // reads its options.
                "--logfile",
                "{install}/logs/valkey.log",
                "--dir",
                "{install}/data",
            ],
            dirs: &["data", "logs"],
            config: Some(ConfigTemplate {
                file: "valkey.conf",
                template: VALKEY_CONF,
            }),
            // Valkey speaks the Redis protocol (PING, SHUTDOWN).
            health: Health::RedisPing { port: 0 },
            stop: StopMethod::RedisShutdown { port: 0 },
            start_timeout_secs: 15,
            web_port: None,
        }),
        yields_to: None,
    },
    ServiceDef {
        kind: ServiceKind::Mailpit,
        id: "mailpit",
        display_name: "Mailpit",
        stack_name: "Mailpit",
        core: false,
        path_var: "MAILPIT_PATH",
        config_var: "MAILPIT_CONFIG_PATH",
        folder: "mailpit",
        config_folder: "mailpit",
        process: &["mailpit"],
        marker: &["mailpit"],
        preserved: &["data"],
        // SMTP first: it's what sites are configured with.
        ports: &[1025, 8025],
        logs: &["logs/mailpit.log"],
        run: Some(RunSpec {
            args: &[
                "--smtp",
                "{listen}:{port0}",
                "--listen",
                "{listen}:{port1}",
                "--database",
                "data/mailpit.db",
                "--log-file",
                "logs/mailpit.log",
                "--disable-version-check",
            ],
            dirs: &["data", "logs"],
            config: None,
            health: Health::Http {
                port: 1,
                path: "/livez",
            },
            stop: StopMethod::Kill,
            start_timeout_secs: 15,
            web_port: Some(1),
        }),
        yields_to: None,
    },
];

/// Fill in `{listen}`, `{install}` and `{portN}` in an argument template.
pub fn expand(template: &str, listen: &str, install: &str, ports: &[u16]) -> String {
    let mut out = template
        .replace("{listen}", listen)
        .replace("{install}", install);
    for (i, port) in ports.iter().enumerate() {
        out = out.replace(&format!("{{port{i}}}"), &port.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_kinds() {
        for (i, def) in DEFS.iter().enumerate() {
            assert_eq!(def.kind as usize, i, "{} is out of order", def.id);
            assert_eq!(def.kind.def().id, def.id);
            assert!(!def.ports.is_empty());
            assert!(!def.process.is_empty() && !def.marker.is_empty());
            if let Some(run) = &def.run {
                // Every port a template or check names exists.
                let n = def.ports.len();
                for arg in run.args {
                    for i in n..n + 4 {
                        assert!(!arg.contains(&format!("{{port{i}}}")), "{}: {arg}", def.id);
                    }
                }
                match run.health {
                    Health::Listening => {}
                    Health::RedisPing { port } | Health::Http { port, .. } => assert!(port < n),
                }
                if let StopMethod::RedisShutdown { port } = run.stop {
                    assert!(port < n);
                }
                assert!(run.web_port.is_none_or(|p| p < n));
                assert!(run.start_timeout_secs > 0);
            }
            // Only optional services yield, to another one on the same ports.
            if let Some(other) = def.yields_to {
                assert!(!def.core && other != def.kind, "{}", def.id);
                assert_eq!(other.def().ports, def.ports, "{}", def.id);
                assert!(other.def().yields_to.is_none(), "{}", def.id);
            }
        }
        let ids: std::collections::HashSet<_> = DEFS.iter().map(|d| d.id).collect();
        assert_eq!(ids.len(), DEFS.len());
    }

    #[test]
    fn paths() {
        let mysql = ServiceKind::Mysql.def();
        assert_eq!(mysql.process_stem(), "mysqld");
        assert_eq!(
            mysql.process_path(),
            PathBuf::from("bin").join(platform::exe_name("mysqld"))
        );
        let php = ServiceKind::Php.def();
        if platform::PHP_FPM {
            assert_eq!(php.process_stem(), "php-fpm");
            assert_eq!(php.marker_path(), PathBuf::from("php-fpm"));
        } else {
            assert_eq!(php.marker_path(), PathBuf::from(platform::exe_name("php")));
            assert_eq!(php.process_stem(), "php-cgi");
        }
    }

    #[test]
    fn redis_yields_to_valkey_on_start_all() {
        use ServiceKind::*;
        let start = super::super::startable;
        assert_eq!(
            start(&[Mysql, Redis, Valkey, Php, Nginx]),
            [Mysql, Valkey, Php, Nginx]
        );
        assert_eq!(start(&[Mysql, Redis, Php]), [Mysql, Redis, Php]);
        assert_eq!(start(&[Valkey, Mailpit]), [Valkey, Mailpit]);
    }

    #[test]
    fn expands_arguments() {
        let ip = "127.0.0.1";
        assert_eq!(
            expand("{listen}:{port1}", ip, "C:/x", &[1025, 8025]),
            "127.0.0.1:8025"
        );
        assert_eq!(expand("--port", ip, "C:/x", &[6379]), "--port");
        assert_eq!(expand("{port0}", ip, "C:/x", &[6379]), "6379");
        assert_eq!(
            expand(
                "{install}/logs/r.log",
                ip,
                "C:/tools/redis/redis-default",
                &[]
            ),
            "C:/tools/redis/redis-default/logs/r.log"
        );
    }
}
