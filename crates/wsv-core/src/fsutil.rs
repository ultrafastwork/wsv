//! File-system helpers for installs: parallel folder copies, content
//! comparison and timestamps. Platform-neutral (std only).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Worker threads for file-heavy work: enough to keep an SSD busy.
pub fn io_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(4, usize::from)
        .clamp(2, 8)
}

/// Every file under `root` (recursively), with its size. Symlinks and
/// junctions are not followed.
fn walk(root: &Path, dirs: &mut Vec<PathBuf>, files: &mut Vec<(PathBuf, u64)>) -> io::Result<()> {
    walk_all(root, dirs, files, &mut Vec::new())
}

/// Like [`walk`], also collecting symbolic links (never followed).
fn walk_all(
    root: &Path,
    dirs: &mut Vec<PathBuf>,
    files: &mut Vec<(PathBuf, u64)>,
    links: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            dirs.push(path.clone());
            walk_all(&path, dirs, files, links)?;
        } else if kind.is_file() {
            files.push((path, entry.metadata()?.len()));
        } else if kind.is_symlink() {
            links.push(path);
        }
    }
    Ok(())
}

/// Copy a folder tree, copying files in parallel. Files already in `to`
/// with the same name are replaced; others are left alone. Symbolic links
/// (Linux releases have them, e.g. `libfoo.so -> libfoo.so.1`) are copied
/// as links.
pub fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    let (mut dirs, mut files, mut links) = (Vec::new(), Vec::new(), Vec::new());
    walk_all(from, &mut dirs, &mut files, &mut links)?;
    fs::create_dir_all(to)?;
    for dir in &dirs {
        fs::create_dir_all(to.join(relative(dir, from)))?;
    }
    for_each_parallel(&files, |(file, _)| {
        fs::copy(file, to.join(relative(file, from)))
            .map(drop)
            .map_err(|e| with_path(e, file))
    })?;
    for link in &links {
        let target = to.join(relative(link, from));
        remove_all(&target).map_err(|e| with_path(e, &target))?;
        crate::platform::copy_symlink(link, &target).map_err(|e| with_path(e, link))?;
    }
    Ok(())
}

/// An I/O error that names the file it happened on.
#[derive(Debug)]
pub struct PathError {
    pub path: PathBuf,
    pub source: io::Error,
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.source)
    }
}

impl std::error::Error for PathError {}

/// Wrap an error with the path it happened on, keeping its kind.
pub fn with_path(e: io::Error, path: &Path) -> io::Error {
    io::Error::new(
        e.kind(),
        PathError {
            path: path.to_path_buf(),
            source: e,
        },
    )
}

/// The OS error code, looking through `with_path`.
pub fn raw_os_error(e: &io::Error) -> Option<i32> {
    e.raw_os_error().or_else(|| {
        e.get_ref()
            .and_then(|inner| inner.downcast_ref::<PathError>())
            .and_then(|p| p.source.raw_os_error())
    })
}

/// The path an error names (from `with_path`), if any.
pub fn error_path(e: &io::Error) -> Option<&Path> {
    e.get_ref()
        .and_then(|inner| inner.downcast_ref::<PathError>())
        .map(|p| p.path.as_path())
}

fn relative<'a>(path: &'a Path, root: &Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(path)
}

/// Run `f` on every item using a few threads; the first error wins.
pub fn for_each_parallel<T: Sync>(
    items: &[T],
    f: impl Fn(&T) -> io::Result<()> + Sync,
) -> io::Result<()> {
    let next = AtomicUsize::new(0);
    let failure: Mutex<Option<io::Error>> = Mutex::new(None);
    let threads = io_threads().min(items.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    if let Err(e) = f(item) {
                        // Stop everyone: skip the remaining items
                        next.store(items.len(), Ordering::Relaxed);
                        if let Ok(mut slot) = failure.lock() {
                            slot.get_or_insert(e);
                        }
                        break;
                    }
                }
            });
        }
    });
    match failure.into_inner() {
        Ok(Some(e)) => Err(e),
        _ => Ok(()),
    }
}

