//! HTTPS downloads, streamed to disk and SHA-256 checked while they arrive.
//! Reference: `downloadFile` in `src/utils/archive-util.js`.

use crate::error::{Error, Result};
use crate::fsutil;
use crate::service::Reporter;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufWriter, Read, Write};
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

/// Download `url` to `dest` and check its SHA-256 against `expected`
/// (64 lowercase hex characters). On any failure `dest` is removed.
pub fn download(url: &str, dest: &Path, expected: &str, r: &dyn Reporter) -> Result<()> {
    download_checked(url, dest, Checksum::Sha256(expected), r).map_err(|e| {
        if e.message.starts_with("Checksum mismatch") {
            e.hint("The download was deleted. Retry; if it keeps failing, the catalog entry (catalog/stacks.json) may be out of date.")
        } else {
            e
        }
    })
}

/// Download `url` to `dest` and verify it. On any failure `dest` is removed.
pub fn download_checked(
    url: &str,
    dest: &Path,
    expected: Checksum<'_>,
    r: &dyn Reporter,
) -> Result<()> {
    let (hasher, expected) = match expected {
        Checksum::Sha256(e) => (Hasher::Sha256(Sha256::new()), e),
        Checksum::Sha1(e) => (Hasher::Sha1(sha1::Sha1::new()), e),
    };
    let result = fetch(url, dest, hasher, r);
    r.progress_end();
    let digest = result.inspect_err(|_| {
        let _ = fsutil::remove_all(dest);
    })?;
    if !digest.eq_ignore_ascii_case(expected) {
        let _ = fsutil::remove_all(dest);
        return Err(Error::new(format!(
            "Checksum mismatch for {url}\n  expected {expected}\n  got      {digest}"
        ))
        .hint("The download was deleted. Retry."));
    }
    Ok(())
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

fn fetch(url: &str, dest: &Path, mut hasher: Hasher, r: &dyn Reporter) -> Result<String> {
    let net = |e: ureq::Error| network_error(url, e);
    let mut response = agent().get(url).call().map_err(net)?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();

    let file = File::create(dest)
        .map_err(|e| Error::new(format!("Could not create {}: {e}", dest.display())))?;
    let mut out = BufWriter::with_capacity(1 << 20, file);
    let mut buf = vec![0u8; 256 * 1024];
    r.progress_start("Downloading", total);
    let write_err =
        |e: std::io::Error| Error::new(format!("Could not write {}: {e}", dest.display()));
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(network_error(url, e)),
        };
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(write_err)?;
        r.progress_advance(n as u64);
    }
    out.flush().map_err(write_err)?;
    out.into_inner()
        .map_err(|e| write_err(e.into_error()))?
        .sync_all()
        .map_err(write_err)?;
    Ok(hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
