//! Updates of wsv itself, for the app (Settings > Updates) and the CLI
//! (`wsv self-update`): wsv's GitHub releases carry a `latest.json` signed
//! with the release key (its public half is embedded here) and a zip of
//! `wsv/` holding `wsv.exe` and `wsv-gui.exe`.
//!
//! [`check`] reads the manifest and its signature over HTTPS and offers
//! only a newer, correctly signed version. [`install`] checks the zip's
//! SHA-256 against that signed manifest right before it unpacks it, and
//! swaps the install folder's entries for the new ones. Windows lets a
//! running exe be renamed, so programs that run keep their old copy until
//! they restart; [`clean_up`] deletes those copies later.
//!
//! The app may have downloaded the zip earlier ([`prepare`]): it waits in
//! `<data dir>/updates`, and is checked again like a fresh one.
//!
//! Only a folder that is wsv's own is replaced: it holds [`MARKER`] (the
//! release zip has it). A `cargo install` copy in `.cargo\bin` shares its
//! folder with other programs, so it is never touched.
//!
//! The manifest's format and signature are NSH's (`nsh update-manifest`,
//! run by `scripts/release.ps1`).

use crate::config::Config;
use crate::error::{Context, Error, Result};
use crate::fsutil::{self, posix};
use crate::install::download::{download, fetch_page, hex};
use crate::install::extract;
use crate::platform;
use crate::process::{self, Snapshot};
use crate::service::{Reporter, Silent};
use crate::version;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use graviola::signing::eddsa::Ed25519VerifyingKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Where releases are published (GitHub Releases).
pub const REPO: &str = "ultrafastwork/wsv";
/// The app's id in the manifest.
pub const APP_ID: &str = "dev.wsv.gui";
/// The file that marks a folder as wsv's own install (the release zip has
/// it): an update replaces and an uninstall deletes only such a folder.
pub const MARKER: &str = ".wsv-app";
/// The folder in wsv's data folder where a downloaded update waits.
pub const DOWNLOADS: &str = "updates";

/// The release key's public half (`nsh keygen`'s `.pub`).
const PUBLIC_KEY: &str = include_str!("../../../assets/release-key.pub");
/// What the signature covers before the manifest's bytes, so that no other
/// thing signed with the key passes for a manifest.
const CONTEXT: &[u8] = b"nsh-updater-manifest\0";
/// A manifest or signature is small.
const SMALL: u64 = 256 * 1024;
/// Replaced files that were in use: `<OLD><pid>-<name>`. The name wsv up
/// to 0.3.5 used too, so either version cleans up after the other.
const OLD: &str = ".nsh-updater-old-";
/// The new version, unpacked beside the install folder while it installs.
const STAGE: &str = ".wsv-update-";
/// A stage or partial download older than this was left by a crash.
const ABANDONED: Duration = Duration::from_secs(60 * 60);

/// A newer version on offer, from a signed manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub version: String,
    pub notes: Option<String>,
    url: String,
    sha256: String,
    size: Option<u64>,
}

impl Offer {
    /// An offer as a feed gives it (for fakes and tests).
    pub fn new(version: &str, notes: Option<&str>, url: &str, sha256: &str) -> Self {
        Self {
            version: version.to_owned(),
            notes: notes.map(str::to_owned),
            url: url.to_owned(),
            sha256: sha256.to_owned(),
            size: None,
        }
    }
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    UpToDate,
    Newer(Offer),
}

