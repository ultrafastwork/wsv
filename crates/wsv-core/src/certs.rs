//! The local certificate authority (CA) and the certificates of HTTPS sites.
//!
//! One CA per user, made the first time a site uses HTTPS: an ECDSA P-256
//! key and a self-signed certificate valid for 10 years, in
//! `WSV_DATA_DIR/ca`. The key file is readable only by the user (anyone
//! holding it could impersonate any website to this user's browsers, once
//! the CA is trusted). The CA is added to the user's trust store through
//! `platform::trust_root_cert`.
//!
//! Each HTTPS site gets its own key and a certificate for its domain, valid
//! for 825 days (Apple's limit for TLS certificates, even from a root the
//! user added). Nginx renews them before it starts or reloads when fewer
//! than 30 days remain, or when the CA has changed.
//!
//! Keys and signatures come from graviola (pure Rust, already rustls's
//! crypto here); rcgen only encodes the certificates.

use crate::config::Config;
use crate::error::{Context, Error, Result};
use crate::fsutil;
use crate::platform::{self, TrustError};
use graviola::hashing::Sha256;
use graviola::signing::ecdsa::{P256, SigningKey as EcKey};
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyUsagePurpose, PublicKeyData, SerialNumber, SignatureAlgorithm, SigningKey,
};
use serde::Serialize;
use sha2::Digest;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CA_FOLDER: &str = "ca";
const CA_CERT_FILE: &str = "wsv-ca.pem";
const CA_KEY_FILE: &str = "wsv-ca-key.pem";
const DAY: u64 = 86_400;
const CA_DAYS: u64 = 3650;
/// The longest validity Apple accepts for a TLS certificate.
pub const SITE_CERT_DAYS: u64 = 825;
/// Renew a site certificate when fewer days than this remain.
pub const RENEW_DAYS: u64 = 30;
/// The CA's organization, shown in the trust store next to its name.
const CA_ORGANIZATION: &str = "wsv local development";

// ---------------------------------------------------------------------------
// Keys

/// An ECDSA P-256 key, usable by rcgen as a signing key.
struct Key {
    inner: EcKey<P256>,
    /// The public key as an uncompressed point (65 bytes).
    public: Vec<u8>,
}

/// An uncompressed P-256 point: 0x04, then x and y (32 bytes each).
const P256_POINT_LEN: usize = 65;

impl Key {
    fn generate() -> Result<Self> {
        let inner = EcKey::<P256>::generate()
            .map_err(|e| Error::new(format!("Could not generate a key: {e:?}")))?;
        Self::wrap(inner)
    }

    fn from_pem(text: &str, file: &Path) -> Result<Self> {
        let broken = || {
            Error::new(format!("{} is not a valid private key.", file.display())).hint(format!(
                "Delete {}, then run: wsv config ca --trust",
                file.display()
            ))
        };
        let pem = pem::parse(text).map_err(|_| broken())?;
        if pem.tag() != "PRIVATE KEY" {
            return Err(broken());
        }
        let inner = EcKey::<P256>::from_pkcs8_der(pem.contents()).map_err(|_| broken())?;
        Self::wrap(inner)
    }

    fn wrap(inner: EcKey<P256>) -> Result<Self> {
        let mut buf = [0u8; 128];
        let spki = inner
            .to_spki_der(&mut buf)
            .map_err(|e| Error::new(format!("Could not encode a public key: {e:?}")))?;
        // The SubjectPublicKeyInfo ends with the point (its BIT STRING).
        let public = spki
            .len()
            .checked_sub(P256_POINT_LEN)
            .map(|start| spki[start..].to_vec())
            .filter(|p| p.first() == Some(&0x04))
            .ok_or_else(|| Error::new("Unexpected public key encoding."))?;
        Ok(Self { inner, public })
    }

    fn to_pem(&self) -> Result<String> {
        let mut buf = [0u8; 256];
        let der = self
            .inner
            .to_pkcs8_der(&mut buf)
            .map_err(|e| Error::new(format!("Could not encode a private key: {e:?}")))?;
        Ok(pem::encode(&pem::Pem::new("PRIVATE KEY", der.to_vec())))
    }
}

impl PublicKeyData for Key {
    fn der_bytes(&self) -> &[u8] {
        &self.public
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &rcgen::PKCS_ECDSA_P256_SHA256
    }
}

