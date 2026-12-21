//! WordPress: download (SHA-1 checked, as wordpress.org publishes), wp-config.php
//! with fresh salts, and the web installer. Reference: `src/utils/wp-util.js`.

use crate::config::{LISTEN_ADDRESS, NGINX_PORT, NGINX_TLS_PORT};
use crate::error::{Context, Error, Result};
use crate::fsutil;
use crate::install::{Checksum, download_checked, extract_zip, fetch_text};
use crate::service::Reporter;
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Every release and its state: "latest", "outdated" (the newest of an
/// older branch) or "insecure" (superseded by a newer release of its branch).
const RELEASES_URL: &str = "https://api.wordpress.org/core/stable-check/1.0/";

/// The archive of a release (`None`: the latest one); its SHA-1 is at the
/// same URL plus ".sha1".
fn download_url(version: Option<&str>) -> String {
    match version {
        Some(v) => format!("https://wordpress.org/wordpress-{v}.zip"),
        None => "https://wordpress.org/latest.zip".to_owned(),
    }
}

/// What asks for the newest release, in `--wp-version` and the GUI.
pub const LATEST: &str = "latest";

/// A WordPress release worth offering: the newest of its branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
    pub version: String,
    /// The newest release of all.
    pub latest: bool,
}

/// "7.0.9" → [7, 0, 9]; `None` unless it is digits separated by dots.
fn version_parts(v: &str) -> Option<Vec<u32>> {
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// Check a requested version before anything else runs: "latest", a branch
/// ("7.0") or an exact release ("7.0.9").
pub fn validate_version(v: &str) -> Result<()> {
    let ok = v == LATEST
        || (v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && version_parts(v).is_some_and(|p| (2..=3).contains(&p.len())));
    if ok {
        Ok(())
    } else {
        Err(Error::new(format!("Invalid WordPress version: {v}"))
            .hint("Use latest, a branch (7.0) or a release (7.0.9); see: wsv site wp-versions"))
    }
}

/// Every release in the stable-check JSON with its state, newest first.
fn parse_releases(json: &str) -> Result<Vec<(String, String)>> {
    let map: std::collections::BTreeMap<String, String> = serde_json::from_str(json)
        .map_err(|e| Error::new(format!("Unexpected WordPress release list: {e}")))?;
    let mut all: Vec<(Vec<u32>, String, String)> = map
        .into_iter()
        .filter_map(|(v, state)| Some((version_parts(&v)?, v, state)))
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(all.into_iter().map(|(_, v, s)| (v, s)).collect())
}

fn fetch_releases() -> Result<Vec<(String, String)>> {
    parse_releases(&fetch_text(RELEASES_URL).map_err(|e| {
        Error::new(format!(
            "Could not get the WordPress releases: {}",
            e.message
        ))
        .hint("Check the internet connection, or use the latest release.")
    })?)
}

/// The newest release of each branch (those wordpress.org doesn't call
/// insecure), newest first.
pub fn releases() -> Result<Vec<Release>> {
    Ok(offered(&fetch_releases()?))
}

fn offered(all: &[(String, String)]) -> Vec<Release> {
    all.iter()
        .filter(|(_, state)| state != "insecure")
        .map(|(v, state)| Release {
            version: v.clone(),
            latest: state == "latest",
        })
        .collect()
}

/// The release a request means: `None` for "latest", the newest of a
/// branch ("7.0" → "7.0.9"), or an exact release that exists.
fn resolve_in(requested: &str, all: &[(String, String)]) -> Result<Option<String>> {
    validate_version(requested)?;
    if requested == LATEST {
        return Ok(None);
    }
    let parts = version_parts(requested).unwrap_or_default();
    let found = all.iter().map(|(v, _)| v).find(|v| {
        let have = version_parts(v).unwrap_or_default();
        if parts.len() == 2 {
            have.starts_with(&parts)
        } else {
            have == parts
        }
    });
    found.cloned().map(Some).ok_or_else(|| {
        Error::new(format!("WordPress {requested} does not exist."))
            .hint("See the releases: wsv site wp-versions")
    })
}

/// [`resolve_in`] against the list from wordpress.org (only fetched for a
/// version other than "latest").
pub fn resolve_version(requested: &str) -> Result<Option<String>> {
    validate_version(requested)?;
    if requested == LATEST {
        return Ok(None);
    }
    resolve_in(requested, &fetch_releases()?)
}

const SALT_KEYS: [&str; 8] = [
    "AUTH_KEY",
    "SECURE_AUTH_KEY",
    "LOGGED_IN_KEY",
    "NONCE_KEY",
    "AUTH_SALT",
    "SECURE_AUTH_SALT",
    "LOGGED_IN_SALT",
    "NONCE_SALT",
];

/// Characters of generated database passwords: no quotes or backslashes,
/// so they are safe inside single-quoted PHP strings.
pub const PASSWORD_CHARS: &str =
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789<>/?}{,.@!#$%^&*()_-=+";

fn random_bytes(n: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).map_err(|e| Error::new(format!("No secure randomness: {e}")))?;
    Ok(buf)
}

