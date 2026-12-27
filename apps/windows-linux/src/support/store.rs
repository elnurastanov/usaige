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

use crate::model::{AccountId, ProviderId, StoredUsage};

pub fn dir() -> PathBuf {
    #[cfg(windows)]
    let base = dirs::data_local_dir().map(|d| d.join("app.usaige"));
    #[cfg(not(windows))]
    let base = dirs::config_dir().map(|d| d.join("usaige"));
    base.unwrap_or_else(|| std::env::temp_dir().join("usaige"))
}

/// The per-provider maps and `favorite` are about each provider's first account and keep the form 1.0 wrote, so that
/// version still reads the file; accounts added later live in `accounts`. Read and change them through the methods.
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
    /// "Check for updates": GitHub releases, at launch and every hour.
    pub check_updates: bool,
    /// Unix seconds of the last update check that worked.
    pub last_update_check: Option<i64>,
    /// A newer release the last check found, and the version that was running then.
    pub found_update: Option<FoundUpdate>,
    /// Set while an update is being installed; the next start tells from it whether that worked.
    pub installing_update: Option<FoundUpdate>,
    /// The user's names for first accounts.
    pub names: BTreeMap<ProviderId, String>,
    /// Main metrics of first accounts (a meter id; missing is Automatic).
    pub metrics: BTreeMap<ProviderId, String>,
    /// Added accounts, in the order they were added.
    pub accounts: Vec<AddedAccount>,
    /// The favorite, when it is an added account.
    pub favorite_account: Option<AccountId>,
}

/// Everything saved about an account the user added.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedAccount {
    pub id: AccountId,
    pub name: String,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default = "on")]
    pub alerts: bool,
    #[serde(default)]
    pub budget: Option<f64>,
    #[serde(default)]
    pub metric: Option<String>,
}

fn on() -> bool {
    true
}

impl AddedAccount {
    pub fn new(id: AccountId, name: String) -> Self {
        AddedAccount {
            id,
            name,
            connected: false,
            collapsed: false,
            alerts: true,
            budget: None,
            metric: None,
        }
    }
}

fn put<T>(map: &mut BTreeMap<ProviderId, T>, provider: ProviderId, value: Option<T>) {
    match value {
        Some(v) => map.insert(provider, v),
        None => map.remove(&provider),
    };
}

impl Settings {
    /// Every account in the order of the window: each provider's first one, then its added ones.
    pub fn ids(&self) -> Vec<AccountId> {
        ProviderId::ALL
            .into_iter()
            .flat_map(|p| {
                let added = self.accounts.iter().map(|a| a.id);
                std::iter::once(AccountId::first(p)).chain(added.filter(move |id| id.provider == p))
            })
            .collect()
    }

    fn added(&self, id: AccountId) -> Option<&AddedAccount> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// Changes an added account. False for a first account, whose settings are in the maps.
    fn change(&mut self, id: AccountId, change: impl FnOnce(&mut AddedAccount)) -> bool {
        if let Some(a) = self.accounts.iter_mut().find(|a| a.id == id) {
            change(a);
        }
        id.is_added()
    }

    pub fn is_connected(&self, id: AccountId) -> bool {
        match id.is_added() {
            true => self.added(id).is_some_and(|a| a.connected),
            false => self.connected.get(&id.provider).copied().unwrap_or(false),
        }
    }

    pub fn set_connected(&mut self, id: AccountId, on: bool) {
        if !self.change(id, |a| a.connected = on) {
            self.connected.insert(id.provider, on);
        }
    }

    pub fn is_collapsed(&self, id: AccountId) -> bool {
        match id.is_added() {
            true => self.added(id).is_some_and(|a| a.collapsed),
            false => self.collapsed.get(&id.provider).copied().unwrap_or(false),
        }
    }

    pub fn set_collapsed(&mut self, id: AccountId, on: bool) {
        if !self.change(id, |a| a.collapsed = on) {
            self.collapsed.insert(id.provider, on);
        }
    }

    pub fn alerts(&self, id: AccountId) -> bool {
        match id.is_added() {
            true => self.added(id).is_none_or(|a| a.alerts),
            false => self
                .provider_alerts
                .get(&id.provider)
                .copied()
                .unwrap_or(true),
        }
    }

