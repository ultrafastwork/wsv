//! `wsv stack install`: download a catalog release, verify it, extract it
//! into a versioned folder and activate it as `<stack>-default`, keeping the
//! user's config and data, with rollback on failure.
//! Reference: `src/commands/stack/install.js`, `src/utils/archive-util.js`.

mod archive;
pub mod configure;
pub mod download;
mod mysql_upgrade;
pub mod system;

pub use archive::{Format, extract, extract_zip};
use download::download_resumable;
pub use download::{Checksum, download, download_checked, fetch_text, hex};
pub use mysql_upgrade::{UpgradeWarning, upgrade_warning};

use crate::catalog::{Catalog, Release, SystemSource};
use crate::config::{Config, LISTEN_ADDRESS, MYSQL_DEFAULT_PORT};
use crate::error::{Error, Result};
use crate::fsutil::{self, posix};
use crate::platform;
use crate::process::{MYSQLD_EXE, Snapshot};
use crate::service::{
    self, Nginx, Reporter, ServiceKind, VERSION_FILE, ensure_loopback, nginx_conf,
    read_version_marker,
};
use crate::version;
use crate::versions::versioned_path;
use configure::PhpTarget;
use serde::Serialize;
use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// User config/data carried over from the previous `-default` folder.
pub fn preserved_items(kind: ServiceKind) -> &'static [&'static str] {
    kind.def().preserved
}

#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// Catalog release: exact ("8.4.28") or a prefix ("8.4", newest match).
    /// `None` installs the catalog default.
    pub version: Option<String>,
    /// Reinstall or upgrade even if a version is installed, and download again.
    pub force: bool,
    /// Use the copy the OS package manager installed instead of a download
    /// (automatic when the catalog has no build for this platform).
    pub system: bool,
    /// Only download it into its versioned folder: the active version stays
    /// (for PHP: a version sites can be pinned to).
    pub no_activate: bool,
}

/// Where a release comes from.
enum Source<'a> {
    Catalog(&'a Release),
    System(&'a SystemSource, system::Found),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallAction {
    /// Fresh install (no previous `-default`, or one without a version marker).
    Installed,
    Reinstalled,
    Upgraded,
    /// Activated an older version.
    Switched,
    /// Nothing done: this version is already active.
    AlreadyInstalled,
    /// Nothing done: another version is active; `--force` upgrades.
    UpgradeAvailable,
    /// `--no-activate`: downloaded into its versioned folder, not activated.
    Downloaded,
    /// `--no-activate`: its versioned folder was already there.
    AlreadyDownloaded,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallReport {
    pub stack: ServiceKind,
    pub action: InstallAction,
    pub version: String,
    /// The version active before (from `.wsv-version`).
    pub previous: Option<String>,
    pub install_path: PathBuf,
    /// The previous `-default` folder, if one was moved aside.
    pub backup: Option<PathBuf>,
    /// Whether the archive was downloaded (vs. reusing the versioned folder).
    pub downloaded: bool,
    pub message: String,
    pub notes: Vec<String>,
}

/// A catalog release by exact version or prefix ("8.4" = newest 8.4.x).
pub fn resolve_release<'a>(
    catalog: &'a Catalog,
    kind: ServiceKind,
    spec: &str,
) -> Result<&'a Release> {
    version::is_valid(spec)
        .then(|| catalog.find(kind, spec))
        .flatten()
        .ok_or_else(|| {
            let stack = catalog.stack(kind);
            let available: Vec<&str> = stack.releases.iter().map(|r| r.version.as_str()).collect();
            let err = Error::new(format!(
                "{} {spec} is not in the stack catalog (catalog/stacks.json) for {}.",
                kind.stack_name(),
                catalog.platform()
            ));
            match (available.is_empty(), stack.system.is_some()) {
                (false, _) => err.hint(format!("Available: {}", available.join(", "))),
                (true, true) => err.hint(format!(
                    "Use the system's {} instead: wsv stack install {} --system",
                    kind.stack_name(),
                    kind.id()
                )),
                (true, false) => err,
            }
        })
}