/// A cryptographically random string, uniform over `alphabet` (≤ 256 chars).
pub fn random_string(len: usize, alphabet: &str) -> Result<String> {
    let chars: Vec<char> = alphabet.chars().collect();
    assert!(!chars.is_empty() && chars.len() <= 256);
    // Reject bytes past the last full multiple of the alphabet size.
    let limit = 256 - 256 % chars.len();
    let mut out = String::with_capacity(len);
    while out.chars().count() < len {
        for b in random_bytes(len * 2)? {
            if usize::from(b) < limit && out.chars().count() < len {
                out.push(chars[usize::from(b) % chars.len()]);
            }
        }
    }
    Ok(out)
}

/// Unpadded base64url (no quotes or backslashes: safe in PHP strings).
pub fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            s.push(char::from(A[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    s
}

/// The 8 `define()` lines for keys and salts, generated locally (fetching
/// them from api.wordpress.org would put remote content into PHP code).
pub fn salts() -> Result<String> {
    SALT_KEYS
        .iter()
        .map(|key| {
            Ok(format!(
                "define( '{key}', '{}' );",
                base64url(&random_bytes(48)?)
            ))
        })
        .collect::<Result<Vec<_>>>()
        .map(|lines| lines.join("\n"))
}

fn skip_ws(s: &str, i: usize) -> usize {
    i + (s.len() - i - s[i..].trim_start().len())
}

/// `define(<ws>'KEY'<ws>,<ws>'value'<ws>);` (either quote) → its byte range.
fn find_define(content: &str, key: &str, value: &str) -> Option<(usize, usize)> {
    content.match_indices("define(").find_map(|(start, m)| {
        let mut i = skip_ws(content, start + m.len());
        let quoted = |i: usize, text: &str| -> Option<usize> {
            let b = content.as_bytes();
            let open = *b.get(i)?;
            if open != b'\'' && open != b'"' {
                return None;
            }
            let after = content.get(i + 1..)?.strip_prefix(text)?;
            let close = *after.as_bytes().first()?;
            (close == b'\'' || close == b'"').then_some(i + 1 + text.len() + 1)
        };
        i = quoted(i, key)?;
        i = skip_ws(content, i);
        i += content[i..].strip_prefix(',').map(|_| 1)?;
        i = skip_ws(content, i);
        i = quoted(i, value)?;
        i = skip_ws(content, i);
        content[i..].strip_prefix(");").map(|_| (start, i + 2))
    })
}

/// `define(<ws>'<key>'` → start of the match.
fn find_define_key(content: &str, key: &str, from: usize) -> Option<(usize, usize)> {
    content[from..]
        .match_indices("define(")
        .find_map(|(rel, m)| {
            let start = from + rel;
            let i = skip_ws(content, start + m.len());
            let quoted = format!("'{key}'");
            content[i..]
                .starts_with(&quoted)
                .then_some((start, i + quoted.len()))
        })
}

/// The key/salt block: from `define('AUTH_KEY'` through the `;` that ends
/// the `define('NONCE_SALT'...` after it.
fn find_salt_block(content: &str) -> Option<(usize, usize)> {
    let (start, after_key) = find_define_key(content, "AUTH_KEY", 0)?;
    let (_, after_nonce) = find_define_key(content, "NONCE_SALT", after_key)?;
    let end = after_nonce + content[after_nonce..].find(';')? + 1;
    Some((start, end))
}

/// wp-config.php from wp-config-sample.php. Refuses to produce a config
/// with placeholder credentials or salts if the sample looks different.
pub fn wp_config(
    sample: &str,
    db_name: &str,
    db_user: &str,
    db_password: &str,
    db_host: &str,
    salts: &str,
) -> Result<String> {
    for value in [db_name, db_user, db_password, db_host] {
        if value.contains(['\'', '\\']) {
            return Err(Error::new(
                "Database settings must not contain quotes or backslashes.",
            ));
        }
    }
    let mut out = sample.to_owned();
    for (key, placeholder, value) in [
        ("DB_NAME", "database_name_here", db_name),
        ("DB_USER", "username_here", db_user),
        ("DB_PASSWORD", "password_here", db_password),
        ("DB_HOST", "localhost", db_host),
    ] {
        let (a, b) = find_define(&out, key, placeholder).ok_or_else(|| {
            Error::new(format!(
                "wp-config-sample.php has an unexpected format (no {key} placeholder)."
            ))
        })?;
        out.replace_range(a..b, &format!("define( '{key}', '{value}' );"));
    }
    let (a, b) = find_salt_block(&out).ok_or_else(|| {
        Error::new(
            "wp-config-sample.php has an unexpected format (no AUTH_KEY ... NONCE_SALT block).",
        )
    })?;
    out.replace_range(a..b, salts);
    Ok(out)
}

/// `wp-config.php` with `lines` added where custom values go: before the
/// "That's all, stop editing!" comment.
pub fn add_to_config(config: &str, lines: &[String]) -> Result<String> {
    if lines.is_empty() {
        return Ok(config.to_owned());
    }
    let at = config.find("/* That's all, stop editing!").ok_or_else(|| {
        Error::new("wp-config.php has an unexpected format (no \"stop editing\" line).")
    })?;
    let mut out = config.to_owned();
    out.insert_str(at, &format!("{}\n\n", lines.join("\n")));
    Ok(out)
}

/// Download WordPress (`version`, or the latest if `None`) into `target`
/// (which must exist and be empty), verified against the SHA-1
/// wordpress.org publishes.
pub fn download(target: &Path, version: Option<&str>, r: &dyn Reporter) -> Result<()> {
    let url = download_url(version);
    let checksum = fetch_text(&format!("{url}.sha1"))?;
    let checksum = checksum.trim();
    if checksum.len() != 40 || !checksum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::new("Could not get the WordPress checksum.")
            .hint("Retry later; wordpress.org may be unavailable."));
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = std::env::temp_dir().join(format!("wsv-wordpress-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&temp).context(|| format!("Could not create {}", temp.display()))?;
    let result = (|| {
        let zip = temp.join("wordpress.zip");
        download_checked(&url, &zip, Checksum::Sha1(checksum), r)?;
        // The archive's single "wordpress/" folder becomes `extracted`.
        let extracted = temp.join("wordpress");
        extract_zip(&zip, &extracted, r)?;
        for entry in std::fs::read_dir(&extracted)
            .context(|| format!("Could not read {}", extracted.display()))?
        {
            let entry = entry.context(|| format!("Could not read {}", extracted.display()))?;
            let to = target.join(entry.file_name());
            if std::fs::rename(entry.path(), &to).is_err() {
                // rename fails across drives: copy instead
                let from = entry.path();
                if from.is_dir() {
                    fsutil::copy_dir(&from, &to)
                } else {
                    std::fs::copy(&from, &to).map(drop)
                }
                .context(|| format!("Could not copy {} to {}", from.display(), to.display()))?;
            }
        }
        Ok(())
    })();
    let _ = fsutil::remove_all(&temp);
    result.map_err(|e: Error| Error {
        message: format!("Failed to download WordPress: {}", e.message),
        hint: e.hint,
    })
}

/// `application/x-www-form-urlencoded`, as `URLSearchParams` encodes it.
pub fn form_encode(fields: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                    out.push(char::from(b));
                }
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    };
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Decode a `Transfer-Encoding: chunked` body (lenient: stops at bad input).
fn dechunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(eol) = rest.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(&rest[..eol]);
        let Ok(size) = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
        else {
            break;
        };
        rest = &rest[eol + 2..];
        if size == 0 || rest.len() < size {
            out.extend_from_slice(&rest[..size.min(rest.len())]);
            break;
        }
        out.extend_from_slice(&rest[..size]);
        rest = rest.get(size + 2..).unwrap_or_default();
    }
    out
}