#[derive(Deserialize)]
struct Manifest {
    id: String,
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    platforms: HashMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    url: String,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

/// The URL of a file of the newest release.
fn feed_url(file: &str) -> String {
    format!("https://github.com/{REPO}/releases/latest/download/{file}")
}

/// Asks the release feed for a newer version.
pub fn check() -> Result<Found> {
    let offline = |e: Error| {
        Error::new(format!("Could not read the release feed: {}", e.message))
            .hint("Check your internet connection, then try again.")
    };
    let manifest = fetch_page(&feed_url("latest.json"), SMALL).map_err(offline)?;
    let signature = fetch_page(&feed_url("latest.json.sig"), SMALL).map_err(offline)?;
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    read_feed(
        manifest.as_bytes(),
        &signature,
        PUBLIC_KEY,
        crate::VERSION,
        &platform,
    )
    .map_err(|e| Error::new(format!("The release feed was refused: {}", e.message)))
}

/// What a manifest offers a `current` version on `platform`, once its
/// signature is verified.
fn read_feed(
    manifest: &[u8],
    signature: &str,
    key: &str,
    current: &str,
    platform: &str,
) -> Result<Found> {
    verify(manifest, signature, key)?;
    let mut m: Manifest = serde_json::from_slice(manifest)
        .map_err(|e| Error::new(format!("the manifest is not valid: {e}")))?;
    if m.id != APP_ID {
        return Err(Error::new(format!(
            "the manifest is {:?}'s, not wsv's",
            m.id
        )));
    }
    // It names files and folders too, so nothing but digits and dots.
    if !version::is_valid(&m.version) {
        return Err(Error::new(format!("{:?} is not a version", m.version)));
    }
    if version::compare(&m.version, current) != Ordering::Greater {
        return Ok(Found::UpToDate);
    }
    let Some(asset) = m.platforms.remove(platform) else {
        return Ok(Found::UpToDate);
    };
    let sha256 = asset
        .sha256
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| Error::new("the release has no SHA-256"))?;
    if !asset.url.starts_with("https://") {
        return Err(Error::new(format!(
            "{:?} is not an HTTPS address",
            asset.url
        )));
    }
    Ok(Found::Newer(Offer {
        version: m.version,
        notes: m
            .notes
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty()),
        url: asset.url,
        sha256: sha256.to_ascii_lowercase(),
        size: asset.size,
    }))
}

/// Checks the manifest's Ed25519 signature (base64) against `key` (base64).
fn verify(manifest: &[u8], signature: &str, key: &str) -> Result<()> {
    let key = STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|bytes| Ed25519VerifyingKey::from_bytes(&bytes).ok())
        .ok_or_else(|| Error::new("the release key is not valid"))?;
    let signed = STANDARD
        .decode(signature.trim())
        .is_ok_and(|s| key.verify(&s, &[CONTEXT, manifest].concat()).is_ok());
    if signed {
        Ok(())
    } else {
        Err(Error::new("it is not signed with wsv's release key"))
    }
}

/// This running copy's install folder, if an update may replace it;
/// otherwise why not.
pub fn installation() -> Result<PathBuf> {
    let exe = std::env::current_exe()
        .map_err(|e| Error::new(format!("Could not find this program: {e}")))?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::new("This program has no folder."))?;
    if !dir.join(MARKER).is_file() {
        return Err(Error::new(format!(
            "This copy of wsv was not installed from a release (it runs from {}), so it can't update itself.",
            posix(dir)
        ))
        .hint(
            "Install the release into %LOCALAPPDATA%\\Programs\\wsv (README: Install), or update this copy with cargo install.",
        ));
    }
    // The new version is unpacked beside the folder: a rename needs the
    // same volume.
    let probe = beside(dir, ".wsv-probe-")?.with_extension(std::process::id().to_string());
    fs::create_dir(&probe)
        .and_then(|()| fs::remove_dir(&probe))
        .map_err(|e| {
            Error::new(format!(
                "Can't write next to {}, so the update can't be installed: {e}",
                posix(dir)
            ))
        })?;
    Ok(dir.to_path_buf())
}

/// `<parent>/<prefix><folder's name>`.
fn beside(dir: &Path, prefix: &str) -> Result<PathBuf> {
    match (dir.parent(), dir.file_name()) {
        (Some(parent), Some(name)) => {
            Ok(parent.join(format!("{prefix}{}", name.to_string_lossy())))
        }
        _ => Err(Error::new(format!("{} can't be replaced.", posix(dir)))),
    }
}

