//! The document root: the folder new sites go in. Its other folders
//! are the user's own, not sites. Changing it writes `DOCUMENT_ROOT` to wsv's `.env` file;
//! sites already made keep their folders (each record holds its full path).

use super::place::{BAD_PATH_CHARS, protected};
use super::record;
use crate::config::{self, Config, DOCUMENT_ROOT_VAR, Origin};
use crate::error::{Context, Error, Result};
use crate::fsutil::{self, same_or_inside};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// The document root now, and where it comes from.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RootInfo {
    pub path: PathBuf,
    pub origin: Origin,
    /// The platform's default (used when nothing sets it).
    pub default: PathBuf,
    /// The `.env` file a change is written to.
    pub env_file: PathBuf,
    pub exists: bool,
}

pub fn info(cfg: &Config) -> RootInfo {
    RootInfo {
        path: cfg.document_root.clone(),
        origin: cfg.document_root_origin,
        default: Config::default_document_root(),
        env_file: cfg.env_path.clone(),
        exists: cfg.document_root.is_dir(),
    }
}

/// What [`set`] did.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RootChange {
    pub path: PathBuf,
    pub previous: PathBuf,
    /// It already was this, from the same place: nothing was written.
    pub unchanged: bool,
    /// The folder didn't exist and was made.
    pub created: bool,
    pub env_file: PathBuf,
    /// Sites in the old document root: they stay there and keep working.
    pub kept: Vec<String>,
    /// Sites from before the records in the old document root: no longer
    /// listed (their folder is known only from the document root).
    pub unlisted: Vec<String>,
    pub message: String,
}

/// Whether wsv may change the document root (the environment wins over
/// its `.env` file).
pub fn check_changeable(cfg: &Config) -> Result<()> {
    if cfg.document_root_origin == Origin::Environment {
        return Err(Error::new(format!(
            "{DOCUMENT_ROOT_VAR} is set in the environment ({}), which wins over wsv's .env file.",
            fsutil::posix(&cfg.document_root)
        ))
        .hint(format!(
            "Remove the {DOCUMENT_ROOT_VAR} environment variable, then change it again"
        )));
    }
    Ok(())
}

/// A folder the document root may be: absolute, no `..`, not a drive root,
/// not a file, no characters Nginx's config can't take, not in or around a
/// wsv folder, not in a site's folder. Returned with forward slashes.
pub fn check(cfg: &Config, path: &Path) -> Result<PathBuf> {
    let shown = fsutil::posix(path).trim().to_owned();
    if shown.is_empty() {
        return Err(Error::new("The document root is required."));
    }
    let trimmed = shown.trim_end_matches('/');
    let shown = if trimmed.is_empty() || trimmed.ends_with(':') {
        shown.clone()
    } else {
        trimmed.to_owned()
    };
    let path = PathBuf::from(&shown);
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(Error::new(format!(
            "The document root must be an absolute path without \"..\": {shown}"
        ))
        .hint("Give the full path, e.g. D:/sites"));
    }
    if path.parent().is_none() {
        return Err(Error::new(format!(
            "A drive or filesystem root can't be the document root: {shown}"
        ))
        .hint("Use a folder in it, e.g. D:/sites"));
    }
    if let Some(c) = shown.chars().find(|c| BAD_PATH_CHARS.contains(c)) {
        return Err(Error::new(format!(
            "The document root can't contain {:?}: {shown}",
            c.to_string()
        )));
    }
    if path.exists() && !path.is_dir() {
        return Err(Error::new(format!("{shown} is a file, not a folder.")));
    }
    for (dir, what) in protected(cfg) {
        if same_or_inside(&path, &dir) || same_or_inside(&dir, &path) {
            return Err(Error::new(format!(
                "{shown} is in or around {what} ({}).",
                fsutil::posix(&dir)
            ))
            .hint("Pick another folder for the sites"));
        }
    }
    for r in record::all(cfg).0 {
        if same_or_inside(&path, &r.path) {
            return Err(Error::new(format!(
                "{shown} is inside the folder of site {} ({}).",
                r.name,
                fsutil::posix(&r.path)
            ))
            .hint("Pick a folder outside every site's"));
        }
    }
    Ok(path)
}

/// Make `path` the document root (`None`: back to the default), creating
/// the folder if it is missing. Sites already made stay where they are.
pub fn set(cfg: &Config, path: Option<&Path>) -> Result<RootChange> {
    check_changeable(cfg)?;
    let target = match path {
        Some(p) => check(cfg, p)?,
        None => Config::default_document_root(),
    };
    let previous = cfg.document_root.clone();
    let same_path = same_or_inside(&target, &previous) && same_or_inside(&previous, &target);
    let wanted_origin = if path.is_some() {
        Origin::EnvFile
    } else {
        Origin::Default
    };
    let shown = fsutil::posix(&target);
    let mut change = RootChange {
        path: target.clone(),
        previous: previous.clone(),
        unchanged: false,
        created: false,
        env_file: cfg.env_path.clone(),
        kept: Vec::new(),
        unlisted: Vec::new(),
        message: String::new(),
    };
    // A chosen folder is made if missing; the default one only with the
    // first site (as before anything was changed).
    let create = path.is_some() && !target.is_dir();
    if same_path && cfg.document_root_origin == wanted_origin && !create {
        change.unchanged = true;
        change.message = format!("The document root already is {shown}.");
        return Ok(change);
    }

    // What the old document root held, before anything changes.
    if !same_path && let Ok(list) = super::list(cfg) {
        for s in list.sites {
            if !same_or_inside(&s.path, &previous) || same_or_inside(&s.path, &target) {
                continue;
            }
            if s.folder.is_some() {
                change.kept.push(s.name);
            } else {
                change.unlisted.push(s.name);
            }
        }
    }

    if create {
        std::fs::create_dir_all(&target).context(|| format!("Could not create {shown}"))?;
        change.created = true;
    }
    let value = path.map(|_| shown.clone());
    config::write_env_var(&cfg.env_path, DOCUMENT_ROOT_VAR, value.as_deref())
        .context(|| format!("Could not save {}", fsutil::posix(&cfg.env_path)))?;
    change.message = if same_path {
        format!("The document root is {shown}.")
    } else {
        format!(
            "The document root is now {shown} (was {}).",
            fsutil::posix(&previous)
        )
    };
    Ok(change)
}

