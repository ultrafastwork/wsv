//! HTTPS downloads, streamed to disk and SHA-256 checked while they arrive.
//! Reference: `downloadFile` in `src/utils/archive-util.js`.

use crate::error::{Error, Result};
use crate::fsutil;
use crate::service::Reporter;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::time::Duration;

/// Lowercase hex of bytes.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 0xf)]));
    }
    s
}

fn agent() -> ureq::Agent {
    // rustls with graviola's crypto (pure Rust: no C compiler for any
    // target), set per agent so nothing process-wide is installed.
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(
            std::sync::Arc::new(rustls_graviola::default_provider()),
        )
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        // Redirects must stay on HTTPS too
        .https_only(true)
        .max_redirects(10)
        .user_agent(format!("wsv/{}", crate::VERSION))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // A stalled transfer fails instead of hanging; big files may take long
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .new_agent()
}

/// The expected digest of a download, as lowercase hex.
#[derive(Debug, Clone, Copy)]
pub enum Checksum<'a> {
    Sha256(&'a str),
    /// Only for sources that publish nothing better (wordpress.org).
    Sha1(&'a str),
}

#[derive(Clone)]
enum Hasher {
    Sha256(Sha256),
    Sha1(sha1::Sha1),
}

impl Hasher {
    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha256(h) => h.update(data),
            Self::Sha1(h) => h.update(data),
        }
    }

    fn finish(self) -> String {
        match self {
            Self::Sha256(h) => hex(&h.finalize()),
            Self::Sha1(h) => hex(&h.finalize()),
        }
    }
}

/// Waits before each new try after a transfer broke off; any progress starts
/// the list over.
const RETRY_WAITS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(30),
];

/// Download `url` to `dest` and check its SHA-256 against `expected`
/// (64 lowercase hex characters). On any failure `dest` is removed.
pub fn download(url: &str, dest: &Path, expected: &str, r: &dyn Reporter) -> Result<()> {
    download_checked(url, dest, Checksum::Sha256(expected), r).map_err(catalog_hint)
}

/// [`download`] for big files: when the connection is lost for good, what
/// arrived stays in `dest`, and the next call continues from there.
pub fn download_resumable(url: &str, dest: &Path, expected: &str, r: &dyn Reporter) -> Result<()> {
    Transfer::new(url, dest, true)
        .run(Checksum::Sha256(expected), r)
        .map_err(catalog_hint)
}

fn catalog_hint(e: Error) -> Error {
    if e.message.starts_with("Checksum mismatch") {
        e.hint("The download was deleted. Retry; if it keeps failing, the catalog entry (catalog/stacks.json) may be out of date.")
    } else {
        e
    }
}

/// Download `url` to `dest` and verify it. On any failure `dest` is removed.
pub fn download_checked(
    url: &str,
    dest: &Path,
    expected: Checksum<'_>,
    r: &dyn Reporter,
) -> Result<()> {
    Transfer::new(url, dest, false).run(expected, r)
}
fn network_error(url: &str, e: impl std::fmt::Display) -> Error {
    Error::new(format!("Download failed: {url}: {e}"))
        .hint("Check your internet connection (and proxy), then retry.")
}

/// A small text document over HTTPS (at most 64 KiB), e.g. a checksum file.
pub fn fetch_text(url: &str) -> Result<String> {
    fetch_page(url, 64 * 1024)
}

/// A text page over HTTPS, at most `limit` bytes (a release feed).
pub fn fetch_page(url: &str, limit: u64) -> Result<String> {
    agent()
        .get(url)
        .call()
        .map_err(|e| network_error(url, e))?
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|e| network_error(url, e))
}

/// Why a transfer ended early.
enum Failed {
    /// The network: what arrived is good.
    Lost(Error),
    Other(Error),
}

struct Transfer<'a> {
    agent: ureq::Agent,
    waits: &'a [Duration],
    url: &'a str,
    dest: &'a Path,
    /// Continue what `dest` holds, and leave it when the network fails.
    resume: bool,
}

impl<'a> Transfer<'a> {
    fn new(url: &'a str, dest: &'a Path, resume: bool) -> Self {
        Self {
            agent: agent(),
            waits: &RETRY_WAITS,
            url,
            dest,
            resume,
        }
    }

