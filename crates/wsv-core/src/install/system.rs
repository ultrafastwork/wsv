//! "Use the system install": take a program the OS package manager
//! installed (e.g. `/usr/sbin/nginx` from apt) and copy it into a versioned
//! folder, so it is activated, switched and rolled back like a download.
//!
//! The copy runs with wsv's own prefix and config, never the distribution's
//! (`/etc/nginx`, its systemd unit). It is a snapshot: after the package
//! manager updates the program, `wsv stack install <stack> --system --force`
//! takes the new one.

use crate::catalog::{SystemFile, SystemSource};
use crate::error::{Context, Error, Result};
use crate::fsutil::{self, posix};
use crate::service::{Reporter, ServiceKind, VERSION_FILE};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Marks a versioned folder copied from the system, with the source path.
pub const SOURCE_FILE: &str = ".wsv-source";

/// A system copy found on this machine.
#[derive(Debug, Clone)]
pub struct Found {
    pub exe: PathBuf,
    pub version: String,
}

/// Package managers, in the order they're suggested, with how to install.
const MANAGERS: [(&str, &str); 6] = [
    ("apt", "sudo apt install"),
    ("dnf", "sudo dnf install"),
    ("pacman", "sudo pacman -S"),
    ("zypper", "sudo zypper install"),
    ("apk", "sudo apk add"),
    ("brew", "brew install"),
];

/// "sudo apt install nginx" for the first package manager on this system
/// the catalog names a package for.
pub fn install_command(sys: &SystemSource) -> Option<String> {
    MANAGERS.iter().find_map(|(manager, cmd)| {
        let package = sys.packages.get(*manager)?;
        let program = if *manager == "apt" {
            "apt-get"
        } else {
            manager
        };
        on_path(program).then(|| format!("{cmd} {package}"))
    })
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The first `x.y[.z...]` in a program's version output: "nginx version:
/// nginx/1.24.0 (Ubuntu)" → "1.24.0", "Redis server v=7.0.15 sha=..." → "7.0.15".
pub fn parse_version(output: &str) -> Option<String> {
    let bytes = output.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let end = bytes[i..]
                .iter()
                .position(|b| !(b.is_ascii_digit() || *b == b'.'))
                .map_or(bytes.len(), |p| i + p);
            let candidate = output[i..end].trim_end_matches('.');
            if candidate.contains('.') && crate::version::is_valid(candidate) {
                return Some(candidate.to_owned());
            }
            i = end;
        }
        i += 1;
    }
    None
}

/// Find the system's copy of `kind` and its version.
pub fn find(kind: ServiceKind, sys: &SystemSource) -> Result<Found> {
    let name = kind.stack_name();
    let stem = kind.def().process_stem();
    let exe = sys
        .paths
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .or_else(|| {
            let path = std::env::var_os("PATH")?;
            std::env::split_paths(&path)
                .map(|d| d.join(stem))
                .find(|p| p.is_file())
        })
        .ok_or_else(|| {
            let err = Error::new(format!("{name} is not installed on this system."));
            match install_command(sys) {
                Some(cmd) => err.hint(format!(
                    "Install it with the package manager, then retry:\n  {cmd}\n  wsv stack install {}",
                    kind.id()
                )),
                None => err.hint(format!(
                    "Install {name} with your package manager (it must provide `{stem}`), then retry."
                )),
            }
        })?;
    let out = Command::new(&exe)
        .args(&sys.version_args)
        .stdin(Stdio::null())
        .output()
        .context(|| format!("Could not run {}", exe.display()))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let version = parse_version(&text).ok_or_else(|| {
        Error::new(format!(
            "Could not read the version of {} (it printed: {}).",
            exe.display(),
            text.trim()
        ))
    })?;
    Ok(Found { exe, version })
}

