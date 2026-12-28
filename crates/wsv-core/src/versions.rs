//! Installed versions of a stack: listing them and switching the active one.
//! Reference: `src/commands/stack/{list,use}.js`, `src/utils/stack-version-util.js`.
//!
//! Layout under a stack's base folder (e.g. `C:/tools/php`):
//! - `php-8.4.28/`: a pristine, version-specific folder (what the zip held)
//! - `php-default/`: the active install, a copy of one of those plus the
//!   user's config/data, marked with `.wsv-version`
//! - `php-default.bak-<UTC stamp>/`: the previous active install, kept after a switch

use crate::catalog::Catalog;
use crate::config::Config;
use crate::error::{Error, Result};
use crate::fsutil::{self, posix};
use crate::install::{self, preserved_items};
use crate::service::{Reporter, ServiceKind, VERSION_FILE, read_version_marker};
use crate::version;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// A versioned folder that holds the stack's executable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Installed {
    pub version: String,
    pub path: PathBuf,
}

/// `<base>/<stack>-<version>`, e.g. `C:/tools/php/php-8.4.28`.
pub fn versioned_path(base: &Path, kind: ServiceKind, version: &str) -> PathBuf {
    base.join(format!("{}-{version}", kind.id()))
}

/// The main executable, relative to an install folder. A versioned folder
/// only counts as installed if it exists.
pub fn stack_executable(kind: ServiceKind) -> PathBuf {
    kind.def().marker_path()
}

/// The version in a folder name like `php-8.4.28`.
fn folder_version(kind: ServiceKind, name: &str) -> Option<&str> {
    let v = name.strip_prefix(kind.id())?.strip_prefix('-')?;
    version::is_valid(v).then_some(v)
}

/// The stack's versioned folders that hold its executable, newest first.
pub fn installed_versions(kind: ServiceKind, base: &Path) -> Vec<Installed> {
    let Ok(entries) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let exe = stack_executable(kind);
    let mut found: Vec<Installed> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name();
            let v = folder_version(kind, name.to_str()?)?.to_owned();
            let path = e.path();
            path.join(&exe)
                .is_file()
                .then_some(Installed { version: v, path })
        })
        .collect();
    found.sort_by(|a, b| version::compare(&b.version, &a.version));
    found
}

// ---------------------------------------------------------------------------
// list

