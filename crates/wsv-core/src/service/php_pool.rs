//! PHP versions per site.
//!
//! A site may pin a PHP minor version ("8.3"); a site without a pin runs on
//! the active version (`php-default`). The default pool (ports 9000+,
//! upstream `php_backend`) serves the active version. Every other pinned
//! minor version gets a pool of its own, run from the newest installed
//! versioned folder of that minor (`php-8.3.37`), on fixed ports
//! (`8.3` → 18300+) behind the upstream `php_8_3`.
//!
//! A pinned site's server block names its version's upstream, and
//! `php-upstream.conf` maps that name to the version's own pool, or to the
//! default pool's workers while that minor is the active version. So a
//! switch of the active version (`wsv stack use php`) changes only the
//! upstream file, never a site's config.

use crate::config::{Config, LISTEN_ADDRESS, PHP_BASE_PORT};
use crate::error::{Error, Result};
use crate::platform;
use crate::service::{ServiceKind, read_version_marker};
use crate::version;
use crate::versions::{self, Installed};
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// A PHP minor version, e.g. 8.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Minor {
    pub major: u16,
    pub minor: u16,
}

impl Minor {
    /// "8.3", or the minor version of a full one ("8.3.37" → 8.3).
    /// Majors 5–9 and minors 0–9: each gets a block of 100 ports.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if !version::is_valid(s) {
            return None;
        }
        let mut parts = s.split('.').map(|p| p.parse::<u16>().ok());
        let (major, minor) = (parts.next()??, parts.next()??);
        ((5..=9).contains(&major) && minor <= 9).then_some(Self { major, minor })
    }

    /// The upstream sites pinned to it use, e.g. `php_8_3`.
    pub fn upstream(self) -> String {
        format!("php_{}_{}", self.major, self.minor)
    }

    /// The first port of its own pool: 8.3 → 18300.
    pub fn base_port(self) -> u16 {
        10_000 + self.major * 1_000 + self.minor * 100
    }

    /// Its own pool's ports: one per php-cgi worker, or php-fpm's one port.
    pub fn ports(self, workers: u16) -> Vec<u16> {
        pool_ports(self.base_port(), workers)
    }

    /// Whether `version` ("8.3.37") belongs to this minor version.
    pub fn matches(self, version: &str) -> bool {
        Self::parse(version) == Some(self)
    }
}

impl fmt::Display for Minor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

impl Serialize for Minor {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Minor {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("not a PHP version: {s}")))
    }
}

/// The ports of a pool starting at `base`.
pub fn pool_ports(base: u16, workers: u16) -> Vec<u16> {
    if platform::PHP_FPM {
        return vec![base];
    }
    (0..workers).map(|i| base + i).collect()
}

/// A PHP version given by the user ("8.3", "8.3.37"), as a minor version.
pub fn parse_minor(s: &str) -> Result<Minor> {
    Minor::parse(s).ok_or_else(|| {
        Error::new(format!(
            "Invalid PHP version: {s} (expected a version such as 8.3)"
        ))
        .hint("See the installed versions: wsv stack list php")
    })
}

/// A pool for one pinned minor version that isn't the active one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub php: Minor,
    /// The installed release that runs it ("8.3.37"); `None`: none installed.
    pub version: Option<String>,
    /// Its versioned folder, e.g. `C:/tools/php/php-8.3.37`.
    pub dir: Option<PathBuf>,
    pub ports: Vec<u16>,
    /// The sites pinned to it.
    pub sites: Vec<String>,
}

impl Pool {
    pub fn base_port(&self) -> u16 {
        self.php.base_port()
    }

    /// e.g. "PHP 8.3.37" or "PHP 8.3".
    pub fn label(&self) -> String {
        match &self.version {
            Some(v) => format!("PHP {v}"),
            None => format!("PHP {}", self.php),
        }
    }

    /// Its watchdog's log (Windows).
    pub fn log_file(&self, cfg: &Config) -> PathBuf {
        cfg.logs_dir()
            .join(format!("php-watchdog-{}.log", self.php))
    }
}

/// What decides which PHP pools run: the active version, the installed
/// versioned folders and the sites' pins.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// The active version (`php-default`'s marker).
    pub active: Option<String>,
    /// Installed versioned folders, newest first.
    pub installed: Vec<Installed>,
    /// Pinned minor versions and their sites (sorted by name).
    pub pins: BTreeMap<Minor, Vec<String>>,
    /// The default pool's ports (`PHP_WORKERS`).
    pub workers: u16,
}

