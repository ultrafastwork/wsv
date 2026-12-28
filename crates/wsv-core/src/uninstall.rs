//! Removing wsv itself (`wsv uninstall`, and "Installed apps" in Windows'
//! Settings, which runs it): the install folder, its `PATH` entry, its
//! Start Menu shortcut and its "Installed apps" entry.
//!
//! What wsv manages stays: sites, databases, stacks and their
//! configuration are never touched here. wsv's own leftovers ([`Extras`])
//! go only when asked for. Only a folder holding [`MARKER`] is deleted.
//!
//! `scripts/uninstall.ps1` does the same without wsv, for an install that
//! no longer runs: keep the two alike.

use crate::config::Config;
use crate::error::{Error, Result};
use crate::fsutil::{self, posix, same_or_inside};
use crate::platform;
use crate::process::{self, Snapshot};
use crate::service::{self, Reporter, ServiceKind, State};
use crate::{certs, hosts, secrets, settings, site, supervisor};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The file that marks a folder as wsv's own install (the release zip has
/// it): an update replaces and an uninstall deletes only such a folder.
pub const MARKER: &str = ".wsv-app";

/// What wsv keeps in its data folder, besides the CA. Nothing else in that
/// folder is deleted.
const DATA_ENTRIES: [&str; 7] = [
    "bin",
    "logs",
    "sites",
    "tmp",
    ".env",
    settings::FILE,
    "settings.json.tmp",
];

/// wsv's leftovers outside its folder, each removed only if asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Extras {
    /// The data folder: settings, logs and the list of sites.
    pub data: bool,
    /// The MySQL root password in the credential store.
    pub mysql_password: bool,
    /// The local certificate authority: its trust and its files.
    pub ca: bool,
    /// The hosts entries of wsv's sites.
    pub hosts: bool,
}

/// What an uninstall would do.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    /// The install folder, deleted as a whole.
    pub folder: PathBuf,
    pub path_entry: bool,
    pub shortcut: Option<PathBuf>,
    pub installed_app: bool,
    /// The desktop app runs and will be closed.
    pub app_running: bool,
    /// wsvd runs and will be stopped.
    pub supervisor_running: bool,
    /// PHP runs under wsv's watchdog and will be stopped.
    pub php_running: bool,
    /// Services that keep running (nothing of wsv holds them).
    pub left_running: Vec<ServiceKind>,
    pub leftovers: Leftovers,
    /// What is never touched, for people.
    pub kept: Vec<String>,
}

/// The [`Extras`] there are to remove (`None`, empty: nothing there).
#[derive(Debug, Clone, Serialize)]
pub struct Leftovers {
    pub data: Option<PathBuf>,
    pub mysql_password: bool,
    /// The CA's name.
    pub ca: Option<String>,
    pub hosts: Vec<String>,
}

/// One thing the uninstall did, or couldn't.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub what: &'static str,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub folder: PathBuf,
    pub steps: Vec<Step>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.steps.iter().all(|s| s.ok)
    }
}

/// The install folder this program runs from, if an uninstall may delete it.
pub fn install_folder(cfg: &Config) -> Result<PathBuf> {
    let exe = std::env::current_exe()
        .map_err(|e| Error::new(format!("Could not find this program: {e}")))?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::new("This program has no folder."))?;
    check_folder(cfg, dir)?;
    Ok(dir.to_path_buf())
}

/// Refuses a folder that isn't wsv's own, or that holds something of the
/// user's: a stack, the document root, a site, the data folder.
fn check_folder(cfg: &Config, dir: &Path) -> Result<()> {
    if !dir.join(MARKER).is_file() {
        return Err(Error::new(format!(
            "This copy of wsv was not installed from a release (it runs from {}), so there is nothing to uninstall.",
            posix(dir)
        ))
        .hint("Uninstall the installed one from Windows' Settings > Apps > Installed apps, or see README: Uninstall."));
    }
    let mut keep: Vec<(PathBuf, &str)> = ServiceKind::ALL
        .iter()
        .flat_map(|&k| {
            let s = cfg.stack(k);
            [
                (s.base.clone(), "a stack's folder"),
                (s.config_dir.clone(), "a stack's configuration"),
            ]
        })
        .collect();
    keep.push((cfg.document_root.clone(), "the document root"));
    keep.push((cfg.data_dir.clone(), "wsv's data folder"));
    keep.extend(
        site::record::all(cfg)
            .0
            .into_iter()
            .map(|r| (r.path, "a site")),
    );
    match keep.iter().find(|(p, _)| same_or_inside(p, dir)) {
        Some((p, what)) => Err(Error::new(format!(
            "{} holds {what} ({}), so wsv won't delete it.",
            posix(dir),
            posix(p)
        ))
        .hint("Move that out of wsv's install folder first.")),
        None => Ok(()),
    }
}

