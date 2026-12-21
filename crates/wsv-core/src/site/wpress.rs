//! All-in-One WP Migration backups (`.wpress`): a flat archive of
//! `wp-content`'s files plus `package.json` (the site's address, WordPress
//! version, table prefix) and `database.sql` (its tables named with the
//! `SERVMASK_PREFIX_` placeholder). WordPress itself is not in it.
//!
//! Each file is a 4377-byte header followed by its bytes:
//! name (255), size (14, decimal), mtime (12), path (4088, relative to
//! `wp-content`), CRC32 (8; zeros in older archives). A header with an empty
//! name ends the archive. With compression on, a file's bytes are chunks of
//! a 4-byte big-endian length and zlib data.

use crate::error::{Context, Error, Result};
use crate::fsutil;
use crate::service::Reporter;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const HEADER: usize = 4377;
const NAME: std::ops::Range<usize> = 0..255;
const SIZE: std::ops::Range<usize> = 255..269;
const PATH: std::ops::Range<usize> = 281..4369;

/// The table prefix placeholder in a .wpress dump.
pub const PLACEHOLDER_PREFIX: &str = "SERVMASK_PREFIX_";
pub const DUMP_NAME: &str = "database.sql";
const PACKAGE: &str = "package.json";
const MULTISITE: &str = "multisite.json";
/// package.json is small; refuse anything that isn't.
const MAX_PACKAGE: u64 = 4 << 20;

/// One file in the archive.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    /// Its folder inside `wp-content`, `/`-separated ("" for the top).
    pub dir: String,
    pub size: u64,
    /// Where its bytes start.
    offset: u64,
}

impl Entry {
    fn at_top(&self, name: &str) -> bool {
        self.dir.is_empty() && self.name == name
    }
}

/// What `package.json` says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Package {
    pub home: Option<String>,
    pub wp_version: Option<String>,
    /// The site's table prefix (checked: letters, digits, `_`).
    pub prefix: Option<String>,
    pub encrypted: bool,
    /// `Compression.Type` when compression is on ("gzip", "bzip2").
    pub compression: Option<String>,
}

/// An opened archive: its files and package.
#[derive(Debug, Clone)]
pub struct Wpress {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub package: Package,
}

fn field(header: &[u8], range: std::ops::Range<usize>) -> &[u8] {
    let raw = &header[range];
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    &raw[..end]
}

/// The folder part of a header: `\` taken as `/`, `.` and empty parts
/// dropped; `None` if it would leave `wp-content` or can't be a file name.
fn clean_dir(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in raw.split(['/', '\\']) {
        match part {
            "" | "." => {}
            p if safe_part(p) => parts.push(p),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

/// A single path part that is a plain name: no `..`, no drive or stream
/// (`:`), no characters Windows refuses, no trailing dot or space.
fn safe_part(p: &str) -> bool {
    !p.is_empty()
        && p != "."
        && p != ".."
        && !p.ends_with(['.', ' '])
        && !p
            .chars()
            .any(|c| c < ' ' || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
}

/// Parse one header; `Ok(None)` at the end block.
fn parse_header(h: &[u8], at: u64) -> io::Result<Option<(String, String, u64)>> {
    let bad = |what: &str| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("broken .wpress header at byte {at} ({what})"),
        )
    };
    let name = field(h, NAME);
    if name.is_empty() {
        return Ok(None);
    }
    let name = std::str::from_utf8(name).map_err(|_| bad("file name"))?;
    let size = std::str::from_utf8(field(h, SIZE)).map_err(|_| bad("size"))?;
    let size: u64 = size.trim().parse().map_err(|_| bad("size"))?;
    let dir = String::from_utf8_lossy(field(h, PATH)).into_owned();
    Ok(Some((name.to_owned(), dir, size)))
}

/// Whether `path`'s first header reads as a .wpress one.
pub fn looks_like(path: &Path) -> bool {
    let mut h = vec![0u8; HEADER];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut h))
        .is_ok_and(|()| matches!(parse_header(&h, 0), Ok(Some(_))))
}