/// Pick the release to install: the catalog's, or the system's copy when
/// asked for (or when the catalog has no build for this platform).
fn resolve_source<'a>(
    catalog: &'a Catalog,
    kind: ServiceKind,
    opts: &InstallOptions,
) -> Result<Source<'a>> {
    let stack = catalog.stack(kind);
    let name = kind.stack_name();
    if opts.system || stack.default.is_none() {
        let Some(sys) = &stack.system else {
            return Err(if opts.system {
                Error::new(format!(
                    "wsv can't use a system {name} on this OS ({}).",
                    catalog.platform()
                ))
                .hint(format!(
                    "Install the catalog build: wsv stack install {}",
                    kind.id()
                ))
            } else {
                Error::new(format!(
                    "The stack catalog has no {name} build for {}.",
                    catalog.platform()
                ))
            });
        };
        let found = system::find(kind, sys)?;
        if let Some(spec) = &opts.version
            && version::newest_matching(std::slice::from_ref(&found.version), spec, |v| v).is_none()
        {
            return Err(Error::new(format!(
                "The system's {name} is {}, not {spec}.",
                found.version
            ))
            .hint(format!(
                "Install {name} {spec} with the package manager, or run: wsv stack install {} --system",
                kind.id()
            )));
        }
        return Ok(Source::System(sys, found));
    }
    Ok(Source::Catalog(match &opts.version {
        Some(spec) => resolve_release(catalog, kind, spec)?,
        // Checked above: the catalog has a default for this platform
        None => stack.default.as_ref().expect("default release"),
    }))
}

/// Install (or upgrade to) a catalog release of one stack.
pub fn install(
    cfg: &Config,
    catalog: &Catalog,
    kind: ServiceKind,
    opts: &InstallOptions,
    r: &dyn Reporter,
) -> Result<InstallReport> {
    let paths = cfg.stack(kind);
    let (name, id) = (kind.stack_name(), kind.id());
    let source = resolve_source(catalog, kind, opts)?;
    let version = match &source {
        Source::Catalog(release) => release.version.as_str(),
        Source::System(_, found) => found.version.as_str(),
    };
    let from_system = matches!(source, Source::System(..));
    let versioned = versioned_path(&paths.base, kind, version);
    let previous = read_version_marker(&paths.install);
    let has_install = paths.install.exists();

    let report = |action, message: String, notes: Vec<String>| InstallReport {
        stack: kind,
        action,
        version: version.to_owned(),
        previous: previous.clone(),
        install_path: paths.install.clone(),
        backup: None,
        downloaded: false,
        message,
        notes,
    };

    if opts.no_activate {
        return download_only(cfg, kind, &source, version, &versioned, opts, r);
    }

    // An explicit --version switches to it; a plain install only upgrades with --force.
    if !opts.force && has_install {
        if previous.as_deref() == Some(version) {
            return Ok(report(
                InstallAction::AlreadyInstalled,
                format!(
                    "{name} {version} is already installed at: {}",
                    posix(&paths.install)
                ),
                vec!["Use --force to reinstall.".into()],
            ));
        }
        // MySQL 9.7 while the default stays 8.4: nothing to upgrade to.
        if opts.version.is_none()
            && let Some(p) = previous.as_deref()
            && version::compare(p, version) == Ordering::Greater
        {
            return Ok(InstallReport {
                version: p.to_owned(),
                ..report(
                    InstallAction::AlreadyInstalled,
                    format!("{name} {p} is installed at: {}", posix(&paths.install)),
                    vec![
                        format!("It is newer than the catalog's default ({version})."),
                        format!("Other versions: wsv stack list {id}"),
                    ],
                )
            });
        }
        if opts.version.is_none() {
            let flags = if from_system && opts.system {
                "--system --force"
            } else {
                "--force"
            };
            let mut notes = vec![format!(
                "{name} {version} is available. Upgrade with: wsv stack install {id} {flags}"
            )];
            if catalog.stack(kind).releases.len() > 1 {
                notes.push(format!("Other versions: wsv stack list {id}"));
            }
            return Ok(report(
                InstallAction::UpgradeAvailable,
                format!(
                    "{name} {} is installed at: {}",
                    previous.as_deref().unwrap_or("(unknown version)"),
                    posix(&paths.install)
                ),
                notes,
            ));
        }
    }

    let retry = if opts.version.is_some() {
        format!("wsv stack install {id} --version {version}")
    } else {
        format!("wsv stack install {id} --force")
    };
    assert_can_activate(cfg, kind, previous.as_deref(), version, &retry, r)?;

    let action = match previous.as_deref() {
        Some(p) if has_install => match version::compare(version, p) {
            Ordering::Equal => InstallAction::Reinstalled,
            Ordering::Greater => InstallAction::Upgraded,
            Ordering::Less => InstallAction::Switched,
        },
        _ => InstallAction::Installed,
    };
    r.step(&match (action, previous.as_deref()) {
        (InstallAction::Installed, _) | (_, None) => format!("Installing {name} {version}"),
        (InstallAction::Reinstalled, _) => format!("Reinstalling {name} {version}"),
        (InstallAction::Upgraded, Some(p)) => format!("Upgrading {name} {p} -> {version}"),
        (_, Some(p)) => format!("Switching {name} {p} -> {version}"),
    });

    fs::create_dir_all(&paths.base).map_err(|e| {
        Error::new(format!(
            "Failed to create directory {}: {e}",
            paths.base.display()
        ))
    })?;

    // Download and extract (or copy from the system), unless this version is
    // already there from the same source (--force fetches it again).
    let reusable = !opts.force
        && read_version_marker(&versioned).as_deref() == Some(version)
        && system::is_system_copy(&versioned) == from_system;
    let downloaded = match &source {
        _ if reusable => {
            r.note(&format!("Using already-downloaded {}", posix(&versioned)));
            false
        }
        Source::Catalog(release) => {
            for a in &release.archives {
                r.note(&format!("Download URL: {}", a.url));
            }
            download_release(kind, release, &versioned, r)?;
            true
        }
        Source::System(sys, found) => {
            system::copy_into(kind, sys, found, &versioned, r)?;
            false
        }
    };

    let activation = activate(cfg, kind, version, &versioned, r)?;
    let mut notes = activation.notes;
    if let Some(b) = &activation.backup {
        notes.extend(backup_kept_notes(b));
    }
    notes.extend(post_install_notes(cfg, kind, activation.backup.is_some()));
    Ok(InstallReport {
        action,
        backup: activation.backup,
        downloaded,
        notes,
        ..report(
            action,
            format!(
                "{name} {version} is now active at {}",
                posix(&paths.install)
            ),
            Vec::new(),
        )
    })
}