/// Lines that explain a change: what was made, what stays where.
pub fn notes(change: &RootChange) -> Vec<String> {
    let mut notes = Vec::new();
    if change.unchanged {
        return notes;
    }
    if change.created {
        notes.push(format!("Created {}.", fsutil::posix(&change.path)));
    }
    if !change.kept.is_empty() {
        notes.push(format!(
            "Sites already made stay in {} and keep working: {}.",
            fsutil::posix(&change.previous),
            change.kept.join(", ")
        ));
    }
    if !change.unlisted.is_empty() {
        notes.push(format!(
            "Older sites in {} without a site record are no longer listed: {}.",
            fsutil::posix(&change.previous),
            change.unlisted.join(", ")
        ));
    }
    notes.push("New sites go in the new folder.".to_owned());
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sandbox {
        dir: PathBuf,
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A configuration with every path in a temporary folder.
    fn sandbox(tag: &str, env_root: Option<&str>) -> (Sandbox, Config) {
        let dir = std::env::temp_dir().join(format!("wsv-root-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sb = Sandbox { dir };
        let cfg = load(&sb, env_root);
        (sb, cfg)
    }

    /// As `Config::load`: the `.env` file in the data folder, read again.
    fn load(sb: &Sandbox, env_root: Option<&str>) -> Config {
        let base = fsutil::posix(&sb.dir);
        let env_file = std::fs::read_to_string(sb.dir.join("data/.env"))
            .map(|s| config::parse_env_file(&s))
            .unwrap_or_default();
        let env_root = env_root.map(str::to_owned);
        Config::from_lookup(env_file, move |k| match k {
            "WSV_DATA_DIR" => Some(format!("{base}/data")),
            DOCUMENT_ROOT_VAR => env_root.clone(),
            k if k.ends_with("_PATH") => Some(format!("{base}/tools/{k}")),
            _ => None,
        })
    }

    fn reload(sb: &Sandbox) -> Config {
        load(sb, None)
    }

    #[test]
    fn set_writes_env_and_reset_removes_it() {
        let (sb, cfg) = sandbox("set", None);
        assert_eq!(cfg.document_root_origin, Origin::Default);
        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        std::fs::write(&cfg.env_path, "# mine\nPHP_WORKERS=6\n").unwrap();
        let sites = format!("{}/sites/", fsutil::posix(&sb.dir));
        let change = set(&cfg, Some(Path::new(&sites))).unwrap();
        assert!(change.created && !change.unchanged);
        let want = PathBuf::from(sites.trim_end_matches('/'));
        assert_eq!(change.path, want);
        assert!(want.is_dir());
        let text = std::fs::read_to_string(&cfg.env_path).unwrap();
        assert!(
            text.starts_with("# mine\nPHP_WORKERS=6\nDOCUMENT_ROOT="),
            "{text}"
        );

        let cfg = reload(&sb);
        assert_eq!(cfg.document_root, want);
        assert_eq!(cfg.document_root_origin, Origin::EnvFile);
        assert!(set(&cfg, Some(&want)).unwrap().unchanged);

        set(&cfg, None).unwrap();
        let text = std::fs::read_to_string(&cfg.env_path).unwrap();
        assert_eq!(text, "# mine\nPHP_WORKERS=6\n");
        assert_eq!(reload(&sb).document_root_origin, Origin::Default);
    }

    #[test]
    fn environment_wins() {
        let (sb, cfg) = sandbox("env", Some("Q:/from-env"));
        let err = set(&cfg, Some(&sb.dir.join("x"))).unwrap_err();
        assert!(err.message.contains("environment"), "{}", err.message);
        assert!(err.hint.is_some());
    }

    #[test]
    fn rejects_bad_folders() {
        let (sb, cfg) = sandbox("bad", None);
        let bad = |p: &Path| check(&cfg, p).unwrap_err().message;
        assert!(bad(Path::new("relative/sites")).contains("absolute"));
        assert!(bad(&sb.dir.join("a").join("..").join("b")).contains("absolute"));
        assert!(bad(&sb.dir.join("we$ird")).contains("can't contain"));
        // The data folder, a stack folder, or around them.
        assert!(bad(&cfg.data_dir).contains("data folder"));
        assert!(bad(&cfg.data_dir.join("www")).contains("data folder"));
        assert!(bad(&sb.dir).contains("in or around"));
        let file = sb.dir.join("file.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(bad(&file).contains("is a file"));
        #[cfg(windows)]
        assert!(bad(Path::new("D:/")).contains("drive or filesystem root"));
        #[cfg(unix)]
        assert!(bad(Path::new("/")).contains("drive or filesystem root"));
        assert!(check(&cfg, &sb.dir.join("ok sites")).is_ok());
    }
}