/// The domains of wsv's sites that the hosts file still lists.
fn hosts_entries(cfg: &Config) -> Vec<String> {
    let mut found: Vec<String> = site::list(cfg)
        .map(|l| l.sites.into_iter().map(|s| s.domain).collect())
        .unwrap_or_default();
    hosts::keep_listed(cfg, &mut found);
    found
}

/// What there is to remove, without changing anything.
pub fn plan(cfg: &Config) -> Result<Plan> {
    let folder = install_folder(cfg)?;
    let snap = Snapshot::capture()?;
    let statuses = service::status_of(cfg, &ServiceKind::ALL)?;
    let runs = |kind: ServiceKind| {
        statuses
            .iter()
            .any(|s| s.service == kind && s.state != State::Stopped)
    };
    Ok(Plan {
        path_entry: platform::user_path_has(&folder),
        shortcut: platform::start_menu_shortcut(&folder),
        installed_app: is_listed(&folder),
        app_running: !programs_in(&snap, &folder, Some(process::GUI_EXE)).is_empty(),
        supervisor_running: supervisor::info(cfg).is_some(),
        php_running: runs(ServiceKind::Php),
        left_running: ServiceKind::ALL
            .into_iter()
            .filter(|&k| k != ServiceKind::Php && runs(k))
            .collect(),
        leftovers: Leftovers {
            data: DATA_ENTRIES
                .iter()
                .any(|e| cfg.data_dir.join(e).exists())
                .then(|| cfg.data_dir.clone()),
            mysql_password: secrets::password_state(cfg).stored,
            ca: certs::ca_status(cfg).ok().and_then(|s| s.name),
            hosts: hosts_entries(cfg),
        },
        kept: vec![
            format!(
                "Your sites and their files ({} and any other folder you chose)",
                posix(&cfg.document_root)
            ),
            "Their databases".into(),
            format!("The stacks ({}, ...)", posix(&cfg.nginx().base)),
            format!(
                "The stacks' configuration ({}, ...)",
                posix(&cfg.nginx().config_dir)
            ),
        ],
        folder,
    })
}

fn is_listed(folder: &Path) -> bool {
    platform::installed_app()
        .is_some_and(|d| process::normalize_path(&d) == process::normalize_path(folder))
}

/// PIDs of wsv's programs running from `folder` (one of them, or all),
/// without this one.
fn programs_in(snap: &Snapshot, folder: &Path, stem: Option<&str>) -> Vec<u32> {
    let image = stem.map(platform::exe_name);
    snap.processes
        .iter()
        .filter(|p| p.pid != std::process::id())
        .filter(|p| image.as_ref().is_none_or(|i| p.name == *i))
        .filter(|p| {
            p.path
                .as_deref()
                .is_some_and(|path| process::is_path_inside(path, folder))
        })
        .map(|p| p.pid)
        .collect()
}

/// Closes the desktop app in `folder`: asks it, then ends it.
fn quit_app(folder: &Path) -> Result<()> {
    let pids = programs_in(&Snapshot::capture()?, folder, Some(process::GUI_EXE));
    if pids.is_empty()
        || (platform::ask_to_quit(folder) && process::wait_for_exit(&pids, Duration::from_secs(5)))
    {
        return Ok(());
    }
    end(&pids)
}

fn end(pids: &[u32]) -> Result<()> {
    for &pid in pids {
        platform::kill(pid);
    }
    if process::wait_for_exit(pids, Duration::from_secs(5)) {
        Ok(())
    } else {
        Err(
            Error::new("A wsv program is still running (it may run as administrator).")
                .hint("Close it (the app: its tray menu, Quit), then uninstall again."),
        )
    }
}

