//! Where a new site goes: its folder (`--path`) and domain (`--domain`),
//! checked before anything is created.

use super::record::{self, FolderOrigin};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::fsutil::{self, same_or_inside};
use crate::service::ServiceKind;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// The domain a site gets unless another is chosen, e.g. "blog.local".
/// Kept as it always was (case and underscores too), so older sites keep
/// theirs.
pub fn default_domain(name: &str) -> String {
    format!("{name}.local")
}

/// The site's address.
pub fn site_url(domain: &str, https: bool) -> String {
    let scheme = if https { "https" } else { "http" };
    format!("{scheme}://{domain}")
}

/// What any stored domain must be: dot-separated labels of letters, digits,
/// `-` and `_` (the default domain of a name like `my_site`), so it is safe
/// in the Nginx config and the hosts file.
pub(crate) fn check_domain_syntax(domain: &str) -> Result<()> {
    let ok = !domain.is_empty()
        && domain.len() <= 253
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    if ok {
        Ok(())
    } else {
        Err(Error::new(format!("Invalid domain: {domain}")))
    }
}

/// A domain typed by the user, as it will be used: trimmed, lower case, no
/// trailing dot. It must be a host name (letters, digits, hyphens; at least
/// one dot), not an IP address or `localhost`.
pub fn validate_domain(input: &str) -> Result<String> {
    let d = input.trim().trim_end_matches('.').to_ascii_lowercase();
    let invalid = |why: &str| {
        Err(Error::new(format!(
            "Invalid domain \"{}\": {why}",
            input.trim()
        )))
    };
    if d.is_empty() {
        return Err(Error::new("Domain is required."));
    }
    if d.len() > 253 {
        return invalid("at most 253 characters");
    }
    if !d.contains('.') {
        return invalid("it needs a dot, e.g. my-site.local or my-site.test");
    }
    for label in d.split('.') {
        if label.is_empty() {
            return invalid("empty part between dots");
        }
        if label.len() > 63 {
            return invalid("each part may have at most 63 characters");
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return invalid("use letters, numbers, hyphens and dots");
        }
        if label.starts_with('-') || label.ends_with('-') {
            return invalid("a part can't start or end with a hyphen");
        }
    }
    if d.rsplit('.')
        .next()
        .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()))
    {
        return invalid("an IP address is not a domain");
    }
    if d == "localhost" {
        return invalid("localhost is taken");
    }
    Ok(d)
}

/// Characters a site folder can't have: Nginx's config syntax (`"`, `;`,
/// braces), its variables (`$`) and line breaks.
pub(crate) const BAD_PATH_CHARS: [char; 7] = ['"', '$', ';', '{', '}', '\n', '\r'];

/// An existing site, as far as placing a new one is concerned.
pub(crate) struct Taken {
    pub name: String,
    pub path: PathBuf,
    pub domain: String,
}

/// Every site: records, plus the ones from before the records. The user's
/// own folders in the document root take no name or domain.
pub(crate) fn taken(cfg: &Config) -> Vec<Taken> {
    let (records, _) = record::all(cfg);
    let mut sites: Vec<Taken> = records
        .into_iter()
        .map(|r| Taken {
            name: r.name,
            path: r.path,
            domain: r.domain,
        })
        .collect();
    if let Ok(entries) = std::fs::read_dir(&cfg.document_root) {
        for e in entries.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(path) = super::older_site(cfg, &name) else {
                continue;
            };
            if sites
                .iter()
                .any(|s| same_or_inside(&s.path, &path) && same_or_inside(&path, &s.path))
            {
                continue;
            }
            sites.push(Taken {
                domain: default_domain(&name),
                name,
                path,
            });
        }
    }
    sites
}

/// Folders a site may not be in, or hold: wsv's stacks, their configs and
/// its own data.
pub(crate) fn protected(cfg: &Config) -> Vec<(PathBuf, &'static str)> {
    let mut list = Vec::new();
    for kind in ServiceKind::ALL {
        let s = cfg.stack(kind);
        list.push((s.base.clone(), "a stack folder"));
        list.push((s.config_dir.clone(), "a stack's config folder"));
    }
    list.push((cfg.data_dir.clone(), "wsv's data folder"));
    list
}