    pub fn set_alerts(&mut self, id: AccountId, on: bool) {
        if !self.change(id, |a| a.alerts = on) {
            self.provider_alerts.insert(id.provider, on);
        }
    }

    pub fn budget(&self, id: AccountId) -> Option<f64> {
        match id.is_added() {
            true => self.added(id)?.budget,
            false => self.budgets.get(&id.provider).copied(),
        }
    }

    pub fn set_budget(&mut self, id: AccountId, cents: Option<f64>) {
        if !self.change(id, |a| a.budget = cents) {
            put(&mut self.budgets, id.provider, cents);
        }
    }

    pub fn metric(&self, id: AccountId) -> Option<String> {
        match id.is_added() {
            true => self.added(id)?.metric.clone(),
            false => self.metrics.get(&id.provider).cloned(),
        }
    }

    pub fn set_metric(&mut self, id: AccountId, meter: Option<String>) {
        if !self.change(id, |a| a.metric = meter.clone()) {
            put(&mut self.metrics, id.provider, meter);
        }
    }

    pub fn name(&self, id: AccountId) -> Option<String> {
        match id.is_added() {
            true => self.added(id).map(|a| a.name.clone()),
            false => self.names.get(&id.provider).cloned(),
        }
    }

    /// `None` takes a first account back to just the provider's name; an added one always keeps a name.
    pub fn set_name(&mut self, id: AccountId, name: Option<String>) {
        if id.is_added() {
            if let Some(name) = name {
                self.change(id, |a| a.name = name);
            }
        } else {
            put(&mut self.names, id.provider, name);
        }
    }

    /// The account the user starred.
    pub fn starred(&self) -> Option<AccountId> {
        self.favorite_account
            .or_else(|| self.favorite.map(AccountId::first))
    }

    pub fn set_starred(&mut self, id: Option<AccountId>) {
        self.favorite = id.map(|id| id.provider);
        self.favorite_account = id.filter(|id| id.is_added());
    }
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
            installing_update: None,
            names: BTreeMap::new(),
            metrics: BTreeMap::new(),
            accounts: Vec::new(),
            favorite_account: None,
        }
    }
}

/// One meter's alert state (the core's `AlertMark`) and when its last alert fired.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMark {
    /// `<account key>/<meter id>`.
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

    #[test]
    fn added_accounts_keep_their_own_settings() {
        let first = AccountId::first(ProviderId::Anthropic);
        let work = AccountId::added(ProviderId::Anthropic, 7);
        let mut s = Settings::default();
        s.accounts.push(AddedAccount::new(work, "Work".into()));
        s.set_connected(first, true);
        s.set_name(first, Some("Personal".into()));
        s.set_metric(work, Some("weekly".into()));
        s.set_budget(work, Some(500.0));
        s.set_alerts(work, false);
        s.set_starred(Some(work));
        assert!(s.is_connected(first) && !s.is_connected(work));
        assert!(s.alerts(first) && !s.alerts(work));
        assert_eq!((s.budget(first), s.budget(work)), (None, Some(500.0)));
        assert_eq!(s.metric(first), None);
        assert_eq!(&s.ids()[..2], &[first, work]);
        assert_eq!(s.ids()[2], AccountId::first(ProviderId::Cursor));

        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.starred(), Some(work));
        assert_eq!(back.name(work).as_deref(), Some("Work"));
        assert_eq!(back.name(first).as_deref(), Some("Personal"));
        // What 1.0 reads: provider ids only, in the fields it knows.
        assert!(json.contains(r#""connected":{"anthropic":true}"#), "{json}");
        assert!(json.contains(r#""favorite":"anthropic""#), "{json}");

        // A 1.0 file: its favorite is the first account.
        let old: Settings =
            serde_json::from_str(r#"{"connected":{"codex":true},"favorite":"codex"}"#).unwrap();
        assert_eq!(old.starred(), Some(AccountId::first(ProviderId::Codex)));
        assert!(old.accounts.is_empty());
        // An account that is gone changes nothing.
        s.accounts.clear();
        s.set_connected(work, true);
        assert!(!s.is_connected(work) && s.connected.len() == 1);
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