    fn run(&self, expected: Checksum<'_>, r: &dyn Reporter) -> Result<()> {
        let (new, expected) = match expected {
            Checksum::Sha256(e) => (Hasher::Sha256(Sha256::new()), e),
            Checksum::Sha1(e) => (Hasher::Sha1(sha1::Sha1::new()), e),
        };
        let mut resume = self.resume;
        loop {
            let result = self.fetch(&new, expected, resume, r);
            r.progress_end();
            let (digest, resumed) = match result {
                Ok(done) => done,
                Err(Failed::Lost(e)) if self.resume => {
                    return Err(e.hint(
                        "Check your internet connection (and proxy), then retry: the download continues where it stopped.",
                    ));
                }
                Err(Failed::Lost(e) | Failed::Other(e)) => {
                    let _ = fsutil::remove_all(self.dest);
                    return Err(e);
                }
            };
            if digest.eq_ignore_ascii_case(expected) {
                return Ok(());
            }
            let _ = fsutil::remove_all(self.dest);
            // The part from an earlier run may be the bad one: once more
            // from the start.
            if resumed {
                resume = false;
                continue;
            }
            return Err(Error::new(format!(
                "Checksum mismatch for {}\n  expected {expected}\n  got      {digest}",
                self.url
            ))
            .hint("The download was deleted. Retry."));
        }
    }