impl SigningKey for Key {
    fn sign(&self, msg: &[u8]) -> std::result::Result<Vec<u8>, rcgen::Error> {
        let mut buf = [0u8; 80];
        self.inner
            .sign_asn1::<Sha256>(&[msg], &mut buf)
            .map(<[u8]>::to_vec)
            .map_err(|_| rcgen::Error::RemoteKeyError)
    }
}

/// A random certificate serial number (positive, 16 bytes).
fn serial() -> Result<SerialNumber> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|e| Error::new(format!("No random numbers available: {e}")))?;
    bytes[0] &= 0x7f;
    bytes[0] |= 0x01;
    Ok(SerialNumber::from_slice(&bytes))
}

fn datetime(t: SystemTime) -> Result<time::OffsetDateTime> {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::new("The system clock is before 1970."))?
        .as_secs();
    time::OffsetDateTime::from_unix_timestamp(i64::try_from(secs).unwrap_or(i64::MAX))
        .map_err(|_| Error::new("The system clock is out of range."))
}

fn cert_error(e: rcgen::Error) -> Error {
    Error::new(format!("Could not create a certificate: {e}"))
}

// ---------------------------------------------------------------------------
// The CA

/// The CA's files.
#[derive(Debug, Clone, Serialize)]
pub struct CaFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

pub fn ca_files(cfg: &Config) -> CaFiles {
    let dir = cfg.data_dir.join(CA_FOLDER);
    CaFiles {
        cert: dir.join(CA_CERT_FILE),
        key: dir.join(CA_KEY_FILE),
    }
}

pub struct Ca {
    key: Key,
    cert_der: Vec<u8>,
    name: String,
}

/// The CA's name follows from its key, so the issuer of the site
/// certificates can be rebuilt from the key alone, and a new CA has a new
/// name (its certificates then never pass as the old one's).
fn ca_name(key: &Key) -> String {
    let digest = sha2::Sha256::digest(&key.public);
    format!("wsv local CA {}", crate::install::hex(&digest[..4]))
}

fn ca_params(key: &Key) -> CertificateParams {
    let mut p = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, ca_name(key));
    dn.push(DnType::OrganizationName, CA_ORGANIZATION);
    p.distinguished_name = dn;
    // It may only sign site certificates, not other CAs.
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    p
}

impl Ca {
    /// The CA certificate (DER), e.g. for a TLS client's roots.
    pub fn cert_der(&self) -> &[u8] {
        &self.cert_der
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn create() -> Result<(Self, String)> {
        let key = Key::generate()?;
        let mut params = ca_params(&key);
        let now = SystemTime::now();
        params.not_before = datetime(now - Duration::from_secs(DAY))?;
        params.not_after = datetime(now + Duration::from_secs(CA_DAYS * DAY))?;
        params.serial_number = Some(serial()?);
        let cert = params.self_signed(&key).map_err(cert_error)?;
        let ca = Self {
            name: ca_name(&key),
            cert_der: cert.der().to_vec(),
            key,
        };
        Ok((ca, cert.pem()))
    }

    /// Issue a certificate for `domain`; returns (certificate PEM, key PEM).
    fn issue(&self, domain: &str) -> Result<(String, String)> {
        // Host names compare case-insensitively; certificates carry them in
        // lower case (a default domain like My_Blog.local keeps its case).
        let domain = domain.to_ascii_lowercase();
        let domain = domain.as_str();
        let key = Key::generate()?;
        let mut params = CertificateParams::new(vec![domain.to_owned()]).map_err(cert_error)?;
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, domain);
        dn.push(DnType::OrganizationName, CA_ORGANIZATION);
        params.distinguished_name = dn;
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        params.serial_number = Some(serial()?);
        // A day back for clock differences, within 825 days in all.
        let now = SystemTime::now();
        params.not_before = datetime(now - Duration::from_secs(DAY))?;
        params.not_after = datetime(now + Duration::from_secs((SITE_CERT_DAYS - 1) * DAY))?;
        let issuer = Issuer::new(ca_params(&self.key), &self.key);
        let cert = params.signed_by(&key, &issuer).map_err(cert_error)?;
        Ok((cert.pem(), key.to_pem()?))
    }
}