#[derive(Debug, Clone, Serialize)]
pub struct VersionEntry {
    pub version: String,
    /// A versioned folder with this version exists.
    pub installed: bool,
    /// The catalog can download it.
    pub in_catalog: bool,
    /// The catalog's default release.
    pub default: bool,
    /// It is the active (`-default`) install.
    pub active: bool,
    /// The installed folder is a copy of the system's program (`--system`).
    pub system_copy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveState {
    /// No `-default` folder.
    None,
    /// A `-default` folder without a `.wsv-version` marker.
    Unknown,
    /// The active version is one of `versions`.
    Listed,
    /// The active version has no versioned folder and isn't in the catalog.
    Unlisted,
}

#[derive(Debug, Clone, Serialize)]
pub struct StackVersions {
    pub stack: ServiceKind,
    pub name: &'static str,
    pub base_path: PathBuf,
    pub install_path: PathBuf,
    pub active: Option<String>,
    pub active_state: ActiveState,
    /// The catalog's default release for this platform (`None`: no build here).
    pub default: Option<String>,
    /// The system's copy can be used instead (`install --system`).
    pub system: bool,
    /// Catalog releases and installed versions, newest first.
    pub versions: Vec<VersionEntry>,
}

/// Catalog releases and installed versions of a stack.
pub fn list(cfg: &Config, catalog: &Catalog, kind: ServiceKind) -> StackVersions {
    let paths = cfg.stack(kind);
    let installed = installed_versions(kind, &paths.base);
    let stack = catalog.stack(kind);
    let active = read_version_marker(&paths.install);

    let mut all: Vec<&str> = stack
        .releases
        .iter()
        .map(|r| r.version.as_str())
        .chain(installed.iter().map(|i| i.version.as_str()))
        .collect();
    all.sort_by(|a, b| version::compare(b, a).then_with(|| b.cmp(a)));
    all.dedup();

    let versions: Vec<VersionEntry> = all
        .into_iter()
        .map(|v| VersionEntry {
            version: v.to_owned(),
            installed: installed.iter().any(|i| i.version == v),
            in_catalog: stack.releases.iter().any(|r| r.version == v),
            default: stack.default.as_ref().is_some_and(|d| d.version == v),
            active: active.as_deref() == Some(v),
            system_copy: installed
                .iter()
                .any(|i| i.version == v && install::system::is_system_copy(&i.path)),
        })
        .collect();

    let active_state = match &active {
        _ if !paths.install.exists() => ActiveState::None,
        None => ActiveState::Unknown,
        Some(a) if versions.iter().any(|e| &e.version == a) => ActiveState::Listed,
        Some(_) => ActiveState::Unlisted,
    };
    StackVersions {
        stack: kind,
        name: kind.stack_name(),
        base_path: paths.base.clone(),
        install_path: paths.install.clone(),
        active,
        active_state,
        default: stack.default.as_ref().map(|d| d.version.clone()),
        system: stack.system.is_some(),
        versions,
    }
}

// ---------------------------------------------------------------------------
// use

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UseAction {
    Switched,
    AlreadyActive,
}

#[derive(Debug, Clone, Serialize)]
pub struct UseReport {
    pub stack: ServiceKind,
    pub action: UseAction,
    pub version: String,
    pub previous: Option<String>,
    pub install_path: PathBuf,
    /// The previous `-default` folder, if it was kept.
    pub backup: Option<PathBuf>,
    pub message: String,
    pub notes: Vec<String>,
}

/// Make an installed version the active `-default` install, without
/// downloading anything: backup, config/data carry-over, rollback on
/// failure, stop/start, like `install`.
///
/// `spec` is exact ("8.4.28") or a prefix ("8.4", newest installed match);
/// `None` means the catalog's default version.
pub fn use_version(
    cfg: &Config,
    catalog: &Catalog,
    kind: ServiceKind,
    spec: Option<&str>,
    r: &dyn Reporter,
) -> Result<UseReport> {
    let paths = cfg.stack(kind);
    let name = kind.stack_name();
    let id = kind.id();
    let installed = installed_versions(kind, &paths.base);
    // No version given: the catalog default, else (no build for this
    // platform) the newest installed one.
    let fallback = catalog
        .stack(kind)
        .default
        .as_ref()
        .map(|d| d.version.as_str())
        .or_else(|| installed.first().map(|i| i.version.as_str()));
    let Some(spec) = spec.or(fallback) else {
        return Err(Error::new(format!(
            "No {name} version is installed in {}.",
            posix(&paths.base)
        ))
        .hint(format!("Install one with: wsv stack install {id}")));
    };
    if !version::is_valid(spec) {
        return Err(Error::new(format!(
            "Invalid version: {spec} (expected e.g. 8.4 or 8.4.28)"
        ))
        .hint(format!("See installed versions: wsv stack list {id}")));
    }

    let Some(target) = version::newest_matching(&installed, spec, |i| &i.version) else {
        let err = Error::new(format!(
            "{name} {spec} is not installed in {}.",
            posix(&paths.base)
        ));
        return Err(match catalog.find(kind, spec) {
            Some(rel) => err.hint(format!(
                "Download and activate it with: wsv stack install {id} --version {}",
                rel.version
            )),
            None => err.hint(format!(
                "See installed and available versions: wsv stack list {id}"
            )),
        });
    };

    let current = read_version_marker(&paths.install);
    let report = |action, backup, message, notes| UseReport {
        stack: kind,
        action,
        version: target.version.clone(),
        previous: current.clone(),
        install_path: paths.install.clone(),
        backup,
        message,
        notes,
    };
    if current.as_deref() == Some(target.version.as_str()) {
        return Ok(report(
            UseAction::AlreadyActive,
            None,
            format!("{name} {} is already active.", target.version),
            Vec::new(),
        ));
    }

    install::assert_can_activate(
        cfg,
        kind,
        current.as_deref(),
        &target.version,
        &format!("wsv stack use {id} {}", target.version),
        r,
    )?;
    if catalog
        .stack(kind)
        .releases
        .iter()
        .all(|r| r.version != target.version)
        && !install::system::is_system_copy(&target.path)
    {
        r.warn(&format!(
            "{name} {} is not in the stack catalog (catalog/stacks.json); it may be outdated.",
            target.version
        ));
    }

    r.step(&format!(
        "Switching {name} {} -> {}",
        current.as_deref().unwrap_or("(unknown version)"),
        target.version
    ));
    let activation = install::activate(cfg, kind, &target.version, &target.path, r)?;
    let mut notes = activation.notes;
    let mut backup = activation.backup;
    if let (Some(b), Some(prev)) = (&backup, &current) {
        let previous = versioned_path(&paths.base, kind, prev);
        if prune_backup(kind, b, &previous, r) {
            backup = None;
        }
    }
    if let Some(b) = &backup {
        notes.extend(install::backup_kept_notes(b));
    }
    Ok(report(
        UseAction::Switched,
        backup,
        format!(
            "{name} {} is now active at {}",
            target.version,
            posix(&paths.install)
        ),
        notes,
    ))
}

/// Delete the `-default` backup made by a switch when the previous
/// version's folder holds exactly the same files: the user's config was
/// carried over, so the backup adds nothing. Kept for MySQL (data) and
/// whenever anything differs. Returns whether it was removed.
fn prune_backup(kind: ServiceKind, backup: &Path, previous: &Path, r: &dyn Reporter) -> bool {
    if kind == ServiceKind::Mysql || !previous.exists() {
        return false;
    }
    let mut ignore = preserved_items(kind).to_vec();
    ignore.push(VERSION_FILE);
    match fsutil::is_backup_redundant(backup, previous, &ignore) {
        Err(e) => {
            r.warn(&format!("Could not check the backup: {e}"));
            false
        }
        Ok(false) => {
            r.note(&format!(
                "The backup has files not in {}, so it was kept.",
                posix(previous)
            ));
            false
        }
        Ok(true) => match fsutil::remove_all(backup) {
            Ok(()) => {
                r.note(&format!(
                    "No backup kept: the previous install matched {} (your config was carried over).",
                    posix(previous)
                ));
                true
            }
            Err(e) => {
                r.warn(&format!(
                    "Could not remove the backup {}: {e}",
                    posix(backup)
                ));
                false
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;

    fn sandbox(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wsv-test-{name}-{}", std::process::id()));
        let _ = fsutil::remove_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_php(base: &Path, folder: &str) {
        let dir = base.join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(stack_executable(ServiceKind::Php)), "").unwrap();
    }

    #[test]
    fn folder_versions() {
        assert_eq!(
            folder_version(ServiceKind::Php, "php-8.4.28"),
            Some("8.4.28")
        );
        assert_eq!(folder_version(ServiceKind::Php, "php-default"), None);
        assert_eq!(folder_version(ServiceKind::Php, "php-8.4.28.bak"), None);
        assert_eq!(folder_version(ServiceKind::Php, "nginx-1.2"), None);
        assert_eq!(folder_version(ServiceKind::Php, "php8.4"), None);
    }

    #[test]
    fn lists_installed_and_catalog_versions() {
        let base = sandbox("versions");
        fake_php(&base, "php-8.4.3");
        fake_php(&base, "php-8.4.28");
        fake_php(&base, "php-7.4.1");
        fs::create_dir_all(base.join("php-8.3.1")).unwrap(); // no php.exe
        fake_php(&base, "php-default");
        fs::write(base.join("php-default").join(VERSION_FILE), "8.4.28\n").unwrap();

        let found: Vec<String> = installed_versions(ServiceKind::Php, &base)
            .into_iter()
            .map(|i| i.version)
            .collect();
        assert_eq!(found, ["8.4.28", "8.4.3", "7.4.1"]);

        let base_str = base.to_string_lossy().into_owned();
        let cfg = Config::from_lookup(HashMap::new(), |k| {
            (k == "PHP_PATH").then(|| base_str.clone())
        });
        let catalog = Catalog::embedded().unwrap();
        let list = list(&cfg, &catalog, ServiceKind::Php);
        assert_eq!(list.active.as_deref(), Some("8.4.28"));
        assert_eq!(list.active_state, ActiveState::Listed);
        let v74 = list.versions.iter().find(|v| v.version == "7.4.1").unwrap();
        assert!(v74.installed && !v74.in_catalog && !v74.active);
        let default = list.versions.iter().find(|v| v.default).unwrap();
        assert_eq!(
            Some(&default.version),
            catalog
                .stack(ServiceKind::Php)
                .default
                .as_ref()
                .map(|d| &d.version)
        );
        // Newest first, no duplicates
        let all: Vec<&str> = list.versions.iter().map(|v| v.version.as_str()).collect();
        let mut sorted = all.clone();
        sorted.sort_by(|a, b| version::compare(b, a));
        sorted.dedup();
        assert_eq!(all, sorted);

        fsutil::remove_all(&base).unwrap();
    }
}
