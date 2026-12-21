//! Archive extraction (zip, .tar.gz, .tar.xz), refusing entries that would
//! land outside the target folder. Reference: `extractZip` in
//! `src/utils/archive-util.js`.
//!
//! The format comes from the file's first bytes, not its name. Zip entries
//! are written in parallel; tar is a stream, so it is read in one pass.
//! Unix permissions are kept (minus setuid/setgid/sticky). Symbolic links
//! (Linux/macOS releases have them, e.g. `libfoo.so -> libfoo.so.1`) must
//! be relative and stay inside the archive; they are created last, so no
//! entry is ever written through one.

use crate::error::{Error, Result};
use crate::fsutil;
use crate::service::Reporter;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use zip::ZipArchive;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    TarGz,
    TarXz,
}

impl Format {
    /// Recognize an archive by its magic bytes.
    pub fn sniff(head: &[u8]) -> Option<Self> {
        if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
            Some(Self::Zip)
        } else if head.starts_with(&[0x1f, 0x8b]) {
            Some(Self::TarGz)
        } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
            Some(Self::TarXz)
        } else {
            None
        }
    }

    pub fn of_file(path: &Path) -> Result<Self> {
        let mut head = [0u8; 6];
        let n = File::open(path)
            .and_then(|mut f| f.read(&mut head))
            .map_err(|e| Error::new(format!("Could not open {}: {e}", path.display())))?;
        Self::sniff(&head[..n]).ok_or_else(|| {
            Error::new(format!(
                "{} is not a zip, .tar.gz or .tar.xz archive.",
                path.display()
            ))
        })
    }
}

struct Entry {
    index: usize,
    path: PathBuf,
    size: u64,
    mode: Option<u32>,
}

/// A relative path made only of normal parts (no `..`, root or drive).
fn safe_relative(name: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in name.components() {
        match c {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Whether a symbolic link at `link` (relative to the archive root) pointing
/// to `target` stays inside the archive: `target` must be relative, and
/// resolving it from the link's folder must never climb above the root.
fn link_stays_inside(link: &Path, target: &Path) -> bool {
    let mut depth: usize = link.parent().map_or(0, |p| p.components().count());
    let mut any = false;
    for c in target.components() {
        match c {
            Component::Normal(_) => {
                depth += 1;
                any = true;
            }
            Component::CurDir => {}
            Component::ParentDir => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return false,
            },
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    any
}

/// Only the permission bits: no setuid, setgid or sticky bit from a download.
#[cfg_attr(not(unix), allow(dead_code))]
fn safe_mode(mode: u32) -> u32 {
    mode & 0o777
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(safe_mode(mode)))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn make_symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn make_symlink(_target: &Path, link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "symbolic links in archives are not supported here ({})",
            link.display()
        ),
    ))
}

fn zip_err(zip: &Path) -> impl Fn(zip::result::ZipError) -> Error + '_ {
    move |e| Error::new(format!("{} is not a valid zip file: {e}", zip.display()))
}

/// Extract a zip archive into `target` (see [`extract`]).
pub fn extract_zip(zip: &Path, target: &Path, r: &dyn Reporter) -> Result<()> {
    extract(zip, target, r)
}

/// Extract an archive (zip, .tar.gz or .tar.xz) into `target`. If the
/// archive holds a single top-level folder, its contents are used. When
/// `target` already exists (a release made of several archives), the
/// archive's entries are added to it; an entry that is already there is
/// an error.
pub fn extract(archive: &Path, target: &Path, r: &dyn Reporter) -> Result<()> {
    let format = Format::of_file(archive)?;
    let staging = PathBuf::from(format!("{}.extracting", target.display()));
    let io_err = |what: &str, p: &Path, e: io::Error| {
        Error::new(format!("Could not {what} {}: {e}", p.display()))
    };
    fsutil::remove_all(&staging).map_err(|e| io_err("remove", &staging, e))?;
    fs::create_dir_all(&staging).map_err(|e| io_err("create", &staging, e))?;
    let extracted = match format {
        Format::Zip => extract_zip_into(archive, &staging, r),
        Format::TarGz | Format::TarXz => extract_tar_into(archive, format, &staging, r),
    };
    let result = extracted.and_then(|()| {
        let entries: Vec<_> = fs::read_dir(&staging)
            .and_then(Iterator::collect::<io::Result<Vec<_>>>)
            .map_err(|e| io_err("read", &staging, e))?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_err("create", parent, e))?;
        }
        let from = match entries.as_slice() {
            [one] if one.file_type().is_ok_and(|t| t.is_dir()) => one.path(),
            _ => staging.clone(),
        };
        if !target.exists() {
            return fsutil::rename(&from, target).map_err(|e| io_err("create", target, e));
        }
        for entry in fs::read_dir(&from).map_err(|e| io_err("read", &from, e))? {
            let entry = entry.map_err(|e| io_err("read", &from, e))?;
            let to = target.join(entry.file_name());
            if fs::symlink_metadata(&to).is_ok() {
                return Err(Error::new(format!(
                    "{} is in more than one archive of this release.",
                    to.display()
                )));
            }
            fsutil::rename(&entry.path(), &to).map_err(|e| io_err("create", &to, e))?;
        }
        Ok(())
    });
    let _ = fsutil::remove_all(&staging);
    result
}

