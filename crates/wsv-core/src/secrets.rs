//! Secrets: the MySQL root password.
//!
//! Lookup order (non-interactive): a `--db-root-password` flag, then
//! `WSV_MYSQL_ROOT_PASSWORD` (environment or `.env`), then the OS credential
//! store (`keyring-core`), under the entry the Node version writes:
//! `wsv:mysql-root`, a generic Windows credential holding UTF-16 text.
//! `WSV_CREDENTIAL_TARGET` points wsv at another entry (tests, sandboxes).

use crate::config::Config;
use crate::error::{Error, Result};
use crate::platform;
use keyring_core::Entry;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const MYSQL_ROOT_ENV: &str = "WSV_MYSQL_ROOT_PASSWORD";
pub const MYSQL_ROOT_TARGET: &str = "wsv:mysql-root";
pub const CREDENTIAL_TARGET_ENV: &str = "WSV_CREDENTIAL_TARGET";
const SERVICE: &str = "wsv";
const USER: &str = "mysql-root";

/// Where the password comes from, for messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Flag,
    Env,
    Keyring,
    Prompt,
}

fn target(cfg: &Config) -> String {
    cfg.var(CREDENTIAL_TARGET_ENV)
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| MYSQL_ROOT_TARGET.to_owned())
}

fn store_error(e: impl std::fmt::Display) -> Error {
    Error::new(format!("The OS credential store is not available: {e}")).hint(format!(
        "Set the password in the {MYSQL_ROOT_ENV} environment variable instead."
    ))
}

fn entry(cfg: &Config) -> Result<Entry> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| {
        platform::credential_store()
            .map(keyring_core::set_default_store)
            .map_err(|e| e.to_string())
    })
    .clone()
    .map_err(store_error)?;
    let target = target(cfg);
    let mods = platform::credential_modifiers(&target);
    let mods: HashMap<&str, &str> = mods.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Entry::new_with_modifiers(SERVICE, USER, &mods).map_err(store_error)
}

/// The password saved in the OS credential store, if any.
pub fn stored_password(cfg: &Config) -> Result<Option<String>> {
    match entry(cfg)?.get_password() {
        Ok(pw) => Ok(Some(pw)),
        Err(keyring_core::Error::NoEntry) => Ok(None),
        Err(e) => Err(Error::new(format!(
            "Could not read the stored MySQL root password ({}): {e}",
            target(cfg)
        ))
        .hint("Store it again with: wsv config mysql-password")),
    }
}

/// Save the password in the OS credential store.
pub fn store_password(cfg: &Config, password: &str) -> Result<()> {
    entry(cfg)?.set_password(password).map_err(|e| {
        Error::new(format!(
            "Could not store the MySQL root password ({}): {e}",
            target(cfg)
        ))
    })
}

/// Delete the stored password. `false` if none was stored.
pub fn delete_password(cfg: &Config) -> Result<bool> {
    match entry(cfg)?.delete_credential() {
        Ok(()) => Ok(true),
        Err(keyring_core::Error::NoEntry) => Ok(false),
        Err(e) => Err(Error::new(format!(
            "Could not delete the stored MySQL root password ({}): {e}",
            target(cfg)
        ))),
    }
}

/// The root password from a flag, the environment or the credential store,
/// without prompting. An explicitly empty value means "empty password".
pub fn resolve_mysql_root(cfg: &Config, flag: Option<&str>) -> Option<(String, Source)> {
    if let Some(pw) = flag {
        return Some((pw.to_owned(), Source::Flag));
    }
    if let Some(pw) = cfg.var(MYSQL_ROOT_ENV) {
        return Some((pw, Source::Env));
    }
    stored_password(cfg)
        .ok()
        .flatten()
        .map(|pw| (pw, Source::Keyring))
}

/// The MySQL root password without prompting, if one is configured.
pub fn mysql_root_password(cfg: &Config) -> Option<String> {
    resolve_mysql_root(cfg, None).map(|(pw, _)| pw)
}

/// Where a root password is configured, for a settings screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct PasswordState {
    /// One is in the OS credential store.
    pub stored: bool,
    /// `WSV_MYSQL_ROOT_PASSWORD` is set (environment or `.env`): it wins
    /// over the stored one.
    pub env: bool,
}

pub fn password_state(cfg: &Config) -> PasswordState {
    PasswordState {
        stored: stored_password(cfg).ok().flatten().is_some(),
        env: cfg.var(MYSQL_ROOT_ENV).is_some(),
    }
}

/// What [`set_mysql_root`] did to MySQL itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerChange {
    /// MySQL already accepted the password.
    Verified,
    /// MySQL's root password was changed to it.
    Changed,
    /// MySQL isn't running, so it was saved unchecked.
    NotRunning,
}

/// wsv's MySQL server runs.
pub fn mysql_running(cfg: &Config) -> Result<bool> {
    Ok(!crate::process::Snapshot::capture()?
        .managed(crate::process::MYSQLD_EXE, &cfg.mysql().install)
        .is_empty())
}

/// The root password MySQL accepts now, among the known ones: stored, from
/// the environment, or empty.
pub fn current_mysql_root(cfg: &Config) -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(Some(stored)) = stored_password(cfg) {
        candidates.push(stored);
    }
    if let Some(env) = cfg.var(MYSQL_ROOT_ENV) {
        candidates.push(env);
    }
    candidates.push(String::new());
    candidates
        .into_iter()
        .find(|c| crate::service::mysql_client::test_connection(cfg, c).is_ok())
}

/// Make `new` MySQL's root password (when MySQL runs) and store it, without
/// asking anything. `current`: the root password MySQL accepts now, needed
/// only when none of the known ones work.
pub fn set_mysql_root(cfg: &Config, new: &str, current: Option<&str>) -> Result<ServerChange> {
    use crate::service::mysql_client as sql;
    let change = if !mysql_running(cfg)? {
        ServerChange::NotRunning
    } else if sql::test_connection(cfg, new).is_ok() {
        ServerChange::Verified
    } else {
        let current = match current {
            Some(c) => {
                sql::test_connection(cfg, c).map_err(|_| {
                    Error::new("MySQL rejects the current root password given.")
                        .hint("Check the current password and try again.")
                })?;
                c.to_owned()
            }
            None => current_mysql_root(cfg).ok_or_else(|| {
                Error::new("MySQL rejects this password, and the current root password is unknown.")
                    .hint("Give the current root password too, so wsv can change it.")
            })?,
        };
        sql::set_root_password(cfg, &current, new)?;
        ServerChange::Changed
    };
    store_password(cfg, new)?;
    Ok(change)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Round trip through Windows Credential Manager under a throwaway target.
    #[test]
    fn store_read_delete() {
        let target = format!("wsv:test-{}", std::process::id());
        // The target comes from the ".env" values (the process env is unset).
        let file = HashMap::from([(CREDENTIAL_TARGET_ENV.to_owned(), target.clone())]);
        let cfg = Config::from_lookup(file, |_| None);
        assert_eq!(super::target(&cfg), target);
        assert_eq!(stored_password(&cfg).unwrap(), None);
        store_password(&cfg, "pä$$ wörd \"x\" 🔑").unwrap();
        assert_eq!(
            stored_password(&cfg).unwrap().as_deref(),
            Some("pä$$ wörd \"x\" 🔑")
        );
        assert!(delete_password(&cfg).unwrap());
        assert!(!delete_password(&cfg).unwrap());
    }
}
