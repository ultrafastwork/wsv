//! The stack catalog (`catalog/stacks.json`): which releases can be installed,
//! from where, and their SHA-256. It is the trust anchor for downloads.
//!
//! Parsed only by commands that need it, so `status` and friends never pay for it.
//!
//! Schema 2:
//!
//! ```json
//! { "schema": 2,
//!   "php": {
//!     "default": "8.6.0",
//!     "system": { "linux": { "paths": ["/usr/sbin/nginx"], "version_args": ["-v"],
//!                            "packages": { "apt": "nginx" } } },
//!     "versions": [
//!       { "version": "8.6.0",
//!         "builds": {
//!           "windows-x86_64": { "url": "https://...", "sha256": "..." },
//!           "linux-x86_64": [ { "url": "...", "sha256": "..." }, { "url": "...", "sha256": "..." } ] } } ] } }
//! ```
//!
//! A build is one archive or several, extracted into the same folder. A
//! stack's releases on this machine are the versions with a build for its
//! platform (`<os>-<cpu>`); its default is `default` if that has a build
//! here, else the newest one that does. `system` says how to use a copy
//! installed by the OS package manager instead (Nginx, Redis and Valkey on Linux).

use crate::error::{Error, Result};
use crate::service::ServiceKind;
use crate::version;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// The catalog shipped with this build (`catalog/stacks.json`, embedded at compile time).
pub const EMBEDDED: &str = include_str!("../../../catalog/stacks.json");

/// The catalog format this build reads.
pub const SCHEMA: u32 = 2;

/// Platforms a build may be listed for.
pub const PLATFORMS: [&str; 6] = [
    "windows-x86_64",
    "windows-aarch64",
    "linux-x86_64",
    "linux-aarch64",
    "macos-x86_64",
    "macos-aarch64",
];

/// Operating systems a system install may be described for.
pub const SYSTEM_OSES: [&str; 2] = ["linux", "macos"];

/// Placeholder in a system file's source for the program's package prefix.
pub const SYSTEM_PREFIX: &str = "{prefix}";

/// This machine's platform key, e.g. `windows-x86_64`.
pub fn current_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// One downloadable archive.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub url: String,
    pub sha256: String,
}

/// A release for this platform.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Extracted in order into the same folder.
    pub archives: Vec<Archive>,
}

/// How to use a copy installed by the system's package manager.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SystemSource {
    /// Where the program usually is; else it is looked up on `PATH`.
    #[serde(default)]
    pub paths: Vec<String>,
    /// Arguments that make the program print its version.
    pub version_args: Vec<String>,
    /// Package name per package manager (`apt`, `dnf`, `pacman`, `zypper`,
    /// `apk`, `brew`), for the install hint.
    #[serde(default)]
    pub packages: BTreeMap<String, String>,
    /// Files from the package copied next to the program (e.g. Nginx's
    /// `mime.types`).
    #[serde(default)]
    pub copy: Vec<SystemFile>,
    /// Folders created in the copy (relative).
    #[serde(default)]
    pub dirs: Vec<String>,
}

/// A file a system install needs besides its program.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SystemFile {
    /// Absolute path on the system, or one starting with `{prefix}`: the
    /// package manager's prefix the program was found under (Homebrew:
    /// `/opt/homebrew` or `/usr/local`).
    pub from: String,
    /// Relative to the install folder.
    pub to: String,
    /// Skip it if it's missing.
    #[serde(default)]
    pub optional: bool,
}