/// The CA, if its files exist. Files that don't belong together are an error.
pub fn load_ca(cfg: &Config) -> Result<Option<Ca>> {
    let files = ca_files(cfg);
    let (Ok(key_text), Ok(cert_text)) = (
        std::fs::read_to_string(&files.key),
        std::fs::read_to_string(&files.cert),
    ) else {
        return Ok(None);
    };
    let key = Key::from_pem(&key_text, &files.key)?;
    let broken = || {
        Error::new(format!(
            "{} does not match its key {}.",
            files.cert.display(),
            files.key.display()
        ))
        .hint(format!(
            "Delete the folder {} (a new CA is made, and site certificates are renewed), then run: wsv config ca --trust",
            files.cert.parent().unwrap_or(Path::new(".")).display()
        ))
    };
    let cert = pem::parse(&cert_text).map_err(|_| broken())?;
    let der = cert.contents().to_vec();
    let info = cert_info(&der).ok_or_else(broken)?;
    // Its public key must be the key's, and its subject the name that key gives.
    let holds_key = der.windows(key.public.len()).any(|w| w == key.public);
    let name = ca_name(&key);
    if !holds_key || !contains(info.subject, name.as_bytes()) {
        return Err(broken());
    }
    Ok(Some(Ca {
        key,
        cert_der: der,
        name,
    }))
}

/// The CA, made now if there is none. `true` if it was just made.
pub fn ensure_ca(cfg: &Config) -> Result<(Ca, bool)> {
    if let Some(ca) = load_ca(cfg)? {
        return Ok((ca, false));
    }
    let files = ca_files(cfg);
    let dir = files.cert.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).context(|| format!("Could not create {}", dir.display()))?;
    let (ca, cert_pem) = Ca::create()?;
    platform::write_private_file(&files.key, ca.key.to_pem()?.as_bytes())
        .context(|| format!("Could not write {}", files.key.display()))?;
    std::fs::write(&files.cert, cert_pem)
        .context(|| format!("Could not write {}", files.cert.display()))?;
    Ok((ca, true))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// SHA-256 of a certificate, as `AB:CD:...` (how browsers show it).