/// `install --no-activate`: fetch the release into its versioned folder and
/// leave the active install alone.
fn download_only(
    cfg: &Config,
    kind: ServiceKind,
    source: &Source<'_>,
    version: &str,
    versioned: &Path,
    opts: &InstallOptions,
    r: &dyn Reporter,
) -> Result<InstallReport> {
    let paths = cfg.stack(kind);
    let (name, id) = (kind.stack_name(), kind.id());
    let from_system = matches!(source, Source::System(..));
    let previous = read_version_marker(&paths.install);
    let reusable = !opts.force
        && read_version_marker(versioned).as_deref() == Some(version)
        && system::is_system_copy(versioned) == from_system;
    let mut notes = Vec::new();
    match previous.as_deref() {
        Some(active) if active != version => {
            notes.push(format!("The active version stays {name} {active}."))
        }
        Some(_) => {}
        None => notes.push(format!("Activate it with: wsv stack use {id} {version}")),
    }
    if kind == ServiceKind::Php {
        notes.push(format!(
            "Pin a site to it: wsv site php <name> {}",
            crate::service::php_pool::Minor::parse(version)
                .map_or_else(|| version.to_owned(), |m| m.to_string())
        ));
    }
    let report = |action, downloaded, message| InstallReport {
        stack: kind,
        action,
        version: version.to_owned(),
        previous: previous.clone(),
        install_path: versioned.to_path_buf(),
        backup: None,
        downloaded,
        message,
        notes: notes.clone(),
    };
    if reusable {
        return Ok(report(
            InstallAction::AlreadyDownloaded,
            false,
            format!(
                "{name} {version} is already installed at: {}",
                posix(versioned)
            ),
        ));
    }
    r.step(&format!("Downloading {name} {version} (not activating it)"));
    fs::create_dir_all(&paths.base).map_err(|e| {
        Error::new(format!(
            "Failed to create directory {}: {e}",
            paths.base.display()
        ))
    })?;
    let downloaded = match source {
        Source::Catalog(release) => {
            for a in &release.archives {
                r.note(&format!("Download URL: {}", a.url));
            }
            download_release(kind, release, versioned, r)?;
            true
        }
        Source::System(sys, found) => {
            system::copy_into(kind, sys, found, versioned, r)?;
            false
        }
    };
    Ok(report(
        InstallAction::Downloaded,
        downloaded,
        format!("{name} {version} is installed at {}", posix(versioned)),
    ))
}

/// Download a release (checksum-verified) and extract it into a fresh
/// versioned folder with a version marker.
fn download_release(
    kind: ServiceKind,
    release: &Release,
    versioned: &Path,
    r: &dyn Reporter,
) -> Result<()> {
    let name = kind.stack_name();
    let count = release.archives.len();
    let file = |i: usize| PathBuf::from(format!("{}.{i}.download", versioned.display()));
    // What arrived of a download that lost its connection stays, for the
    // next try to continue.
    let mut keep = false;
    let result = (|| {
        // All downloads first: nothing is extracted unless every checksum matches
        for (i, a) in release.archives.iter().enumerate() {
            let part = if count > 1 {
                format!(" ({}/{count})", i + 1)
            } else {
                String::new()
            };
            r.step(&format!("Downloading {name} {}{part}", release.version));
            download_resumable(&a.url, &file(i), &a.sha256, r).inspect_err(|_| keep = true)?;
        }
        r.note(&format!("{name} downloaded (checksum verified)."));

        r.step(&format!("Extracting {name}"));
        fsutil::remove_all(versioned)
            .map_err(|e| Error::new(format!("Could not remove {}: {e}", versioned.display())))?;
        for i in 0..count {
            extract(&file(i), versioned, r).inspect_err(|_| {
                let _ = fsutil::remove_all(versioned);
            })?;
        }
        fs::write(versioned.join(VERSION_FILE), &release.version).map_err(|e| {
            Error::new(format!(
                "Could not write {}: {e}",
                versioned.join(VERSION_FILE).display()
            ))
        })
    })();
    if !keep {
        for i in 0..count {
            let _ = fsutil::remove_all(&file(i));
        }
    }
    result.map_err(|e| {
        let hint = e.hint.clone();
        let err = Error::new(format!("Failed to install {name}: {}", e.message));
        match hint {
            Some(h) => err.hint(h),
            None => err,
        }
    })?;
    r.note(&format!("{name} extracted to {}", posix(versioned)));
    if let Some(base) = versioned.parent() {
        remove_old_parts(base);
    }
    Ok(())
}