/// Copy the system program (and the support files the catalog lists) into
/// a fresh versioned folder with version and source markers.
pub fn copy_into(
    kind: ServiceKind,
    sys: &SystemSource,
    found: &Found,
    versioned: &Path,
    r: &dyn Reporter,
) -> Result<()> {
    let name = kind.stack_name();
    r.step(&format!(
        "Copying {name} {} from {}",
        found.version,
        found.exe.display()
    ));
    let result = (|| -> Result<()> {
        fsutil::remove_all(versioned)
            .context(|| format!("Could not remove {}", versioned.display()))?;
        let target = versioned.join(kind.def().process_path());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .context(|| format!("Could not create {}", parent.display()))?;
        }
        // fs::copy keeps the permission bits (the program stays executable)
        fs::copy(&found.exe, &target)
            .context(|| format!("Could not copy {}", found.exe.display()))?;
        let prefix = install_prefix(&found.exe);
        for file in &sys.copy {
            copy_support(file, &prefix, versioned)?;
        }
        for dir in &sys.dirs {
            let d = versioned.join(dir);
            fs::create_dir_all(&d).context(|| format!("Could not create {}", d.display()))?;
        }
        fs::write(versioned.join(VERSION_FILE), &found.version)
            .context(|| format!("Could not write {}", versioned.display()))?;
        fs::write(
            versioned.join(SOURCE_FILE),
            format!("system {}\n", found.exe.display()),
        )
        .context(|| format!("Could not write {}", versioned.display()))
    })();
    if result.is_err() {
        let _ = fsutil::remove_all(versioned);
    }
    result?;
    r.note(&format!("{name} copied to {}", posix(versioned)));
    Ok(())
}

/// The package manager's prefix a program lives under: its folder's parent,
/// e.g. `/opt/homebrew/bin/nginx` → `/opt/homebrew` (Apple silicon) or
/// `/usr/local` (Intel). Taken from the path as found, before any symlink
/// into Homebrew's Cellar is followed.
fn install_prefix(exe: &Path) -> String {
    exe.parent()
        .and_then(Path::parent)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `from` with `{prefix}` replaced, e.g. `{prefix}/etc/nginx/mime.types`.
fn support_source(from: &str, prefix: &str) -> PathBuf {
    match from.strip_prefix(crate::catalog::SYSTEM_PREFIX) {
        Some(rest) => PathBuf::from(format!("{prefix}{rest}")),
        None => PathBuf::from(from),
    }
}

fn copy_support(file: &SystemFile, prefix: &str, versioned: &Path) -> Result<()> {
    let from = support_source(&file.from, prefix);
    let from = from.as_path();
    let to = versioned.join(&file.to);
    if !from.is_file() {
        if file.optional {
            return Ok(());
        }
        return Err(Error::new(format!(
            "{} is missing (it comes with the system package).",
            from.display()
        ))
        .hint("Reinstall the package with your package manager, then retry."));
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).context(|| format!("Could not create {}", parent.display()))?;
    }
    fs::copy(from, &to).context(|| format!("Could not copy {}", from.display()))?;
    Ok(())
}

/// Whether a versioned folder is a copy of a system install.
pub fn is_system_copy(dir: &Path) -> bool {
    dir.join(SOURCE_FILE).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_from_output() {
        assert_eq!(
            parse_version("nginx version: nginx/1.24.0 (Ubuntu)\n").as_deref(),
            Some("1.24.0")
        );
        assert_eq!(
            parse_version("Redis server v=7.0.15 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64")
                .as_deref(),
            Some("7.0.15")
        );
        assert_eq!(
            parse_version("PHP 8.3.6 (fpm-fcgi) (built: Apr 10 2024)").as_deref(),
            Some("8.3.6")
        );
        assert_eq!(parse_version("x86_64 build 2024"), None);
        assert_eq!(parse_version("version 7"), None);
    }

    #[test]
    fn prefix_paths() {
        let prefix = install_prefix(Path::new("/opt/homebrew/bin/nginx"));
        assert_eq!(prefix, "/opt/homebrew");
        assert_eq!(
            support_source("{prefix}/etc/nginx/mime.types", &prefix),
            PathBuf::from("/opt/homebrew/etc/nginx/mime.types")
        );
        assert_eq!(
            support_source("/etc/nginx/mime.types", &prefix),
            PathBuf::from("/etc/nginx/mime.types")
        );
    }
}