fn fingerprint(der: &[u8]) -> String {
    sha2::Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// What `wsv config ca` shows.
#[derive(Debug, Clone, Serialize)]
pub struct CaStatus {
    pub exists: bool,
    pub cert: PathBuf,
    pub key: PathBuf,
    pub name: Option<String>,
    /// ISO 8601 UTC.
    pub expires: Option<String>,
    pub sha256: Option<String>,
    /// Whether the trust store has it (`None`: unknown, or no CA).
    pub trusted: Option<bool>,
    pub store: &'static str,
    /// How browsers with their own store (Firefox) can trust it.
    pub browser_note: String,
}

pub fn ca_status(cfg: &Config) -> Result<CaStatus> {
    let files = ca_files(cfg);
    let ca = load_ca(cfg)?;
    let expires = ca
        .as_ref()
        .and_then(|c| cert_info(&c.cert_der))
        .map(|i| crate::service::watchdog::iso8601(i.not_after));
    Ok(CaStatus {
        exists: ca.is_some(),
        name: ca.as_ref().map(|c| c.name.clone()),
        sha256: ca.as_ref().map(|c| fingerprint(&c.cert_der)),
        trusted: ca
            .as_ref()
            .and_then(|c| platform::root_cert_trusted(&c.cert_der, &files.cert)),
        expires,
        store: platform::TRUST_STORE,
        browser_note: browser_note(&files.cert),
        cert: files.cert,
        key: files.key,
    })
}

pub fn browser_note(cert: &Path) -> String {
    format!(
        "{} CA file: {}",
        platform::BROWSER_TRUST_NOTE,
        cert.display()
    )
}

/// What trusting or untrusting the CA did.
#[derive(Debug, Clone, Serialize)]
pub struct TrustReport {
    /// trusted, already_trusted, removed, not_trusted, cancelled,
    /// unsupported, failed
    pub status: &'static str,
    pub message: String,
    /// The CA was made just now.
    pub created: bool,
    pub cert: PathBuf,
}

impl TrustReport {
    /// The CA is in the trust store (now or already).
    pub fn ok(&self) -> bool {
        matches!(
            self.status,
            "trusted" | "already_trusted" | "removed" | "not_trusted"
        )
    }
}

fn trust_failure(e: TrustError, created: bool, cert: PathBuf, what: &str) -> TrustReport {
    let (status, message) = match e {
        TrustError::Cancelled => ("cancelled", format!("{what}: cancelled.")),
        TrustError::Unsupported(how) => ("unsupported", format!("{what}: {how}")),
        TrustError::Failed(why) => ("failed", format!("{what} failed: {why}")),
    };
    TrustReport {
        status,
        message,
        created,
        cert,
    }
}

/// Make the CA if needed and add it to the trust store unless it is there.
/// Windows may show its own Yes/No warning (Windows 11 26300 adds it
/// without one); macOS asks for the password; Linux goes through sudo.
pub fn trust_ca(cfg: &Config) -> Result<TrustReport> {
    trust_ca_with(cfg).map(|(_, report)| report)
}

/// [`trust_ca`], also returning the CA (for issuing site certificates).
pub fn trust_ca_with(cfg: &Config) -> Result<(Ca, TrustReport)> {
    let (ca, created) = ensure_ca(cfg)?;
    let cert = ca_files(cfg).cert;
    if platform::root_cert_trusted(&ca.cert_der, &cert) == Some(true) {
        let report = TrustReport {
            status: "already_trusted",
            message: format!(
                "{} is already trusted ({}).",
                ca.name,
                platform::TRUST_STORE
            ),
            created,
            cert,
        };
        return Ok((ca, report));
    }
    let report = match platform::trust_root_cert(&ca.cert_der, &cert) {
        Ok(()) => TrustReport {
            status: "trusted",
            message: format!("{} added to {}.", ca.name, platform::TRUST_STORE),
            created,
            cert,
        },
        Err(e) => trust_failure(e, created, cert, "Trusting the local CA"),
    };
    Ok((ca, report))
}

/// Remove the CA from the trust store (its files stay, so HTTPS sites keep
/// their certificates; browsers then warn about them).
pub fn untrust_ca(cfg: &Config) -> Result<TrustReport> {
    let cert = ca_files(cfg).cert;
    let Some(ca) = load_ca(cfg)? else {
        return Ok(TrustReport {
            status: "not_trusted",
            message: "There is no local CA yet.".into(),
            created: false,
            cert,
        });
    };
    if platform::root_cert_trusted(&ca.cert_der, &cert) == Some(false) {
        return Ok(TrustReport {
            status: "not_trusted",
            message: format!("{} is not in {}.", ca.name, platform::TRUST_STORE),
            created: false,
            cert,
        });
    }
    Ok(match platform::untrust_root_cert(&ca.cert_der, &cert) {
        Ok(()) => TrustReport {
            status: "removed",
            message: format!("{} removed from {}.", ca.name, platform::TRUST_STORE),
            created: false,
            cert,
        },
        Err(e) => trust_failure(e, false, cert, "Removing the local CA"),
    })
}

// ---------------------------------------------------------------------------
// Site certificates

/// A site's certificate and key (Nginx `ssl_certificate*`).
#[derive(Debug, Clone, Serialize)]
pub struct SiteCertFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

/// Whether `files` hold a certificate for `domain` from this CA with more
/// than [`RENEW_DAYS`] left.
pub fn site_cert_current(ca: &Ca, domain: &str, files: &SiteCertFiles) -> bool {
    if !files.key.is_file() {
        return false;
    }
    let Some(der) = std::fs::read_to_string(&files.cert)
        .ok()
        .and_then(|t| pem::parse(t).ok())
        .map(|p| p.contents().to_vec())
    else {
        return false;
    };
    let (Some(cert), Some(ca_cert)) = (cert_info(&der), cert_info(&ca.cert_der)) else {
        return false;
    };
    let fresh = cert
        .not_after
        .duration_since(SystemTime::now())
        .is_ok_and(|left| left > Duration::from_secs(RENEW_DAYS * DAY));
    fresh
        && cert.issuer == ca_cert.subject
        && contains(cert.subject, domain.to_ascii_lowercase().as_bytes())
}

/// Write a new key and certificate for `domain` to `files`.
pub fn issue_site_cert(ca: &Ca, domain: &str, files: &SiteCertFiles) -> Result<()> {
    let (cert, key) = ca.issue(domain)?;
    if let Some(dir) = files.cert.parent() {
        std::fs::create_dir_all(dir).context(|| format!("Could not create {}", dir.display()))?;
    }
    platform::write_private_file(&files.key, key.as_bytes())
        .context(|| format!("Could not write {}", files.key.display()))?;
    std::fs::write(&files.cert, cert)
        .context(|| format!("Could not write {}", files.cert.display()))
}

/// Issue a certificate unless a current one is there. `true` if issued.
pub fn ensure_site_cert(ca: &Ca, domain: &str, files: &SiteCertFiles) -> Result<bool> {
    if site_cert_current(ca, domain, files) {
        return Ok(false);
    }
    issue_site_cert(ca, domain, files)?;
    Ok(true)
}

/// Delete a site's certificate and key (HTTPS turned off).
pub fn remove_site_cert(files: &SiteCertFiles) -> Result<()> {
    for f in [&files.cert, &files.key] {
        fsutil::remove_all(f).or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(Error::new(format!("Could not delete {}: {e}", f.display())))
            }
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Reading certificates wsv made (just the fields it checks)

struct CertInfo<'a> {
    /// The issuer and subject names, as encoded (DER).
    issuer: &'a [u8],
    subject: &'a [u8],
    not_after: SystemTime,
}

/// One DER element: (tag, the whole element, its contents, what follows).
type Element<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

fn der_next(input: &[u8]) -> Option<Element<'_>> {
    let (&tag, rest) = input.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (len, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let n = usize::from(first & 0x7f);
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        let len = rest[..n]
            .iter()
            .fold(0usize, |acc, &b| acc << 8 | usize::from(b));
        (len, &rest[n..])
    };
    if rest.len() < len {
        return None;
    }
    let header = input.len() - rest.len();
    Some((tag, &input[..header + len], &rest[..len], &rest[len..]))
}

