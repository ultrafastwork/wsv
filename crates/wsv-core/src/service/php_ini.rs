//! php.ini for the pool of a pinned PHP version: made once, on the pool's
//! first start, in its versioned folder (where php-cgi and php-fpm look
//! for it). Later edits there are kept.

use super::php_pool::Pool;
use crate::config::{Config, slash_path};
use crate::fsutil::posix;
use crate::install::configure;
use crate::platform;
use std::path::Path;

/// Write `dir/php.ini` if it is missing: from the active install's
/// php.ini (adjusted for this version), else from the version's
/// php.ini-development (Windows) or wsv's template (Linux/macOS static
/// builds). Returns notes for the user.
pub(crate) fn prepare_pool_ini(cfg: &Config, dir: &Path, pool: &Pool) -> Vec<String> {
    let ini = dir.join("php.ini");
    if ini.exists() {
        return Vec::new();
    }
    let version = pool.version.as_deref().unwrap_or_default();
    let active = cfg.php().install.join("php.ini");
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut notes = Vec::new();
    let written = if let Ok(text) = std::fs::read_to_string(&active) {
        // Paths into the active install (error_log on Linux/macOS) now
        // point into this version's folder.
        let text = text
            .replace(
                &slash_path(&abs(&cfg.php().install)),
                &slash_path(&abs(dir)),
            )
            .replace(
                &abs(&cfg.php().install).display().to_string(),
                &abs(dir).display().to_string(),
            );
        std::fs::write(&ini, text).map(|()| {
            notes.push(format!("Made {} from the active php.ini.", posix(&ini)));
        })
    } else if let Ok(dev) = std::fs::read_to_string(dir.join("php.ini-development")) {
        // An absolute extension_dir: php-cgi resolves a relative one from
        // its working directory, not its own folder.
        let ext = abs(&dir.join("ext")).display().to_string();
        let text = configure::php_ini_from_development(&dev).replace(
            "extension_dir = \"ext\"",
            &format!("extension_dir = \"{ext}\""),
        );
        std::fs::write(&ini, text).map(|()| {
            notes.push(format!("Made {} from php.ini-development.", posix(&ini)));
        })
    } else if platform::PHP_FPM {
        std::fs::write(
            &ini,
            super::php_fpm::php_ini_template(&slash_path(&abs(dir))),
        )
        .map(|()| notes.push(format!("Wrote {} (default settings).", posix(&ini))))
    } else {
        return vec![format!(
            "No php.ini for PHP {version}: none to copy from. Write one at {}",
            posix(&ini)
        )];
    };
    if let Err(e) = written {
        return vec![format!("Could not write {}: {e}", posix(&ini))];
    }
    if !platform::PHP_FPM {
        match crate::install::reconcile_php_ini_at(dir, &cfg.php().base, version) {
            Ok(ch) => {
                notes.extend(ch.disabled.into_iter().map(|l| {
                    format!("Disabled in its php.ini (not available in PHP {version}): {l}")
                }));
                notes.extend(ch.notes);
            }
            Err(e) => notes.push(format!("Could not adjust {}: {e}", posix(&ini))),
        }
    }
    notes
}

// The derivation with reconcile is Windows's (php-cgi + ext/ DLLs).
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::service::php_pool::Minor;
    use std::collections::HashMap;

    #[test]
    fn pool_ini_from_the_active_one() {
        let base = std::env::temp_dir().join(format!("wsv-pool-ini-{}", std::process::id()));
        let _ = crate::fsutil::remove_all(&base);
        let (active, pool_dir) = (base.join("php-default"), base.join("php-8.3.37"));
        for d in [&active, &pool_dir] {
            std::fs::create_dir_all(d.join("ext")).unwrap();
        }
        std::fs::write(pool_dir.join("ext").join("php_gd.dll"), "").unwrap();
        let active_ext = active.join("ext").display().to_string();
        std::fs::write(
            active.join("php.ini"),
            format!("extension_dir = \"{active_ext}\"\nextension=gd\nextension=intl\nmemory_limit = 1G\n"),
        )
        .unwrap();
        let b = base.to_string_lossy().into_owned();
        let cfg = Config::from_lookup(HashMap::new(), move |k| {
            (k == "PHP_PATH").then(|| b.clone())
        });
        let pool = Pool {
            php: Minor::parse("8.3").unwrap(),
            version: Some("8.3.37".into()),
            dir: Some(pool_dir.clone()),
            ports: vec![18300],
            sites: vec!["a".into()],
        };
        let notes = prepare_pool_ini(&cfg, &pool_dir, &pool);
        assert!(notes[0].starts_with("Made "), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("intl")), "{notes:?}");
        let ini = std::fs::read_to_string(pool_dir.join("php.ini")).unwrap();
        let want_ext = std::path::absolute(pool_dir.join("ext")).unwrap();
        assert!(
            ini.contains(&format!("extension_dir = \"{}\"", want_ext.display())),
            "{ini}"
        );
        assert!(ini.contains("\nextension=gd\n") && ini.contains(";extension=intl"));
        assert!(ini.contains("memory_limit = 1G"));
        // Kept once made
        std::fs::write(pool_dir.join("php.ini"), "edited").unwrap();
        assert!(prepare_pool_ini(&cfg, &pool_dir, &pool).is_empty());
        assert_eq!(
            std::fs::read_to_string(pool_dir.join("php.ini")).unwrap(),
            "edited"
        );
        crate::fsutil::remove_all(&base).unwrap();
    }
}