/// Deletes the parts of downloads that nobody continued for a week.
fn remove_old_parts(base: &Path) {
    const WEEK: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);
    for entry in fs::read_dir(base).into_iter().flatten().flatten() {
        let old = || {
            let modified = entry.metadata().and_then(|m| m.modified()).ok()?;
            Some(modified.elapsed().ok()? > WEEK)
        };
        if entry.file_name().to_string_lossy().ends_with(".download") && old() == Some(true) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Whether the stack runs from its `-default` folder (PHP: workers or watchdog).
fn is_running(cfg: &Config, kind: ServiceKind) -> Result<bool> {
    let snap = Snapshot::capture()?;
    let dir = &cfg.stack(kind).install;
    Ok(!snap.managed(kind.def().process_stem(), dir).is_empty()
        || (kind == ServiceKind::Php && !snap.php_watchdogs(dir).is_empty()))
}

/// Refuse to swap a stack's `-default` folder when that isn't safe (MySQL),
/// or when the user doesn't agree to an upgrade that can't be undone.
pub fn assert_can_activate(
    cfg: &Config,
    kind: ServiceKind,
    from: Option<&str>,
    to: &str,
    retry: &str,
    r: &dyn Reporter,
) -> Result<()> {
    let install = &cfg.mysql().install;
    if kind != ServiceKind::Mysql || !install.exists() {
        return Ok(());
    }
    // data/ is carried over and upgraded in place on start: an older MySQL
    // can't read data a newer one has upgraded.
    if let Some(from) = from
        && version::compare(to, from) == Ordering::Less
    {
        return Err(mysql_upgrade::downgrade_refused(install, from, to));
    }
    // Before "stop MySQL": the backup command needs it running.
    if let Some(warning) = upgrade_warning(cfg, kind, to) {
        r.confirm_upgrade(&warning)?;
    }
    // A running mysqld locks its files, so the folder can't be swapped. Stopping
    // it here isn't safe either: without the root password it would be
    // force-killed, and MySQL can't be upgraded after an unclean shutdown.
    if is_running(cfg, kind)? {
        return Err(Error::new("MySQL is running. Stop it first, then retry.")
            .hint(format!("wsv stack stop mysql\n{retry}")));
    }
    Ok(())
}

pub(crate) struct Activation {
    pub backup: Option<PathBuf>,
    pub notes: Vec<String>,
}

pub(crate) fn backup_kept_notes(backup: &Path) -> Vec<String> {
    vec![
        format!("Previous installation backed up to: {}", posix(backup)),
        "Delete the backup once you've verified everything works.".into(),
    ]
}

/// `<install>.bak-<UTC stamp>`, with a counter if that name is taken.
fn backup_path(install: &Path) -> PathBuf {
    let base = format!(
        "{}.bak-{}",
        install.display(),
        fsutil::utc_stamp(SystemTime::now())
    );
    let mut candidate = PathBuf::from(&base);
    let mut n = 2;
    while candidate.exists() {
        candidate = PathBuf::from(format!("{base}-{n}"));
        n += 1;
    }
    candidate
}

/// Whether an I/O error means "a file is open somewhere".
fn is_in_use(e: &io::Error) -> bool {
    // 5 = access denied, 32 = sharing violation, 33 = lock violation
    e.kind() == io::ErrorKind::PermissionDenied
        || matches!(fsutil::raw_os_error(e), Some(5 | 32 | 33))
}

/// Make a versioned folder the active `-default` install: stop the stack if
/// running (Nginx/PHP), back up `-default`, copy the version in, carry over
/// the user's config/data, reconcile config with the new version, restart.
/// On failure the previous `-default` is restored.
pub(crate) fn activate(
    cfg: &Config,
    kind: ServiceKind,
    version: &str,
    versioned: &Path,
    r: &dyn Reporter,
) -> Result<Activation> {
    let name = kind.stack_name();
    let install = &cfg.stack(kind).install;
    // The supervisor must not restart it while it is down for the swap.
    let _hold = crate::supervisor::hold(cfg, &[kind]);
    let svc = service::get(kind, cfg);
    let was_running = kind != ServiceKind::Mysql && is_running(cfg, kind)?;
    if was_running {
        let outcome = svc.stop(r)?;
        r.note(&outcome.message);
    }

    r.step(&format!("Activating {name} {version}"));
    let had_install = install.exists();
    // MySQL upgrades data/ in place on its first start, and an older MySQL
    // can't read it afterwards. So on a version change the backup keeps its
    // own copy of my.ini and data/: restoring the .bak-* folder then really
    // goes back. A reinstall of the same version just moves them (fast).
    let snapshot_data = kind == ServiceKind::Mysql
        && had_install
        && read_version_marker(install).as_deref() != Some(version);
    if snapshot_data {
        r.step("Copying MySQL data/ so the backup keeps the pre-upgrade data");
    }
    let mut backup: Option<PathBuf> = None;
    let mut moved: Vec<&str> = Vec::new();
    let swap = (|| -> io::Result<()> {
        if had_install {
            let target = backup_path(install);
            fs::rename(install, &target)?;
            backup = Some(target);
        }
        fsutil::copy_dir(versioned, install)?;
        // Versioned folders not extracted by wsv may lack the marker
        fs::write(install.join(VERSION_FILE), version)?;
        if let Some(b) = &backup {
            for item in preserved_items(kind) {
                let from = b.join(item);
                if !from.exists() {
                    continue;
                }
                let to = install.join(item);
                fsutil::remove_all(&to)?;
                if snapshot_data {
                    if from.is_dir() {
                        fsutil::copy_dir(&from, &to)?;
                    } else {
                        fs::copy(&from, &to)?;
                    }
                } else {
                    // Move, not copy: data/ can be large
                    fs::rename(&from, &to)?;
                    moved.push(item);
                }
            }
        }
        Ok(())
    })();

    if let Err(e) = swap {
        let mut msg = format!("Failed to activate {name}: {e}");
        let mut hint = None;
        if is_in_use(&e) {
            let what = match fsutil::error_path(&e) {
                Some(p) => format!("{} is", posix(p)),
                None => format!("Files in {} are", posix(install)),
            };
            hint = Some(format!(
                "{what} in use (e.g. by an editor, Explorer, a terminal or antivirus). Close it and retry."
            ));
        }
        if let Some(b) = &backup {
            match restore_backup(b, install, &moved) {
                Ok(()) => msg.push_str("\nPrevious installation restored."),
                Err(re) => {
                    msg.push_str(&format!(
                        "\nCould not restore the previous installation automatically: {re}\nYour previous installation (including config/data) is in: {}",
                        posix(b)
                    ));
                }
            }
        } else if !had_install {
            // Fresh install: don't leave a half-copied -default folder behind
            let _ = fsutil::remove_all(install);
        } else {
            msg.push_str("\nThe existing installation was left unchanged.");
        }
        // Don't leave a service down that was running before the attempt
        if was_running && install.exists() {
            match svc.start(r) {
                Ok(o) => r.note(&o.message),
                Err(se) => r.warn(&format!("Could not start {name} again: {se}")),
            }
        }
        let err = Error::new(msg);
        return Err(match hint {
            Some(h) => err.hint(h),
            None => err,
        });
    }

    // Existing (carried-over) config is kept; defaults only fill in what's missing.
    let mut notes = Vec::new();
    if snapshot_data && backup.is_some() {
        notes.push(
            "The backup holds the pre-upgrade my.ini and data/: to go back, stop MySQL and rename it to mysql-default."
                .into(),
        );
    }
    match kind {
        ServiceKind::Php => configure_php(cfg, version, r),
        ServiceKind::Mysql => configure_mysql(cfg, r),
        ServiceKind::Nginx => configure_nginx(cfg, backup.is_none(), r),
        ServiceKind::Redis | ServiceKind::Valkey | ServiceKind::Mailpit => {
            configure_generic(cfg, kind, r)
        }
    }

    if was_running {
        match svc.start(r) {
            // One note per line (PHP: the default pool, then pinned ones).
            Ok(o) => notes.extend(o.message.lines().map(str::to_owned)),
            Err(e) => r.warn(&format!(
                "{name} {version} is active, but it failed to start: {e}{}",
                e.hint
                    .as_deref()
                    .map(|h| format!("\n{h}"))
                    .unwrap_or_default()
            )),
        }
    }
    // Sites pinned to a PHP version reach it through php-upstream.conf,
    // which maps the active version to the default pool: remap it.
    if kind == ServiceKind::Php {
        let nginx = Nginx::new(cfg);
        if nginx.is_running().unwrap_or(false) {
            match nginx.reload(r) {
                Ok(_) => r.note("Nginx reloaded: the PHP versions of pinned sites are remapped."),
                Err(e) => r.warn(&format!(
                    "Nginx could not reload, so sites pinned to a PHP version may reach the wrong pool: {e}"
                )),
            }
        }
    }
    Ok(Activation { backup, notes })
}

/// Undo a failed activation: put carried-over items back into the backup,
/// remove the partial new install and move the backup back into place.
fn restore_backup(backup: &Path, install: &Path, moved: &[&str]) -> io::Result<()> {
    for item in moved {
        let (from, to) = (install.join(item), backup.join(item));
        if from.exists() && !to.exists() {
            fs::rename(from, to)?;
        }
    }
    fsutil::remove_all(install)?;
    fs::rename(backup, install)
}

/// The `<stack>-blueprint` folder next to the install, if any.
fn blueprint_dir(cfg: &Config, kind: ServiceKind) -> Option<PathBuf> {
    let dir = cfg
        .stack(kind)
        .install
        .parent()?
        .join(format!("{}-blueprint", kind.id()));
    dir.is_dir().then_some(dir)
}

fn configure_php(cfg: &Config, version: &str, r: &dyn Reporter) {
    configure_php_ini(cfg, version, r);
    // php-fpm: its pool config, and php.ini if nothing above made one
    if platform::PHP_FPM {
        match service::PhpFpm::new(cfg).ensure_config() {
            Ok(files) => {
                for f in files {
                    r.note(&format!("Wrote {} (default settings).", posix(&f)));
                }
            }
            Err(e) => r.warn(&format!("Failed to configure php-fpm: {e}")),
        }
    }
}

fn configure_php_ini(cfg: &Config, version: &str, r: &dyn Reporter) {
    let install = &cfg.php().install;
    let ini = install.join("php.ini");
    if ini.exists() {
        match reconcile_php_ini(cfg, version) {
            Ok(ch) => {
                r.note("Kept existing php.ini.");
                for line in ch.disabled {
                    r.warn(&format!(
                        "Disabled in php.ini (not available in PHP {version}): {line}"
                    ));
                }
                for line in ch.enabled {
                    r.note(&format!(
                        "Enabled in php.ini (available in PHP {version}): {line}"
                    ));
                }
                for note in ch.notes {
                    r.note(&note);
                }
            }
            Err(e) => r.warn(&format!("Could not update php.ini: {e}")),
        }
        return;
    }
    if let Some(bp) = blueprint_dir(cfg, ServiceKind::Php)
        && fs::copy(bp.join("php.ini"), &ini).is_ok()
    {
        r.note("php.ini configured from blueprint.");
        return;
    }
    let dev = install.join("php.ini-development");
    if !dev.exists() && platform::PHP_FPM {
        // The static Linux/macOS builds ship no php.ini at all
        return;
    }
    let made = fs::read_to_string(dev)
        .and_then(|dev| fs::write(&ini, configure::php_ini_from_development(&dev)));
    match made {
        Ok(()) => r.note("php.ini configured (fallback mode)."),
        Err(e) => r.warn(&format!("Failed to configure php.ini automatically: {e}")),
    }
}

fn reconcile_php_ini(cfg: &Config, version: &str) -> io::Result<configure::PhpIniChanges> {
    reconcile_php_ini_at(&cfg.php().install, &cfg.php().base, version)
}

/// Make the php.ini in `install` (a folder under PHP's `base`) load cleanly
/// for `version`: extensions it lacks disabled, `extension_dir` pointed at
/// its own `ext/`. Used for the active install and for the versioned
/// folders pinned sites run from.
pub(crate) fn reconcile_php_ini_at(
    install: &Path,
    base: &Path,
    version: &str,
) -> io::Result<configure::PhpIniChanges> {
    let ini_path = install.join("php.ini");
    let ext_dir = install.join("ext");
    let available = |value: &str| {
        let n = configure::extension_name(value);
        ext_dir.join(format!("php_{n}.dll")).exists()
            || ext_dir.join(format!("{n}.dll")).exists()
            || install.join(value.trim()).exists()
    };
    let base = std::path::absolute(base).unwrap_or_else(|_| base.to_path_buf());
    let ext_abs = std::path::absolute(&ext_dir).unwrap_or_else(|_| ext_dir.clone());
    let retarget = |value: &str| -> Option<(String, String)> {
        let p = Path::new(value);
        if !p.is_absolute() {
            return None;
        }
        let dir = std::path::absolute(p).ok()?;
        let (d, b) = (lower(&dir), lower(&base));
        let in_base = d.len() > b.len() + 1
            && d.starts_with(&b)
            && matches!(d.as_bytes()[b.len()], b'\\' | b'/');
        if !in_base || d == lower(&ext_abs) {
            return None;
        }
        Some((
            ext_abs.display().to_string(),
            format!(
                "php.ini extension_dir pointed at {}; now {}.",
                posix(&dir),
                posix(&ext_abs)
            ),
        ))
    };
    let content = fs::read_to_string(&ini_path)?;
    let ch = configure::reconcile_php_ini(
        &content,
        &PhpTarget {
            version,
            available: &available,
            opcache_dll: ext_dir.join("php_opcache.dll").exists(),
            retarget_ext_dir: &retarget,
        },
    );
    if ch.content != content {
        fs::write(&ini_path, &ch.content)?;
    }
    Ok(ch)
}

fn lower(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

fn configure_mysql(cfg: &Config, r: &dyn Reporter) {
    let install = &cfg.mysql().install;
    // mysqld looks in lib/private first (its RUNPATH)
    match platform::alias_renamed_library(
        &install.join("lib").join("private"),
        "libaio.so.1",
        "libaio.so.1t64",
    ) {
        Ok(Some(note)) => r.note(&note),
        Ok(None) => {}
        Err(e) => r.warn(&format!("Could not link libaio for MySQL: {e}")),
    }
    // A missing shared library (Linux) shows up only when a program starts
    for (program, used_for) in [
        (MYSQLD_EXE, "the server"),
        ("mysql", "wsv's queries and site create"),
    ] {
        let exe = install.join("bin").join(platform::exe_name(program));
        if let Some(problem) = cannot_run(&exe) {
            r.warn(&format!(
                "{} ({used_for}) can't start: {problem}\nInstall the library it names with your package manager (see README: Linux), then retry.",
                posix(&exe)
            ));
        }
    }
    let ini = install.join("my.ini");
    if ini.exists() {
        r.note("Kept existing my.ini.");
    } else {
        let from_blueprint = blueprint_dir(cfg, ServiceKind::Mysql)
            .and_then(|bp| fs::read_to_string(bp.join("my.ini")).ok())
            .map(|c| configure::my_ini_from_blueprint(&c, &install.to_string_lossy()));
        let (content, how) = match from_blueprint {
            Some(c) => (c, "my.ini configured from blueprint."),
            None => {
                let base = std::path::absolute(install).unwrap_or_else(|_| install.clone());
                (
                    configure::default_my_ini(&posix(&base), MYSQL_DEFAULT_PORT),
                    "my.ini configured (default settings).",
                )
            }
        };
        match fs::write(&ini, content) {
            Ok(()) => r.note(how),
            Err(e) => r.warn(&format!("Failed to create my.ini: {e}")),
        }
    }
    if let Ok(content) = fs::read_to_string(&ini)
        && let Some((updated, added)) = ensure_loopback(&content)
    {
        match fs::write(&ini, updated) {
            Ok(()) => {
                for setting in added {
                    r.note(&format!(
                        "Added to my.ini (keeps MySQL off the network): {setting}"
                    ));
                }
            }
            Err(e) => r.warn(&format!("Could not update my.ini: {e}")),
        }
    }
}

/// Why `exe --version` fails, if it does (e.g. "error while loading shared
/// libraries: libncurses.so.6: ..."). `None` if it runs or doesn't exist.
fn cannot_run(exe: &Path) -> Option<String> {
    if !exe.is_file() {
        return None;
    }
    let out = platform::hide_window(std::process::Command::new(exe).arg("--version"))
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => None,
        Ok(o) => Some(String::from_utf8_lossy(&o.stderr).trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(o.status.to_string())),
        Err(e) => Some(e.to_string()),
    }
}

/// Shared config (sites.conf, PHP upstream, wp.conf), the sites.conf
/// include in nginx.conf, loopback-only listen. Only a fresh install gets
/// the blueprint; upgrades keep the carried-over conf/.
fn configure_nginx(cfg: &Config, fresh: bool, r: &dyn Reporter) {
    let install = &cfg.nginx().install;
    let copied = fresh
        && blueprint_dir(cfg, ServiceKind::Nginx)
            .is_some_and(|bp| fsutil::copy_dir(&bp, install).is_ok());

    let config_dir = &cfg.nginx().config_dir;
    let result = (|| -> Result<()> {
        fn io(p: &Path) -> impl Fn(io::Error) -> Error + '_ {
            move |e| Error::new(format!("{}: {e}", p.display()))
        }
        fs::create_dir_all(config_dir).map_err(io(config_dir))?;
        // A system copy (Linux) comes without nginx.conf: wsv's default,
        // with every path inside the install folder.
        let main = install.join("conf").join("nginx.conf");
        if !main.exists() {
            if let Some(parent) = main.parent() {
                fs::create_dir_all(parent).map_err(io(parent))?;
            }
            fs::write(&main, nginx_conf::default_nginx_conf()).map_err(io(&main))?;
            r.note(&format!("Wrote {} (default settings).", posix(&main)));
        }
        for dir in ["logs", "temp", "html"] {
            let d = install.join(dir);
            fs::create_dir_all(&d).map_err(io(&d))?;
        }
        for (file, content) in [
            (
                "wp.conf",
                "client_max_body_size 9216M;\nfastcgi_read_timeout 300;\n",
            ),
            ("php83.conf", "client_max_body_size 4096M;\n"),
        ] {
            let path = config_dir.join(file);
            if !path.exists() {
                fs::write(&path, content).map_err(io(&path))?;
            }
        }
        let nginx = Nginx::new(cfg);
        let main = install.join("conf").join("nginx.conf");
        match fs::read_to_string(&main) {
            Ok(content) => {
                let updated = configure::configure_nginx_conf(&content, &nginx.sites_conf());
                if updated != content {
                    fs::write(&main, updated).map_err(io(&main))?;
                }
            }
            Err(e) => r.warn(&format!(
                "Failed to configure main nginx.conf: {}: {e}",
                main.display()
            )),
        }
        nginx.migrate_config().map(drop)
    })();
    if let Err(e) = result {
        r.warn(&format!("Failed to configure Nginx: {e}"));
    }
    r.note(if !fresh {
        "Kept existing Nginx configuration."
    } else if copied {
        "Nginx configured from blueprint."
    } else {
        "Nginx configured (default settings)."
    });
}