impl Plan {
    pub fn load(cfg: &Config) -> Self {
        let mut pins: BTreeMap<Minor, Vec<String>> = BTreeMap::new();
        for rec in crate::site::record::all(cfg).0 {
            if let Some(m) = rec.php.as_deref().and_then(Minor::parse) {
                pins.entry(m).or_default().push(rec.name);
            }
        }
        for sites in pins.values_mut() {
            sites.sort_by_key(|s| s.to_lowercase());
        }
        Self {
            active: read_version_marker(&cfg.php().install),
            installed: versions::installed_versions(ServiceKind::Php, &cfg.php().base),
            pins,
            workers: cfg.php_workers,
        }
    }

    pub fn active_minor(&self) -> Option<Minor> {
        self.active.as_deref().and_then(Minor::parse)
    }

    /// The newest installed release of a minor version.
    pub fn newest(&self, php: Minor) -> Option<&Installed> {
        self.installed.iter().find(|i| php.matches(&i.version))
    }

    /// The release a site with this pin runs on: the active one for no pin
    /// or the active minor, else the newest installed of its minor.
    pub fn serves(&self, pin: Option<Minor>) -> Option<String> {
        match pin {
            None => self.active.clone(),
            Some(m) if Some(m) == self.active_minor() => self.active.clone(),
            Some(m) => self.newest(m).map(|i| i.version.clone()),
        }
    }

    /// The minor versions a site can pick, newest first: the installed
    /// ones plus the active one, each with the release it would run.
    pub fn choices(&self) -> Vec<(Minor, String)> {
        let mut out: Vec<(Minor, String)> = Vec::new();
        let active = self.active_minor().zip(self.active.clone());
        for (m, v) in active.into_iter().chain(
            self.installed
                .iter()
                .filter_map(|i| Minor::parse(&i.version).map(|m| (m, i.version.clone()))),
        ) {
            if !out.iter().any(|(o, _)| *o == m) {
                out.push((m, v));
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.0));
        out
    }

    /// The pools to run besides the default one: one per pinned minor
    /// version other than the active one.
    pub fn pools(&self) -> Vec<Pool> {
        let active = self.active_minor();
        self.pins
            .iter()
            .filter(|(m, _)| Some(**m) != active)
            .map(|(&php, sites)| {
                let found = self.newest(php);
                Pool {
                    php,
                    version: found.map(|i| i.version.clone()),
                    dir: found.map(|i| i.path.clone()),
                    ports: php.ports(self.workers),
                    sites: sites.clone(),
                }
            })
            .collect()
    }

