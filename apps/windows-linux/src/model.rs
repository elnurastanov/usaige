//! What the window and the tray show, and how numbers are written.

use serde::{Deserialize, Serialize};
use usaige_core::accounts::new_account_key;
use usaige_core::{MeterUnit, UsageSnapshot};

/// Providers Usaige knows. The serialized name is the core's provider id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Anthropic,
    Cursor,
    Codex,
    Copilot,
    Gemini,
    #[serde(rename = "elevenlabs")]
    ElevenLabs,
    #[serde(rename = "openrouter")]
    OpenRouter,
    ClaudeApi,
    OpenaiApi,
    #[serde(rename = "deepseek")]
    DeepSeek,
    Xai,
    Higgsfield,
}

impl ProviderId {
    /// In the order of the window: subscriptions, then pay-as-you-go.
    pub const ALL: [ProviderId; 12] = [
        ProviderId::Anthropic,
        ProviderId::Cursor,
        ProviderId::Codex,
        ProviderId::Copilot,
        ProviderId::Gemini,
        ProviderId::ElevenLabs,
        ProviderId::OpenRouter,
        ProviderId::ClaudeApi,
        ProviderId::OpenaiApi,
        ProviderId::DeepSeek,
        ProviderId::Xai,
        ProviderId::Higgsfield,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderId::Anthropic => "Claude",
            ProviderId::Cursor => "Cursor",
            ProviderId::Codex => "Codex",
            ProviderId::Copilot => "Copilot",
            ProviderId::Gemini => "Gemini",
            ProviderId::OpenRouter => "OpenRouter",
            ProviderId::ClaudeApi => "Claude API",
            ProviderId::OpenaiApi => "OpenAI API",
            ProviderId::ElevenLabs => "ElevenLabs",
            ProviderId::DeepSeek => "DeepSeek",
            ProviderId::Xai => "xAI",
            ProviderId::Higgsfield => "Higgsfield",
        }
    }

    /// The core's provider id (also the secret store account for a pasted key).
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderId::Anthropic => "anthropic",
            ProviderId::Cursor => "cursor",
            ProviderId::Codex => "codex",
            ProviderId::Copilot => "copilot",
            ProviderId::Gemini => "gemini",
            ProviderId::OpenRouter => "openrouter",
            ProviderId::ClaudeApi => "claude_api",
            ProviderId::OpenaiApi => "openai_api",
            ProviderId::ElevenLabs => "elevenlabs",
            ProviderId::DeepSeek => "deepseek",
            ProviderId::Xai => "xai",
            ProviderId::Higgsfield => "higgsfield",
        }
    }

    pub(crate) fn from_core(id: &str) -> Option<Self> {
        ProviderId::ALL.into_iter().find(|p| p.as_str() == id)
    }

    /// Billed by use (the "Pay-as-you-go" section): the headline is money spent, not a percent.
    pub fn is_pay_as_you_go(self) -> bool {
        matches!(
            self,
            ProviderId::OpenRouter
                | ProviderId::ClaudeApi
                | ProviderId::OpenaiApi
                | ProviderId::DeepSeek
                | ProviderId::Xai
                | ProviderId::Higgsfield
        )
    }

    /// Connected with a key the user pastes into Usaige.
    pub fn uses_pasted_key(self) -> bool {
        self.is_pay_as_you_go() || matches!(self, ProviderId::Copilot | ProviderId::ElevenLabs)
    }

    /// Has a budget the user sets in Usaige (Copilot: the plan's monthly AI credits).
    pub fn has_budget(self) -> bool {
        matches!(
            self,
            ProviderId::ClaudeApi
                | ProviderId::OpenaiApi
                | ProviderId::Copilot
                | ProviderId::Higgsfield
        )
    }
}

/// One account of a provider (core `accounts`). The first account's key is the provider id, so everything saved
/// before there were several accounts still belongs to it; added ones have a key like `anthropic-3f9a1c2b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct AccountId {
    pub provider: ProviderId,
    added: Option<u32>,
}