/// A data-driven service: its config file from the template if the
/// release (or the carried-over install) has none.
fn configure_generic(cfg: &Config, kind: ServiceKind, r: &dyn Reporter) {
    let Some(svc) = service::Generic::new(cfg, kind) else {
        return;
    };
    match svc.ensure_config() {
        Ok(true) => r.note(&format!(
            "{} configured (default settings).",
            kind.stack_name()
        )),
        Ok(false) => {}
        Err(e) => r.warn(&format!("Failed to configure {}: {e}", kind.stack_name())),
    }
}

/// What to do next after a fresh install (or an upgrade, for MySQL).
fn post_install_notes(cfg: &Config, kind: ServiceKind, upgraded: bool) -> Vec<String> {
    let install = posix(&cfg.stack(kind).install);
    if upgraded {
        return if kind == ServiceKind::Mysql {
            vec![
                "Existing my.ini and data/ were kept. MySQL upgrades its data automatically on the next start: wsv stack restart mysql".into(),
            ]
        } else {
            Vec::new()
        };
    }
    match kind {
        ServiceKind::Nginx => {
            let nginx = Nginx::new(cfg);
            let mut notes = vec![
                format!("nginx.conf includes {}", nginx.sites_conf()),
                format!("Listens on {LISTEN_ADDRESS} only (not reachable from the network)"),
                format!("Review settings at: {install}/conf/nginx.conf"),
            ];
            if let Some(hint) = platform::low_port_problem(&nginx.exe(), crate::config::NGINX_PORT)
            {
                notes.push("Before the first start:".into());
                notes.extend(hint.lines().map(str::to_owned));
            }
            notes.push("Start with: wsv stack start nginx".into());
            notes
        }
        ServiceKind::Php if platform::PHP_FPM => vec![
            "This PHP build has its extensions built in; it runs as php-fpm.".into(),
            format!("Review settings at: {install}/php.ini and {install}/php-fpm.conf"),
            "Start with: wsv stack start php".into(),
        ],
        ServiceKind::Php => vec![
            "php.ini has the required extensions enabled.".into(),
            format!("Review settings at: {install}/php.ini"),
            "Start with: wsv stack start php".into(),
        ],
        ServiceKind::Mysql => vec![
            format!(
                "Initialize the data directory: \"{install}/bin/{}\" --defaults-file=\"{install}/my.ini\" --initialize-insecure",
                platform::exe_name(MYSQLD_EXE)
            ),
            "Start with: wsv stack start mysql".into(),
            "Set a root password, then store it: wsv config mysql-password".into(),
        ],
        ServiceKind::Redis | ServiceKind::Valkey => vec![
            format!(
                "Listens on {LISTEN_ADDRESS}:{} only; settings: {install}/{}.conf",
                kind.def().ports[0],
                kind.id()
            ),
            format!("Start with: wsv stack start {}", kind.id()),
        ],
        ServiceKind::Mailpit => {
            let p = kind.def().ports;
            vec![
                format!(
                    "SMTP on {LISTEN_ADDRESS}:{}, web interface on http://{LISTEN_ADDRESS}:{} (loopback only)",
                    p[0], p[1]
                ),
                "Start with: wsv stack start mailpit".into(),
            ]
        }
    }
}