/// Whether the desktop app of this install is open (it keeps the version it
/// started with).
pub fn app_running() -> bool {
    let Ok(folder) = installation() else {
        return false;
    };
    let gui = platform::exe_name(process::GUI_EXE);
    Snapshot::capture().is_ok_and(|snap| {
        snap.processes.iter().any(|p| {
            p.name == gui
                && p.path
                    .as_deref()
                    .is_some_and(|path| process::is_path_inside(path, &folder))
        })
    })
}

// ---------------------------------------------------------------------------
// The download waiting in the data folder

fn archive_name(version: &str) -> String {
    format!("wsv-{version}.zip")
}

/// Whether `file` is exactly what the signed manifest names.
fn is_offered(file: &Path, offer: &Offer) -> bool {
    let read = || -> io::Result<bool> {
        let mut f = fs::File::open(file)?;
        if let Some(size) = offer.size
            && f.metadata()?.len() != size
        {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            match f.read(&mut buf)? {
                0 => break,
                n => hash.update(&buf[..n]),
            }
        }
        Ok(hex(&hash.finalize()) == offer.sha256)
    };
    read().unwrap_or(false)
}

/// Downloads `offer` into `dir` under a name of this process, checks it,
/// and gives it its own name only then: a file with that name is whole.
fn fetch(dir: &Path, offer: &Offer, r: &dyn Reporter) -> Result<PathBuf> {
    fs::create_dir_all(dir).context(|| format!("Could not create {}", posix(dir)))?;
    let file = dir.join(archive_name(&offer.version));
    let part = dir.join(format!(
        "{}.{}.part",
        archive_name(&offer.version),
        std::process::id()
    ));
    download(&offer.url, &part, &offer.sha256, r).map_err(|e| {
        let err = Error::new(e.message);
        err.hint("Check your internet connection, then try again.")
    })?;
    if !is_offered(&part, offer) {
        let _ = fs::remove_file(&part);
        return Err(Error::new(
            "The download is not the file the signed release names, so it was deleted.",
        ));
    }
    fsutil::rename(&part, &file).context(|| format!("Could not save {}", posix(&file)))?;
    Ok(file)
}

/// Makes the downloads folder hold `wanted` (downloaded and verified, for a
/// later [`install`]) and nothing else: older, skipped and partial downloads
/// go. `None` only cleans.
pub fn prepare(cfg: &Config, wanted: Option<&Offer>) -> Result<()> {
    let dir = cfg.data_dir.join(DOWNLOADS);
    let keep = wanted.map(|o| archive_name(&o.version));
    for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A partial one may still be arriving, in another wsv.
        if Some(&name) == keep.as_ref() || (name.ends_with(".part") && !abandoned(&entry.path())) {
            continue;
        }
        let _ = fs::remove_file(entry.path());
    }
    let Some(offer) = wanted else {
        // Only when empty.
        let _ = fs::remove_dir(&dir);
        return Ok(());
    };
    if is_offered(&dir.join(archive_name(&offer.version)), offer) {
        return Ok(());
    }
    fetch(&dir, offer, &Silent).map(drop)
}

/// Not touched for an hour.
fn abandoned(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|age| age > ABANDONED)
        })
}

// ---------------------------------------------------------------------------
// Installing

/// Installs `offer` over this copy: the download waiting for it if there is
/// one, else a new one. Programs that run keep the old version until they
/// restart.
pub fn install(cfg: &Config, offer: &Offer, r: &dyn Reporter) -> Result<()> {
    let folder = installation()?;
    let dir = cfg.data_dir.join(DOWNLOADS);
    let waiting = dir.join(archive_name(&offer.version));
    // Checked now, whenever it was downloaded.
    let archive = if is_offered(&waiting, offer) {
        waiting
    } else {
        r.step(&format!("Downloading wsv {}", offer.version));
        fetch(&dir, offer, r)?
    };
    r.step(&format!("Installing wsv {}", offer.version));
    let result = replace(&folder, &archive);
    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir(&dir);
    result?;
    #[cfg(windows)]
    crate::uninstall::refresh_installed_app(&offer.version);
    Ok(())
}

