//! "Start from": a new site made from an existing WordPress folder (copied;
//! the original is never changed), a backup archive (zip, .tar.gz,
//! .tar.xz) of the files plus a `.sql` or `.sql.gz` dump, or an
//! All-in-One WP Migration backup (`.wpress`, see [`super::wpress`]).
//!
//! The dump is the one `.sql`/`.sql.gz` file next to WordPress (or one
//! folder away from it), or the one the user names. It never ends up in
//! the site's folder, where Nginx would serve it.

use super::wordpress;
use super::wpress::{self, Wpress};
use crate::config::Config;
use crate::error::{Context, Error, Result};
use crate::fsutil;
use crate::install::{Format, extract};
use crate::service::Reporter;
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// What a site starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// A WordPress folder, copied.
    Folder,
    /// A zip, .tar.gz or .tar.xz backup, extracted.
    Archive,
    /// An All-in-One WP Migration backup: its `wp-content` over a fresh
    /// download of the WordPress version it names.
    Wpress,
}

impl SourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "WordPress folder",
            Self::Archive => "Backup archive",
            Self::Wpress => "All-in-One WP Migration backup",
        }
    }
}

/// Where a new site's files and database come from.
#[derive(Debug, Clone)]
pub struct SourceOptions {
    /// A WordPress folder or a backup archive.
    pub from: PathBuf,
    /// The dump to import; `None`: the one found in `from`.
    pub sql: Option<PathBuf>,
}

/// What a source holds, checked before anything is made.
#[derive(Debug, Clone, Serialize)]
pub struct SourceCheck {
    pub kind: SourceKind,
    /// The source, absolute.
    pub path: PathBuf,
    /// The dump: the given one, the one found (a folder's), or the name of
    /// the one inside a zip. `None` for a .tar.* archive: it is looked for
    /// once extracted.
    pub dump: Option<PathBuf>,
    /// WordPress's version, when it can be read without extracting.
    pub version: Option<String>,
}

/// Whether `name` is a dump file name (`.sql`, `.sql.gz`).
pub fn is_dump_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".sql") || n.ends_with(".sql.gz")
}