/// Where a stack's newest releases are announced, for `wsv stack outdated`:
/// a page whose text names each release as `pattern` with `{version}` in it
/// (`nginx-{version}.zip` on nginx.org's download page).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Upstream {
    /// An HTTPS page or feed.
    pub url: String,
    /// The text around each version: exactly one `{version}`.
    pub pattern: String,
    /// The OSes whose builds come from this source (all, if empty).
    #[serde(default)]
    pub os: Vec<String>,
    /// Whether a newer branch than the catalog's counts (PHP 8.7 for a
    /// catalog of 8.6); `false` follows only the branches listed (MySQL's
    /// LTS lines, not its innovation releases).
    #[serde(default = "yes")]
    pub branches: bool,
    /// How many leading parts of a version make its branch: 2 (the
    /// default) for PHP 8.5 or MySQL 8.4, 1 where every minor release is a
    /// plain update (Nginx mainline, Redis 8, Mailpit 1).
    #[serde(default = "two")]
    pub branch_parts: usize,
}

fn yes() -> bool {
    true
}

fn two() -> usize {
    2
}

/// The OSes an upstream source may be limited to.
pub const UPSTREAM_OSES: [&str; 3] = ["windows", "linux", "macos"];

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum RawBuild {
    One(Archive),
    Many(Vec<Archive>),
}