/// Checks any site folder must pass, new or (before deleting it) recorded:
/// absolute, no `..`, not a drive or filesystem root, not the document root
/// or around it, not in or around a wsv folder.
pub(crate) fn check_folder_location(cfg: &Config, path: &Path) -> Result<()> {
    let shown = fsutil::posix(path);
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(Error::new(format!(
            "Site folder must be an absolute path without \"..\": {shown}"
        )));
    }
    if path.parent().is_none() {
        return Err(Error::new(format!(
            "A drive or filesystem root can't be a site folder: {shown}"
        )));
    }
    if same_or_inside(&cfg.document_root, path) {
        return Err(Error::new(format!(
            "The document root ({}) can't be inside a site folder: {shown}",
            fsutil::posix(&cfg.document_root)
        ))
        .hint("Pick a folder inside the document root, or somewhere else"));
    }
    for (dir, what) in protected(cfg) {
        if same_or_inside(path, &dir) || same_or_inside(&dir, path) {
            return Err(Error::new(format!(
                "{shown} is in or around {what} ({}).",
                fsutil::posix(&dir)
            ))
            .hint("Pick another folder for the site"));
        }
    }
    Ok(())
}

/// The folder a new site may use: `given` (made absolute against the
/// current folder) or `<document root>/<name>`. It must be missing or an
/// empty folder, outside every other site's.
pub fn check_path(
    cfg: &Config,
    name: &str,
    given: Option<&Path>,
) -> Result<(PathBuf, FolderOrigin)> {
    let path = match given {
        Some(p) if p.as_os_str().is_empty() => return Err(Error::new("Site folder is required.")),
        Some(p) => std::path::absolute(p)
            .map_err(|e| Error::new(format!("Invalid site folder {}: {e}", p.display())))?,
        None => cfg.site_dir(name),
    };
    let shown = fsutil::posix(&path);
    if let Some(c) = shown.chars().find(|c| BAD_PATH_CHARS.contains(c)) {
        return Err(Error::new(format!(
            "Site folder can't contain {:?}: {shown}",
            c.to_string()
        )));
    }
    check_folder_location(cfg, &path)?;
    for s in taken(cfg) {
        let inside = same_or_inside(&path, &s.path);
        let around = same_or_inside(&s.path, &path);
        let message = match (inside, around) {
            (true, true) => format!("{shown} is the folder of site {}.", s.name),
            (true, false) => format!(
                "{shown} is inside the folder of site {} ({}).",
                s.name,
                fsutil::posix(&s.path)
            ),
            (false, true) => format!(
                "{shown} holds the folder of site {} ({}).",
                s.name,
                fsutil::posix(&s.path)
            ),
            (false, false) => continue,
        };
        return Err(Error::new(message).hint("Pick a folder of its own"));
    }
    match std::fs::metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((path, FolderOrigin::Created)),
        Err(e) => Err(Error::new(format!("Could not check {shown}: {e}"))),
        Ok(m) if !m.is_dir() => Err(Error::new(format!("{shown} is a file, not a folder."))),
        Ok(_) => match fsutil::is_empty_dir(&path) {
            Ok(true) => Ok((path, FolderOrigin::Existing)),
            Ok(false) => Err(Error::new(format!("Folder is not empty: {shown}"))
                .hint("Pick an empty folder, or a new one (it is created)")),
            Err(e) => Err(Error::new(format!("Could not read {shown}: {e}"))),
        },
    }
}

/// The domain a new site may use: `given` (see [`validate_domain`]) or
/// `<name>.local`, unused by any other site.
pub fn check_domain(cfg: &Config, name: &str, given: Option<&str>) -> Result<String> {
    let domain = match given {
        Some(d) => validate_domain(d)?,
        None => default_domain(name),
    };
    if let Some(s) = taken(cfg)
        .into_iter()
        .find(|s| s.domain.eq_ignore_ascii_case(&domain))
    {
        return Err(
            Error::new(format!("Site {} already uses the domain {domain}.", s.name))
                .hint("Choose another domain"),
        );
    }
    Ok(domain)
}