/// Whether every file in `backup` also exists, byte-identical, in
/// `reference`, so deleting the backup loses nothing. Paths compare
/// case-insensitively; top-level items named in `ignore` are skipped.
pub fn is_backup_redundant(backup: &Path, reference: &Path, ignore: &[&str]) -> io::Result<bool> {
    let ignored: Vec<String> = ignore.iter().map(|i| i.to_lowercase()).collect();
    let key = |p: &Path, root: &Path| relative(p, root).to_string_lossy().to_lowercase();

    let (mut d, mut backup_files) = (Vec::new(), Vec::new());
    walk(backup, &mut d, &mut backup_files)?;
    let (mut d, mut reference_files) = (Vec::new(), Vec::new());
    walk(reference, &mut d, &mut reference_files)?;
    let refs: HashMap<String, (PathBuf, u64)> = reference_files
        .into_iter()
        .map(|(p, size)| (key(&p, reference), (p, size)))
        .collect();

    let mut pairs = Vec::new();
    for (file, size) in &backup_files {
        let rel = key(file, backup);
        let top = rel.split(['\\', '/']).next().unwrap_or_default();
        if ignored.iter().any(|i| i == top) {
            continue;
        }
        match refs.get(&rel) {
            Some((other, other_size)) if other_size == size => pairs.push((file, other)),
            _ => return Ok(false),
        }
    }
    let differ = AtomicUsize::new(0);
    for_each_parallel(&pairs, |(a, b)| {
        if differ.load(Ordering::Relaxed) == 0 && !same_content(a, b)? {
            differ.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    })?;
    Ok(differ.into_inner() == 0)
}

/// Whether two files hold the same bytes.
pub fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut fa, mut fb) = (File::open(a)?, File::open(b)?);
    if fa.metadata()?.len() != fb.metadata()?.len() {
        return Ok(false);
    }
    let (mut ba, mut bb) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let n = read_full(&mut fa, &mut ba)?;
        let m = read_full(&mut fb, &mut bb)?;
        if n != m || ba[..n] != bb[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match f.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// `fs::rename`, retried for up to ~4 s while it fails with "access denied":
/// on Windows a virus scanner that still has a file of a just-extracted
/// folder open makes renaming the folder fail for a moment.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut wait = std::time::Duration::from_millis(50);
    for _ in 0..8 {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(std::time::Duration::from_millis(800));
            }
            other => return other,
        }
    }
    fs::rename(from, to)
}

/// Remove a file or folder if it exists.
pub fn remove_all(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Remove everything inside a folder, keeping the folder itself.
pub fn remove_contents(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        remove_all(&entry?.path())?;
    }
    Ok(())
}

/// Whether a folder exists and has nothing in it.
pub fn is_empty_dir(dir: &Path) -> io::Result<bool> {
    Ok(fs::read_dir(dir)?.next().is_none())
}

/// A path for comparing: forward slashes, no trailing one, lower case
/// where the platform's paths ignore case.
fn comparable(p: &Path) -> String {
    let s = posix(p);
    let s = s.trim_end_matches('/');
    if crate::platform::CASE_INSENSITIVE_PATHS {
        s.to_lowercase()
    } else {
        s.to_owned()
    }
}

/// Whether `path` is `base` or a folder inside it (by name; no file access).
pub fn same_or_inside(path: &Path, base: &Path) -> bool {
    let (p, b) = (comparable(path), comparable(base));
    p == b || p.strip_prefix(&b).is_some_and(|rest| rest.starts_with('/'))
}

/// UTC time as `YYYYMMDDTHHMMSS`, as the Node version names backups.
pub fn utc_stamp(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days.try_into().unwrap_or(0));
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// Local time for people, like `2026-11-22 03:29:36` (UTC, marked as such,
/// where the platform can't tell the time zone).
pub fn local_datetime(t: SystemTime) -> String {
    let offset = crate::platform::utc_offset_secs(t);
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        + offset.unwrap_or(0);
    let (days, sod) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}{}",
        sod / 3600,
        sod / 60 % 60,
        sod % 60,
        if offset.is_some() { "" } else { " UTC" }
    )
}