    /// The minor versions `php-upstream.conf` defines an upstream for:
    /// every installed or pinned one and the active one, so a site config
    /// naming one always loads.
    fn upstream_minors(&self) -> Vec<Minor> {
        let mut all: Vec<Minor> = self
            .installed
            .iter()
            .filter_map(|i| Minor::parse(&i.version))
            .chain(self.pins.keys().copied())
            .chain(self.active_minor())
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// `php-upstream.conf`: `php_backend` (the default pool), then one
    /// upstream per minor version.
    pub fn upstream_conf(&self) -> String {
        let default_ports = pool_ports(PHP_BASE_PORT, self.workers);
        let mut s = crate::service::nginx_conf::php_upstream(
            LISTEN_ADDRESS,
            PHP_BASE_PORT,
            u16::try_from(default_ports.len()).unwrap_or(1),
        );
        let active = self.active_minor();
        for m in self.upstream_minors() {
            let (note, ports) = if Some(m) == active {
                (
                    "the active version: php_backend's workers",
                    default_ports.clone(),
                )
            } else {
                ("its own pool", m.ports(self.workers))
            };
            s.push_str(&format!(
                "\n# PHP {m} ({note})\nupstream {} {{\n",
                m.upstream()
            ));
            for p in ports {
                s.push_str(&format!("\tserver {LISTEN_ADDRESS}:{p};\n"));
            }
            s.push_str("}\n");
        }
        s
    }
}

/// Check a pin before a site gets it: the minor version must be installed
/// (or active). Returns the release it would run.
pub fn require_installed(plan: &Plan, php: Minor) -> Result<String> {
    plan.serves(Some(php)).ok_or_else(|| {
        let installed: Vec<String> = plan.choices().iter().map(|(m, _)| m.to_string()).collect();
        let mut err = Error::new(format!("PHP {php} is not installed."));
        if !installed.is_empty() {
            err.message
                .push_str(&format!(" Installed: {}.", installed.join(", ")));
        }
        err.hint(format!(
            "Install it without changing the active version: wsv stack install php --version {php} --no-activate"
        ))
    })
}

/// Whether `dir` is one of PHP's versioned folders (pools run from them).
pub fn in_versioned_folder(plan: &Plan, path: &Path) -> bool {
    plan.installed
        .iter()
        .any(|i| crate::process::is_path_inside(path, &i.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(v: &str) -> Installed {
        Installed {
            version: v.into(),
            path: PathBuf::from(format!("C:/tools/php/php-{v}")),
        }
    }

    fn plan(active: &str, inst: &[&str], pins: &[(&str, &[&str])]) -> Plan {
        Plan {
            active: Some(active.into()),
            installed: inst.iter().map(|v| installed(v)).collect(),
            pins: pins
                .iter()
                .map(|(m, s)| {
                    (
                        Minor::parse(m).unwrap(),
                        s.iter().map(|x| (*x).to_owned()).collect(),
                    )
                })
                .collect(),
            workers: 2,
        }
    }

    #[test]
    fn minors() {
        let m = Minor::parse("8.3").unwrap();
        assert_eq!(m, Minor { major: 8, minor: 3 });
        assert_eq!(Minor::parse("8.3.37"), Some(m));
        assert_eq!(m.to_string(), "8.3");
        assert_eq!(m.upstream(), "php_8_3");
        assert_eq!(m.base_port(), 18300);
        assert_eq!(Minor::parse("7.4").unwrap().base_port(), 17400);
        assert_eq!(Minor::parse("9.9").unwrap().base_port(), 19900);
        for bad in ["8", "", "8.", "x.3", "4.4", "10.0", "8.10", "8.3-rc"] {
            assert_eq!(Minor::parse(bad), None, "{bad}");
        }
        assert!(m.matches("8.3.0") && !m.matches("8.30.1") && !m.matches("8.4.1"));
        assert_eq!(serde_json::to_string(&m).unwrap(), "\"8.3\"");
    }

    #[test]
    fn pools_skip_the_active_minor() {
        let p = plan(
            "8.6.0",
            &["8.6.0", "8.4.28", "8.4.21", "8.3.37"],
            &[("8.4", &["a", "b"]), ("8.6", &["c"]), ("8.2", &["d"])],
        );
        let pools = p.pools();
        assert_eq!(pools.len(), 2);
        assert_eq!(pools[0].php.to_string(), "8.2");
        assert_eq!(pools[0].version, None);
        assert_eq!(pools[1].version.as_deref(), Some("8.4.28"));
        assert_eq!(pools[1].sites, ["a", "b"]);
        assert_eq!(p.serves(None).as_deref(), Some("8.6.0"));
        assert_eq!(p.serves(Minor::parse("8.6")).as_deref(), Some("8.6.0"));
        assert_eq!(p.serves(Minor::parse("8.4")).as_deref(), Some("8.4.28"));
        assert_eq!(p.serves(Minor::parse("8.2")), None);
        let choices: Vec<String> = p
            .choices()
            .iter()
            .map(|(m, v)| format!("{m}={v}"))
            .collect();
        assert_eq!(choices, ["8.6=8.6.0", "8.4=8.4.28", "8.3=8.3.37"]);
        assert!(require_installed(&p, Minor::parse("8.3").unwrap()).is_ok());
        let err = require_installed(&p, Minor::parse("8.2").unwrap()).unwrap_err();
        assert!(err.hint.unwrap().contains("--version 8.2 --no-activate"));
    }

    #[test]
    fn upstreams_map_versions() {
        let p = plan("8.6.0", &["8.6.0", "8.3.37"], &[("8.2", &["d"])]);
        let conf = p.upstream_conf();
        let (default_block, rest) = conf.split_once("\n# PHP 8.2").unwrap();
        assert!(default_block.starts_with("# Generated by wsv"));
        assert!(default_block.contains("upstream php_backend {"));
        let first = if platform::PHP_FPM {
            "\tserver 127.0.0.1:18200;\n}"
        } else {
            "\tserver 127.0.0.1:18200;\n\tserver 127.0.0.1:18201;\n}"
        };
        assert!(rest.starts_with(&format!(" (its own pool)\nupstream php_8_2 {{\n{first}")));
        assert!(
            conf.contains(
                "# PHP 8.3 (its own pool)\nupstream php_8_3 {\n\tserver 127.0.0.1:18300;"
            )
        );
        assert!(conf.contains(
            "# PHP 8.6 (the active version: php_backend's workers)\nupstream php_8_6 {\n\tserver 127.0.0.1:9000;"
        ));
        // Nothing installed beyond the active version, nothing pinned
        let bare = plan("8.6.0", &[], &[]).upstream_conf();
        assert_eq!(bare.matches("upstream ").count(), 2);
    }
}