/// Uninstalls the wsv this program belongs to. Fails before deleting
/// anything if one of its programs can't be stopped; what goes wrong later
/// is a failed step, and the rest still happens.
pub fn run(cfg: &Config, extras: Extras, r: &dyn Reporter) -> Result<Report> {
    let plan = plan(cfg)?;
    let folder = plan.folder.clone();

    // Nothing of wsv may run or start again: the app first (it starts
    // wsvd), then wsvd (it starts PHP), then PHP with its watchdog.
    r.step("Stopping wsv");
    quit_app(&folder)?;
    supervisor::stop(cfg)?;
    if plan.php_running {
        r.step("Stopping PHP");
        service::get(ServiceKind::Php, cfg).stop(r)?;
    }
    end(&programs_in(&Snapshot::capture()?, &folder, None))?;

    let mut steps = Vec::new();
    let mut add = |what: &'static str, result: Result<String>| {
        let (ok, message) = match result {
            Ok(m) => (true, m),
            Err(e) => (
                false,
                match e.hint {
                    Some(h) => format!("{} {h}", e.message),
                    None => e.message,
                },
            ),
        };
        steps.push(Step { what, ok, message });
    };

    // These need the data folder (the sites, the CA) and this program (the
    // elevated hosts edit), so they come first.
    if extras.hosts && !plan.leftovers.hosts.is_empty() {
        r.step("Removing the hosts entries");
        let names = plan.leftovers.hosts.join(", ");
        add(
            "hosts",
            hosts::remove_many(cfg, &plan.leftovers.hosts)
                .map(|()| format!("Hosts entries removed: {names}")),
        );
    }
    let mut ca_gone = plan.leftovers.ca.is_none();
    if extras.ca && !ca_gone {
        r.step("Removing the local certificate authority");
        let result = remove_ca(cfg);
        ca_gone = result.is_ok();
        add("ca", result);
    }
    if extras.mysql_password && plan.leftovers.mysql_password {
        add(
            "mysql_password",
            secrets::delete_password(cfg).map(|_| "Stored MySQL root password deleted.".into()),
        );
    }
    if extras.data && plan.leftovers.data.is_some() {
        r.step("Deleting the data folder");
        add("data", remove_data(cfg, ca_gone));
    }

    r.step("Deleting wsv");
    if let Some(lnk) = &plan.shortcut {
        add(
            "shortcut",
            std::fs::remove_file(lnk)
                .map(|()| "Start Menu shortcut deleted.".into())
                .map_err(|e| Error::new(format!("Could not delete {}: {e}", posix(lnk)))),
        );
    }
    if plan.path_entry {
        add(
            "path",
            platform::user_path_remove(&folder)
                .map(|_| "Removed from your PATH.".into())
                .map_err(|e| Error::new(format!("Could not change your PATH: {e}"))),
        );
    }
    let deleted = remove_folder(&folder);
    let gone = deleted.is_ok();
    add("folder", deleted);
    // Last, and only then: Settings still offers to try again otherwise.
    if plan.installed_app && gone {
        add(
            "installed_app",
            platform::remove_installed_app()
                .map(|()| "Removed from Windows' installed apps.".into())
                .map_err(|e| Error::new(format!("Could not update Windows' installed apps: {e}"))),
        );
    }
    Ok(Report { folder, steps })
}

/// Untrusts the CA and deletes its files.
fn remove_ca(cfg: &Config) -> Result<String> {
    let report = certs::untrust_ca(cfg)?;
    if !report.ok() {
        return Err(Error::new(report.message));
    }
    if let Some(dir) = certs::ca_files(cfg).cert.parent() {
        delete(dir)?;
    }
    Ok("Local certificate authority removed.".into())
}

/// Deletes wsv's own files in its data folder, and the folder if nothing
/// else is in it. The CA's files stay unless it is gone: Windows trusts it
/// still, and only they say which one it is.
fn remove_data(cfg: &Config, ca_gone: bool) -> Result<String> {
    let dir = &cfg.data_dir;
    for entry in DATA_ENTRIES {
        delete(&dir.join(entry))?;
    }
    if ca_gone {
        delete(&dir.join("ca"))?;
    }
    // Only an empty folder goes: whatever else is in it isn't wsv's.
    Ok(match std::fs::remove_dir(dir) {
        Ok(()) => format!("Deleted {}", posix(dir)),
        Err(_) if ca_gone => format!(
            "Deleted wsv's files in {} (the folder has others).",
            posix(dir)
        ),
        Err(_) => format!(
            "Deleted wsv's files in {}, except the local certificate authority.",
            posix(dir)
        ),
    })
}

/// Delete a file or folder, trying again for a moment: a program that just
/// ended, or a virus scanner, may still hold it.
fn delete(path: &Path) -> Result<()> {
    let mut last = None;
    let done = process::wait_until(Duration::from_secs(5), Duration::from_millis(100), || {
        last = fsutil::remove_all(path).err();
        last.is_none()
    });
    match last {
        Some(e) if !done => Err(Error::new(format!("Could not delete {}: {e}", posix(path)))),
        _ => Ok(()),
    }
}