const SEQUENCE: u8 = 0x30;
const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;
/// `[0]`: the version field of a v3 certificate.
const VERSION_TAG: u8 = 0xa0;

fn cert_info(der: &[u8]) -> Option<CertInfo<'_>> {
    let (SEQUENCE, _, cert, _) = der_next(der)? else {
        return None;
    };
    let (SEQUENCE, _, tbs, _) = der_next(cert)? else {
        return None;
    };
    let (tag, _, _, after_version) = der_next(tbs)?;
    let rest = if tag == VERSION_TAG {
        after_version
    } else {
        tbs
    };
    let (_, _, _, rest) = der_next(rest)?; // serial number
    let (_, _, _, rest) = der_next(rest)?; // signature algorithm
    let (SEQUENCE, issuer, _, rest) = der_next(rest)? else {
        return None;
    };
    let (SEQUENCE, _, validity, rest) = der_next(rest)? else {
        return None;
    };
    let (SEQUENCE, subject, _, _) = der_next(rest)? else {
        return None;
    };
    let (_, _, _, validity) = der_next(validity)?; // not before
    let (tag, _, not_after, _) = der_next(validity)?;
    Some(CertInfo {
        issuer,
        subject,
        not_after: parse_time(tag, not_after)?,
    })
}

/// UTCTime `YYMMDDHHMMSSZ` or GeneralizedTime `YYYYMMDDHHMMSSZ`.
fn parse_time(tag: u8, bytes: &[u8]) -> Option<SystemTime> {
    let s = std::str::from_utf8(bytes).ok()?.strip_suffix('Z')?;
    let full = match tag {
        UTC_TIME if s.len() == 12 => {
            let yy: u32 = s[..2].parse().ok()?;
            format!("{}{s}", if yy < 50 { "20" } else { "19" })
        }
        GENERALIZED_TIME if s.len() == 14 => s.to_owned(),
        _ => return None,
    };
    if !full.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    fsutil::parse_utc(&format!(
        "{}-{}-{}T{}:{}:{}Z",
        &full[0..4],
        &full[4..6],
        &full[6..8],
        &full[8..10],
        &full[10..12],
        &full[12..14]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::client::WebPkiServerVerifier;
    use rustls::client::danger::ServerCertVerifier;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
    use std::sync::Arc;

    fn cfg(data: &Path) -> Config {
        let data = data.to_string_lossy().into_owned();
        Config::from_lookup(std::collections::HashMap::new(), move |k| {
            (k == "WSV_DATA_DIR").then(|| data.clone())
        })
    }

    fn der_of(file: &Path) -> Vec<u8> {
        pem::parse(std::fs::read_to_string(file).unwrap())
            .unwrap()
            .contents()
            .to_vec()
    }

    #[test]
    fn makes_a_ca_and_site_certificates_that_verify() {
        let base = std::env::temp_dir().join(format!("wsv-certs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cfg = cfg(&base);
        assert!(load_ca(&cfg).unwrap().is_none());
        let (ca, created) = ensure_ca(&cfg).unwrap();
        assert!(created);
        assert!(ca.name().starts_with("wsv local CA "));
        // Loaded again: the same CA.
        let (again, created) = ensure_ca(&cfg).unwrap();
        assert!(!created);
        assert_eq!(again.cert_der(), ca.cert_der());
        let status = ca_status(&cfg).unwrap();
        assert!(status.exists);
        assert_eq!(status.sha256.as_deref().map(str::len), Some(95));
        let ca_info = cert_info(ca.cert_der()).unwrap();
        let years = ca_info
            .not_after
            .duration_since(SystemTime::now())
            .unwrap()
            .as_secs()
            / DAY;
        assert!((CA_DAYS - 2..=CA_DAYS).contains(&years), "{years}");
        assert_eq!(ca_info.issuer, ca_info.subject);

        let files = SiteCertFiles {
            cert: base.join("sites").join("blog").join("blog.crt"),
            key: base.join("sites").join("blog").join("blog.key"),
        };
        assert!(!site_cert_current(&ca, "blog.local", &files));
        assert!(ensure_site_cert(&ca, "blog.local", &files).unwrap());
        assert!(site_cert_current(&ca, "blog.local", &files));
        assert!(!ensure_site_cert(&ca, "blog.local", &files).unwrap());
        assert!(!site_cert_current(&ca, "shop.local", &files));

        let leaf = der_of(&files.cert);
        let info = cert_info(&leaf).unwrap();
        assert_eq!(info.issuer, ca_info.subject);
        let days = info
            .not_after
            .duration_since(SystemTime::now())
            .unwrap()
            .as_secs()
            / DAY;
        assert!(
            (SITE_CERT_DAYS - 3..SITE_CERT_DAYS).contains(&days),
            "{days}"
        );

        // A TLS client trusting the CA accepts it for its domain only.
        let provider = Arc::new(rustls_graviola::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(CertificateDer::from(ca.cert_der().to_vec()))
            .unwrap();
        let verifier =
            WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()
                .unwrap();
        let now = UnixTime::now();
        let leaf = CertificateDer::from(leaf);
        let name = ServerName::try_from("blog.local").unwrap();
        verifier
            .verify_server_cert(&leaf, &[], &name, &[], now)
            .unwrap();
        let other = ServerName::try_from("shop.local").unwrap();
        assert!(
            verifier
                .verify_server_cert(&leaf, &[], &other, &[], now)
                .is_err()
        );
        // Nginx's key file loads (PKCS#8).
        let key = PrivateKeyDer::try_from(der_of(&files.key)).unwrap();
        provider.key_provider.load_private_key(key).unwrap();

        // A new CA: the old certificate is no longer current.
        std::fs::remove_dir_all(base.join(CA_FOLDER)).unwrap();
        let (new_ca, created) = ensure_ca(&cfg).unwrap();
        assert!(created && new_ca.name() != ca.name());
        assert!(!site_cert_current(&new_ca, "blog.local", &files));

        // Files that don't belong together are refused.
        let other_dir = base.join("other");
        let other_cfg = super::tests::cfg(&other_dir);
        ensure_ca(&other_cfg).unwrap();
        std::fs::copy(ca_files(&cfg).cert, ca_files(&other_cfg).cert).unwrap();
        assert!(load_ca(&other_cfg).is_err());

        remove_site_cert(&files).unwrap();
        remove_site_cert(&files).unwrap();
        assert!(!files.cert.exists() && !files.key.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn reads_certificate_times() {
        let t = |tag, s: &str| parse_time(tag, s.as_bytes()).map(crate::service::watchdog::iso8601);
        assert_eq!(
            t(UTC_TIME, "261123101500Z").as_deref(),
            Some("2026-11-23T10:15:00.000Z")
        );
        assert_eq!(
            t(UTC_TIME, "991231235959Z").as_deref(),
            Some("1999-12-31T23:59:59.000Z")
        );
        assert_eq!(
            t(GENERALIZED_TIME, "20541123101500Z").as_deref(),
            Some("2054-11-23T10:15:00.000Z")
        );
        assert!(t(UTC_TIME, "2611231015Z").is_none());
        assert!(t(GENERALIZED_TIME, "2054112310150aZ").is_none());
        assert!(t(0x04, "261123101500Z").is_none());
        assert!(cert_info(b"\x30\x05\x30").is_none());
        assert!(cert_info(&[]).is_none());
    }
}