/// `YYYY-MM-DDTHH:MM:SS[.fff]Z` (as `iso8601` writes it) → the time.
pub fn parse_utc(s: &str) -> Option<SystemTime> {
    let s = s.strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let num = |v: &str| v.parse::<i64>().ok();
    let mut d = date.splitn(3, '-').map(num);
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let time = time.split('.').next()?;
    let mut t = time.splitn(3, ':').map(num);
    let (hh, mm, ss) = (t.next()??, t.next()??, t.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = u64::try_from(days * 86_400 + hh * 3600 + mm * 60 + ss).ok()?;
    Some(UNIX_EPOCH + std::time::Duration::from_secs(secs))
}

/// Days since 1970-01-01 → (year, month, day). Howard Hinnant's algorithm.
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// A path with forward slashes, for messages (as Node's `toPosix`).
pub fn posix(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn parses_utc() {
        let t = UNIX_EPOCH + Duration::from_secs(1_795_000_000);
        let s = crate::service::watchdog::iso8601(t);
        assert_eq!(parse_utc(&s), Some(t));
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(UNIX_EPOCH));
        assert_eq!(
            parse_utc("2024-02-29T12:00:00Z"),
            Some(UNIX_EPOCH + Duration::from_secs(1_709_208_000))
        );
        assert_eq!(parse_utc("2024-02-29T12:00:00"), None);
        assert_eq!(parse_utc("2024-13-01T00:00:00Z"), None);
        assert_eq!(parse_utc(""), None);
    }

    #[test]
    fn local_datetime_shape() {
        let s = local_datetime(UNIX_EPOCH + Duration::from_secs(1_795_000_000));
        // "YYYY-MM-DD HH:MM:SS", plus " UTC" where the zone is unknown
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], " ");
        assert_eq!(&s[13..14], ":");
        assert!(s.len() == 19 || s.ends_with(" UTC"));
    }

    #[test]
    fn stamps() {
        assert_eq!(utc_stamp(UNIX_EPOCH), "19700101T000000");
        // 2026-11-18T11:42:56Z
        let t = UNIX_EPOCH + Duration::from_secs(1_795_002_176);
        assert_eq!(utc_stamp(t), "20261118T114256");
        // Leap day
        let t = UNIX_EPOCH + Duration::from_secs(1_709_208_000);
        assert_eq!(utc_stamp(t), "20240229T120000");
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wsv-test-{name}-{}", std::process::id()));
        let _ = remove_all(&dir);
        dir
    }

    #[test]
    fn copies_and_compares_trees() {
        let root = tmp("fsutil");
        let a = root.join("a");
        fs::create_dir_all(a.join("sub/deep")).unwrap();
        fs::create_dir_all(a.join("empty")).unwrap();
        fs::write(a.join("x.txt"), "hello").unwrap();
        fs::write(a.join("sub/deep/y.bin"), vec![7u8; 200_000]).unwrap();
        fs::write(a.join(".wsv-version"), "1.0").unwrap();

        let b = root.join("b");
        copy_dir(&a, &b).unwrap();
        assert!(b.join("empty").is_dir());
        assert!(same_content(&a.join("sub/deep/y.bin"), &b.join("sub/deep/y.bin")).unwrap());
        assert!(is_backup_redundant(&a, &b, &[]).unwrap());

        // A changed byte, an extra file, or a size change make the backup worth keeping
        let mut big = vec![7u8; 200_000];
        big[150_000] = 8;
        fs::write(b.join("sub/deep/y.bin"), &big).unwrap();
        assert!(!is_backup_redundant(&a, &b, &[]).unwrap());
        fs::write(b.join("sub/deep/y.bin"), vec![7u8; 200_000]).unwrap();
        fs::write(a.join("conf.ini"), "x").unwrap();
        assert!(!is_backup_redundant(&a, &b, &[]).unwrap());
        assert!(is_backup_redundant(&a, &b, &["CONF.INI"]).unwrap());
        // Files only in the reference don't matter
        fs::write(b.join("new.txt"), "x").unwrap();
        assert!(is_backup_redundant(&a, &b, &["conf.ini"]).unwrap());

        remove_all(&root).unwrap();
        assert!(!root.exists());
    }
}