impl Wpress {
    /// Read the archive's index (every header; the bytes are skipped) and
    /// its package.json.
    pub fn open(path: &Path) -> Result<Self> {
        let shown = fsutil::posix(path);
        let broken =
            |e: io::Error| Error::new(format!("{shown} is not a valid .wpress backup: {e}"));
        let mut file = File::open(path).context(|| format!("Could not open {shown}"))?;
        let len = file
            .metadata()
            .context(|| format!("Could not read {shown}"))?
            .len();
        let mut reader = BufReader::with_capacity(HEADER, &mut file);
        let mut entries = Vec::new();
        let mut at = 0u64;
        let mut h = vec![0u8; HEADER];
        loop {
            if at == len {
                break; // some writers leave out the end block
            }
            reader.read_exact(&mut h).map_err(|e| {
                broken(if e.kind() == io::ErrorKind::UnexpectedEof {
                    io::Error::other(format!(
                        "it ends inside a file header at byte {at} (incomplete, or not a .wpress)"
                    ))
                } else {
                    e
                })
            })?;
            let Some((name, dir, size)) = parse_header(&h, at).map_err(broken)? else {
                break;
            };
            let offset = at + HEADER as u64;
            if offset.checked_add(size).is_none_or(|end| end > len) {
                return Err(broken(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("{name} runs past the end; the file is incomplete"),
                )));
            }
            let dir = clean_dir(&dir)
                .filter(|_| safe_part(&name))
                .ok_or_else(|| {
                    Error::new(format!("{shown} has an unsafe file path: {dir}/{name}"))
                })?;
            reader.seek_relative(size as i64).map_err(broken)?;
            at = offset + size;
            entries.push(Entry {
                name,
                dir,
                size,
                offset,
            });
        }
        drop(reader);
        let package = match entries.iter().find(|e| e.at_top(PACKAGE)) {
            Some(e) if e.size <= MAX_PACKAGE => {
                let mut text = vec![0u8; e.size as usize];
                file.seek(SeekFrom::Start(e.offset))
                    .and_then(|_| file.read_exact(&mut text))
                    .context(|| format!("Could not read {shown}"))?;
                parse_package(&text).map_err(|e| {
                    Error::new(format!("{shown} has an unreadable package.json: {e}"))
                })?
            }
            Some(_) => {
                return Err(Error::new(format!(
                    "{shown} has an oversized package.json."
                )));
            }
            None => {
                return Err(Error::new(format!(
                    "{shown} is not an All-in-One WP Migration backup (no package.json)."
                )));
            }
        };
        Ok(Self {
            path: path.to_path_buf(),
            entries,
            package,
        })
    }

    pub fn has_dump(&self) -> bool {
        self.entries.iter().any(|e| e.at_top(DUMP_NAME))
    }

    /// Refuse what wsv can't import: encryption, bzip2, multisite.
    pub fn check_supported(&self) -> Result<()> {
        let shown = fsutil::posix(&self.path);
        if self.package.encrypted {
            return Err(Error::new(format!(
                "{shown} is encrypted with a password; wsv can't import encrypted backups."
            ))
            .hint("Export the site again without a password"));
        }
        match self.package.compression.as_deref() {
            None | Some("gzip") => {}
            Some(other) => {
                return Err(Error::new(format!(
                    "{shown} is compressed with {other}; wsv imports uncompressed or gzip backups."
                ))
                .hint("Export the site again without compression, or with gzip"));
            }
        }
        if self.entries.iter().any(|e| e.at_top(MULTISITE)) {
            return Err(Error::new(format!(
                "{shown} is from a WordPress multisite network; wsv makes single sites."
            )));
        }
        Ok(())
    }

    /// Write `wp-content`'s files into `wp_content` (existing files are
    /// replaced) and the dump to `dump` (if the archive has one and `dump`
    /// is given).
    pub fn extract(&self, wp_content: &Path, dump: Option<&Path>, r: &dyn Reporter) -> Result<()> {
        let shown = fsutil::posix(&self.path);
        let mut file = File::open(&self.path).context(|| format!("Could not open {shown}"))?;
        let total: u64 = self.entries.iter().map(|e| e.size).sum();
        r.progress_start("Extracting", Some(total));
        let result = (|| -> Result<()> {
            for e in &self.entries {
                let to = if e.dir.is_empty() && [PACKAGE, MULTISITE].contains(&e.name.as_str()) {
                    None
                } else if e.at_top(DUMP_NAME) {
                    dump.map(Path::to_path_buf)
                } else {
                    let mut to = wp_content.to_path_buf();
                    to.extend(e.dir.split('/').filter(|p| !p.is_empty()));
                    Some(to.join(&e.name))
                };
                if let Some(to) = to {
                    self.copy_entry(&mut file, e, &to)?;
                }
                r.progress_advance(e.size);
            }
            Ok(())
        })();
        r.progress_end();
        result
    }

    fn copy_entry(&self, file: &mut File, e: &Entry, to: &Path) -> Result<()> {
        let shown = fsutil::posix(&self.path);
        let write_err =
            |err: io::Error| Error::new(format!("Could not write {}: {err}", to.display()));
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(write_err)?;
        }
        // A folder (or link) in the way is never followed or replaced.
        if fs::symlink_metadata(to).is_ok_and(|m| !m.is_file()) {
            return Err(Error::new(format!(
                "{shown} would replace a folder with a file: {}",
                to.display()
            )));
        }
        file.seek(SeekFrom::Start(e.offset))
            .context(|| format!("Could not read {shown}"))?;
        let mut bytes = BufReader::with_capacity(1 << 18, (&mut *file).take(e.size));
        let mut out = BufWriter::with_capacity(1 << 18, File::create(to).map_err(write_err)?);
        let config = e.dir.is_empty() && [PACKAGE, MULTISITE].contains(&e.name.as_str());
        let copied = if self.package.compression.is_some() && !config {
            inflate_chunks(&mut bytes, &mut out)
        } else {
            io::copy(&mut bytes, &mut out).map(drop)
        };
        copied
            .and_then(|()| out.flush())
            .map_err(|err| Error::new(format!("Could not extract {} from {shown}: {err}", e.name)))
    }
}