    /// Streams the file to `dest`, reconnecting and continuing when the
    /// connection breaks. Gives its digest, and whether it continued what
    /// an earlier run left.
    fn fetch(
        &self,
        new: &Hasher,
        expected: &str,
        resume: bool,
        r: &dyn Reporter,
    ) -> std::result::Result<(String, bool), Failed> {
        let write_err = |e: std::io::Error| {
            Failed::Other(Error::new(format!(
                "Could not write {}: {e}",
                self.dest.display()
            )))
        };
        let lost = |e: &dyn std::fmt::Display| Failed::Lost(network_error(self.url, e));
        let mut out = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(!resume)
            .open(self.dest)
            .map_err(|e| {
                Failed::Other(Error::new(format!(
                    "Could not create {}: {e}",
                    self.dest.display()
                )))
            })?;
        let mut hasher = new.clone();
        let mut buf = vec![0u8; 256 * 1024];
        let mut done = 0u64;
        loop {
            match out.read(&mut buf).map_err(write_err)? {
                0 => break,
                n => {
                    hasher.update(&buf[..n]);
                    done += n as u64;
                }
            }
        }
        let mut resumed = done > 0;
        if resumed && hasher.clone().finish().eq_ignore_ascii_case(expected) {
            return Ok((expected.to_owned(), false));
        }

        let mut started = false;
        let mut tries = 0;
        loop {
            let mut request = self.agent.get(self.url);
            if done > 0 {
                request = request.header("range", format!("bytes={done}-"));
            }
            let broken = match request.call() {
                Ok(mut response) => {
                    let header = |name: &str| {
                        let v = response.headers().get(name)?;
                        v.to_str().ok().map(str::to_owned)
                    };
                    let continues = done > 0
                        && response.status().as_u16() == 206
                        && header("content-range")
                            .is_some_and(|v| v.starts_with(&format!("bytes {done}-")));
                    let length = header("content-length").and_then(|v| v.parse::<u64>().ok());
                    if done > 0 && !continues {
                        // The server sends the whole file again.
                        out.set_len(0).map_err(write_err)?;
                        out.rewind().map_err(write_err)?;
                        hasher = new.clone();
                        done = 0;
                        resumed = false;
                        if started {
                            r.progress_end();
                            started = false;
                        }
                        if response.status().as_u16() == 206 {
                            continue;
                        }
                    }
                    let total = length.map(|l| l + done);
                    if !started {
                        r.progress_start("Downloading", total);
                        r.progress_advance(done);
                        started = true;
                    }
                    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
                    loop {
                        match reader.read(&mut buf) {
                            Ok(0) if total.is_some_and(|t| done < t) => {
                                break lost(&"the connection was closed early");
                            }
                            Ok(0) => {
                                out.sync_all().map_err(write_err)?;
                                return Ok((hasher.finish(), resumed));
                            }
                            Ok(n) => {
                                hasher.update(&buf[..n]);
                                out.write_all(&buf[..n]).map_err(write_err)?;
                                done += n as u64;
                                tries = 0;
                                r.progress_advance(n as u64);
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(e) => break lost(&e),
                        }
                    }
                }
                // What we have is not a part of this file.
                Err(ureq::Error::StatusCode(416)) if done > 0 => {
                    out.set_len(0).map_err(write_err)?;
                    out.rewind().map_err(write_err)?;
                    hasher = new.clone();
                    done = 0;
                    resumed = false;
                    continue;
                }
                Err(e @ ureq::Error::StatusCode(400..=499)) => {
                    return Err(Failed::Other(network_error(self.url, e)));
                }
                // Offline from the start: say so at once.
                Err(e) if !started => return Err(lost(&e)),
                Err(e) => lost(&e),
            };
            let Some(wait) = self.waits.get(tries) else {
                return Err(broken);
            };
            tries += 1;
            r.note("The connection broke off; continuing the download…");
            std::thread::sleep(*wait);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    #[test]
    fn hex_and_sha256() {
        assert_eq!(hex(&[0x00, 0x0f, 0xab, 0xff]), "000fabff");
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut h = Hasher::Sha1(sha1::Sha1::new());
        h.update(b"abc");
        assert_eq!(h.finish(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    /// A web server for `body` that closes each connection after `cut`
    /// bytes of it. `ranges`: whether it can continue a file.
    fn serve(body: Vec<u8>, cut: usize, ranges: bool) -> (String, Arc<Mutex<Vec<usize>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut from = 0;
                for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_ascii_lowercase();
                    if let Some(v) = line.strip_prefix("range: bytes=") {
                        from = v.trim_end_matches('-').parse().unwrap();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                log.lock().unwrap().push(from);
                let len = body.len();
                let (status, extra) = if from >= len {
                    ("416 Range Not Satisfiable", String::new())
                } else if ranges && from > 0 {
                    (
                        "206 Partial Content",
                        format!("content-range: bytes {from}-{}/{len}\r\n", len - 1),
                    )
                } else {
                    from = 0;
                    ("200 OK", String::new())
                };
                let rest = body.get(from..).unwrap_or_default();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\n{extra}connection: close\r\n\r\n",
                    rest.len()
                );
                let _ = stream.write_all(&rest[..rest.len().min(cut)]);
            }
        });
        (url, asked)
    }

    fn get(url: &str, dest: &Path, resume: bool, body: &[u8]) -> Result<()> {
        Transfer {
            agent: ureq::Agent::new_with_defaults(),
            waits: &[Duration::from_millis(1); 3],
            url,
            dest,
            resume,
        }
        .run(
            Checksum::Sha256(&hex(&Sha256::digest(body))),
            &crate::service::Silent,
        )
    }

    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("wsv-test-dl-{name}-{}", std::process::id()));
        let _ = fsutil::remove_all(&p);
        p
    }

    fn body() -> Vec<u8> {
        (0..1000u32).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn a_broken_download_continues() {
        let dest = scratch("continues");
        let (url, asked) = serve(body(), 300, true);
        get(&url, &dest, false, &body()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body());
        assert_eq!(*asked.lock().unwrap(), [0, 300, 600, 900]);
        fs::remove_file(&dest).unwrap();
    }

    #[test]
    fn a_later_run_continues_the_file_of_an_earlier_one() {
        let dest = scratch("later");
        let (url, asked) = serve(body(), 5000, true);
        fs::write(&dest, &body()[..400]).unwrap();
        get(&url, &dest, true, &body()).unwrap();
        // Whole already: nothing to ask for.
        get(&url, &dest, true, &body()).unwrap();
        assert_eq!(*asked.lock().unwrap(), [400]);
        // Another file's part, or more than the file: from the start.
        for bad in [vec![7; 400], vec![7; 2000]] {
            fs::write(&dest, bad).unwrap();
            get(&url, &dest, true, &body()).unwrap();
            assert_eq!(fs::read(&dest).unwrap(), body());
        }
        fs::remove_file(&dest).unwrap();
    }

    #[test]
    fn a_server_without_ranges_starts_over() {
        let dest = scratch("no-ranges");
        let (url, _) = serve(body(), 5000, false);
        fs::write(&dest, &body()[..400]).unwrap();
        get(&url, &dest, true, &body()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body());
        fs::remove_file(&dest).unwrap();
    }

    #[test]
    fn a_lost_connection_keeps_the_part_only_to_resume() {
        let dest = scratch("lost");
        // Never sends a byte of it.
        let (url, asked) = serve(body(), 0, true);
        fs::write(&dest, &body()[..400]).unwrap();
        let e = get(&url, &dest, true, &body()).unwrap_err();
        assert!(e.hint.unwrap().contains("continues where it stopped"));
        assert_eq!(fs::read(&dest).unwrap(), body()[..400]);
        assert_eq!(asked.lock().unwrap().len(), 4);
        assert!(get(&url, &dest, false, &body()).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn a_wrong_file_is_deleted() {
        let dest = scratch("wrong");
        let (url, _) = serve(body(), 5000, true);
        let e = get(&url, &dest, true, b"something else").unwrap_err();
        assert!(e.message.starts_with("Checksum mismatch"));
        assert!(!dest.exists());
    }
}