/// Deletes the install folder. This running program is moved out and
/// deleted once it has exited; the marker goes last, so a folder that
/// could not be deleted whole can still be uninstalled.
fn remove_folder(folder: &Path) -> Result<String> {
    let me = std::env::current_exe().ok();
    let is_me = |p: &Path| {
        me.as_deref()
            .is_some_and(|m| process::normalize_path(m) == process::normalize_path(p))
    };
    // A working folder can't be deleted.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    let failed = |e: std::io::Error| Error::new(format!("Could not read {}: {e}", posix(folder)));
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if !is_me(&path) && !path.ends_with(MARKER) {
            delete(&path)?;
        }
    }
    if let Some(me) = me.filter(|m| process::is_path_inside(m, folder)) {
        let name = format!("wsv-uninstall-{}.exe", std::process::id());
        // Beside the folder if the temp folder is on another drive.
        let moved = [std::env::temp_dir(), folder.with_file_name("")]
            .into_iter()
            .map(|d| d.join(&name))
            .find(|to| std::fs::rename(&me, to).is_ok())
            .ok_or_else(|| Error::new(format!("Could not remove {}.", posix(&me))))?;
        if platform::delete_after_exit(&moved).is_err() {
            return Err(Error::new(format!(
                "Everything is removed except {}: delete it by hand.",
                posix(&moved)
            )));
        }
    }
    delete(&folder.join(MARKER))?;
    // Another program (a terminal) may have it as its working folder; it
    // is empty by now.
    let _ = delete(folder);
    Ok(if folder.exists() {
        format!(
            "Deleted everything in {} (the empty folder is in use).",
            posix(folder)
        )
    } else {
        format!("Deleted {}", posix(folder))
    })
}

/// Keeps wsv's entry in "Installed apps" right after an update: this
/// version, and there at all (installs from before the entry). An entry of
/// another copy is left alone.
pub fn refresh_installed_app() {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        return;
    };
    if !dir.join(MARKER).is_file() {
        return;
    }
    let same = |other: &Path| process::normalize_path(other) == process::normalize_path(&dir);
    let ours = match platform::installed_app() {
        Some(listed) => same(&listed),
        None => platform::default_install_dir().is_some_and(|d| same(&d)),
    };
    if ours {
        let _ = platform::write_installed_app(&dir, crate::VERSION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn sandbox(name: &str) -> (PathBuf, Config) {
        let root = std::env::temp_dir().join(format!("wsv-uninst-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("app")).unwrap();
        let r = root.clone();
        let cfg = Config::from_lookup(HashMap::new(), move |k| {
            let sub = match k {
                "WSV_DATA_DIR" => "data",
                "DOCUMENT_ROOT" => "www",
                _ if k.ends_with("_PATH") => "stacks",
                _ => return None,
            };
            Some(r.join(sub).to_string_lossy().into_owned())
        });
        (root, cfg)
    }

    #[test]
    fn only_a_marked_folder_without_the_users_things() {
        let (root, cfg) = sandbox("marker");
        let app = root.join("app");
        let e = check_folder(&cfg, &app).unwrap_err();
        assert!(e.message.contains("not installed from a release"));
        std::fs::write(app.join(MARKER), "{}").unwrap();
        check_folder(&cfg, &app).unwrap();
        // The data folder, the stacks and the document root are inside.
        std::fs::write(root.join(MARKER), "{}").unwrap();
        let e = check_folder(&cfg, &root).unwrap_err();
        assert!(e.message.contains("won't delete it"), "{}", e.message);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn data_folder_keeps_what_is_not_wsvs() {
        let (root, cfg) = sandbox("data");
        let data = cfg.data_dir.clone();
        for d in ["bin", "logs", "sites", "ca", "mine"] {
            std::fs::create_dir_all(data.join(d)).unwrap();
        }
        std::fs::write(data.join("settings.json"), "{}").unwrap();
        // Still trusted: the CA's files stay.
        let m = remove_data(&cfg, false).unwrap();
        assert!(m.contains("except the local certificate authority"), "{m}");
        assert!(data.join("ca").is_dir() && data.join("mine").is_dir());
        assert!(!data.join("sites").exists() && !data.join("settings.json").exists());
        let m = remove_data(&cfg, true).unwrap();
        assert!(m.contains("has others"), "{m}");
        assert!(!data.join("ca").exists());
        std::fs::remove_dir(data.join("mine")).unwrap();
        assert!(remove_data(&cfg, true).unwrap().starts_with("Deleted "));
        assert!(!data.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn deletes_an_install_folder() {
        let (root, _) = sandbox("folder");
        let app = root.join("app");
        for f in [
            "wsv.exe",
            "wsv-gui.exe",
            MARKER,
            ".nsh-updater-old-1-wsv.exe",
        ] {
            std::fs::write(app.join(f), "x").unwrap();
        }
        remove_folder(&app).unwrap();
        assert!(!app.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