/// The body of a raw HTTP/1.1 response, decoded.
fn response_body(raw: &[u8]) -> String {
    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return String::from_utf8_lossy(raw).into_owned();
    };
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let body = &raw[split + 4..];
    let chunked = head
        .lines()
        .any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked"));
    String::from_utf8_lossy(&if chunked {
        dechunk(body)
    } else {
        body.to_vec()
    })
    .into_owned()
}

pub struct Admin<'a> {
    pub title: &'a str,
    pub user: &'a str,
    pub password: &'a str,
    pub email: &'a str,
}

/// A site as the local Nginx serves it: its host name, and for an HTTPS
/// site a TLS client that trusts only the local CA.
pub struct Endpoint {
    pub host: String,
    tls: Option<Arc<rustls::ClientConfig>>,
}

impl Endpoint {
    pub fn http(host: &str) -> Self {
        Self {
            host: host.to_owned(),
            tls: None,
        }
    }

    /// An HTTPS site whose certificate comes from the CA `ca_der`.
    pub fn https(host: &str, ca_der: &[u8]) -> Result<Self> {
        let failed = |e: String| Error::new(format!("Could not set up the TLS client: {e}"));
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(ca_der.to_vec().into())
            .map_err(|e| failed(e.to_string()))?;
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls_graviola::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| failed(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
        Ok(Self {
            host: host.to_owned(),
            tls: Some(Arc::new(config)),
        })
    }

    pub fn url(&self) -> String {
        super::site_url(&self.host, self.tls.is_some())
    }
}

/// Read a TLS stream to its end. A server that closes the connection
/// without TLS's close message still sent a whole response by then.
fn read_tls(
    stream: &mut rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
) -> std::io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    match stream.read_to_end(&mut raw) {
        Ok(_) => Ok(raw),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !raw.is_empty() => Ok(raw),
        Err(e) => Err(e),
    }
}