/// The name must be free: no site has it. (Its folder is [`check_path`]'s.)
pub fn check_name(cfg: &Config, name: &str) -> Result<()> {
    super::validate_name(name, true)?;
    if record::load(cfg, name)?.is_some() {
        return Err(
            Error::new(format!("Site {name} already exists.")).hint(format!(
                "Choose another name, or see it with: wsv site info {name}"
            )),
        );
    }
    if let Some(dir) = super::older_site(cfg, name) {
        return Err(Error::new(format!(
            "Site {name} already exists: {}",
            fsutil::posix(&dir)
        ))
        .hint(format!(
            "Choose another name, or remove it first: wsv site delete {name}"
        )));
    }
    Ok(())
}

/// Where a new site goes, once every check passed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Placement {
    pub path: PathBuf,
    pub domain: String,
    pub folder: FolderOrigin,
}

/// Each check on its own (for a form that shows each under its field).
#[derive(Debug, Clone)]
pub struct PlacementCheck {
    pub name: Result<()>,
    pub path: Result<(PathBuf, FolderOrigin)>,
    pub domain: Result<String>,
}

impl PlacementCheck {
    /// The placement, or the first problem.
    pub fn into_result(self) -> Result<Placement> {
        self.name?;
        let (path, folder) = self.path?;
        Ok(Placement {
            path,
            domain: self.domain?,
            folder,
        })
    }
}

pub fn check_placement(
    cfg: &Config,
    name: &str,
    path: Option<&Path>,
    domain: Option<&str>,
) -> PlacementCheck {
    PlacementCheck {
        name: check_name(cfg, name),
        path: check_path(cfg, name, path),
        domain: check_domain(cfg, name, domain),
    }
}