/// Unpacks `archive` beside `folder`, checks it and swaps it in.
fn replace(folder: &Path, archive: &Path) -> Result<()> {
    let stage = beside(folder, STAGE)?;
    if abandoned(&stage) {
        let _ = fsutil::remove_all(&stage);
    }
    // Its creation is the lock: one update at a time.
    fs::create_dir(&stage).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => Error::new("Another update of wsv is being installed.")
            .hint(format!(
                "Wait for it. If none is running, delete {} and try again.",
                posix(&stage)
            )),
        _ => Error::new(format!("Could not create {}: {e}", posix(&stage))),
    })?;
    let new = stage.join("wsv");
    let result = extract(archive, &new, &Silent)
        .and_then(|()| check_new(&new))
        .and_then(|()| swap(folder, &new));
    let _ = fsutil::remove_all(&stage);
    result
}

/// The unpacked release holds what an install needs, or nothing changes.
fn check_new(new: &Path) -> Result<()> {
    let programs = ["wsv", "wsv-gui"].map(platform::exe_name);
    for name in programs.iter().map(String::as_str).chain([MARKER]) {
        if !new.join(name).is_file() {
            return Err(Error::new(format!(
                "The release has no {name}, so it was not installed."
            )));
        }
    }
    Ok(())
}