fn extract_zip_into(zip: &Path, dest: &Path, r: &dyn Reporter) -> Result<()> {
    let open = || -> Result<ZipArchive<File>> {
        let file = File::open(zip)
            .map_err(|e| Error::new(format!("Could not open {}: {e}", zip.display())))?;
        ZipArchive::new(file).map_err(zip_err(zip))
    };
    let mut archive = open()?;

    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(zip_err(zip))?;
        let raw = entry.name().unwrap_or_default().into_owned();
        let path = entry
            .enclosed_name()
            .and_then(|p| safe_relative(&p))
            .ok_or_else(|| {
                Error::new(format!(
                    "{} has an unsafe entry \"{raw}\" (outside the target folder); refusing to extract.",
                    zip.display()
                ))
            })?;
        if entry.is_symlink() {
            return Err(Error::new(format!(
                "{} has a symbolic link \"{raw}\"; refusing to extract.",
                zip.display()
            )));
        }
        if entry.is_dir() {
            dirs.push(path);
        } else {
            files.push(Entry {
                index,
                path,
                size: entry.size(),
                mode: entry.unix_mode(),
            });
        }
    }
    drop(archive);

    for dir in dirs
        .iter()
        .map(PathBuf::as_path)
        .chain(files.iter().filter_map(|f| f.path.parent()))
    {
        let d = dest.join(dir);
        fs::create_dir_all(&d)
            .map_err(|e| Error::new(format!("Could not create {}: {e}", d.display())))?;
    }

    // Biggest first, so one large file doesn't finish last on its own
    files.sort_by_key(|f| std::cmp::Reverse(f.size));
    r.progress_start("Extracting", Some(files.iter().map(|f| f.size).sum()));
    let next = AtomicUsize::new(0);
    let failure: Mutex<Option<Error>> = Mutex::new(None);
    let threads = fsutil::io_threads().min(files.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let fail = |e: Error| {
                    next.store(files.len(), Ordering::Relaxed);
                    if let Ok(mut slot) = failure.lock() {
                        slot.get_or_insert(e);
                    }
                };
                // Each thread reads through its own handle
                let mut archive = match open() {
                    Ok(a) => a,
                    Err(e) => return fail(e),
                };
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = files.get(i) else { break };
                    if let Err(e) = write_zip_entry(&mut archive, f, dest, zip) {
                        return fail(e);
                    }
                    r.progress_advance(f.size);
                }
            });
        }
    });
    r.progress_end();
    match failure.into_inner() {
        Ok(Some(e)) => Err(e),
        _ => Ok(()),
    }
}

fn write_zip_entry(
    archive: &mut ZipArchive<File>,
    f: &Entry,
    dest: &Path,
    zip: &Path,
) -> Result<()> {
    let mut entry = archive.by_index(f.index).map_err(zip_err(zip))?;
    let path = dest.join(&f.path);
    let fail = |e: io::Error| {
        Error::new(format!(
            "Could not extract {} from {}: {e}",
            f.path.display(),
            zip.display()
        ))
    };
    let out = File::create(&path)
        .map_err(|e| Error::new(format!("Could not create {}: {e}", path.display())))?;
    let mut out = BufWriter::with_capacity(256 * 1024, out);
    // Reading to the end also checks the entry's CRC-32
    io::copy(&mut entry, &mut out)
        .and_then(|_| {
            out.into_inner()
                .map(drop)
                .map_err(io::IntoInnerError::into_error)
        })
        .map_err(fail)?;
    if let Some(mode) = f.mode {
        set_mode(&path, mode).map_err(fail)?;
    }
    Ok(())
}

/// Counts the compressed bytes read, for the progress bar.
struct Counting<'a, R> {
    inner: R,
    r: &'a dyn Reporter,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.r.progress_advance(n as u64);
        Ok(n)
    }
}

