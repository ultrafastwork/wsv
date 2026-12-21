//! Are the stacks on their newest releases? `wsv stack outdated` and the
//! GUI's service pages compare three things per stack:
//!
//! - the active install's version,
//! - the newest release in this wsv's catalog (installable now, checksum
//!   verified), and
//! - the newest releases its upstream announces (each stack's `upstream`
//!   source in `catalog/stacks.json`).
//!
//! A newer catalog release is one `wsv stack install` away. A newer
//! upstream release is not installable until the catalog lists it with its
//! SHA-256 (`scripts/update-catalog.ps1`), which then ships in a wsv update:
//! the catalog stays the trust anchor, and nothing is installed by itself.

use crate::catalog::{Catalog, Upstream};
use crate::config::Config;
use crate::error::Error;
use crate::install::download::fetch_page;
use crate::service::ServiceKind;
use crate::version;
use crate::versions;
use serde::Serialize;
use std::cmp::Ordering;

/// The most of a release page read (Valkey's feed is ~250 KB).
const PAGE_LIMIT: u64 = 2 * 1024 * 1024;

/// One stack's versions: active, in the catalog, and upstream.
#[derive(Debug, Clone, Serialize)]
pub struct Freshness {
    pub stack: ServiceKind,
    pub name: &'static str,
    /// The active install's version (`None`: not installed, or unknown).
    pub active: Option<String>,
    /// The newest catalog release for this platform.
    pub catalog: Option<String>,
    /// A catalog release newer than the active one: the newest of the
    /// active one's branch, else the catalog's default
    /// (`wsv stack install <stack> --version <it>`).
    pub install: Option<String>,
    /// Upstream releases newer than the catalog's: per branch the catalog
    /// lists, and a newer branch (newest first).
    pub upstream: Vec<String>,
    /// Where they were read (`None`: the catalog names no source here).
    pub source: Option<String>,
    /// Why upstream could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
}

impl Freshness {
    /// Nothing newer to install, in the catalog or upstream (as far as known).
    pub fn up_to_date(&self) -> bool {
        self.install.is_none() && self.upstream.is_empty()
    }
}

/// Checks `kinds` (their upstream pages in parallel).
pub fn check(cfg: &Config, catalog: &Catalog, kinds: &[ServiceKind]) -> Vec<Freshness> {
    std::thread::scope(|s| {
        let handles: Vec<_> = kinds
            .iter()
            .map(|&kind| s.spawn(move || check_one(cfg, catalog, kind)))
            .collect();
        handles
            .into_iter()
            .zip(kinds)
            .map(|(h, &kind)| {
                h.join().unwrap_or_else(|_| Freshness {
                    stack: kind,
                    name: kind.display_name(),
                    active: None,
                    catalog: None,
                    install: None,
                    upstream: Vec::new(),
                    source: None,
                    error: Some(Error::new("The check stopped unexpectedly.")),
                })
            })
            .collect()
    })
}

fn check_one(cfg: &Config, catalog: &Catalog, kind: ServiceKind) -> Freshness {
    let stack = catalog.stack(kind);
    let listed: Vec<&str> = stack.releases.iter().map(|r| r.version.as_str()).collect();
    let active = versions::list(cfg, catalog, kind).active;
    let parts = stack.upstream.as_ref().map_or(2, |u| u.branch_parts);
    let install = active.as_deref().and_then(|a| {
        installable(
            a,
            &listed,
            stack.default.as_ref().map(|d| d.version.as_str()),
            parts,
        )
    });
    let (upstream, error) = match &stack.upstream {
        Some(source) => match read(source) {
            Ok(found) => (newer(&listed, &found, source.branches, parts), None),
            Err(e) => (Vec::new(), Some(e)),
        },
        None => (Vec::new(), None),
    };
    Freshness {
        stack: kind,
        name: kind.display_name(),
        active,
        catalog: listed.first().map(|v| (*v).to_owned()),
        install,
        upstream,
        source: stack.upstream.as_ref().map(|u| u.url.clone()),
        error,
    }
}

/// The versions `source` announces, newest first.
pub fn read(source: &Upstream) -> crate::Result<Vec<String>> {
    let page = fetch_page(&source.url, PAGE_LIMIT)?;
    let found = scan(&page, &source.pattern);
    if found.is_empty() {
        return Err(Error::new(format!(
            "No release found at {} (pattern \"{}\").",
            source.url, source.pattern
        ))
        .hint("The page may have changed: update the stack's upstream in catalog/stacks.json."));
    }
    Ok(found)
}

/// Every version in `text` written as `pattern` (`nginx-{version}.zip`),
/// newest first, without duplicates.
pub fn scan(text: &str, pattern: &str) -> Vec<String> {
    let Some((prefix, suffix)) = pattern.split_once("{version}") else {
        return Vec::new();
    };
    if prefix.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(prefix) {
        rest = &rest[at + prefix.len()..];
        let run = rest
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        // A sentence's full stop is not part of the version.
        let candidate = rest[..run].trim_end_matches('.');
        if version::is_valid(candidate) && rest[candidate.len()..].starts_with(suffix) {
            found.push(candidate.to_owned());
        }
    }
    found.sort_by(|a, b| version::compare(b, a));
    found.dedup_by(|a, b| version::compare(a, b) == Ordering::Equal);
    found
}