impl RawBuild {
    fn into_archives(self) -> Vec<Archive> {
        match self {
            Self::One(a) => vec![a],
            Self::Many(v) => v,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRelease {
    version: String,
    builds: BTreeMap<String, RawBuild>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStack {
    default: Option<String>,
    #[serde(default)]
    system: BTreeMap<String, SystemSource>,
    #[serde(default)]
    versions: Vec<RawRelease>,
    #[serde(default)]
    upstream: Vec<Upstream>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StackReleases {
    /// The release installed when no version is given (`None`: no build
    /// for this platform).
    pub default: Option<Release>,
    /// Releases with a build for this platform, newest first.
    pub releases: Vec<Release>,
    /// The system install for this OS, if the catalog describes one.
    pub system: Option<SystemSource>,
    /// Where this OS's builds are released, if the catalog says.
    pub upstream: Option<Upstream>,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    platform: String,
    stacks: BTreeMap<String, StackReleases>,
}

impl Catalog {
    /// Parse and validate the embedded catalog for this machine.
    pub fn embedded() -> Result<Self> {
        Self::parse(EMBEDDED)
    }

    /// Parse and validate a catalog for this machine.
    pub fn parse(json: &str) -> Result<Self> {
        Self::parse_for(json, &current_platform())
    }

    /// Parse and validate a catalog, keeping the releases of `platform`.
    /// Every malformed entry (for any platform) is an error: an install must
    /// never fall back to an unchecked URL or hash.
    pub fn parse_for(json: &str, platform: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct Raw {
            schema: u32,
            #[serde(flatten)]
            stacks: BTreeMap<String, RawStack>,
        }
        let raw: Raw = serde_json::from_str(json)
            .map_err(|e| Error::new(format!("stacks.json is not valid: {e}")))?;
        if raw.schema != SCHEMA {
            return Err(Error::new(format!(
                "stacks.json has schema {}, but this wsv reads schema {SCHEMA}.",
                raw.schema
            )));
        }
        let os = platform.split('-').next().unwrap_or_default();
        let mut stacks = BTreeMap::new();
        for (name, entry) in raw.stacks {
            if name.parse::<ServiceKind>().is_err() {
                return Err(Error::new(format!(
                    "stacks.json: unknown stack \"{name}\"."
                )));
            }
            stacks.insert(name.clone(), validate(&name, entry, platform, os)?);
        }
        for kind in ServiceKind::ALL {
            if !stacks.contains_key(kind.id()) {
                return Err(Error::new(format!(
                    "stacks.json has no \"{}\" entry.",
                    kind.id()
                )));
            }
        }
        Ok(Self {
            platform: platform.to_owned(),
            stacks,
        })
    }

    /// The platform this catalog was read for, e.g. `linux-x86_64`.
    pub fn platform(&self) -> &str {
        &self.platform
    }

    pub fn stack(&self, kind: ServiceKind) -> &StackReleases {
        // parse() guarantees every ServiceKind is present
        &self.stacks[kind.id()]
    }

    /// The newest release matching a spec ("8.4" → newest 8.4.x).
    pub fn find(&self, kind: ServiceKind, spec: &str) -> Option<&Release> {
        version::newest_matching(&self.stack(kind).releases, spec, |r| &r.version)
    }
}

/// An absolute path, or one under the program's package prefix
/// (`{prefix}/etc/nginx/mime.types`), without `..`.
fn is_system_source(from: &str) -> bool {
    let rest = from.strip_prefix(SYSTEM_PREFIX).unwrap_or(from);
    rest.starts_with('/') && !rest.split('/').any(|part| part == "..")
}

fn validate(stack: &str, entry: RawStack, platform: &str, os: &str) -> Result<StackReleases> {
    let err = |msg: String| Error::new(format!("stacks.json: {msg}"));
    let mut seen = HashSet::new();
    for r in &entry.versions {
        if !version::is_valid(&r.version) {
            return Err(err(format!("invalid {stack} version \"{}\".", r.version)));
        }
        if !seen.insert(r.version.as_str()) {
            return Err(err(format!("duplicate {stack} version \"{}\".", r.version)));
        }
        if r.builds.is_empty() {
            return Err(err(format!("{stack} {} has no builds.", r.version)));
        }
        for (key, build) in &r.builds {
            if !PLATFORMS.contains(&key.as_str()) {
                return Err(err(format!(
                    "{stack} {}: unknown platform \"{key}\" (expected one of {}).",
                    r.version,
                    PLATFORMS.join(", ")
                )));
            }
            let archives = match build {
                RawBuild::One(a) => std::slice::from_ref(a),
                RawBuild::Many(v) => v.as_slice(),
            };
            if archives.is_empty() {
                return Err(err(format!("{stack} {} {key} has no archives.", r.version)));
            }
            for a in archives {
                if !is_https_url(&a.url) {
                    return Err(err(format!(
                        "{stack} {} {key} url must be HTTPS.",
                        r.version
                    )));
                }
                if !is_sha256_hex(&a.sha256) {
                    return Err(err(format!(
                        "{stack} {} {key} sha256 must be 64 lowercase hex characters.",
                        r.version
                    )));
                }
            }
        }
    }
    let Some(default) = entry.default.as_deref() else {
        return Err(err(format!("\"{stack}\" has no default version.")));
    };
    if !seen.contains(default) {
        return Err(err(format!(
            "\"{stack}\" has no release matching its default version."
        )));
    }
    for (key, sys) in &entry.system {
        if !SYSTEM_OSES.contains(&key.as_str()) {
            return Err(err(format!(
                "{stack} system: unknown OS \"{key}\" (expected one of {}).",
                SYSTEM_OSES.join(", ")
            )));
        }
        let safe_rel = |p: &str| {
            !p.is_empty()
                && !p.starts_with('/')
                && p.split('/').all(|part| !part.is_empty() && part != "..")
        };
        if sys.version_args.is_empty()
            || sys.paths.iter().any(|p| !p.starts_with('/'))
            || sys
                .copy
                .iter()
                .any(|f| !is_system_source(&f.from) || !safe_rel(&f.to))
            || sys.dirs.iter().any(|d| !safe_rel(d))
        {
            return Err(err(format!(
                "{stack} system {key}: needs version_args, absolute paths and sources, and relative targets inside the install."
            )));
        }
    }

    for u in &entry.upstream {
        if !is_https_url(&u.url)
            || u.pattern.matches("{version}").count() != 1
            || u.pattern.starts_with("{version}")
            || !(1..=3).contains(&u.branch_parts)
            || u.os.iter().any(|o| !UPSTREAM_OSES.contains(&o.as_str()))
        {
            return Err(err(format!(
                "{stack} upstream: needs an HTTPS url, a pattern with text before its one {{version}}, branch_parts 1 to 3, and OSes among {}.",
                UPSTREAM_OSES.join(", ")
            )));
        }
    }
    let upstream = entry
        .upstream
        .into_iter()
        .find(|u| u.os.is_empty() || u.os.iter().any(|o| o == os));

    let mut releases: Vec<Release> = entry
        .versions
        .into_iter()
        .filter_map(|mut r| {
            let build = r.builds.remove(platform)?;
            Some(Release {
                version: r.version,
                archives: build.into_archives(),
            })
        })
        .collect();
    releases.sort_by(|a, b| version::compare(&b.version, &a.version));
    let default = releases
        .iter()
        .find(|r| r.version == default)
        .or_else(|| releases.first())
        .cloned();
    let mut system = entry.system;
    Ok(StackReleases {
        default,
        releases,
        system: system.remove(os),
        upstream,
    })
}

fn is_https_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
        && !host.contains('@')
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "fbb1501009be34655cc238d460714cf20391b639013f4c73859813d7938783fd";
    const WIN: &str = "windows-x86_64";
    const LINUX: &str = "linux-x86_64";

    fn one(v: &str) -> String {
        format!(
            r#"{{ "default": "{v}", "versions": [{{ "version": "{v}", "builds": {{ "{WIN}": {{ "url": "https://x.org/a.zip", "sha256": "{SHA}" }} }} }}] }}"#
        )
    }

    fn catalog(php: &str) -> String {
        format!(
            r#"{{ "schema": 2,
                "nginx": {nginx},
                "mysql": {mysql},
                "redis": {redis},
                "valkey": {valkey},
                "mailpit": {mailpit},
                "php": {php}
            }}"#,
            nginx = one("1.0"),
            mysql = one("8.4.1"),
            redis = one("8.0.0"),
            valkey = one("9.0.0"),
            mailpit = one("1.0.0"),
        )
    }

    /// (platform, url, sha256)
    type Build<'a> = (&'a str, &'a str, &'a str);

    /// A PHP entry: (version, builds).
    fn php(default: &str, versions: &[(&str, &[Build<'_>])]) -> String {
        let items: Vec<String> = versions
            .iter()
            .map(|(v, builds)| {
                let b: Vec<String> = builds
                    .iter()
                    .map(|(p, u, s)| format!(r#""{p}": {{ "url": "{u}", "sha256": "{s}" }}"#))
                    .collect();
                format!(r#"{{ "version": "{v}", "builds": {{ {} }} }}"#, b.join(","))
            })
            .collect();
        format!(
            r#"{{ "default": "{default}", "versions": [{}] }}"#,
            items.join(",")
        )
    }

    #[test]
    fn embedded_catalog_is_valid_everywhere() {
        for platform in PLATFORMS {
            let c = Catalog::parse_for(EMBEDDED, platform).unwrap();
            for kind in ServiceKind::ALL {
                let s = c.stack(kind);
                if let Some(d) = &s.default {
                    assert!(s.releases.contains(d));
                }
            }
        }
        // Windows has a build of everything; Linux has a build or a system install.
        let c = Catalog::parse_for(EMBEDDED, WIN).unwrap();
        assert!(
            ServiceKind::ALL
                .iter()
                .all(|&k| c.stack(k).default.is_some())
        );
        // Linux and macOS have a build or a system install (Homebrew).
        for platform in [
            "linux-x86_64",
            "linux-aarch64",
            "macos-x86_64",
            "macos-aarch64",
        ] {
            let c = Catalog::parse_for(EMBEDDED, platform).unwrap();
            for kind in ServiceKind::ALL {
                let s = c.stack(kind);
                assert!(
                    s.default.is_some() || s.system.is_some(),
                    "{kind} on {platform}"
                );
            }
        }
        // Oracle's last Intel macOS build of MySQL 8.4 is 8.4.11; Apple
        // silicon and the other platforms get the newest.
        let mysql = |platform: &str| {
            let c = Catalog::parse_for(EMBEDDED, platform).unwrap();
            let s = c.stack(ServiceKind::Mysql);
            (
                s.default.as_ref().map(|r| r.version.clone()),
                s.releases.iter().any(|r| r.version.starts_with("9.7.")),
            )
        };
        // 9.7 is there to choose, never the default.
        assert_eq!(mysql("macos-x86_64"), (Some("8.4.11".into()), false));
        assert_eq!(mysql("macos-aarch64").0, Some("8.4.13.1".into()));
        assert_eq!(mysql(WIN), (Some("8.4.13.1".into()), true));
    }

    #[test]
    fn system_sources() {
        assert!(is_system_source("/etc/nginx/mime.types"));
        assert!(is_system_source("{prefix}/etc/nginx/mime.types"));
        assert!(!is_system_source("{prefix}etc/nginx"));
        assert!(!is_system_source("{prefix}/../etc/passwd"));
        assert!(!is_system_source("etc/nginx/mime.types"));
        assert!(!is_system_source("/etc/../root"));
    }

    #[test]
    fn sorts_newest_first_and_finds_by_spec() {
        let json = catalog(&php(
            "8.4.28",
            &[
                ("8.4.3", &[(WIN, "https://x.org/a.zip", SHA)]),
                ("8.5.1", &[(WIN, "https://x.org/b.zip", SHA)]),
                ("8.4.28", &[(WIN, "https://x.org/c.zip", SHA)]),
            ],
        ));
        let c = Catalog::parse_for(&json, WIN).unwrap();
        let versions: Vec<_> = c
            .stack(ServiceKind::Php)
            .releases
            .iter()
            .map(|r| r.version.as_str())
            .collect();
        assert_eq!(versions, ["8.5.1", "8.4.28", "8.4.3"]);
        assert_eq!(c.find(ServiceKind::Php, "8.4").unwrap().version, "8.4.28");
        assert!(c.find(ServiceKind::Php, "7").is_none());
        let d = c.stack(ServiceKind::Php).default.as_ref().unwrap();
        assert_eq!(d.version, "8.4.28");
        assert_eq!(d.archives[0].url, "https://x.org/c.zip");
    }

    #[test]
    fn picks_this_platforms_builds() {
        let json = catalog(&php(
            "8.6.0",
            &[
                ("8.6.0", &[(WIN, "https://x.org/w86.zip", SHA)]),
                (
                    "8.5.8",
                    &[
                        (WIN, "https://x.org/w85.zip", SHA),
                        (LINUX, "https://x.org/l85.tar.gz", SHA),
                    ],
                ),
                ("8.4.9", &[(LINUX, "https://x.org/l84.tar.gz", SHA)]),
            ],
        ));
        let linux = Catalog::parse_for(&json, LINUX).unwrap();
        let s = linux.stack(ServiceKind::Php);
        // The default has no Linux build: the newest Linux one is used.
        assert_eq!(s.default.as_ref().unwrap().version, "8.5.8");
        assert_eq!(s.releases.len(), 2);
        assert!(linux.find(ServiceKind::Php, "8.6").is_none());
        // No Linux build at all
        assert!(linux.stack(ServiceKind::Nginx).default.is_none());
        assert!(linux.stack(ServiceKind::Nginx).releases.is_empty());
        let mac = Catalog::parse_for(&json, "macos-aarch64").unwrap();
        assert!(mac.stack(ServiceKind::Php).default.is_none());
    }

    #[test]
    fn several_archives_and_system_installs() {
        let php = format!(
            r#"{{ "default": "8.5.8",
                 "system": {{ "linux": {{ "paths": ["/usr/sbin/php-fpm"], "version_args": ["-v"], "packages": {{ "apt": "php-fpm" }} }} }},
                 "versions": [{{ "version": "8.5.8", "builds": {{ "{LINUX}": [
                    {{ "url": "https://x.org/cli.tar.gz", "sha256": "{SHA}" }},
                    {{ "url": "https://x.org/fpm.tar.gz", "sha256": "{SHA}" }} ] }} }}] }}"#
        );
        let c = Catalog::parse_for(&catalog(&php), LINUX).unwrap();
        let s = c.stack(ServiceKind::Php);
        assert_eq!(s.default.as_ref().unwrap().archives.len(), 2);
        let sys = s.system.as_ref().unwrap();
        assert_eq!(sys.paths, ["/usr/sbin/php-fpm"]);
        assert_eq!(sys.packages["apt"], "php-fpm");
        // Only the OS it is described for
        let c = Catalog::parse_for(&catalog(&php), "macos-aarch64").unwrap();
        assert!(c.stack(ServiceKind::Php).system.is_none());
    }

    #[test]
    fn rejects_bad_entries() {
        let cases = [
            php("1", &[("1", &[(WIN, "http://x.org/a.zip", SHA)])]),
            php("1", &[("1", &[(WIN, "https://", SHA)])]),
            php("1", &[("1", &[(WIN, "https://user@x.org/a.zip", SHA)])]),
            php(
                "1",
                &[("1", &[(WIN, "https://x.org/a.zip", &SHA.to_uppercase())])],
            ),
            php("1", &[("1", &[(WIN, "https://x.org/a.zip", &SHA[1..])])]),
            php("1", &[("1.x", &[(WIN, "https://x.org/a.zip", SHA)])]),
            php(
                "1",
                &[("1", &[("windows-mips", "https://x.org/a.zip", SHA)])],
            ),
            php("1", &[("1", &[])]),
            php(
                "1",
                &[
                    ("1", &[(WIN, "https://x.org/a.zip", SHA)]),
                    ("1", &[(WIN, "https://x.org/b.zip", SHA)]),
                ],
            ),
            php("2", &[("1", &[(WIN, "https://x.org/a.zip", SHA)])]),
            format!(
                r#"{{ "default": "1", "versions": [{{ "version": "1", "builds": {{ "{WIN}": [] }} }}] }}"#
            ),
            format!(
                r#"{{ "default": "1", "system": {{ "windows": {{ "version_args": ["-v"] }} }}, "versions": [{{ "version": "1", "builds": {{ "{WIN}": {{ "url": "https://x.org/a", "sha256": "{SHA}" }} }} }}] }}"#
            ),
            format!(
                r#"{{ "default": "1", "system": {{ "linux": {{ "paths": ["php"], "version_args": ["-v"] }} }}, "versions": [{{ "version": "1", "builds": {{ "{WIN}": {{ "url": "https://x.org/a", "sha256": "{SHA}" }} }} }}] }}"#
            ),
            format!(
                r#"{{ "default": "1", "versions": [{{ "version": "1", "url": "https://x.org/a", "sha256": "{SHA}" }}] }}"#
            ),
        ];
        for case in cases {
            assert!(
                Catalog::parse_for(&catalog(&case), WIN).is_err(),
                "accepted: {case}"
            );
        }
    }

    #[test]
    fn requires_schema_and_every_stack() {
        let json = format!(
            r#"{{ "schema": 2, "nginx": {{ "default": "1", "versions": [{{ "version": "1", "builds": {{ "{WIN}": {{ "url": "https://x.org/a", "sha256": "{SHA}" }} }} }}] }} }}"#
        );
        assert!(Catalog::parse_for(&json, WIN).is_err());
        let v1 = catalog(&one("1")).replace("\"schema\": 2,", "");
        assert!(Catalog::parse_for(&v1, WIN).is_err());
        let v3 = catalog(&one("1")).replace("\"schema\": 2", "\"schema\": 3");
        assert!(Catalog::parse_for(&v3, WIN).is_err());
        let unknown =
            catalog(&one("1")).replace("\"schema\": 2,", "\"schema\": 2, \"apache\": {},");
        assert!(Catalog::parse_for(&unknown, WIN).is_err());
        assert!(Catalog::parse_for(&catalog(&one("1")), WIN).is_ok());
    }
}