impl AccountId {
    /// The provider's first account.
    pub const fn first(provider: ProviderId) -> Self {
        AccountId {
            provider,
            added: None,
        }
    }

    /// An account the user adds next to the first one. `random`: a fresh random number.
    pub const fn added(provider: ProviderId, random: u32) -> Self {
        AccountId {
            provider,
            added: Some(random),
        }
    }

    pub fn is_added(self) -> bool {
        self.added.is_some()
    }

    /// Names the account in settings, the secret store, alert marks and its sign-in folder.
    pub fn key(self) -> String {
        let provider = self.provider.as_str().to_string();
        match self.added {
            Some(random) => new_account_key(provider, random),
            None => provider,
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        let id = match key.split_once('-') {
            None => Self::first(ProviderId::from_core(key)?),
            Some((provider, random)) => Self::added(
                ProviderId::from_core(provider)?,
                u32::from_str_radix(random, 16).ok()?,
            ),
        };
        // Exactly the form `key` writes: it also names a folder.
        (id.key() == key).then_some(id)
    }
}

impl From<AccountId> for String {
    fn from(id: AccountId) -> String {
        id.key()
    }
}

impl TryFrom<String> for AccountId {
    type Error = String;
    fn try_from(key: String) -> Result<Self, String> {
        AccountId::parse(&key).ok_or_else(|| "unknown account".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Percent,
    Cents,
    Requests,
    /// Money left on a prepaid balance, in cents.
    Balance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMeter {
    pub id: String,
    pub label: String,
    pub used_percent: Option<f64>,
    pub used: Option<f64>,
    pub limit: Option<f64>,
    pub unit: Unit,
    /// Unix seconds.
    pub resets_at: Option<i64>,
    /// Length of the window that ends at `resets_at` (5 h, 7 days, the billing cycle).
    pub window_seconds: Option<i64>,
}

impl StoredMeter {
    /// Share of the window still to go before the reset, 0…1. `None` when the window or reset time is unknown.
    pub fn time_left_fraction(&self, now: i64) -> Option<f64> {
        let (reset, window) = (self.resets_at?, self.window_seconds?);
        (window > 0).then(|| ((reset - now) as f64 / window as f64).clamp(0.0, 1.0))
    }
}

/// What the app last knew about one account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredUsage {
    pub provider: ProviderId,
    pub plan: Option<String>,
    pub account: Option<String>,
    pub meters: Vec<StoredMeter>,
    /// Unix seconds.
    pub fetched_at: Option<i64>,
    /// Last refresh error.
    pub error: Option<String>,
    /// Added accounts only; `None` is the provider's first account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<AccountId>,
}

impl StoredUsage {
    pub fn id(&self) -> AccountId {
        self.account_id.unwrap_or(AccountId::first(self.provider))
    }

    pub fn empty(id: AccountId) -> Self {
        StoredUsage {
            provider: id.provider,
            plan: None,
            account: None,
            meters: Vec::new(),
            fetched_at: None,
            error: None,
            account_id: id.is_added().then_some(id),
        }
    }

    /// Automatic, the meter that matters most: Claude's 5-hour session, Cursor's included usage, spend this month (the core
    /// lists it first).
    pub fn automatic_meter(&self) -> Option<&StoredMeter> {
        if self.provider.is_pay_as_you_go() {
            return self.meters.first();
        }
        self.meters
            .iter()
            .find(|m| m.used_percent.is_some())
            .or(self.meters.first())
    }

    pub fn from_snapshot(s: UsageSnapshot, id: AccountId) -> Self {
        StoredUsage {
            provider: id.provider,
            plan: s.plan,
            account: s.account,
            meters: s
                .meters
                .into_iter()
                .map(|m| StoredMeter {
                    id: m.id,
                    label: m.label,
                    used_percent: m.used_percent,
                    used: m.used,
                    limit: m.limit,
                    unit: match m.unit {
                        MeterUnit::Percent => Unit::Percent,
                        MeterUnit::Cents => Unit::Cents,
                        MeterUnit::Requests => Unit::Requests,
                        MeterUnit::Balance => Unit::Balance,
                    },
                    resets_at: m.resets_at,
                    window_seconds: m.window_seconds,
                })
                .collect(),
            fetched_at: Some(s.fetched_at),
            error: None,
            account_id: id.is_added().then_some(id),
        }
    }
}

/// One account's card.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderState {
    pub id: AccountId,
    pub provider: ProviderId,
    /// The provider's name.
    pub name: &'static str,
    /// The user's name for the account ("Work").
    pub account_name: Option<String>,
    /// "Claude", or "Claude Work".
    pub title: String,
    /// Added in Usaige next to the provider's first account.
    pub added: bool,
    /// The provider can have several accounts, so this one can be named.
    pub can_name: bool,
    /// "Add account" sits on this card (the provider's last one).
    pub offers_another: bool,
    /// The id of the meter the user chose as the main one; `None` is Automatic, also while the provider doesn't
    /// report the chosen one.
    pub metric: Option<String>,
    pub connected: bool,
    /// Waiting for the user to finish signing in in the browser.
    pub signing_in: bool,
    pub busy: bool,
    pub usage: Option<StoredUsage>,
    pub error: Option<String>,
    pub favorite: bool,
    pub collapsed: bool,
    /// Subscriptions or pay-as-you-go (the window's two sections).
    pub pay_as_you_go: bool,
    /// Connect asks for a pasted key.
    pub uses_key: bool,
    pub has_budget: bool,
    /// The user's monthly budget in cents.
    pub budget: Option<f64>,
    /// This account's own alerts switch.
    pub alerts: bool,
    /// The highest alert sent in the current window: level (80 or 95) and when (unix seconds).
    pub last_alert: Option<LastAlert>,
}

impl ProviderState {
    fn chosen_meter(&self) -> Option<&StoredMeter> {
        let id = self.metric.as_ref()?;
        self.usage.as_ref()?.meters.iter().find(|m| m.id == *id)
    }

