//! Updates of wsv itself (nsh-updater): wsv's GitHub releases carry a
//! `latest.json` signed with the release key (its public half is embedded
//! here) and a zip of `wsv/` holding `wsv.exe` and `wsv-gui.exe`.
//!
//! Checking reads the manifest and its signature over HTTPS (wsv-core's
//! client) and offers only a newer, correctly signed version. Installing
//! downloads the zip, checks its SHA-256 against the signed manifest, and
//! swaps the install folder's entries for the new ones; Windows lets a
//! running exe be renamed, so the CLI, the PHP watchdog and wsvd keep
//! running their old copy until they restart. The app then restarts, and
//! restarts an outdated wsvd at launch ([`crate::backend::Core`]).
//!
//! Only a folder that is wsv's own is replaced: it holds [`MARKER`] (the
//! release zip has it). A `cargo install` copy in `.cargo\bin` shares its
//! folder with other programs, so it is never touched: it updates with
//! `cargo install` instead.

use nsh_updater::install::Installation;
use nsh_updater::{Config, MANIFEST, SIGNATURE};
use std::path::{Path, PathBuf};
use wsv_core::install::download::{download, fetch_page};
use wsv_core::{Error, Reporter};

/// Where releases are published (GitHub Releases).
pub const REPO: &str = "ultrafastwork/wsv";
/// The app's id in the manifest.
pub const APP_ID: &str = "dev.wsv.gui";
pub use wsv_core::uninstall::MARKER;
/// The release key's public half (`nsh keygen`'s `.pub`).
const PUBLIC_KEY: &str = include_str!("../../../assets/release-key.pub");
/// A manifest or signature is small.
const SMALL: u64 = 256 * 1024;

/// A newer version on offer.
#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    UpToDate,
    Newer(Offer),
}

fn config() -> Result<Config, Error> {
    let json = serde_json::json!({
        "id": APP_ID,
        "version": wsv_core::VERSION,
        "name": "wsv",
        "github": REPO,
        "publicKey": PUBLIC_KEY.trim(),
    });
    Config::parse(json.to_string().as_bytes())
        .map_err(|e| Error::new(format!("The updater's settings are not valid: {e}")))
}

/// Asks the release feed for a newer version.
pub fn check() -> Result<Found, Error> {
    let cfg = config()?;
    let manifest_url = cfg.manifest_url();
    let signature_url = cfg
        .signature_url()
        .ok_or_else(|| Error::new("The updater has no release key."))?;
    let manifest = fetch_page(&manifest_url, SMALL).map_err(|e| {
        Error::new(format!("Could not read the release feed: {}", e.message))
            .hint("Check your internet connection, then try again.")
    })?;
    let signature = fetch_page(&signature_url, SMALL)?;
    let found = cfg
        .check(
            manifest.as_bytes(),
            Some(signature.as_bytes()),
            &nsh_updater::platform(),
        )
        .map_err(|e| Error::new(format!("The release feed was refused: {e}")))?;
    Ok(match found {
        None => Found::UpToDate,
        Some(a) => match a.sha256 {
            Some(sha256) => Found::Newer(Offer {
                version: a.version,
                notes: a.notes,
                url: a.url,
                sha256,
                size: a.size,
            }),
            // A page to send the user to: not something to install here.
            None => Found::UpToDate,
        },
    })
}

/// This running copy's install folder, if an update may replace it;
/// otherwise why not.
pub fn installation() -> Result<(PathBuf, Installation), Error> {
    let exe = std::env::current_exe()
        .map_err(|e| Error::new(format!("Could not find this program: {e}")))?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::new("This program has no folder."))?
        .to_path_buf();
    if !dir.join(MARKER).is_file() {
        return Err(Error::new(format!(
            "This copy of wsv was not installed from a release (it runs from {}), so it can't update itself.",
            wsv_core::fsutil::posix(&dir)
        ))
        .hint(
            "Install the release into %LOCALAPPDATA%\\Programs\\wsv (README: Install), or update this copy with cargo install.",
        ));
    }
    let inst = Installation::directory(&dir, &exe)
        .ok_or_else(|| Error::new("This program is not in its install folder."))?;
    if !inst.can_install() {
        return Err(Error::new(format!(
            "Can't write next to {}, so the update can't be installed.",
            wsv_core::fsutil::posix(&dir)
        )));
    }
    Ok((dir, inst))
}

/// Deletes what an earlier update could not (the old exes, in use then),
/// and corrects wsv's version in Windows' installed apps.
pub fn clean_up() {
    wsv_core::uninstall::refresh_installed_app();
    if let Ok((_, inst)) = installation() {
        inst.remove_leftovers();
    }
}

/// Downloads `offer`, checks it and installs it over this copy. The caller
/// restarts the app.
pub fn install(offer: &Offer, r: &dyn Reporter) -> Result<(), Error> {
    let (_, inst) = installation()?;
    let archive =
        std::env::temp_dir().join(format!("wsv-{}-{}.zip", offer.version, std::process::id()));
    r.step(&format!("Downloading wsv {}", offer.version));
    download(&offer.url, &archive, &offer.sha256, r)?;
    let result = check_size(&archive, offer.size).and_then(|()| {
        r.step("Installing");
        inst.install(&archive)
            .map_err(|e| Error::new(format!("Could not install the update: {e}")))
    });
    let _ = std::fs::remove_file(&archive);
    result.map(|_| ())
}

fn check_size(archive: &Path, size: Option<u64>) -> Result<(), Error> {
    let Some(size) = size else { return Ok(()) };
    let len = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    if len == size {
        Ok(())
    } else {
        Err(Error::new(format!(
            "The download has {len} bytes, the release says {size}."
        )))
    }
}

/// The manifest's and signature's URLs (for the docs and the release
/// script's check).
pub fn feed_urls() -> (String, String) {
    let base = format!("https://github.com/{REPO}/releases/latest/download");
    (format!("{base}/{MANIFEST}"), format!("{base}/{SIGNATURE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_valid_and_signed() {
        let cfg = config().unwrap();
        assert_eq!(cfg.manifest_url(), feed_urls().0);
        assert_eq!(cfg.signature_url(), Some(feed_urls().1));
    }

    /// `scripts/release.ps1` runs this on what it built
    /// (`WSV_VERIFY_RELEASE` = its output folder); elsewhere it passes.
    #[test]
    fn built_release_verifies() {
        let Some(dir) = std::env::var_os("WSV_VERIFY_RELEASE") else {
            return;
        };
        let dir = Path::new(&dir);
        let manifest = std::fs::read(dir.join(MANIFEST)).unwrap();
        let signature = std::fs::read(dir.join(SIGNATURE)).unwrap();
        nsh_updater::verify(PUBLIC_KEY.trim(), &manifest, &signature)
            .expect("signed with the release key");
        let m: nsh_updater::Manifest = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(m.id, APP_ID);
        assert!(m.platforms.contains_key("windows-x86_64"));
    }

    #[test]
    fn refuses_unsigned_and_older_manifests() {
        let cfg = config().unwrap();
        let manifest = br#"{"id":"dev.wsv.gui","version":"99.0.0","platforms":{"windows-x86_64":{"url":"wsv.zip","sha256":"00"}}}"#;
        // Signed with another key.
        let other =
            nsh_updater::sign("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=", manifest).unwrap();
        assert!(
            cfg.check(manifest, Some(other.as_bytes()), "windows-x86_64")
                .is_err()
        );
        assert!(cfg.check(manifest, None, "windows-x86_64").is_err());
    }
}