/// Swaps the entries of `folder` for those of `new`. The old ones are
/// renamed, as a program that runs can't be deleted; every rename is undone
/// if one fails.
fn swap(folder: &Path, new: &Path) -> Result<()> {
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut old: Vec<PathBuf> = Vec::new();
    let result = (|| -> io::Result<()> {
        let mut rename = |from: PathBuf, to: PathBuf| -> io::Result<()> {
            fsutil::rename(&from, &to).map_err(|e| fsutil::with_path(e, &from))?;
            done.push((from, to));
            Ok(())
        };
        let names = |dir: &Path| -> io::Result<Vec<std::ffi::OsString>> {
            fs::read_dir(dir)?.map(|e| Ok(e?.file_name())).collect()
        };
        for name in names(folder)? {
            if name.to_string_lossy().starts_with(OLD) {
                continue;
            }
            let aside = folder.join(format!(
                "{OLD}{}-{}",
                std::process::id(),
                name.to_string_lossy()
            ));
            rename(folder.join(&name), aside.clone())?;
            old.push(aside);
        }
        for name in names(new)? {
            rename(new.join(&name), folder.join(&name))?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        for (from, to) in done.iter().rev() {
            let _ = fsutil::rename(to, from);
        }
        let file = fsutil::error_path(&e).map(posix);
        let err = Error::new(format!(
            "Could not install the update, so wsv is as it was: {e}"
        ));
        return Err(match file {
            Some(f) => err.hint(format!(
                "{f} may be in use: close what uses it, then retry."
            )),
            None => err,
        });
    }
    // Those in use go later (`clean_up`).
    for path in old {
        let _ = fsutil::remove_all(&path);
    }
    Ok(())
}

/// Deletes what an earlier update could not (old programs that were in use,
/// what a crash left), and corrects wsv's version in Windows' installed
/// apps.
pub fn clean_up() {
    let Ok(folder) = installation() else { return };
    #[cfg(windows)]
    crate::uninstall::refresh_installed_app(crate::VERSION);
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(OLD) {
            let _ = fsutil::remove_all(&entry.path());
        }
    }
    if let Ok(stage) = beside(&folder, STAGE)
        && abandoned(&stage)
    {
        let _ = fsutil::remove_all(&stage);
    }
}

/// Has the old copy of this very program, still running after `wsv
/// self-update`, deleted once it exits. (The app restarts instead, and its
/// new version cleans up.)
#[cfg(windows)]
pub fn delete_own_copy_after_exit() {
    let Ok(folder) = installation() else { return };
    let own = format!("{OLD}{}-", std::process::id());
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&own) {
            let _ = platform::delete_after_exit(&entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use graviola::signing::eddsa::Ed25519SigningKey;
    use std::io::Write;

    const PLATFORM: &str = "windows-x86_64";

    fn key() -> (Ed25519SigningKey, String) {
        let key = Ed25519SigningKey::from_bytes(&[7; 32]).unwrap();
        let public = STANDARD.encode(key.public_key().as_bytes());
        (key, public)
    }

    fn sign(key: &Ed25519SigningKey, message: &[u8]) -> String {
        STANDARD.encode(key.sign(message))
    }

    fn manifest(version: &str, url: &str) -> String {
        format!(
            r#"{{"id":"{APP_ID}","version":"{version}","notes":" New. \n","platforms":{{"{PLATFORM}":{{"url":"{url}","sha256":"{}","size":3}}}}}}"#,
            "AB".repeat(32)
        )
    }

    #[test]
    fn a_signed_newer_release_is_offered() {
        let (key, public) = key();
        let read = |m: &str, current: &str, platform: &str| {
            let sig = sign(&key, &[CONTEXT, m.as_bytes()].concat());
            read_feed(m.as_bytes(), &sig, &public, current, platform)
        };
        let m = manifest("0.10.0", "https://example.com/wsv.zip");
        let Found::Newer(offer) = read(&m, "0.9.9", PLATFORM).unwrap() else {
            panic!("not offered");
        };
        assert_eq!(offer.version, "0.10.0");
        assert_eq!(offer.notes.as_deref(), Some("New."));
        assert_eq!(offer.sha256, "ab".repeat(32));
        assert_eq!(read(&m, "0.10.0", PLATFORM).unwrap(), Found::UpToDate);
        assert_eq!(read(&m, "1.0.0", PLATFORM).unwrap(), Found::UpToDate);
        assert_eq!(read(&m, "0.1.0", "linux-x86_64").unwrap(), Found::UpToDate);

        // Signed, but not something to install.
        for bad in [
            manifest("0.10.0", "http://example.com/wsv.zip"),
            manifest("../evil", "https://example.com/wsv.zip"),
            m.replace(APP_ID, "other.app"),
            m.replace(&"AB".repeat(32), "00"),
            "not json".to_owned(),
        ] {
            assert!(read(&bad, "0.9.9", PLATFORM).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_manifest_not_signed_by_the_key_is_refused() {
        let (key, public) = key();
        let m = manifest("9.0.0", "https://example.com/wsv.zip");
        let good = sign(&key, &[CONTEXT, m.as_bytes()].concat());
        let read = |m: &str, sig: &str, public: &str| {
            read_feed(m.as_bytes(), sig, public, "0.1.0", PLATFORM)
        };
        assert!(read(&m, &good, &public).is_ok());
        // Changed after signing, no signature, signed as something else,
        // another key's.
        assert!(read(&m.replace("9.0.0", "9.0.1"), &good, &public).is_err());
        assert!(read(&m, "", &public).is_err());
        assert!(read(&m, "AAAA", &public).is_err());
        assert!(read(&m, &sign(&key, m.as_bytes()), &public).is_err());
        assert!(read(&m, &good, PUBLIC_KEY).is_err());
    }

    /// `scripts/release.ps1` runs this on what it built
    /// (`WSV_VERIFY_RELEASE` = its output folder); elsewhere it passes.
    #[test]
    fn built_release_verifies() {
        let Some(dir) = std::env::var_os("WSV_VERIFY_RELEASE") else {
            return;
        };
        let dir = Path::new(&dir);
        let manifest = fs::read(dir.join("latest.json")).unwrap();
        let signature = fs::read_to_string(dir.join("latest.json.sig")).unwrap();
        let found = read_feed(&manifest, &signature, PUBLIC_KEY, "0.0.0", PLATFORM)
            .expect("signed with the release key");
        assert!(matches!(found, Found::Newer(_)));
    }

    /// A folder like an install, holding `version` of everything.
    fn folder(dir: &Path, version: &str) {
        fs::create_dir_all(dir).unwrap();
        for name in [
            platform::exe_name("wsv"),
            platform::exe_name("wsv-gui"),
            MARKER.to_owned(),
        ] {
            fs::write(dir.join(name), version).unwrap();
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wsv-update-{name}-{}", std::process::id()));
        let _ = fsutil::remove_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip(path: &Path, files: &[&str], version: &str) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for f in files {
            z.start_file(
                format!("wsv/{f}"),
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(version.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn an_update_replaces_the_folder_or_nothing() {
        let dir = scratch("replace");
        let app = dir.join("app");
        folder(&app, "1");
        fs::write(app.join("gone-in-2.txt"), "1").unwrap();
        let (exe, gui) = (platform::exe_name("wsv"), platform::exe_name("wsv-gui"));
        let archive = dir.join("new.zip");

        // Not a whole release: nothing changes.
        zip(&archive, &[&exe, MARKER], "2");
        assert!(replace(&app, &archive).is_err());
        assert_eq!(fs::read_to_string(app.join(&exe)).unwrap(), "1");

        // One update at a time.
        zip(&archive, &[&exe, &gui, MARKER], "2");
        let stage = beside(&app, STAGE).unwrap();
        fs::create_dir(&stage).unwrap();
        assert!(replace(&app, &archive).is_err());
        fs::remove_dir(&stage).unwrap();

        replace(&app, &archive).unwrap();
        for f in [exe.as_str(), &gui, MARKER] {
            assert_eq!(fs::read_to_string(app.join(f)).unwrap(), "2");
        }
        assert_eq!(fs::read_dir(&app).unwrap().count(), 3);
        assert!(!stage.exists());
        fsutil::remove_all(&dir).unwrap();
    }

    /// A file another program holds without sharing can't be renamed.
    #[cfg(windows)]
    #[test]
    fn a_file_in_use_undoes_the_update() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("in-use");
        let (app, new) = (dir.join("app"), dir.join("new"));
        folder(&app, "1");
        folder(&new, "2");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(app.join("wsv.exe"))
            .unwrap();
        let e = swap(&app, &new).unwrap_err();
        assert!(e.hint.unwrap().contains("wsv.exe"));
        drop(held);
        for f in ["wsv.exe", "wsv-gui.exe", MARKER] {
            assert_eq!(fs::read_to_string(app.join(f)).unwrap(), "1");
        }
        assert_eq!(fs::read_dir(&app).unwrap().count(), 3);
        fsutil::remove_all(&dir).unwrap();
    }

    #[test]
    fn only_the_wanted_download_stays() {
        let dir = scratch("prepare");
        let d = dir.to_string_lossy().into_owned();
        let cfg = Config::from_lookup(HashMap::new(), move |k| {
            (k == "WSV_DATA_DIR").then(|| d.clone())
        });
        let downloads = dir.join(DOWNLOADS);
        fs::create_dir_all(&downloads).unwrap();
        let sha = hex(&Sha256::digest(b"new"));
        // Port 9 refuses: a download would fail.
        let offer = Offer::new("2.0.0", None, "https://127.0.0.1:9/wsv.zip", &sha);
        let file = |name: &str| downloads.join(name);
        fs::write(file("wsv-1.0.0.zip"), "old").unwrap();
        fs::write(file("wsv-2.0.0.zip"), "new").unwrap();
        fs::write(file("wsv-3.0.0.zip.1.part"), "arriving").unwrap();

        // There already, and whole.
        prepare(&cfg, Some(&offer)).unwrap();
        assert!(file("wsv-2.0.0.zip").exists());
        assert!(!file("wsv-1.0.0.zip").exists());
        assert!(file("wsv-3.0.0.zip.1.part").exists());

        // Changed since: not used, and a failed download leaves no parts.
        fs::write(file("wsv-2.0.0.zip"), "bad").unwrap();
        assert!(prepare(&cfg, Some(&offer)).is_err());
        assert!(!is_offered(&file("wsv-2.0.0.zip"), &offer));
        assert_eq!(fs::read_dir(&downloads).unwrap().count(), 2);

        // Skipped or switched off.
        fs::remove_file(file("wsv-3.0.0.zip.1.part")).unwrap();
        prepare(&cfg, None).unwrap();
        assert!(!downloads.exists());
        fsutil::remove_all(&dir).unwrap();
    }
}