/// Compressed content: chunks of a big-endian u32 length and zlib data.
fn inflate_chunks(input: &mut impl Read, out: &mut impl Write) -> io::Result<()> {
    let mut len = [0u8; 4];
    loop {
        match input.read(&mut len[..1])? {
            0 => return Ok(()),
            _ => input.read_exact(&mut len[1..])?,
        }
        let n = u64::from(u32::from_be_bytes(len));
        let mut chunk = flate2::read::ZlibDecoder::new(input.by_ref().take(n));
        io::copy(&mut chunk, out)?;
        // Whatever the decoder left of this chunk (nothing, normally).
        io::copy(&mut chunk.into_inner(), &mut io::sink())?;
    }
}

fn parse_package(text: &[u8]) -> std::result::Result<Package, serde_json::Error> {
    let v: serde_json::Value = serde_json::from_slice(text)?;
    let s = |v: &serde_json::Value| {
        v.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let compression = v
        .get("Compression")
        .filter(|c| c.get("Enabled").and_then(serde_json::Value::as_bool) == Some(true))
        .map(|c| {
            c.get("Type")
                .and_then(s)
                .unwrap_or_else(|| "gzip".into())
                .to_ascii_lowercase()
        });
    Ok(Package {
        home: v
            .get("HomeURL")
            .and_then(s)
            .or_else(|| v.get("SiteURL").and_then(s)),
        wp_version: v.pointer("/WordPress/Version").and_then(s),
        prefix: v
            .pointer("/Database/Prefix")
            .and_then(s)
            .filter(|p| p.len() <= 64 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')),
        encrypted: v.get("Encrypted").and_then(serde_json::Value::as_bool) == Some(true)
            || v.get("EncryptedSignature").is_some_and(|x| !x.is_null()),
        compression,
    })
}

/// Build a .wpress archive (tests).
#[cfg(test)]
pub(crate) fn build(files: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (dir, name, data) in files {
        let mut h = vec![0u8; HEADER];
        h[..name.len()].copy_from_slice(name.as_bytes());
        let size = data.len().to_string();
        h[SIZE.start..SIZE.start + size.len()].copy_from_slice(size.as_bytes());
        h[269..270].copy_from_slice(b"0");
        h[PATH.start..PATH.start + dir.len()].copy_from_slice(dir.as_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(data);
    }
    out.extend_from_slice(&[0u8; HEADER]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::Silent;

    fn zchunks(data: &[u8], size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for part in data.chunks(size) {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
            z.write_all(part).unwrap();
            let z = z.finish().unwrap();
            out.extend_from_slice(&(z.len() as u32).to_be_bytes());
            out.extend_from_slice(&z);
        }
        out
    }

    #[test]
    fn reads_and_extracts() {
        let base = std::env::temp_dir().join(format!("wsv-wpress-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let package = br#"{"SiteURL":"https://old.example.com","HomeURL":"https://old.example.com","WordPress":{"Version":"6.8.3"},"Database":{"Prefix":"wp_"}}"#;
        let archive = base.join("site.wpress");
        fs::write(
            &archive,
            build(&[
                (".", "package.json", package),
                (".", "database.sql", b"SELECT 1;"),
                ("themes/x", "style.css", b"/* x */"),
                ("uploads\\2024\\01", "a.txt", b"hello"),
            ]),
        )
        .unwrap();
        assert!(looks_like(&archive));
        let w = Wpress::open(&archive).unwrap();
        assert_eq!(w.entries.len(), 4);
        assert_eq!(w.entries[3].dir, "uploads/2024/01");
        assert_eq!(w.package.wp_version.as_deref(), Some("6.8.3"));
        assert_eq!(w.package.prefix.as_deref(), Some("wp_"));
        assert_eq!(w.package.home.as_deref(), Some("https://old.example.com"));
        assert!(w.has_dump());
        w.check_supported().unwrap();
        let content = base.join("wp-content");
        let dump = base.join("dump.sql");
        w.extract(&content, Some(&dump), &Silent).unwrap();
        assert_eq!(fs::read(&dump).unwrap(), b"SELECT 1;");
        assert_eq!(
            fs::read(content.join("uploads/2024/01/a.txt")).unwrap(),
            b"hello"
        );
        assert!(content.join("themes/x/style.css").is_file());
        assert!(!content.join("package.json").exists() && !content.join("database.sql").exists());

        // Compressed (two chunks), and the refusals.
        let big: Vec<u8> = (0..3000u32).flat_map(|i| i.to_le_bytes()).collect();
        let zipped = base.join("z.wpress");
        fs::write(
            &zipped,
            build(&[
                (
                    ".",
                    "package.json",
                    br#"{"Compression":{"Enabled":true,"Type":"gzip"}}"#,
                ),
                ("plugins", "big.bin", &zchunks(&big, 5000)),
            ]),
        )
        .unwrap();
        let z = Wpress::open(&zipped).unwrap();
        assert_eq!(z.package.compression.as_deref(), Some("gzip"));
        z.extract(&base.join("z"), None, &Silent).unwrap();
        assert_eq!(fs::read(base.join("z/plugins/big.bin")).unwrap(), big);
        for (pkg, want) in [
            (&br#"{"Encrypted":true}"#[..], "encrypted"),
            (
                br#"{"Compression":{"Enabled":true,"Type":"bzip2"}}"#,
                "bzip2",
            ),
        ] {
            fs::write(&zipped, build(&[(".", "package.json", pkg)])).unwrap();
            let err = Wpress::open(&zipped)
                .unwrap()
                .check_supported()
                .unwrap_err();
            assert!(err.message.contains(want), "{}", err.message);
        }
        fs::write(
            &zipped,
            build(&[(".", "package.json", b"{}"), (".", "multisite.json", b"{}")]),
        )
        .unwrap();
        assert!(Wpress::open(&zipped).unwrap().check_supported().is_err());

        // Paths that would leave wp-content; a truncated file; not a .wpress.
        for (dir, name) in [
            ("../..", "x.php"),
            ("uploads", ".."),
            ("C:", "x"),
            ("a/../../b", "x"),
        ] {
            fs::write(
                &zipped,
                build(&[(".", "package.json", b"{}"), (dir, name, b"x")]),
            )
            .unwrap();
            assert!(
                Wpress::open(&zipped)
                    .unwrap_err()
                    .message
                    .contains("unsafe"),
                "{dir}/{name}"
            );
        }
        let mut cut = build(&[(".", "package.json", b"{}"), ("u", "a", b"12345")]);
        cut.truncate(HEADER * 2 + 4);
        fs::write(&zipped, cut).unwrap();
        assert!(Wpress::open(&zipped).is_err());
        fs::write(&zipped, b"PK\x03\x04 not this").unwrap();
        assert!(!looks_like(&zipped));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn checks_path_parts() {
        assert_eq!(
            clean_dir("./plugins//akismet/").as_deref(),
            Some("plugins/akismet")
        );
        assert_eq!(clean_dir(".").as_deref(), Some(""));
        assert!(clean_dir("a/..").is_none() && clean_dir("a:b").is_none());
        assert!(!safe_part("x.") && !safe_part("a*b") && safe_part("index.php"));
    }
}