/// A folder WordPress lives in: `wp-includes`, plus `wp-content` or
/// `wp-load.php`.
pub fn is_wordpress(dir: &Path) -> bool {
    dir.join("wp-includes").is_dir()
        && (dir.join("wp-content").is_dir() || dir.join("wp-load.php").is_file())
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// WordPress in `top` or up to two folders below it (the first level that
/// has one; two at the same level is an error).
pub fn find_wordpress(top: &Path) -> Result<PathBuf> {
    let mut level = vec![top.to_path_buf()];
    for _ in 0..3 {
        let found: Vec<&PathBuf> = level.iter().filter(|d| is_wordpress(d)).collect();
        match found.as_slice() {
            [one] => return Ok((*one).clone()),
            [] => {}
            more => {
                return Err(Error::new(format!(
                    "{} holds more than one WordPress: {}",
                    fsutil::posix(top),
                    more.iter()
                        .map(|p| fsutil::posix(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
        level = level.iter().flat_map(|d| subdirs(d)).collect();
    }
    Err(Error::new(format!(
        "No WordPress in {} (a folder with wp-includes and wp-content).",
        fsutil::posix(top)
    ))
    .hint("Pick the folder (or backup) that holds WordPress's files"))
}

/// Dump files in `top` and one folder below it, and directly in
/// WordPress's folder `wp` (whose subfolders are WordPress's own).
fn find_dumps(top: &Path, wp: &Path) -> Vec<PathBuf> {
    let files = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .map(|it| {
                it.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .filter(|e| is_dump_name(&e.file_name().to_string_lossy()))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = files(top);
    for d in subdirs(top) {
        out.extend(files(&d));
    }
    out.extend(files(wp));
    out.sort();
    out.dedup();
    out
}

/// The one dump among `found`.
fn one_dump(found: Vec<PathBuf>, source: &Path) -> Result<PathBuf> {
    let shown = fsutil::posix(source);
    match found.len() {
        1 => Ok(found.into_iter().next().unwrap_or_default()),
        0 => Err(
            Error::new(format!("No database dump (.sql or .sql.gz) in {shown}."))
                .hint("Name the dump: --sql <file> (the GUI: Database dump → Change…)"),
        ),
        _ => Err(Error::new(format!(
            "More than one database dump in {shown}: {}",
            found
                .iter()
                .map(|p| p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned())
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .hint("Name the one to import: --sql <file> (the GUI: Database dump → Change…)")),
    }
}

fn check_dump_file(sql: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(sql)
        .map_err(|e| Error::new(format!("Invalid dump path {}: {e}", sql.display())))?;
    let shown = fsutil::posix(&path);
    match fs::metadata(&path) {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Err(Error::new(format!("{shown} is not a file."))),
        Err(e) => {
            return Err(Error::new(format!(
                "Database dump not found: {shown} ({e})"
            )));
        }
    }
    if !is_dump_name(&shown) {
        return Err(Error::new(format!(
            "{shown} is not a database dump (.sql or .sql.gz)."
        )));
    }
    Ok(path)
}

/// Refuse a multisite WordPress (its addresses live in more tables, per
/// site): wsv makes single sites.
fn check_not_multisite(wp: &Path) -> Result<()> {
    let config = fs::read_to_string(wp.join("wp-config.php")).unwrap_or_default();
    if wordpress::is_multisite(&config) {
        return Err(Error::new(format!(
            "{} is a WordPress multisite network; wsv makes single sites.",
            fsutil::posix(wp)
        )));
    }
    Ok(())
}

/// Check a source before anything is made: what it is, that it holds
/// WordPress, and which dump will be imported.
pub fn check_source(src: &SourceOptions) -> Result<SourceCheck> {
    if src.from.as_os_str().is_empty() {
        return Err(Error::new(
            "Pick a WordPress folder or a backup to start from.",
        ));
    }
    let path = std::path::absolute(&src.from)
        .map_err(|e| Error::new(format!("Invalid path {}: {e}", src.from.display())))?;
    let shown = fsutil::posix(&path);
    let meta = fs::metadata(&path).map_err(|e| Error::new(format!("Not found: {shown} ({e})")))?;
    let given = src.sql.as_deref().map(check_dump_file).transpose()?;
    if meta.is_dir() {
        let wp = find_wordpress(&path)?;
        check_not_multisite(&wp)?;
        let dump = match given {
            Some(d) => d,
            None => one_dump(find_dumps(&path, &wp), &path)?,
        };
        return Ok(SourceCheck {
            kind: SourceKind::Folder,
            version: wordpress::version(&wp),
            dump: Some(dump),
            path,
        });
    }
    let Ok(format) = Format::of_file(&path) else {
        let named = shown.to_ascii_lowercase().ends_with(".wpress");
        if !named && !wpress::looks_like(&path) {
            return Err(Error::new(format!(
                "{shown} is neither a folder nor a zip, .tar.gz, .tar.xz or .wpress backup."
            )));
        }
        let w = Wpress::open(&path)?;
        w.check_supported()?;
        let dump = match given {
            Some(d) => d,
            None if w.has_dump() => PathBuf::from(wpress::DUMP_NAME),
            None => {
                return Err(Error::new(format!(
                    "{shown} has no database dump (it was exported without the database)."
                ))
                .hint("Name a dump: --sql <file> (the GUI: Database dump → Change…)"));
            }
        };
        return Ok(SourceCheck {
            kind: SourceKind::Wpress,
            version: w.package.wp_version.clone(),
            dump: Some(dump),
            path,
        });
    };
    let dump = match (given, format) {
        (Some(d), _) => Some(d),
        (None, Format::Zip) => Some(zip_dump(&path)?),
        (None, _) => None,
    };
    Ok(SourceCheck {
        kind: SourceKind::Archive,
        path,
        dump,
        version: None,
    })
}

/// The dump inside a zip (read from its directory, nothing extracted),
/// after checking it holds WordPress.
fn zip_dump(path: &Path) -> Result<PathBuf> {
    let shown = fsutil::posix(path);
    let file = fs::File::open(path).context(|| format!("Could not open {shown}"))?;
    let zip = zip::ZipArchive::new(BufReader::new(file))
        .map_err(|e| Error::new(format!("{shown} is not a valid zip file: {e}")))?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(std::borrow::Cow::into_owned))
        .collect();
    let depth = |n: &str| n.trim_end_matches('/').split('/').count();
    if !names
        .iter()
        .any(|n| n.ends_with("wp-includes/version.php") && depth(n) <= 4)
    {
        return Err(Error::new(format!(
            "No WordPress in {shown} (no wp-includes folder)."
        )));
    }
    // A single top folder is dropped when extracting; allow one more level.
    let found: Vec<PathBuf> = names
        .iter()
        .filter(|n| is_dump_name(n) && depth(n) <= 3)
        .map(PathBuf::from)
        .collect();
    one_dump(found, path)
}

/// Open a dump for reading, decompressing a `.sql.gz`.
pub fn open_dump(path: &Path) -> std::io::Result<Box<dyn BufRead + Send>> {
    let mut file = BufReader::with_capacity(1 << 18, fs::File::open(path)?);
    let gz = file.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    Ok(if gz {
        Box::new(BufReader::with_capacity(
            1 << 18,
            flate2::read::MultiGzDecoder::new(file),
        ))
    } else {
        Box::new(file)
    })
}

/// A folder removed when dropped.
pub(crate) struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fsutil::remove_all(&self.0);
    }
}

/// A site folder filled from a source.
pub(crate) struct Filled {
    pub kind: SourceKind,
    /// The dump to import (in the staging folder for an archive).
    pub dump: PathBuf,
    /// How to show the dump: its path, or `<archive> → <name in it>`.
    pub dump_shown: String,
    /// The table prefix the site had, for a dump that names its tables with
    /// a placeholder (.wpress): from its package.json.
    pub prefix: Option<String>,
    _staging: Option<Staging>,
}

/// A new staging folder in wsv's data folder.
fn staging(cfg: &Config) -> Result<Staging> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = cfg.data_dir.join("tmp").join(format!("import-{nanos}"));
    fs::create_dir_all(&dir).context(|| format!("Could not create {}", dir.display()))?;
    Ok(Staging(dir))
}

/// Move (or, across drives, copy) everything in `from` into `to`.
fn move_into(from: &Path, to: &Path) -> Result<()> {
    for entry in fs::read_dir(from).context(|| format!("Could not read {}", from.display()))? {
        let entry = entry.context(|| format!("Could not read {}", from.display()))?;
        let dest = to.join(entry.file_name());
        let src = entry.path();
        if fs::rename(&src, &dest).is_err() {
            if src.is_dir() {
                fsutil::copy_dir(&src, &dest)
            } else {
                fs::copy(&src, &dest).map(drop)
            }
            .context(|| format!("Could not copy {} to {}", src.display(), dest.display()))?;
        }
    }
    Ok(())
}

/// Remove dump files from the top of the site's folder: Nginx would serve them.
fn remove_dumps(site: &Path) -> Result<()> {
    for entry in fs::read_dir(site).context(|| format!("Could not read {}", site.display()))? {
        let entry = entry.context(|| format!("Could not read {}", site.display()))?;
        if entry.file_type().is_ok_and(|t| t.is_file())
            && is_dump_name(&entry.file_name().to_string_lossy())
        {
            fs::remove_file(entry.path())
                .context(|| format!("Could not remove {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Copy or extract the source's WordPress into `site` (an empty folder) and
/// find the dump.
pub(crate) fn fill(
    cfg: &Config,
    src: &SourceOptions,
    check: &SourceCheck,
    site: &Path,
    r: &dyn Reporter,
) -> Result<Filled> {
    if fsutil::same_or_inside(site, &check.path) || fsutil::same_or_inside(&check.path, site) {
        return Err(Error::new(format!(
            "The site's folder and the source overlap: {} and {}",
            fsutil::posix(site),
            fsutil::posix(&check.path)
        )));
    }
    match check.kind {
        SourceKind::Folder => {
            r.step("Copying the site's files");
            let wp = find_wordpress(&check.path)?;
            fsutil::copy_dir(&wp, site)
                .map_err(|e| Error::new(format!("Could not copy {}: {e}", fsutil::posix(&wp))))?;
            remove_dumps(site)?;
            let dump = match &check.dump {
                Some(d) => d.clone(),
                None => one_dump(find_dumps(&check.path, &wp), &check.path)?,
            };
            Ok(Filled {
                kind: check.kind,
                dump_shown: fsutil::posix(&dump),
                dump,
                prefix: None,
                _staging: None,
            })
        }
        SourceKind::Wpress => fill_wpress(cfg, src, check, site, r),
        SourceKind::Archive => {
            r.step("Extracting the backup");
            let staging = staging(cfg)?;
            let top = staging.0.join("backup");
            extract(&check.path, &top, r)?;
            let wp = find_wordpress(&top)?;
            check_not_multisite(&wp)?;
            let (dump, dump_shown) = match &src.sql {
                Some(_) => {
                    let d = check.dump.clone().unwrap_or_default();
                    (d.clone(), fsutil::posix(&d))
                }
                None => {
                    let d = one_dump(find_dumps(&top, &wp), &check.path)?;
                    let inner = d.strip_prefix(&top).unwrap_or(&d).to_path_buf();
                    let shown =
                        format!("{} → {}", fsutil::posix(&check.path), fsutil::posix(&inner));
                    (d, shown)
                }
            };
            // A dump inside WordPress's folder stays behind in staging.
            let keep = if dump.parent() == Some(wp.as_path()) {
                let moved = staging.0.join(dump.file_name().unwrap_or_default());
                fs::rename(&dump, &moved)
                    .context(|| format!("Could not move {}", dump.display()))?;
                moved
            } else {
                dump
            };
            move_into(&wp, site)?;
            remove_dumps(site)?;
            Ok(Filled {
                kind: check.kind,
                dump: keep,
                dump_shown,
                prefix: None,
                _staging: Some(staging),
            })
        }
    }
}

/// A .wpress: WordPress (the version it was exported from, else the
/// latest) downloaded into `site`, then the backup's `wp-content` over it.
fn fill_wpress(
    cfg: &Config,
    src: &SourceOptions,
    check: &SourceCheck,
    site: &Path,
    r: &dyn Reporter,
) -> Result<Filled> {
    let w = Wpress::open(&check.path)?;
    w.check_supported()?;
    let release = match &w.package.wp_version {
        Some(v) => {
            r.step(&format!("Looking up WordPress {v} (the backup's version)"));
            match wordpress::validate_version(v).and_then(|()| wordpress::resolve_version(v)) {
                Ok(found) => found,
                Err(e) => {
                    r.warn(&format!(
                        "WordPress {v} can't be downloaded ({}); using the latest release.",
                        e.message
                    ));
                    None
                }
            }
        }
        None => None,
    };
    match &release {
        Some(v) => r.step(&format!("Downloading WordPress {v}")),
        None => r.step("Downloading WordPress"),
    }
    wordpress::download(site, release.as_deref(), r)?;
    r.step("Extracting the backup");
    let staging = staging(cfg)?;
    let staged = staging.0.join(wpress::DUMP_NAME);
    let own_dump = src.sql.is_none();
    w.extract(
        &site.join("wp-content"),
        own_dump.then_some(staged.as_path()),
        r,
    )?;
    remove_dumps(site)?;
    let (dump, dump_shown) = if own_dump {
        let shown = format!("{} → {}", fsutil::posix(&check.path), wpress::DUMP_NAME);
        (staged, shown)
    } else {
        let d = check.dump.clone().unwrap_or_default();
        (d.clone(), fsutil::posix(&d))
    };
    Ok(Filled {
        kind: check.kind,
        dump,
        dump_shown,
        prefix: w.package.prefix.clone(),
        _staging: Some(staging),
    })
}

/// Read a dump's first bytes: is it SQL text at all?
pub(crate) fn looks_like_sql(path: &Path) -> bool {
    let Ok(mut r) = open_dump(path) else {
        return false;
    };
    let mut head = vec![0u8; 4096];
    let n = r.read(&mut head).unwrap_or(0);
    head.truncate(n);
    !head.is_empty() && !head.contains(&0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wp_at(dir: &Path) {
        fs::create_dir_all(dir.join("wp-includes")).unwrap();
        fs::create_dir_all(dir.join("wp-content").join("uploads")).unwrap();
        fs::write(
            dir.join("wp-includes").join("version.php"),
            "<?php\n$wp_version = '6.9.1';\n",
        )
        .unwrap();
    }

    #[test]
    fn finds_wordpress_and_its_dump() {
        let base = std::env::temp_dir().join(format!("wsv-source-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // Files at the top, the dump beside them.
        let flat = base.join("flat");
        wp_at(&flat);
        fs::write(flat.join("backup.sql"), "SELECT 1;").unwrap();
        fs::write(flat.join("wp-content").join("uploads").join("old.sql"), "").unwrap();
        let src = SourceOptions {
            from: flat.clone(),
            sql: None,
        };
        let c = check_source(&src).unwrap();
        assert_eq!(c.kind, SourceKind::Folder);
        assert_eq!(c.dump.as_deref(), Some(flat.join("backup.sql").as_path()));
        assert_eq!(c.version.as_deref(), Some("6.9.1"));
        assert!(looks_like_sql(&flat.join("backup.sql")));

        // WordPress one folder down, the dump in another one.
        let nested = base.join("nested");
        wp_at(&nested.join("public_html"));
        fs::create_dir_all(nested.join("db")).unwrap();
        fs::write(nested.join("db").join("site.sql.gz"), "").unwrap();
        assert_eq!(find_wordpress(&nested).unwrap(), nested.join("public_html"));
        let c = check_source(&SourceOptions {
            from: nested.clone(),
            sql: None,
        })
        .unwrap();
        assert!(c.dump.unwrap().ends_with("site.sql.gz"));

        // Two dumps: name one. None: name one.
        fs::write(nested.join("other.sql"), "").unwrap();
        let err = check_source(&SourceOptions {
            from: nested.clone(),
            sql: None,
        })
        .unwrap_err();
        assert!(err.message.contains("More than one"), "{}", err.message);
        let named = check_source(&SourceOptions {
            from: nested.clone(),
            sql: Some(nested.join("other.sql")),
        })
        .unwrap();
        assert!(named.dump.unwrap().ends_with("other.sql"));
        assert!(
            check_source(&SourceOptions {
                from: nested.clone(),
                sql: Some(nested.join("missing.sql")),
            })
            .is_err()
        );

        // Not WordPress; multisite; a file that is no archive.
        let empty = base.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(
            check_source(&SourceOptions {
                from: empty,
                sql: None
            })
            .is_err()
        );
        fs::write(
            flat.join("wp-config.php"),
            "<?php\ndefine( 'MULTISITE', true );\n",
        )
        .unwrap();
        assert!(
            check_source(&src)
                .unwrap_err()
                .message
                .contains("multisite")
        );
        assert!(
            check_source(&SourceOptions {
                from: flat.join("backup.sql"),
                sql: None,
            })
            .is_err()
        );
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn checks_a_wpress_backup() {
        let base = std::env::temp_dir().join(format!("wsv-source-wpress-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let package: &[u8] =
            br#"{"HomeURL":"https://old.example.com","WordPress":{"Version":"6.8.3"}}"#;
        // Found by its content, whatever its name.
        let file = base.join("backup.bin");
        fs::write(
            &file,
            wpress::build(&[
                (".", "package.json", package),
                (".", "database.sql", b"SELECT 1;"),
            ]),
        )
        .unwrap();
        let src = SourceOptions {
            from: file.clone(),
            sql: None,
        };
        let c = check_source(&src).unwrap();
        assert_eq!(c.kind, SourceKind::Wpress);
        assert_eq!(c.version.as_deref(), Some("6.8.3"));
        assert_eq!(c.dump.as_deref(), Some(Path::new("database.sql")));
        // Exported without the database: name a dump.
        fs::write(&file, wpress::build(&[(".", "package.json", package)])).unwrap();
        let err = check_source(&src).unwrap_err();
        assert!(err.message.contains("no database dump"), "{}", err.message);
        let sql = base.join("db.sql");
        fs::write(&sql, "SELECT 1;").unwrap();
        let named = check_source(&SourceOptions {
            from: file.clone(),
            sql: Some(sql.clone()),
        })
        .unwrap();
        assert_eq!(named.dump.as_deref(), Some(sql.as_path()));
        // A .wpress name that isn't one.
        let fake = base.join("x.wpress");
        fs::write(&fake, "nope").unwrap();
        assert!(
            check_source(&SourceOptions {
                from: fake,
                sql: None
            })
            .is_err()
        );
        fs::remove_dir_all(&base).unwrap();
    }
}