    /// The main metric: tray icon and ring.
    pub fn primary_meter(&self) -> Option<&StoredMeter> {
        self.chosen_meter()
            .or_else(|| self.usage.as_ref()?.automatic_meter())
    }

    /// With a chosen meter: the fullest of the others, once it reaches the first alert level (80 %).
    pub fn near_limit(&self) -> Option<&StoredMeter> {
        let chosen = self.chosen_meter()?;
        self.usage
            .as_ref()?
            .meters
            .iter()
            .filter(|m| m.id != chosen.id && m.used_percent.is_some_and(|p| p >= 80.0))
            .max_by(|a, b| a.used_percent.partial_cmp(&b.used_percent).unwrap())
    }

    /// Every meter, the chosen one first.
    #[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
    pub fn ordered_meters(&self) -> Vec<&StoredMeter> {
        let mut list: Vec<&StoredMeter> = self.usage.iter().flat_map(|u| &u.meters).collect();
        list.sort_by_key(|m| self.metric.as_ref() != Some(&m.id));
        list
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastAlert {
    pub level: u8,
    pub at: i64,
}

/// A newer release and how far "Update now" got with it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub version: String,
    /// The release page.
    pub url: String,
    pub stage: UpdateStage,
    /// Installing asks for the user's password (.deb and .rpm).
    pub needs_password: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateStage {
    /// "Update now" downloads it.
    Available,
    /// This copy can't update itself, or the release isn't signed: "Open release page".
    Page,
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    /// Downloaded and checked. Nothing is installed until the user clicks "Restart to update".
    Ready,
    Installing,
    Failed {
        problem: UpdateProblem,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateProblem {
    /// The download broke off.
    Stopped,
    /// The signature doesn't fit; the file is deleted.
    Unsafe,
    NotInstalled,
}

/// The update this start of Usaige completed.
#[derive(Debug, Clone, Serialize)]
pub struct UpdatedView {
    pub version: String,
    pub url: String,
}

/// The "Check for updates" row.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckView {
    pub checking: bool,
    /// Unix seconds of the last check that worked.
    pub last_check: Option<i64>,
    /// Why the latest check failed.
    pub problem: Option<String>,
    /// The last result is from "Check now" (it shows also while the hourly check is off).
    pub manual: bool,
}

/// Everything the window shows; sent with every change (`state` event).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub providers: Vec<ProviderState>,
    /// Unix seconds.
    pub last_refresh: Option<i64>,
    pub refreshing: bool,
    pub show_in_tray: bool,
    /// Starts hidden at login (read from the system each time).
    pub open_at_login: bool,
    pub check_updates: bool,
    /// A newer release on GitHub: version and release page.
    pub update: Option<UpdateView>,
    /// "Updated to 1.3.0", after "Restart to update" and until the next "Check now".
    pub updated: Option<UpdatedView>,
    pub update_check: UpdateCheckView,
    /// Usage alerts at 80 / 95 % (SPEC §3.5): the global switch and sound at 95 %.
    pub alerts_enabled: bool,
    pub alert_sound: bool,
    /// Started with `--demo`: sample data, nothing fetched or saved.
    pub demo: bool,
    /// The account the window should scroll to (popover row clicked), once.
    pub focus: Option<AccountId>,
    pub version: &'static str,
    pub platform: &'static str,
}

impl View {
    pub fn favorite(&self) -> Option<&ProviderState> {
        self.providers.iter().find(|p| p.favorite)
    }

    /// Connected providers, favorite first.
    #[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
    pub fn connected_favorite_first(&self) -> Vec<&ProviderState> {
        let mut list: Vec<&ProviderState> = self.providers.iter().filter(|p| p.connected).collect();
        list.sort_by_key(|p| !p.favorite);
        list
    }
}

// MARK: - Formatting (same rules as the macOS app, SPEC §3.4)

/// One decimal below 10 % when fractional ("3.5%"), else whole numbers.
pub fn percent(value: f64) -> String {
    if value < 10.0 && value.round() != value {
        format!("{value:.1}%")
    } else {
        format!("{}%", value.round() as i64)
    }
}

#[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
pub fn amount(value: f64, unit: Unit) -> String {
    match unit {
        Unit::Cents | Unit::Balance => dollars(value / 100.0),
        Unit::Requests => grouped(value.round() as i64),
        Unit::Percent => percent(value),
    }
}

/// 12345 → "12,345".
#[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

#[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
fn dollars(value: f64) -> String {
    if value >= 100.0 {
        format!("${}", group_thousands(value.round() as i64))
    } else {
        format!("${value:.2}")
    }
}

#[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
fn group_thousands(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// "4h 12m", "2d 5h", "now".
pub fn countdown(to: i64, now: i64) -> String {
    let seconds = to - now;
    if seconds <= 0 {
        return "now".into();
    }
    let (days, hours, minutes) = (
        seconds / 86_400,
        (seconds % 86_400) / 3_600,
        (seconds % 3_600) / 60,
    );
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{}m", minutes.max(1))
    }
}

/// "54% · resets in 2h 10m", "$12.00 of $20.00 · 60% · resets in 3d 4h".
#[cfg_attr(windows, allow(dead_code))] // the GNOME tray menu only
pub fn meter_summary(m: &StoredMeter, now: i64) -> String {
    let mut parts = Vec::new();
    if let (Some(used), true) = (m.used, m.unit != Unit::Percent) {
        parts.push(match m.limit {
            Some(limit) => format!("{} of {}", amount(used, m.unit), amount(limit, m.unit)),
            None if m.unit == Unit::Balance => format!("{} left", amount(used, m.unit)),
            None => format!("{} used", amount(used, m.unit)),
        });
    }
    if let Some(p) = m.used_percent {
        parts.push(percent(p));
    }
    if let Some(reset) = m.resets_at {
        parts.push(format!("resets in {}", countdown(reset, now)));
    }
    parts.join(" · ")
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(percent(3.5), "3.5%");
        assert_eq!(percent(54.0), "54%");
        assert_eq!(percent(53.7), "54%");
        assert_eq!(percent(100.0), "100%");
        assert_eq!(amount(1234.0, Unit::Cents), "$12.34");
        assert_eq!(amount(123_456.0, Unit::Cents), "$1,235");
        assert_eq!(amount(10_000.0, Unit::Requests), "10,000");
        assert_eq!(amount(50.0, Unit::Requests), "50");
        assert_eq!(amount(1234.0, Unit::Balance), "$12.34");
        assert_eq!(countdown(100, 200), "now");
        assert_eq!(countdown(30, 0), "1m");
        assert_eq!(countdown(4 * 3600 + 12 * 60, 0), "4h 12m");
        assert_eq!(countdown(2 * 86_400 + 5 * 3600 + 59, 0), "2d 5h");
    }

    #[test]
    fn account_keys() {
        let first = AccountId::first(ProviderId::OpenaiApi);
        assert_eq!(first.key(), "openai_api");
        let added = AccountId::added(ProviderId::Anthropic, 0x3f9a);
        assert_eq!(added.key(), "anthropic-00003f9a");
        for id in [first, added] {
            assert_eq!(AccountId::parse(&id.key()), Some(id));
        }
        for bad in [
            "",
            "nope",
            "anthropic-",
            "anthropic-3f9a",
            "anthropic-00003F9A",
            "anthropic-+0003f9a",
            "anthropic-../../x",
        ] {
            assert_eq!(AccountId::parse(bad), None, "{bad}");
        }
        assert_eq!(
            serde_json::to_string(&added).unwrap(),
            r#""anthropic-00003f9a""#
        );
    }

    fn meter(id: &str, percent: f64) -> StoredMeter {
        StoredMeter {
            id: id.into(),
            label: id.into(),
            used_percent: Some(percent),
            used: None,
            limit: None,
            unit: Unit::Percent,
            resets_at: None,
            window_seconds: None,
        }
    }

    #[test]
    fn main_metric() {
        let id = AccountId::first(ProviderId::Anthropic);
        let mut usage = StoredUsage::empty(id);
        usage.meters = vec![
            meter("session", 27.0),
            meter("weekly", 96.0),
            meter("x", 85.0),
        ];
        let mut p = ProviderState {
            id,
            provider: id.provider,
            name: "Claude",
            account_name: None,
            title: "Claude".into(),
            added: false,
            can_name: true,
            offers_another: true,
            metric: None,
            connected: true,
            signing_in: false,
            busy: false,
            usage: Some(usage),
            error: None,
            favorite: true,
            collapsed: false,
            pay_as_you_go: false,
            uses_key: false,
            has_budget: false,
            budget: None,
            alerts: true,
            last_alert: None,
        };
        let ids = |p: &ProviderState| -> Vec<String> {
            p.ordered_meters().iter().map(|m| m.id.clone()).collect()
        };
        // Automatic: the first limit, and no second warning (the popover shows the fullest one itself).
        assert_eq!(p.primary_meter().unwrap().id, "session");
        assert!(p.near_limit().is_none());
        assert_eq!(ids(&p), ["session", "weekly", "x"]);
        p.metric = Some("x".into());
        assert_eq!(p.primary_meter().unwrap().id, "x");
        assert_eq!(p.near_limit().unwrap().id, "weekly");
        assert_eq!(ids(&p), ["x", "session", "weekly"]);
        // A meter the provider no longer reports: back to Automatic.
        p.metric = Some("gone".into());
        assert_eq!(p.primary_meter().unwrap().id, "session");
        assert!(p.near_limit().is_none());
    }

    #[test]
    fn time_left() {
        let m = StoredMeter {
            id: "session".into(),
            label: "Session (5h)".into(),
            used_percent: Some(54.0),
            used: None,
            limit: None,
            unit: Unit::Percent,
            resets_at: Some(5 * 3600),
            window_seconds: Some(5 * 3600),
        };
        assert_eq!(m.time_left_fraction(0), Some(1.0));
        assert_eq!(m.time_left_fraction(4 * 3600), Some(0.2));
        assert_eq!(m.time_left_fraction(6 * 3600), Some(0.0));
        assert_eq!(meter_summary(&m, 3 * 3600), "54% · resets in 2h 0m");
    }
}