/// A version's branch: its first `parts` parts ("8.4.13.1" → "8.4" for 2).
fn branch(v: &str, parts: usize) -> String {
    v.split('.').take(parts).collect::<Vec<_>>().join(".")
}

/// The upstream versions newer than the catalog's: the newest of each
/// branch the catalog lists, when newer than the catalog's newest there,
/// and (with `branches`) the newest overall when its branch is newer than
/// every branch listed. Newest first.
pub fn newer(listed: &[&str], upstream: &[String], branches: bool, parts: usize) -> Vec<String> {
    let branch = |v: &str| branch(v, parts);
    let mut tracked: Vec<String> = listed.iter().map(|v| branch(v)).collect();
    tracked.sort_by(|a, b| version::compare(b, a));
    tracked.dedup();
    let newest_in = |items: &mut dyn Iterator<Item = &str>, b: &str| {
        items
            .filter(|v| branch(v) == b)
            .max_by(|x, y| version::compare(x, y))
            .map(str::to_owned)
    };
    let mut out: Vec<String> = tracked
        .iter()
        .filter_map(|b| {
            let up = newest_in(&mut upstream.iter().map(String::as_str), b)?;
            let have = newest_in(&mut listed.iter().copied(), b)?;
            (version::compare(&up, &have) == Ordering::Greater).then_some(up)
        })
        .collect();
    if branches
        && let Some(top) = upstream.iter().max_by(|a, b| version::compare(a, b))
        && tracked
            .iter()
            .all(|b| version::compare(&branch(top), b) == Ordering::Greater)
    {
        out.push(top.clone());
    }
    out.sort_by(|a, b| version::compare(b, a));
    out.dedup();
    out
}

/// A catalog release newer than `active`: the newest of its branch, else
/// the default.
fn installable(
    active: &str,
    listed: &[&str],
    default: Option<&str>,
    parts: usize,
) -> Option<String> {
    let newer_than_active = |v: &str| version::compare(v, active) == Ordering::Greater;
    let b = branch(active, parts);
    listed
        .iter()
        .copied()
        .filter(|v| branch(v, parts) == b && newer_than_active(v))
        .max_by(|x, y| version::compare(x, y))
        .or_else(|| default.filter(|d| newer_than_active(d)))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn scans_versions_around_the_pattern() {
        let page = r#"<a href="/download/nginx-1.31.11.zip">x</a> nginx-1.30.9.zip"
            nginx-1.31.11.zip" nginx-1.31.12.tar.gz" nginx-1.31.10.zip.asc" nginx-.zip""#;
        assert_eq!(
            scan(page, r#"nginx-{version}.zip""#),
            s(&["1.31.11", "1.30.9"])
        );
        // Pre-releases don't match: the suffix must follow the digits.
        let feed =
            r#"tag/mysql-8.4.13.1" tag/mysql-9.7.4" tag/mysql-9.8.0-rc1" tag/mysql-26.10.0""#;
        assert_eq!(
            scan(feed, r#"tag/mysql-{version}""#),
            s(&["26.10.0", "9.7.4", "8.4.13.1"])
        );
        assert!(scan("anything", "{version}.zip").is_empty());
        assert!(scan("anything", "no placeholder").is_empty());
    }

    #[test]
    fn newer_per_branch_and_new_branches() {
        let up = s(&["8.6.1", "8.5.14", "8.4.29", "8.4.28", "8.3.38", "8.1.34"]);
        let listed = ["8.6.0", "8.5.13", "8.4.29", "8.3.37"];
        // 8.4 is current, 8.1 isn't listed (not followed).
        assert_eq!(
            newer(&listed, &up, true, 2),
            s(&["8.6.1", "8.5.14", "8.3.38"])
        );
        // A new branch counts only with `branches`.
        let up = s(&["26.10.0", "9.7.4.1", "8.4.13.1"]);
        assert_eq!(
            newer(&["8.4.13"], &up, true, 2),
            s(&["26.10.0", "8.4.13.1"])
        );
        assert_eq!(newer(&["8.4.13"], &up, false, 2), s(&["8.4.13.1"]));
        // Up to date.
        assert!(newer(&["1.31.11"], &s(&["1.31.11", "1.30.9"]), true, 1).is_empty());
        // One-part branches: a minor release is a plain update.
        let up = s(&["8.12.2", "8.10.3", "9.0.0"]);
        assert_eq!(newer(&["8.10.3"], &up, false, 1), s(&["8.12.2"]));
        assert_eq!(newer(&["8.10.3"], &up, true, 1), s(&["9.0.0", "8.12.2"]));
    }

    #[test]
    fn installable_prefers_the_active_branch() {
        let listed = ["8.6.1", "8.5.14", "8.4.29"];
        assert_eq!(
            installable("8.5.13", &listed, Some("8.6.1"), 2).as_deref(),
            Some("8.5.14")
        );
        assert_eq!(
            installable("8.5.14", &listed, Some("8.6.1"), 2).as_deref(),
            Some("8.6.1")
        );
        assert_eq!(installable("8.6.1", &listed, Some("8.6.1"), 2), None);
        // An active version beyond the catalog's.
        assert_eq!(installable("8.7.0", &listed, Some("8.6.1"), 2), None);
    }
}