fn extract_tar_into(archive: &Path, format: Format, dest: &Path, r: &dyn Reporter) -> Result<()> {
    let file = File::open(archive)
        .map_err(|e| Error::new(format!("Could not open {}: {e}", archive.display())))?;
    let total = file.metadata().ok().map(|m| m.len());
    r.progress_start("Extracting", total);
    let counted = BufReader::with_capacity(1 << 20, Counting { inner: file, r });
    let result = match format {
        Format::TarGz => unpack_tar(flate2::read::GzDecoder::new(counted), dest, archive),
        _ => unpack_tar(lzma_rust2::XzReader::new(counted, true), dest, archive),
    };
    r.progress_end();
    result
}

fn unpack_tar(reader: impl Read, dest: &Path, archive: &Path) -> Result<()> {
    let bad = |e: io::Error| {
        Error::new(format!(
            "{} is not a valid tar archive: {e}",
            archive.display()
        ))
    };
    let unsafe_entry = |raw: &str, why: &str| {
        Error::new(format!(
            "{} has {why} \"{raw}\"; refusing to extract.",
            archive.display()
        ))
    };
    let write_err = |p: &Path, e: io::Error| {
        Error::new(format!(
            "Could not extract {} from {}: {e}",
            p.display(),
            archive.display()
        ))
    };
    let mut tar = tar::Archive::new(reader);
    // (link, target): created after every file, so nothing is written through them
    let mut links: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut dir_modes: Vec<(PathBuf, u32)> = Vec::new();
    for entry in tar.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let raw_path = entry.path().map_err(bad)?.into_owned();
        let raw = raw_path.display().to_string();
        let Some(rel) = safe_relative(&raw_path) else {
            // "./" itself is harmless; anything else outside is not
            if raw_path.components().all(|c| c == Component::CurDir) {
                continue;
            }
            return Err(unsafe_entry(&raw, "an entry outside the target folder"));
        };
        let path = dest.join(&rel);
        let mode = entry.header().mode().ok();
        let kind = entry.header().entry_type();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| write_err(&rel, e))?;
        }
        match kind {
            tar::EntryType::Directory => {
                fs::create_dir_all(&path).map_err(|e| write_err(&rel, e))?;
                if let Some(m) = mode {
                    dir_modes.push((path, m));
                }
            }
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                let mut out = BufWriter::with_capacity(
                    256 * 1024,
                    File::create(&path).map_err(|e| write_err(&rel, e))?,
                );
                io::copy(&mut entry, &mut out)
                    .and_then(|_| {
                        out.into_inner()
                            .map(drop)
                            .map_err(io::IntoInnerError::into_error)
                    })
                    .map_err(|e| write_err(&rel, e))?;
                if let Some(m) = mode {
                    set_mode(&path, m).map_err(|e| write_err(&rel, e))?;
                }
            }
            tar::EntryType::Symlink => {
                let target = entry
                    .link_name()
                    .map_err(bad)?
                    .ok_or_else(|| unsafe_entry(&raw, "a symbolic link without a target"))?
                    .into_owned();
                if !link_stays_inside(&rel, &target) {
                    return Err(unsafe_entry(
                        &raw,
                        &format!(
                            "a symbolic link pointing outside the folder ({})",
                            target.display()
                        ),
                    ));
                }
                links.push((path, target));
            }
            tar::EntryType::Link => {
                // A hard link: a copy of a file extracted earlier
                let target = entry
                    .link_name()
                    .map_err(bad)?
                    .and_then(|t| safe_relative(&t))
                    .ok_or_else(|| unsafe_entry(&raw, "a hard link outside the folder"))?;
                let from = dest.join(&target);
                if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
                    return Err(unsafe_entry(&raw, "a hard link to a missing file"));
                }
                fs::copy(&from, &path).map_err(|e| write_err(&rel, e))?;
            }
            // Extended headers are read by the tar crate itself
            tar::EntryType::XHeader | tar::EntryType::XGlobalHeader => {}
            other => {
                return Err(unsafe_entry(
                    &raw,
                    &format!("an unsupported entry type ({other:?})"),
                ));
            }
        }
    }
    for (link, target) in links {
        if fs::symlink_metadata(&link).is_ok() {
            return Err(Error::new(format!(
                "{} has the entry \"{}\" twice; refusing to extract.",
                archive.display(),
                link.display()
            )));
        }
        make_symlink(&target, &link).map_err(|e| write_err(&link, e))?;
    }
    // Last, so a read-only folder doesn't block its own contents
    for (dir, mode) in dir_modes.into_iter().rev() {
        set_mode(&dir, mode | 0o700).map_err(|e| write_err(&dir, e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::Silent;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wsv-test-{name}-{}", std::process::id()));
        let _ = fsutil::remove_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            if name.ends_with('/') {
                w.add_directory(*name, SimpleFileOptions::default())
                    .unwrap();
            } else {
                w.start_file(*name, SimpleFileOptions::default()).unwrap();
                w.write_all(data).unwrap();
            }
        }
        w.finish().unwrap();
    }

    enum T<'a> {
        File(&'a str, &'a [u8], u32),
        Dir(&'a str),
        Symlink(&'a str, &'a str),
    }

    fn tar_bytes(entries: &[T<'_>]) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        for e in entries {
            let mut h = tar::Header::new_gnu();
            match *e {
                T::File(name, data, mode) => {
                    h.set_entry_type(tar::EntryType::Regular);
                    h.set_size(data.len() as u64);
                    h.set_mode(mode);
                    b.append_data(&mut h, name, data).unwrap();
                }
                T::Dir(name) => {
                    h.set_entry_type(tar::EntryType::Directory);
                    h.set_size(0);
                    h.set_mode(0o755);
                    b.append_data(&mut h, name, io::empty()).unwrap();
                }
                T::Symlink(name, target) => {
                    h.set_entry_type(tar::EntryType::Symlink);
                    h.set_size(0);
                    h.set_mode(0o777);
                    b.append_link(&mut h, name, target).unwrap();
                }
            }
        }
        b.into_inner().unwrap()
    }

    fn gz(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn xz(data: &[u8]) -> Vec<u8> {
        let mut w =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::default()).unwrap();
        w.write_all(data).unwrap();
        w.finish().unwrap()
    }

    #[test]
    fn safe_paths() {
        assert_eq!(
            safe_relative(Path::new("a/./b")),
            Some(PathBuf::from("a/b"))
        );
        assert_eq!(safe_relative(Path::new("../x")), None);
        assert_eq!(safe_relative(Path::new("a/../../x")), None);
        assert_eq!(safe_relative(Path::new("/etc/x")), None);
        assert_eq!(safe_relative(Path::new(".")), None);
    }

    #[test]
    fn symlink_targets() {
        let ok = |l: &str, t: &str| link_stays_inside(Path::new(l), Path::new(t));
        assert!(ok("lib/libx.so", "libx.so.1"));
        assert!(ok("bin/mysql", "../lib/x"));
        assert!(ok("a/b/c", "../../d"));
        assert!(!ok("a/b/c", "../../../d"));
        assert!(!ok("x", "../y"));
        assert!(!ok("x", "/etc/passwd"));
        assert!(!ok("lib/a", "../lib/../../b"));
        assert!(!ok("lib/a", "."));
        assert_eq!(safe_mode(0o4755), 0o755);
        assert_eq!(safe_mode(0o100644), 0o644);
    }

    #[test]
    fn sniffs_formats() {
        assert_eq!(Format::sniff(b"PK\x03\x04rest"), Some(Format::Zip));
        assert_eq!(Format::sniff(&[0x1f, 0x8b, 8]), Some(Format::TarGz));
        assert_eq!(Format::sniff(&xz(b"x")), Some(Format::TarXz));
        assert_eq!(Format::sniff(b"<html>"), None);
    }

    #[test]
    fn flattens_single_top_folder() {
        let root = tmp("zip-single");
        let zip = root.join("a.zip");
        let big = vec![42u8; 300_000];
        make_zip(
            &zip,
            &[
                ("php-8.4/", b""),
                ("php-8.4/php.exe", b"exe"),
                ("php-8.4/ext/php_gd.dll", &big),
                ("php-8.4/empty/", b""),
            ],
        );
        let target = root.join("php-8.4.0");
        extract_zip(&zip, &target, &Silent).unwrap();
        assert_eq!(fs::read(target.join("php.exe")).unwrap(), b"exe");
        assert_eq!(fs::read(target.join("ext/php_gd.dll")).unwrap(), big);
        assert!(target.join("empty").is_dir());
        assert!(!root.join("php-8.4.0.extracting").exists());
        fsutil::remove_all(&root).unwrap();
    }

    #[test]
    fn keeps_flat_archives() {
        let root = tmp("zip-flat");
        let zip = root.join("a.zip");
        make_zip(&zip, &[("nginx.exe", b"x"), ("conf/nginx.conf", b"y")]);
        let target = root.join("out");
        extract_zip(&zip, &target, &Silent).unwrap();
        assert!(target.join("nginx.exe").is_file());
        assert!(target.join("conf/nginx.conf").is_file());
        fsutil::remove_all(&root).unwrap();
    }

    #[test]
    fn rejects_bad_archives() {
        let root = tmp("zip-bad");
        let zip = root.join("bad.zip");
        fs::write(&zip, b"not a zip").unwrap();
        assert!(extract_zip(&zip, &root.join("out"), &Silent).is_err());
        assert!(!root.join("out").exists());
        assert!(!root.join("out.extracting").exists());
        fs::write(&zip, b"PK\x03\x04 broken").unwrap();
        assert!(extract(&zip, &root.join("out"), &Silent).is_err());
        assert!(!root.join("out").exists());
        fsutil::remove_all(&root).unwrap();
    }

    #[test]
    fn extracts_tar_gz_and_xz() {
        let root = tmp("tar");
        let tar = tar_bytes(&[
            T::Dir("mysql-8.4/"),
            T::Dir("mysql-8.4/bin/"),
            T::File("mysql-8.4/bin/mysqld", b"elf", 0o4755),
            T::File("mysql-8.4/share/errmsg.sys", b"msg", 0o644),
        ]);
        for (name, data) in [("a.tar.gz", gz(&tar)), ("a.tar.xz", xz(&tar))] {
            let archive = root.join(name);
            fs::write(&archive, data).unwrap();
            let target = root.join(format!("out-{name}"));
            extract(&archive, &target, &Silent).unwrap();
            assert_eq!(fs::read(target.join("bin/mysqld")).unwrap(), b"elf");
            assert_eq!(fs::read(target.join("share/errmsg.sys")).unwrap(), b"msg");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(target.join("bin/mysqld"))
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o7777, 0o755, "setuid is dropped");
            }
        }
        fsutil::remove_all(&root).unwrap();
    }

    #[test]
    fn merges_several_archives() {
        let root = tmp("tar-merge");
        let target = root.join("php-8.5.0");
        for (name, file) in [("cli.tar.gz", "php"), ("fpm.tar.gz", "php-fpm")] {
            let archive = root.join(name);
            fs::write(&archive, gz(&tar_bytes(&[T::File(file, b"x", 0o755)]))).unwrap();
            extract(&archive, &target, &Silent).unwrap();
        }
        assert!(target.join("php").is_file() && target.join("php-fpm").is_file());
        // The same entry twice is an error
        let again = root.join("cli.tar.gz");
        assert!(extract(&again, &target, &Silent).is_err());
        fsutil::remove_all(&root).unwrap();
    }

    #[test]
    fn rejects_unsafe_tar_entries() {
        let root = tmp("tar-bad");
        let cases: [&[T<'_>]; 2] = [
            &[T::Symlink("lib/evil", "../../etc")],
            &[T::Symlink("evil", "/etc/passwd")],
        ];
        for (i, entries) in cases.iter().enumerate() {
            let archive = root.join(format!("{i}.tar.gz"));
            fs::write(&archive, gz(&tar_bytes(entries))).unwrap();
            let target = root.join(format!("out{i}"));
            assert!(extract(&archive, &target, &Silent).is_err(), "case {i}");
            assert!(!target.exists());
        }
        // A raw "../" path (the tar builder refuses to write one)
        let mut h = tar::Header::new_old();
        h.as_old_mut().name[..9].copy_from_slice(b"../escape");
        h.set_size(1);
        h.set_entry_type(tar::EntryType::Regular);
        h.set_cksum();
        let mut raw = h.as_bytes().to_vec();
        raw.extend_from_slice(&[b'x'; 512]);
        raw.extend_from_slice(&[0; 1024]);
        let archive = root.join("dotdot.tar.gz");
        fs::write(&archive, gz(&raw)).unwrap();
        assert!(extract(&archive, &root.join("out-dd"), &Silent).is_err());
        assert!(!root.join("escape").exists());
        fsutil::remove_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn creates_inner_symlinks() {
        let root = tmp("tar-link");
        // Two top-level entries, so nothing is flattened
        let tar = tar_bytes(&[
            T::File("lib/libx.so.1", b"so", 0o755),
            T::Symlink("lib/libx.so", "libx.so.1"),
            T::Symlink("bin-link", "lib/libx.so"),
        ]);
        let archive = root.join("l.tar.gz");
        fs::write(&archive, gz(&tar)).unwrap();
        let target = root.join("out");
        extract(&archive, &target, &Silent).unwrap();
        assert_eq!(fs::read(target.join("lib/libx.so")).unwrap(), b"so");
        assert_eq!(fs::read(target.join("bin-link")).unwrap(), b"so");
        assert!(
            fs::symlink_metadata(target.join("lib/libx.so"))
                .unwrap()
                .is_symlink()
        );
        fsutil::remove_all(&root).unwrap();
    }
}