/// One HTTP/1.1 request to the local Nginx (127.0.0.1) with `Host: <host>`,
/// so it doesn't depend on the hosts file; over TLS (port 443, the site's
/// certificate checked against the local CA) for an HTTPS site. Returns the
/// decoded body.
fn local_request(
    site: &Endpoint,
    method: &str,
    path: &str,
    form: Option<&str>,
) -> std::io::Result<String> {
    let host = &site.host;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: wsv/{}\r\nConnection: close\r\n",
        crate::VERSION
    );
    if let Some(body) = form {
        request.push_str(&format!(
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
    } else {
        request.push_str("\r\n");
    }
    let port = if site.tls.is_some() {
        NGINX_TLS_PORT
    } else {
        NGINX_PORT
    };
    let addr = SocketAddr::from((LISTEN_ADDRESS, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let raw = match &site.tls {
        None => {
            stream.write_all(request.as_bytes())?;
            let mut raw = Vec::new();
            stream.read_to_end(&mut raw)?;
            raw
        }
        Some(config) => {
            let name = rustls::pki_types::ServerName::try_from(host.to_ascii_lowercase())
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
            let conn = rustls::ClientConnection::new(config.clone(), name)
                .map_err(std::io::Error::other)?;
            let mut tls = rustls::StreamOwned::new(conn, stream);
            tls.write_all(request.as_bytes())?;
            read_tls(&mut tls)?
        }
    };
    Ok(response_body(&raw))
}

/// Wait until Nginx serves the site's installer. `nginx -s reload` returns
/// at once, and old workers keep answering new connections for a moment
/// with the old config (the default server).
pub fn wait_until_served(site: &Endpoint, timeout: Duration) -> bool {
    crate::process::wait_until(timeout, Duration::from_millis(200), || {
        local_request(site, "GET", "/wp-admin/install.php", None)
            .is_ok_and(|body| body.contains("wp-admin") || body.contains("WordPress"))
    })
}

/// Run the web installer through the local Nginx.
pub fn install(site: &Endpoint, admin: &Admin<'_>) -> Result<()> {
    let host = &site.host;
    let body = form_encode(&[
        ("weblog_title", admin.title),
        ("user_name", admin.user),
        ("admin_password", admin.password),
        ("admin_password2", admin.password),
        ("admin_email", admin.email),
        ("blog_public", "1"),
        ("Submit", "Install WordPress"),
        ("language", ""),
    ]);
    let finish = format!("Finish setup at {}/wp-admin/install.php", site.url());
    if !wait_until_served(site, Duration::from_secs(10)) {
        return Err(Error::new(format!(
            "Failed to install WordPress: Nginx does not serve {host} yet."
        ))
        .hint(finish));
    }
    let text = local_request(site, "POST", "/wp-admin/install.php?step=2", Some(&body))
        .map_err(|e| Error::new(format!("Failed to install WordPress: {e}")))?;
    if text.contains("Success!") || text.contains("WordPress has been installed") {
        Ok(())
    } else if text.contains("Error establishing a database connection") {
        Err(Error::new("Failed to install WordPress: database connection error.").hint(finish))
    } else if text.contains("Already Installed") {
        Err(Error::new("WordPress is already installed for this site."))
    } else {
        let title = page_title(&text).unwrap_or("no title");
        Err(Error::new(format!(
            "Failed to install WordPress: unexpected installer response (page \"{title}\")."
        ))
        .hint(finish))
    }
}

/// The text of the first `<title>`, trimmed.
fn page_title(html: &str) -> Option<&str> {
    let start = html.find("<title")?;
    let start = start + html[start..].find('>')? + 1;
    let end = start + html[start..].find("</title>")?;
    Some(html[start..end].trim())
}

/// The value of `define( 'KEY', 'value' );` in wp-config.php text (a
/// quoted string only).
pub fn config_define(config: &str, key: &str) -> Option<String> {
    config.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix("define")?.trim_start();
        let rest = rest.strip_prefix('(')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let rest = rest[1..]
            .strip_prefix(key)?
            .strip_prefix(quote)?
            .trim_start();
        let rest = rest.strip_prefix(',')?.trim_start();
        let q = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let value = &rest[1..];
        let end = value.find(q)?;
        Some(value[..end].to_owned())
    })
}

/// A PHP single-quoted string literal.
pub fn php_string(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The byte range of the statement `define( 'KEY', <anything> );` that
/// starts a line (so a commented-out one doesn't count).
fn find_define_statement(config: &str, key: &str) -> Option<(usize, usize)> {
    let b = config.as_bytes();
    config.match_indices("define").find_map(|(start, _)| {
        let line_start = config[..start].rfind('\n').map_or(0, |i| i + 1);
        if !config[line_start..start].trim().is_empty() {
            return None;
        }
        let mut i = skip_ws(config, start + "define".len());
        i += config[i..].strip_prefix('(').map(|_| 1)?;
        i = skip_ws(config, i);
        let quote = *b.get(i)?;
        if quote != b'\'' && quote != b'"' {
            return None;
        }
        let after = config.get(i + 1..)?.strip_prefix(key)?;
        if after.as_bytes().first() != Some(&quote) {
            return None;
        }
        i = skip_ws(config, i + key.len() + 2);
        i += config[i..].strip_prefix(',').map(|_| 1)?;
        // The value: up to the `)` that closes define( ), past strings.
        let mut depth = 0usize;
        let mut in_str: Option<u8> = None;
        while i < b.len() {
            let c = b[i];
            match in_str {
                Some(_) if c == b'\\' => i += 1,
                Some(q) if c == q => in_str = None,
                Some(_) => {}
                None if c == b'\'' || c == b'"' => in_str = Some(c),
                None if c == b'(' => depth += 1,
                None if c == b')' && depth == 0 => break,
                None if c == b')' => depth -= 1,
                // A statement ended before define( ) closed: not one.
                None if c == b';' => return None,
                None => {}
            }
            i += 1;
        }
        let close = i;
        let end = skip_ws(config, close.checked_add(1)?);
        config[end..].strip_prefix(';').map(|_| (start, end + 1))
    })
}

/// wp-config.php with `define( 'KEY', <value> );` replacing the existing
/// define of `key` (`value` is PHP code, e.g. [`php_string`]); `None` if
/// it has none.
pub fn set_define(config: &str, key: &str, value: &str) -> Option<String> {
    let (a, b) = find_define_statement(config, key)?;
    let mut out = config.to_owned();
    out.replace_range(a..b, &format!("define( '{key}', {value} );"));
    Some(out)
}

/// Whether wp-config.php turns on multisite (`MULTISITE` true).
pub fn is_multisite(config: &str) -> bool {
    find_define_statement(config, "MULTISITE").is_some_and(|(a, b)| {
        let stmt = config[a..b].to_ascii_lowercase();
        stmt.contains("true") || stmt.contains(", 1 )") || stmt.contains(",1)")
    })
}

/// wp-config.php with `$table_prefix` set to `prefix` (letters, digits, `_`).
pub fn set_table_prefix(config: &str, prefix: &str) -> Result<String> {
    if prefix.is_empty()
        || !prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(Error::new(format!("Invalid table prefix: {prefix}")));
    }
    let mut offset = 0;
    for line in config.split_inclusive('\n') {
        if line.trim_start().starts_with("$table_prefix") {
            let indent = &line[..line.len() - line.trim_start().len()];
            let eol = &line[line.trim_end().len()..];
            let mut out = config.to_owned();
            out.replace_range(
                offset..offset + line.len(),
                &format!("{indent}$table_prefix = '{prefix}';{eol}"),
            );
            return Ok(out);
        }
        offset += line.len();
    }
    Err(Error::new(
        "wp-config.php has an unexpected format (no $table_prefix line).",
    ))
}

/// `$table_prefix = 'wp_';` from wp-config.php text, if it is a valid one
/// (letters, digits and underscores).
pub fn table_prefix(config: &str) -> Option<String> {
    config.lines().find_map(|line| {
        let rest = line
            .trim_start()
            .strip_prefix("$table_prefix")?
            .trim_start();
        let rest = rest.strip_prefix('=')?.trim_start();
        let q = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let value = &rest[1..];
        let prefix = &value[..value.find(q)?];
        (!prefix.is_empty()
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then(|| prefix.to_owned())
    })
}

/// `$wp_version = '6.9';` from wp-includes/version.php.
pub fn version(site_path: &Path) -> Option<String> {
    let content =
        std::fs::read_to_string(site_path.join("wp-includes").join("version.php")).ok()?;
    // The first mention is usually in a `@global string $wp_version` comment.
    content.match_indices("$wp_version").find_map(|(i, m)| {
        let rest = content[i + m.len()..].trim_start();
        let rest = rest.strip_prefix('=')?.trim_start();
        let rest = rest.strip_prefix(['\'', '"'])?;
        let end = rest.find(['\'', '"'])?;
        Some(rest[..end].to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "<?php\n/** The name of the database for WordPress */\ndefine( 'DB_NAME', 'database_name_here' );\n\n/** Database username */\ndefine( 'DB_USER', 'username_here' );\n\n/** Database password */\ndefine( 'DB_PASSWORD', 'password_here' );\n\n/** Database hostname */\ndefine( 'DB_HOST', 'localhost' );\n\ndefine( 'DB_CHARSET', 'utf8mb4' );\n\n/**#@+\n * Authentication unique keys and salts.\n */\ndefine( 'AUTH_KEY',         'put your unique phrase here' );\ndefine( 'SECURE_AUTH_KEY',  'put your unique phrase here' );\ndefine( 'LOGGED_IN_KEY',    'put your unique phrase here' );\ndefine( 'NONCE_KEY',        'put your unique phrase here' );\ndefine( 'AUTH_SALT',        'put your unique phrase here' );\ndefine( 'SECURE_AUTH_SALT', 'put your unique phrase here' );\ndefine( 'LOGGED_IN_SALT',   'put your unique phrase here' );\ndefine( 'NONCE_SALT',       'put your unique phrase here' );\n\n/**#@-*/\n$table_prefix = 'wp_';\n";

    #[test]
    fn reads_wp_config() {
        let out = wp_config(SAMPLE, "my_blog", "u", "pw", "localhost", "S").unwrap();
        assert_eq!(config_define(&out, "DB_NAME").as_deref(), Some("my_blog"));
        assert_eq!(config_define(&out, "DB_HOST").as_deref(), Some("localhost"));
        assert_eq!(config_define(&out, "DB").as_deref(), None);
        assert_eq!(
            config_define("define(\"DB_NAME\",\"x\");", "DB_NAME").as_deref(),
            Some("x")
        );
        assert_eq!(
            config_define("// define( 'DB_NAME', 'x' );", "DB_NAME"),
            None
        );
        assert_eq!(table_prefix(&out).as_deref(), Some("wp_"));
        assert_eq!(
            table_prefix("$table_prefix  = \"shop_2\";").as_deref(),
            Some("shop_2")
        );
        assert_eq!(table_prefix("$table_prefix = 'a`b';"), None);
        assert_eq!(table_prefix("$table_prefix = '';"), None);
    }

    #[test]
    fn edits_existing_wp_config() {
        let config = "<?php\n// define( 'DB_NAME', 'commented' );\ndefine('DB_NAME', \"old_db\");\n  define( 'WP_HOME', 'https://old.com' ) ;\ndefine( 'FORCE_SSL_ADMIN', true );\ndefine( 'X', getenv( 'X' ) ?: 'a;b' );\n$table_prefix  = 'shop_';\n";
        let out = set_define(config, "DB_NAME", &php_string("new_db")).unwrap();
        assert!(
            out.contains("// define( 'DB_NAME', 'commented' );\ndefine( 'DB_NAME', 'new_db' );\n")
        );
        let out = set_define(&out, "WP_HOME", &php_string("http://a.local")).unwrap();
        assert!(
            out.contains("  define( 'WP_HOME', 'http://a.local' );\n"),
            "{out}"
        );
        let out = set_define(&out, "FORCE_SSL_ADMIN", "false").unwrap();
        assert!(out.contains("define( 'FORCE_SSL_ADMIN', false );"));
        let out = set_define(&out, "X", "1").unwrap();
        assert!(out.contains("define( 'X', 1 );\n$table_prefix"), "{out}");
        assert!(set_define(config, "DB_USER", "''").is_none());
        assert_eq!(php_string("a'b\\c"), "'a\\'b\\\\c'");
        let out = set_table_prefix(config, "wp2_").unwrap();
        assert!(out.ends_with("$table_prefix = 'wp2_';\n"));
        assert!(set_table_prefix(config, "a-b").is_err());
        assert!(!is_multisite(config));
        assert!(is_multisite("<?php\ndefine( 'MULTISITE', true );\n"));
        assert!(!is_multisite("<?php\ndefine( 'MULTISITE', false );\n"));
    }

    #[test]
    fn writes_wp_config() {
        let out = wp_config(SAMPLE, "blog", "blog_user", "p@ss$", "localhost", "SALTS").unwrap();
        assert!(out.contains("define( 'DB_NAME', 'blog' );"));
        assert!(out.contains("define( 'DB_USER', 'blog_user' );"));
        assert!(out.contains("define( 'DB_PASSWORD', 'p@ss$' );"));
        assert!(out.contains("define( 'DB_HOST', 'localhost' );"));
        assert!(
            out.contains(
                "/**#@+\n * Authentication unique keys and salts.\n */\nSALTS\n\n/**#@-*/"
            )
        );
        assert!(!out.contains("put your unique phrase here"));
        assert!(out.contains("define( 'DB_CHARSET', 'utf8mb4' );"));

        let other_host = wp_config(SAMPLE, "a", "b", "c", "127.0.0.1:3307", "S").unwrap();
        assert!(other_host.contains("define( 'DB_HOST', '127.0.0.1:3307' );"));
        // Double quotes and odd spacing in the sample still match.
        let dq = SAMPLE.replace(
            "define( 'DB_NAME', 'database_name_here' );",
            "define(\"DB_NAME\",\n  \"database_name_here\" );",
        );
        assert!(
            wp_config(&dq, "x", "y", "z", "localhost", "S")
                .unwrap()
                .contains("define( 'DB_NAME', 'x' );")
        );
    }

    #[test]
    fn refuses_bad_samples_and_values() {
        assert!(wp_config(SAMPLE, "a'b", "u", "p", "localhost", "S").is_err());
        assert!(wp_config(SAMPLE, "a", "u", "p\\", "localhost", "S").is_err());
        let no_salts = SAMPLE.replace("NONCE_SALT", "OTHER");
        assert!(wp_config(&no_salts, "a", "u", "p", "localhost", "S").is_err());
        let changed = SAMPLE.replace("username_here", "someone");
        assert!(wp_config(&changed, "a", "u", "p", "localhost", "S").is_err());
    }

    #[test]
    fn salts_and_random() {
        let s = salts().unwrap();
        assert_eq!(s.lines().count(), 8);
        assert!(s.starts_with("define( 'AUTH_KEY', '"));
        assert!(!s.contains(['\\', '"']));
        assert_eq!(
            s.lines().next().unwrap().len(),
            "define( 'AUTH_KEY', '' );".len() + 64
        );
        let pw = random_string(32, PASSWORD_CHARS).unwrap();
        assert_eq!(pw.chars().count(), 32);
        assert!(pw.chars().all(|c| PASSWORD_CHARS.contains(c)));
        assert_ne!(pw, random_string(32, PASSWORD_CHARS).unwrap());
    }

    #[test]
    fn encodes() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(
            form_encode(&[("a b", "x&y=z"), ("e", "ü~*")]),
            "a+b=x%26y%3Dz&e=%C3%BC%7E*"
        );
    }

    #[test]
    fn reads_http_responses() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        assert_eq!(response_body(plain), "hello");
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nSucc\r\n4;x=y\r\ness!\r\n0\r\n\r\n";
        assert_eq!(response_body(chunked), "Success!");
        assert_eq!(
            page_title("<html><title lang=x> Welcome to nginx! </title>"),
            Some("Welcome to nginx!")
        );
        assert_eq!(page_title("<p>none</p>"), None);
    }

    #[test]
    fn versions() {
        for ok in ["latest", "7.0", "7.0.9", "6.10.1"] {
            assert!(validate_version(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", "7", "7.", ".7", "7.0.1.2", "v7.0", "7.0-beta", "Latest", "../x",
        ] {
            assert!(validate_version(bad).is_err(), "{bad}");
        }
        let json = r#"{"6.9":"insecure","6.9.12":"outdated","7.0":"insecure","7.0.9":"outdated","7.0.10":"outdated","7.1.5":"latest","7.1":"insecure","x":"latest"}"#;
        let all = parse_releases(json).unwrap();
        let order: Vec<&str> = all.iter().map(|(v, _)| v.as_str()).collect();
        assert_eq!(
            order,
            ["7.1.5", "7.1", "7.0.10", "7.0.9", "7.0", "6.9.12", "6.9"]
        );
        let offered = offered(&all);
        assert_eq!(offered.len(), 4);
        assert!(offered[0].latest && offered[0].version == "7.1.5");
        assert!(!offered[1].latest);
        assert_eq!(resolve_in("latest", &all).unwrap(), None);
        assert_eq!(resolve_in("7.0", &all).unwrap().as_deref(), Some("7.0.10"));
        assert_eq!(resolve_in("7.0.9", &all).unwrap().as_deref(), Some("7.0.9"));
        assert_eq!(resolve_in("6.9", &all).unwrap().as_deref(), Some("6.9.12"));
        assert!(resolve_in("7.0.99", &all).is_err());
        assert!(resolve_in("5.0", &all).is_err());
        assert_eq!(
            download_url(Some("7.0.9")),
            "https://wordpress.org/wordpress-7.0.9.zip"
        );
        assert_eq!(download_url(None), "https://wordpress.org/latest.zip");
    }

    #[test]
    fn adds_config_lines() {
        let config = "<?php\n/* Add any custom values between this line and the \"stop editing\" line. */\n\n\n\n/* That's all, stop editing! Happy publishing. */\nrequire_once ABSPATH . 'wp-settings.php';\n";
        let out = add_to_config(config, &["define( 'X', false );".to_owned()]).unwrap();
        assert!(out.contains("define( 'X', false );\n\n/* That's all, stop editing!"));
        assert_eq!(add_to_config(config, &[]).unwrap(), config);
        assert!(add_to_config("<?php\n", &["x".to_owned()]).is_err());
    }

    #[test]
    fn reads_wp_version() {
        let dir = std::env::temp_dir().join(format!("wsv-wpver-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("wp-includes")).unwrap();
        std::fs::write(
            dir.join("wp-includes").join("version.php"),
            "<?php\n/**\n * @global string $wp_version\n */\n$wp_version = '6.9.1';\n$wp_db_version = 1;\n",
        )
        .unwrap();
        assert_eq!(version(&dir).as_deref(), Some("6.9.1"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(version(&dir), None);
    }
}
