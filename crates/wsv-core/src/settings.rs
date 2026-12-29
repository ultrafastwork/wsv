//! wsv's own settings, shared by the CLI and the GUI: `settings.json` in
//! wsv's data folder. A missing or unreadable file means the defaults; keys
//! wsv doesn't know are dropped on the next save.

use crate::config::Config;
use crate::error::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const FILE: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub supervisor: SupervisorSettings,
    pub updates: UpdateSettings,
}

/// Updates of wsv itself, in the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// A version the user doesn't want to hear about ("Skip this version").
    /// Only that one: the next newer release shows again.
    pub skipped: Option<String>,
    /// Download a newer version as soon as a check finds it, so installing
    /// it (always the user's click) doesn't wait for the download.
    pub download: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            skipped: None,
            download: true,
        }
    }
}

/// How the supervisor (`wsvd`) runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SupervisorSettings {
    /// Start wsvd when services are started (`wsv stack start`, the GUI's
    /// Start buttons) and when the GUI opens. Off until the user turns it on.
    pub auto_start: bool,
    /// wsvd restarts a service it keeps that stopped unexpectedly. Off:
    /// it only notices, logs and reports.
    pub restart_crashed: bool,
}

impl Default for SupervisorSettings {
    fn default() -> Self {
        Self {
            auto_start: false,
            restart_crashed: true,
        }
    }
}

pub fn path(cfg: &Config) -> PathBuf {
    cfg.data_dir.join(FILE)
}

impl Settings {
    /// The saved settings, or the defaults.
    pub fn load(cfg: &Config) -> Self {
        std::fs::read_to_string(path(cfg))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Save them (through a temporary file, so a reader never sees half).
    pub fn save(&self, cfg: &Config) -> Result<()> {
        let target = path(cfg);
        let tmp = target.with_extension("json.tmp");
        let what = || format!("Could not save {}", target.display());
        std::fs::create_dir_all(&cfg.data_dir).context(what)?;
        let mut text = serde_json::to_string_pretty(self).context(what)?;
        text.push('\n');
        std::fs::write(&tmp, text).context(what)?;
        crate::fsutil::rename(&tmp, &target).context(what)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn defaults_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("wsv-settings-{}", std::process::id()));
        let d = dir.to_string_lossy().into_owned();
        let cfg = Config::from_lookup(HashMap::new(), move |k| {
            (k == "WSV_DATA_DIR").then(|| d.clone())
        });
        let s = Settings::load(&cfg);
        assert!(!s.supervisor.auto_start);
        assert!(s.supervisor.restart_crashed);

        let changed = Settings {
            supervisor: SupervisorSettings {
                auto_start: true,
                restart_crashed: false,
            },
            updates: UpdateSettings {
                skipped: Some("9.9.9".into()),
                download: false,
            },
        };
        changed.save(&cfg).unwrap();
        assert_eq!(Settings::load(&cfg), changed);

        // Partial and unknown keys: the rest are defaults.
        std::fs::write(
            path(&cfg),
            r#"{"supervisor":{"auto_start":true},"future":1}"#,
        )
        .unwrap();
        let s = Settings::load(&cfg);
        assert!(s.supervisor.auto_start && s.supervisor.restart_crashed);
        std::fs::write(path(&cfg), "not json").unwrap();
        assert_eq!(Settings::load(&cfg), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
