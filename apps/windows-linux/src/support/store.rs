//! Usaige's files: `settings.json` (connected providers, favorite, tray switch, collapsed cards, alert switches,
//! budgets), `usage.json` (the last usage, shown at the next launch) and `alerts.json` (which 80 / 95 % alerts
//! already fired in each meter's current window).
//!
//! Folder: `%LOCALAPPDATA%\app.usaige` on Windows (next to the webview's data; the installer puts the app itself in
//! `%LOCALAPPDATA%\Usaige`), `$XDG_CONFIG_HOME/usaige` (`~/.config/usaige`) on Linux.
//! Owner-only on Linux (`0600` files in a `0700` folder): they hold the account email and usage numbers.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::model::{ProviderId, StoredUsage};

pub fn dir() -> PathBuf {
    #[cfg(windows)]
    let base = dirs::data_local_dir().map(|d| d.join("app.usaige"));
    #[cfg(not(windows))]
    let base = dirs::config_dir().map(|d| d.join("usaige"));
    base.unwrap_or_else(|| std::env::temp_dir().join("usaige"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub connected: BTreeMap<ProviderId, bool>,
    pub favorite: Option<ProviderId>,
    pub collapsed: BTreeMap<ProviderId, bool>,
    pub show_in_tray: bool,
    /// Usage alerts, all providers (SPEC §3.5).
    pub alerts_enabled: bool,
    /// Play the system sound with 95 % alerts.
    pub alert_sound: bool,
    /// Each provider's own alerts switch (on unless turned off).
    pub provider_alerts: BTreeMap<ProviderId, bool>,
    /// Monthly budgets in cents (Claude API, OpenAI API, Copilot's allowance).
    pub budgets: BTreeMap<ProviderId, f64>,
    /// "Check for updates": GitHub releases, at most once a day.
    pub check_updates: bool,
    /// Unix seconds of the last update check that got an answer.
    pub last_update_check: Option<i64>,
    /// A newer release the last check found, and the version that was running then.
    pub found_update: Option<FoundUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundUpdate {
    pub version: String,
    pub url: String,
    pub from: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            connected: BTreeMap::new(),
            favorite: None,
            collapsed: BTreeMap::new(),
            show_in_tray: true,
            alerts_enabled: true,
            alert_sound: true,
            provider_alerts: BTreeMap::new(),
            budgets: BTreeMap::new(),
            check_updates: true,
            last_update_check: None,
            found_update: None,
        }
    }
}

/// One meter's alert state (the core's `AlertMark`) and when its last alert fired.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMark {
    /// `<provider>/<meter id>`.
    pub key: String,
    pub level: u8,
    pub window_end: Option<i64>,
    /// Unix seconds.
    #[serde(default)]
    pub fired_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertsFile {
    pub marks: Vec<StoredMark>,
}

pub fn load_alerts() -> AlertsFile {
    load(&dir().join("alerts.json")).unwrap_or_default()
}

pub fn save_alerts(alerts: &AlertsFile) {
    save(&dir().join("alerts.json"), alerts);
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsageFile {
    /// Unix seconds.
    pub updated_at: Option<i64>,
    pub providers: Vec<StoredUsage>,
    pub favorite: Option<ProviderId>,
}

pub fn load_settings() -> Settings {
    load(&dir().join("settings.json")).unwrap_or_default()
}

pub fn save_settings(settings: &Settings) {
    save(&dir().join("settings.json"), settings);
}

pub fn load_usage() -> UsageFile {
    load(&dir().join("usage.json")).unwrap_or_default()
}

pub fn save_usage(usage: &UsageFile) {
    save(&dir().join("usage.json"), usage);
}

fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(e) => {
            log::warn!("Can't decode {}: {e}", path.display());
            None
        }
    }
}

fn save<T: Serialize>(path: &Path, value: &T) {
    let result = serde_json::to_vec_pretty(value)
        .map_err(std::io::Error::other)
        .and_then(|data| write_private(path, &data));
    if let Err(e) = result {
        log::error!("Can't write {}: {e}", path.display());
    }
}

/// Writes `data` atomically (temp file + rename), owner-only.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    create_private_dir(folder)?;
    let tmp = path.with_extension("tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

pub fn create_private_dir(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_default_and_round_trip() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.show_in_tray && s.alerts_enabled && s.alert_sound);
        // Settings from 0.3 (no alert or budget fields) still load.
        let old: Settings =
            serde_json::from_str(r#"{"connected":{"cursor":true},"showInTray":false}"#).unwrap();
        assert!(!old.show_in_tray && old.alerts_enabled && old.budgets.is_empty());
        let mut s = Settings::default();
        s.connected.insert(ProviderId::Cursor, true);
        s.favorite = Some(ProviderId::Anthropic);
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""connected":{"cursor":true}"#), "{json}");
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.favorite, Some(ProviderId::Anthropic));
        let mut s = Settings::default();
        s.budgets.insert(ProviderId::ClaudeApi, 10_000.0);
        s.provider_alerts.insert(ProviderId::OpenRouter, false);
        let json = serde_json::to_string(&s).unwrap();
        assert!(
            json.contains(r#""budgets":{"claude_api":10000.0}"#),
            "{json}"
        );
        assert!(
            json.contains(r#""providerAlerts":{"openrouter":false}"#),
            "{json}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn private_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("usaige-test-{}", std::process::id()));
        let file = dir.join("sub").join("x.json");
        write_private(&file, b"{}").unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(file.parent().unwrap()), 0o700);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
