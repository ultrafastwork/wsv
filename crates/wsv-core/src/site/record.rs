//! What wsv remembers about each site it created: one JSON file per site in
//! `WSV_DATA_DIR/sites/<name>.json`. It is what makes a folder a site:
//! other folders in the document root are the user's own. Only a site from
//! before the records has none; its Nginx config shows it is one
//! (`older_site`), and its folder and domain follow from its name.

use crate::config::Config;
use crate::error::{Context, Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The record format this wsv writes. Records from a newer wsv are refused
/// rather than misread.
pub const SCHEMA: u32 = 1;

/// Who made the site's folder, which decides what `site delete` removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderOrigin {
    /// wsv created it: deleting the site deletes it.
    Created,
    /// The user picked an empty folder that already existed: deleting the
    /// site empties it but keeps the folder.
    Existing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteRecord {
    pub schema: u32,
    /// The site name (database, Nginx config and record file are named after it).
    pub name: String,
    /// The title given to the WordPress installer, if it ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The site's folder (Nginx `root`), absolute.
    pub path: PathBuf,
    /// The host name it is served at (Nginx `server_name`, hosts entry).
    pub domain: String,
    /// When it was created, ISO 8601 UTC.
    pub created: String,
    pub folder: FolderOrigin,
    /// Served over HTTPS (port 80 redirects). Records written before HTTPS
    /// existed have no such field: plain HTTP.
    #[serde(default)]
    pub https: bool,
    /// The WordPress folder or backup the site was started from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PathBuf>,
    /// The PHP minor version the site is pinned to ("8.3"); `None`: the
    /// active version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub php: Option<String>,
}

impl SiteRecord {
    /// The pinned PHP minor version, if any.
    pub fn php_minor(&self) -> Option<crate::service::php_pool::Minor> {
        self.php
            .as_deref()
            .and_then(crate::service::php_pool::Minor::parse)
    }
}

/// The folder holding the records.
pub fn dir(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("sites")
}

/// A site's record file.
pub fn file(cfg: &Config, name: &str) -> PathBuf {
    dir(cfg).join(format!("{name}.json"))
}

/// Read and check a record's text; `name` is the one its file is named after.
fn parse(text: &str, name: &str, file: &Path) -> Result<SiteRecord> {
    let broken = |why: String| {
        Error::new(format!("Site record {} is invalid: {why}", file.display()))
            .hint("Fix or delete the file; the site's folder is not affected.")
    };
    let rec: SiteRecord = serde_json::from_str(text).map_err(|e| broken(e.to_string()))?;
    if rec.schema > SCHEMA {
        return Err(Error::new(format!(
            "Site record {} was written by a newer wsv (format {}).",
            file.display(),
            rec.schema
        ))
        .hint("Update wsv: cargo install, or the release you use"));
    }
    let same_name = if crate::platform::CASE_INSENSITIVE_PATHS {
        rec.name.eq_ignore_ascii_case(name)
    } else {
        rec.name == name
    };
    if !same_name {
        return Err(broken(format!("it names the site \"{}\"", rec.name)));
    }
    super::validate_name(&rec.name, false).map_err(|e| broken(e.message))?;
    if !rec.path.is_absolute() {
        return Err(broken("the site's path is not absolute".into()));
    }
    super::place::check_domain_syntax(&rec.domain).map_err(|e| broken(e.message))?;
    if let Some(php) = &rec.php
        && crate::service::php_pool::Minor::parse(php).map(|m| m.to_string()) != Some(php.clone())
    {
        return Err(broken(format!(
            "\"php\" is \"{php}\", not a PHP version such as 8.3"
        )));
    }
    Ok(rec)
}

/// A site's record, if it has one.
pub fn load(cfg: &Config, name: &str) -> Result<Option<SiteRecord>> {
    let path = file(cfg, name);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text, name, &path).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::new(format!(
            "Could not read {}: {e}",
            path.display()
        ))),
    }
}

/// Every record, plus a message for each file that could not be read.
pub fn all(cfg: &Config) -> (Vec<SiteRecord>, Vec<String>) {
    let (mut records, mut problems) = (Vec::new(), Vec::new());
    let Ok(entries) = std::fs::read_dir(dir(cfg)) else {
        return (records, problems);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => match n.strip_suffix(".json") {
                Some(stem) => stem.to_owned(),
                None => continue,
            },
            None => continue,
        };
        let read = std::fs::read_to_string(&path)
            .map_err(|e| Error::new(format!("Could not read {}: {e}", path.display())))
            .and_then(|text| parse(&text, &name, &path));
        match read {
            Ok(r) => records.push(r),
            Err(e) => problems.push(e.message),
        }
    }
    (records, problems)
}