/// Where a new site goes: its name, folder and domain all checked.
pub fn placement(
    cfg: &Config,
    name: &str,
    path: Option<&Path>,
    domain: Option<&str>,
) -> Result<Placement> {
    check_placement(cfg, name, path, domain).into_result()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn domains() {
        let v = |d: &str| validate_domain(d).map_err(|e| e.message);
        assert_eq!(v("shop.test").unwrap(), "shop.test");
        assert_eq!(
            v(" My-Shop.Example.TEST. ").unwrap(),
            "my-shop.example.test"
        );
        assert_eq!(v("a1.b2.local").unwrap(), "a1.b2.local");
        assert!(v("").is_err());
        assert!(v("shop").unwrap_err().contains("needs a dot"));
        assert!(v("shop..test").is_err());
        assert!(v("-shop.test").is_err());
        assert!(v("shop-.test").is_err());
        assert!(v("sh_op.test").is_err());
        assert!(v("shop test.local").is_err());
        assert!(v("shop.test;").is_err());
        assert!(v("127.0.0.1").unwrap_err().contains("IP address"));
        assert!(v(&format!("{}.test", "a".repeat(64))).is_err());
        assert!(v(&format!("{}.test", "a".repeat(63))).is_ok());
        assert!(v(&format!("{}a.test", "a.".repeat(125))).is_err());
        // Stored domains: the defaults of older names pass too.
        assert!(check_domain_syntax("My_Site.local").is_ok());
        assert!(check_domain_syntax("a b.local").is_err());
        assert!(check_domain_syntax("a.local\"").is_err());
        assert_eq!(default_domain("blog"), "blog.local");
        assert_eq!(site_url("shop.test", false), "http://shop.test");
        assert_eq!(site_url("shop.test", true), "https://shop.test");
    }

    #[test]
    fn folders_and_domains_of_new_sites() {
        let base = std::env::temp_dir().join(format!("wsv-place-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("www");
        let data = base.join("data");
        let tools = base.join("tools");
        std::fs::create_dir_all(root.join("blog")).unwrap();
        let vars: HashMap<&str, PathBuf> = HashMap::from([
            ("DOCUMENT_ROOT", root.clone()),
            ("WSV_DATA_DIR", data.clone()),
            ("NGINX_PATH", tools.join("nginx")),
            ("NGINX_CONFIG_PATH", tools.join("nginx-config")),
        ]);
        let cfg = Config::from_lookup(HashMap::new(), |k| {
            vars.get(k).map(|p| p.to_string_lossy().into_owned())
        });

        // "blog" is a site from before the records: its Nginx config says so.
        let conf = tools.join("nginx-config").join("sites").join("blog");
        std::fs::create_dir_all(&conf).unwrap();
        let served = fsutil::posix(&root.join("blog"));
        std::fs::write(conf.join("blog.conf"), format!("root \"{served}\";\n")).unwrap();
        // "own" is a folder of the user's: its name and domain are free, the
        // folder isn't once something is in it.
        let own = root.join("own");
        std::fs::create_dir_all(&own).unwrap();
        assert_eq!(
            placement(&cfg, "own", None, None).unwrap().folder,
            FolderOrigin::Existing
        );
        std::fs::write(own.join("notes.txt"), "").unwrap();
        assert!(check_name(&cfg, "own").is_ok());
        assert!(check_domain(&cfg, "own", None).is_ok());
        let err = check_path(&cfg, "own", None).unwrap_err();
        assert!(err.message.contains("not empty"), "{}", err.message);

        // Defaults
        let p = placement(&cfg, "shop", None, None).unwrap();
        assert_eq!(p.path, cfg.site_dir("shop"));
        assert_eq!(p.domain, "shop.local");
        assert_eq!(p.folder, FolderOrigin::Created);

        // The name, its folder or its domain already taken by "blog"
        assert!(check_name(&cfg, "blog").is_err());
        assert!(check_domain(&cfg, "x", Some("BLOG.local")).is_err());
        assert!(check_path(&cfg, "x", Some(&root.join("blog").join("sub"))).is_err());

        // Elsewhere: missing, empty, not empty, a file
        let away = base.join("away");
        let p = placement(&cfg, "shop", Some(&away), Some("Shop.Test")).unwrap();
        assert_eq!(
            (p.folder, p.domain.as_str()),
            (FolderOrigin::Created, "shop.test")
        );
        std::fs::create_dir_all(&away).unwrap();
        assert_eq!(
            check_path(&cfg, "shop", Some(&away)).unwrap().1,
            FolderOrigin::Existing
        );
        std::fs::write(away.join("index.html"), "").unwrap();
        assert!(
            check_path(&cfg, "shop", Some(&away))
                .unwrap_err()
                .message
                .contains("not empty")
        );
        assert!(check_path(&cfg, "shop", Some(&away.join("index.html"))).is_err());

        // Protected places and odd characters
        assert!(check_path(&cfg, "shop", Some(&root)).is_err());
        assert!(check_path(&cfg, "shop", Some(&base)).is_err());
        assert!(check_path(&cfg, "shop", Some(&data.join("x"))).is_err());
        assert!(check_path(&cfg, "shop", Some(&tools.join("nginx").join("x"))).is_err());
        assert!(check_path(&cfg, "shop", Some(&base.join("a$b"))).is_err());
        assert!(check_path(&cfg, "shop", Some(&base.join("a;b"))).is_err());
        assert!(check_path(&cfg, "shop", Some(Path::new(""))).is_err());
        let fs_root: PathBuf = base.ancestors().last().unwrap().into();
        assert!(check_path(&cfg, "shop", Some(&fs_root)).is_err());

        // A recorded site elsewhere takes its folder and domain.
        record::save(
            &cfg,
            &record::SiteRecord {
                schema: record::SCHEMA,
                name: "far".into(),
                title: None,
                path: base.join("far"),
                domain: "far.test".into(),
                created: String::new(),
                folder: FolderOrigin::Created,
                https: false,
                source: None,
                php: None,
            },
        )
        .unwrap();
        assert!(check_name(&cfg, "far").is_err());
        assert!(check_domain(&cfg, "x", Some("far.test")).is_err());
        assert!(check_path(&cfg, "x", Some(&base.join("far").join("in"))).is_err());
        let check = check_placement(&cfg, "far", Some(&base.join("far")), Some("ok.test"));
        assert!(check.name.is_err() && check.path.is_err() && check.domain.is_ok());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