/// Write a record (to a temporary file first, so a crash leaves the old one).
pub fn save(cfg: &Config, rec: &SiteRecord) -> Result<PathBuf> {
    let folder = dir(cfg);
    std::fs::create_dir_all(&folder)
        .context(|| format!("Could not create {}", folder.display()))?;
    let path = file(cfg, &rec.name);
    let tmp = path.with_extension("json.tmp");
    let mut text = serde_json::to_string_pretty(rec)
        .map_err(|e| Error::new(format!("Could not write the site record: {e}")))?;
    text.push('\n');
    std::fs::write(&tmp, text).context(|| format!("Could not write {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).context(|| format!("Could not write {}", path.display()))?;
    Ok(path)
}

/// Delete a site's record, if it has one.
pub fn remove(cfg: &Config, name: &str) -> Result<()> {
    let path = file(cfg, name);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::new(format!(
            "Could not delete {}: {e}",
            path.display()
        ))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(data: &Path) -> Config {
        let data = data.to_string_lossy().into_owned();
        Config::from_lookup(HashMap::new(), move |k| {
            (k == "WSV_DATA_DIR").then(|| data.clone())
        })
    }

    fn record(name: &str, path: &str) -> SiteRecord {
        SiteRecord {
            schema: SCHEMA,
            name: name.into(),
            title: Some("My Shop".into()),
            path: std::env::temp_dir().join(path),
            domain: format!("{name}.test"),
            created: "2026-11-23T10:00:00Z".into(),
            folder: FolderOrigin::Created,
            https: false,
            source: None,
            php: None,
        }
    }

    #[test]
    fn older_records_are_plain_http() {
        let path = std::env::temp_dir()
            .join("shop")
            .to_string_lossy()
            .replace('\\', "/");
        let text = format!(
            r#"{{"schema":1,"name":"shop","path":"{path}","domain":"shop.test","created":"2026-11-23T10:00:00Z","folder":"created"}}"#
        );
        let rec = parse(&text, "shop", Path::new("shop.json")).unwrap();
        assert!(!rec.https);
        let with = serde_json::to_string(&SiteRecord { https: true, ..rec }).unwrap();
        assert!(with.contains("\"https\":true"));
        assert!(parse(&with, "shop", Path::new("shop.json")).unwrap().https);
    }

    #[test]
    fn saves_loads_and_removes() {
        let data = std::env::temp_dir().join(format!("wsv-records-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let cfg = cfg(&data);
        assert_eq!(load(&cfg, "shop").unwrap(), None);
        assert!(all(&cfg).0.is_empty());
        let rec = record("shop", "shop");
        save(&cfg, &rec).unwrap();
        assert_eq!(load(&cfg, "shop").unwrap(), Some(rec.clone()));
        let text = std::fs::read_to_string(file(&cfg, "shop")).unwrap();
        assert!(text.contains("\"folder\": \"created\""), "{text}");

        // A broken file is reported, the rest still listed.
        std::fs::write(file(&cfg, "bad"), "{").unwrap();
        std::fs::write(dir(&cfg).join("notes.txt"), "").unwrap();
        let (records, problems) = all(&cfg);
        assert_eq!(records, [rec]);
        assert_eq!(problems.len(), 1);
        assert!(load(&cfg, "bad").is_err());

        // Named after another site, from a newer wsv, or with a bad domain.
        let mut other = record("other", "o");
        std::fs::write(file(&cfg, "x"), serde_json::to_string(&other).unwrap()).unwrap();
        assert!(
            load(&cfg, "x")
                .unwrap_err()
                .message
                .contains("names the site")
        );
        other.schema = SCHEMA + 1;
        std::fs::write(file(&cfg, "other"), serde_json::to_string(&other).unwrap()).unwrap();
        assert!(
            load(&cfg, "other")
                .unwrap_err()
                .message
                .contains("newer wsv")
        );
        let mut bad_domain = record("dom", "d");
        bad_domain.domain = "a b".into();
        std::fs::write(
            file(&cfg, "dom"),
            serde_json::to_string(&bad_domain).unwrap(),
        )
        .unwrap();
        assert!(load(&cfg, "dom").is_err());

        // A PHP pin round-trips; a malformed one is refused.
        let pinned = SiteRecord {
            php: Some("8.3".into()),
            ..record("pin", "p")
        };
        save(&cfg, &pinned).unwrap();
        let loaded = load(&cfg, "pin").unwrap().unwrap();
        assert_eq!(loaded.php_minor().map(|m| m.base_port()), Some(18300));
        for bad in ["8.3.1", "8", "x"] {
            let rec = SiteRecord {
                php: Some(bad.into()),
                ..record("pin", "p")
            };
            std::fs::write(file(&cfg, "pin"), serde_json::to_string(&rec).unwrap()).unwrap();
            assert!(load(&cfg, "pin").is_err(), "{bad}");
        }
        remove(&cfg, "pin").unwrap();

        remove(&cfg, "shop").unwrap();
        remove(&cfg, "shop").unwrap();
        assert_eq!(load(&cfg, "shop").unwrap(), None);
        std::fs::remove_dir_all(&data).unwrap();
    }
}
