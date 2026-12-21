//! Everything the window and the tray show, and the actions behind their buttons.
//!
//! State lives behind a mutex that is never held across an `await`. Every change is pushed to the window
//! (`state` event) and the tray.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};

use usaige_core::alerts::{check_alerts, AlertMark};
use usaige_core::{MeterUnit, UsageSnapshot};

use crate::model::{now_unix, LastAlert, ProviderId, ProviderState, StoredUsage, View};
use crate::providers::{self, keys, ProviderError};
use crate::support::notify;
use crate::support::store::{self, AlertsFile, Settings, StoredMark, UsageFile};
use crate::tray;

/// Refresh every 5 minutes; limits move slowly and providers rate-limit.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// How long to wait for the user in the browser.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
struct Provider {
    connected: bool,
    signing_in: bool,
    busy: bool,
    usage: Option<StoredUsage>,
    error: Option<String>,
}

struct Inner {
    providers: HashMap<ProviderId, Provider>,
    settings: Settings,
    last_refresh: Option<i64>,
    refreshing: bool,
    /// Started with `--demo` (or `USAIGE_DEMO=1`): sample data from the core, nothing fetched, nothing saved.
    demo: bool,
    /// The card the window scrolls to next (a clicked popover row or alert).
    focus: Option<ProviderId>,
    /// Which alerts fired in each meter's current window.
    marks: Vec<StoredMark>,
}

pub struct Model {
    app: AppHandle,
    inner: Mutex<Inner>,
    sign_ins: Mutex<HashMap<ProviderId, JoinHandle<()>>>,
}

impl Model {
    /// Loads the last state from disk. Cursor also needs Usaige's key in the secret store (checked in `start`).
    pub fn new(app: AppHandle, demo: bool) -> Arc<Self> {
        let settings = store::load_settings();
        let saved = if demo {
            UsageFile::default()
        } else {
            store::load_usage()
        };
        let providers = ProviderId::ALL
            .iter()
            .map(|&id| {
                let connected = demo || settings.connected.get(&id).copied().unwrap_or(false);
                let usage = saved
                    .providers
                    .iter()
                    .find(|u| u.provider == id && connected)
                    .cloned();
                let error = usage.as_ref().and_then(|u| u.error.clone());
                (
                    id,
                    Provider {
                        connected,
                        usage,
                        error,
                        ..Default::default()
                    },
                )
            })
            .collect();
        Arc::new(Model {
            app,
            inner: Mutex::new(Inner {
                providers,
                settings,
                last_refresh: saved.updated_at,
                refreshing: false,
                demo,
                focus: None,
                // The demo starts with no alerts sent, so its sample meters fire real notifications once.
                marks: if demo {
                    Vec::new()
                } else {
                    store::load_alerts().marks
                },
            }),
            sign_ins: Mutex::new(HashMap::new()),
        })
    }

    /// Checks stored keys, refreshes now and every 5 minutes, and redraws the tray every minute (the ring shows
    /// the time left until the reset, so it moves even when usage doesn't).
    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let demo = me.lock().demo;
            for id in ProviderId::ALL.into_iter().filter(|_| !demo) {
                let connected = me.lock().providers[&id].connected;
                if connected && !providers::has_credentials(id).await {
                    me.set_connected(id, false);
                    me.update(id, |p| p.usage = None);
                }
            }
            me.notify();
            let mut refresh = tokio::time::interval(REFRESH_INTERVAL);
            let mut redraw = tokio::time::interval(Duration::from_secs(60));
            refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            redraw.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = refresh.tick() => me.refresh_all().await,
                    _ = redraw.tick() => tray::update(&me.app, &me.view()),
                }
            }
        });
    }

    pub fn view(&self) -> View {
        let inner = self.lock();
        let favorite = favorite_of(&inner);
        let last_alerts = last_alerts(&inner.marks);
        View {
            providers: ProviderId::ALL
                .iter()
                .map(|&id| {
                    let p = &inner.providers[&id];
                    ProviderState {
                        id,
                        name: id.display_name(),
                        connected: p.connected,
                        signing_in: p.signing_in,
                        busy: p.busy,
                        usage: p.usage.clone().filter(|_| p.connected),
                        error: p.error.clone(),
                        favorite: favorite == Some(id),
                        collapsed: inner.settings.collapsed.get(&id).copied().unwrap_or(false),
                        pay_as_you_go: id.is_pay_as_you_go(),
                        uses_key: id.uses_pasted_key(),
                        has_budget: id.has_budget(),
                        budget: inner.settings.budgets.get(&id).copied(),
                        alerts: inner
                            .settings
                            .provider_alerts
                            .get(&id)
                            .copied()
                            .unwrap_or(true),
                        last_alert: last_alerts.get(&id).copied(),
                    }
                })
                .collect(),
            last_refresh: inner.last_refresh,
            refreshing: inner.refreshing,
            show_in_tray: inner.settings.show_in_tray,
            open_at_login: !inner.demo && crate::support::autostart::is_enabled(),
            check_updates: inner.settings.check_updates,
            update: inner
                .settings
                .found_update
                .as_ref()
                .filter(|f| {
                    inner.settings.check_updates
                        && !inner.demo
                        && f.from == env!("CARGO_PKG_VERSION")
                })
                .map(|f| crate::model::UpdateView {
                    version: f.version.clone(),
                    url: f.url.clone(),
                }),
            alerts_enabled: inner.settings.alerts_enabled,
            alert_sound: inner.settings.alert_sound,
            demo: inner.demo,
            focus: inner.focus,
            version: env!("CARGO_PKG_VERSION"),
            platform: if cfg!(windows) { "windows" } else { "linux" },
        }
    }

    // MARK: Actions

    /// Opens the provider's sign-in (browser) and waits for the user to finish there.
    pub fn connect(self: &Arc<Self>, id: ProviderId) {
        let mut sign_ins = self.sign_ins.lock().unwrap();
        if sign_ins.contains_key(&id) {
            return;
        }
        self.update(id, |p| {
            p.signing_in = true;
            p.error = None;
        });
        self.notify();
        let me = self.clone();
        let demo = self.lock().demo;
        // Registered before the task can finish: it removes itself under the same lock.
        let task = tauri::async_runtime::spawn(async move {
            let sign_in = async {
                if demo {
                    Ok(())
                } else {
                    providers::sign_in(id, &me.app).await
                }
            };
            let result = tokio::time::timeout(SIGN_IN_TIMEOUT, sign_in)
                .await
                .unwrap_or_else(|_| {
                    Err(providers::ProviderError::new(
                        "Sign-in took too long. Click Connect to try again.",
                    ))
                });
            me.sign_ins.lock().unwrap().remove(&id);
            match result {
                Ok(()) => {
                    crate::show_window(&me.app);
                    me.set_connected(id, true);
                    me.update(id, |p| p.signing_in = false);
                    me.notify();
                    me.refresh(id).await;
                    me.lock().last_refresh = Some(now_unix());
                }
                Err(e) => {
                    log::warn!("{id:?} sign-in failed: {}", e.message);
                    me.update(id, |p| {
                        p.signing_in = false;
                        p.error = Some(e.message);
                    });
                }
            }
            me.persist();
            me.notify();
        });
        sign_ins.insert(id, task);
    }

    /// Connects a provider with a key the user pasted: checks it by reading usage, then keeps it. `budget_cents`
    /// (optional) is saved with it. Returns the problem to show next to the key field.
    pub async fn connect_key(
        self: &Arc<Self>,
        id: ProviderId,
        key: String,
        budget_cents: Option<f64>,
    ) -> Result<(), String> {
        if !id.uses_pasted_key() {
            return Err(format!("{} doesn't use a key.", id.display_name()));
        }
        if let Some(budget) = budget_cents {
            self.lock().settings.budgets.insert(id, budget);
        }
        let budget = self.budget(id);
        self.update(id, |p| p.busy = true);
        self.notify();
        let result = if self.lock().demo {
            Ok(demo_snapshot(id, budget))
        } else {
            keys::connect(id, &key, budget).await.map_err(|e| e.message)
        };
        match result {
            Ok(snapshot) => {
                self.save_settings();
                self.set_connected(id, true);
                self.apply(id, Ok(snapshot)).await;
                self.persist();
                self.notify();
                Ok(())
            }
            Err(message) => {
                self.update(id, |p| p.busy = false);
                self.notify();
                Err(message)
            }
        }
    }

    /// The user's monthly budget in cents; `None` removes it. Re-reads the provider so the meter shows it.
    pub async fn set_budget(self: &Arc<Self>, id: ProviderId, cents: Option<f64>) {
        {
            let mut inner = self.lock();
            match cents.filter(|c| *c > 0.0) {
                Some(c) => inner.settings.budgets.insert(id, c),
                None => inner.settings.budgets.remove(&id),
            };
        }
        self.save_settings();
        self.notify();
        if self.lock().providers[&id].connected {
            self.refresh(id).await;
            self.persist();
        }
    }

    pub fn set_alerts(&self, on: bool) {
        self.lock().settings.alerts_enabled = on;
        self.save_settings();
        self.notify();
    }

    pub fn set_alert_sound(&self, on: bool) {
        self.lock().settings.alert_sound = on;
        self.save_settings();
        self.notify();
    }

    pub fn set_provider_alerts(&self, id: ProviderId, on: bool) {
        self.lock().settings.provider_alerts.insert(id, on);
        self.save_settings();
        self.notify();
    }

    /// The window scrolls to this provider's card (once: the window clears it with `take_focus`).
    pub fn focus(&self, id: ProviderId) {
        self.lock().focus = Some(id);
        self.notify();
    }

    pub fn take_focus(&self) {
        self.lock().focus = None;
    }

    pub fn cancel_sign_in(&self, id: ProviderId) {
        if let Some(task) = self.sign_ins.lock().unwrap().remove(&id) {
            // Dropping the sign-in stops Claude Code's login and the Cursor polling.
            task.abort();
            self.update(id, |p| p.signing_in = false);
            self.notify();
        }
    }

    /// Forgets what Usaige stored for the provider. The provider account is untouched.
    pub async fn disconnect(self: &Arc<Self>, id: ProviderId) {
        self.cancel_sign_in(id);
        // The demo never touches real keys.
        if !self.lock().demo {
            providers::sign_out(id).await;
        }
        self.set_connected(id, false);
        self.update(id, |p| {
            p.usage = None;
            p.error = None;
        });
        self.persist();
        self.notify();
    }

    pub fn set_favorite(&self, id: ProviderId) {
        self.lock().settings.favorite = Some(id);
        // In the demo this is kept in memory only (`save_settings` skips the demo).
        self.save_settings();
        self.persist();
        self.notify();
    }

    pub fn set_collapsed(&self, id: ProviderId, collapsed: bool) {
        self.lock().settings.collapsed.insert(id, collapsed);
        self.save_settings();
        self.notify();
    }

    /// Err: a message to show by the switch.
    pub fn set_open_at_login(&self, on: bool) -> Result<(), String> {
        if self.lock().demo {
            return Err("Not in the demo.".into());
        }
        let result = crate::support::autostart::set(on);
        if let Err(e) = &result {
            log::warn!("open at login: {e}");
        }
        self.notify();
        result
    }

    pub fn set_show_in_tray(&self, show: bool) {
        self.lock().settings.show_in_tray = show;
        self.save_settings();
        self.notify();
    }

    pub async fn refresh_all(self: &Arc<Self>) {
        let connected: Vec<ProviderId> = {
            let mut inner = self.lock();
            if inner.refreshing {
                return;
            }
            inner.refreshing = true;
            ProviderId::ALL
                .into_iter()
                .filter(|id| inner.providers[id].connected)
                .collect()
        };
        self.notify();
        // In parallel; one failing does not affect the others.
        let tasks: Vec<_> = connected
            .into_iter()
            .map(|id| {
                let me = self.clone();
                tauri::async_runtime::spawn(async move { me.refresh(id).await })
            })
            .collect();
        for task in tasks {
            let _ = task.await;
        }
        {
            let mut inner = self.lock();
            inner.refreshing = false;
            inner.last_refresh = Some(now_unix());
        }
        self.persist();
        self.notify();
        self.check_for_update_if_due().await;
    }

    pub fn set_check_updates(self: &Arc<Self>, on: bool) {
        self.lock().settings.check_updates = on;
        self.save_settings();
        self.notify();
        if on {
            let me = self.clone();
            tauri::async_runtime::spawn(async move { me.check_for_update_if_due().await });
        }
    }

    /// Opens the release page of the update the check found (never anything else).
    pub fn open_update(&self) {
        let url = self
            .lock()
            .settings
            .found_update
            .as_ref()
            .map(|f| f.url.clone());
        if let Some(url) = url {
            use tauri_plugin_opener::OpenerExt;
            if let Err(e) = self.app.opener().open_url(url, None::<&str>) {
                log::warn!("can't open the release page: {e}");
            }
        }
    }

    /// Asks GitHub for the latest release at most once a day (core `update_check_request`). Quiet on failure:
    /// the next day tries again.
    async fn check_for_update_if_due(self: &Arc<Self>) {
        {
            let inner = self.lock();
            let due = inner
                .settings
                .last_update_check
                .is_none_or(|last| now_unix() - last >= 24 * 3600);
            if !inner.settings.check_updates || inner.demo || !due {
                return;
            }
        }
        let r = crate::support::http::send(usaige_core::update::update_check_request()).await;
        if r.status == 0 {
            return;
        }
        let current = env!("CARGO_PKG_VERSION");
        let Ok(found) =
            usaige_core::update::update_parse_latest(r.status, r.body, current.to_string())
        else {
            return;
        };
        {
            let mut inner = self.lock();
            inner.settings.last_update_check = Some(now_unix());
            inner.settings.found_update = found.map(|u| crate::support::store::FoundUpdate {
                version: u.version,
                url: u.url,
                from: current.to_string(),
            });
        }
        self.save_settings();
        self.notify();
    }

    // MARK: Internals

    async fn refresh(self: &Arc<Self>, id: ProviderId) {
        self.update(id, |p| p.busy = true);
        self.notify();
        let budget = self.budget(id);
        let result = if self.lock().demo {
            Ok(demo_snapshot(id, budget))
        } else {
            providers::fetch(id, budget).await
        };
        self.apply(id, result).await;
        self.notify();
    }

    /// Shows a fresh reading (and its alerts) or the error.
    async fn apply(self: &Arc<Self>, id: ProviderId, result: Result<UsageSnapshot, ProviderError>) {
        match result {
            Ok(snapshot) => {
                self.check_alerts(id, &snapshot);
                self.update(id, |p| {
                    p.busy = false;
                    p.error = None;
                    p.usage = Some(StoredUsage::from_snapshot(snapshot, id));
                })
            }
            Err(e) => {
                log::warn!("{id:?} refresh failed: {}", e.message);
                if e.needs_sign_in {
                    // The provider ended the sign-in: back to Connect.
                    providers::sign_out(id).await;
                    self.set_connected(id, false);
                    self.update(id, |p| {
                        p.busy = false;
                        p.usage = None;
                        p.error = Some(e.message);
                    });
                } else {
                    self.update(id, |p| {
                        p.busy = false;
                        if let Some(u) = p.usage.as_mut() {
                            u.error = Some(e.message.clone());
                        }
                        p.error = Some(e.message);
                    });
                }
            }
        }
    }

    /// Runs the core's alert check after every reading (also while alerts are off, so turning them on later
    /// doesn't fire for an old crossing) and shows what it returns when both switches are on.
    fn check_alerts(&self, id: ProviderId, snapshot: &UsageSnapshot) {
        let now = now_unix();
        let (alerts, show, demo) = {
            let mut inner = self.lock();
            let marks = inner
                .marks
                .iter()
                .map(|m| AlertMark {
                    key: m.key.clone(),
                    level: m.level,
                    window_end: m.window_end,
                })
                .collect();
            let result = check_alerts(
                id.display_name().into(),
                snapshot.clone(),
                marks,
                inner.settings.alert_sound,
                now,
            );
            let fired: Vec<String> = result
                .alerts
                .iter()
                .map(|a| format!("{}/{}", a.provider, a.meter_id))
                .collect();
            let old = std::mem::take(&mut inner.marks);
            inner.marks = result
                .marks
                .into_iter()
                .map(|m| {
                    let fired_at = if fired.contains(&m.key) {
                        Some(now)
                    } else {
                        old.iter().find(|o| o.key == m.key).and_then(|o| o.fired_at)
                    };
                    StoredMark {
                        key: m.key,
                        level: m.level,
                        window_end: m.window_end,
                        fired_at,
                    }
                })
                .collect();
            let show = inner.settings.alerts_enabled
                && inner
                    .settings
                    .provider_alerts
                    .get(&id)
                    .copied()
                    .unwrap_or(true);
            (result.alerts, show, inner.demo)
        };
        if !demo {
            store::save_alerts(&AlertsFile {
                marks: self.lock().marks.clone(),
            });
        }
        if show {
            for alert in &alerts {
                notify::show(&self.app, alert, id);
            }
        }
    }

    fn budget(&self, id: ProviderId) -> Option<f64> {
        self.lock().settings.budgets.get(&id).copied()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    fn update(&self, id: ProviderId, change: impl FnOnce(&mut Provider)) {
        if let Some(p) = self.lock().providers.get_mut(&id) {
            change(p);
        }
    }

    fn set_connected(&self, id: ProviderId, connected: bool) {
        {
            let mut inner = self.lock();
            if !inner.demo {
                inner.settings.connected.insert(id, connected);
            }
            if let Some(p) = inner.providers.get_mut(&id) {
                p.connected = connected;
            }
        }
        self.save_settings();
    }

    fn save_settings(&self) {
        let (settings, demo) = {
            let inner = self.lock();
            (inner.settings.clone(), inner.demo)
        };
        // The demo changes nothing on disk (switches and budgets last until it quits).
        if !demo {
            store::save_settings(&settings);
        }
    }

    /// Writes the last usage so the next launch can show it right away.
    fn persist(&self) {
        let file = {
            let inner = self.lock();
            if inner.demo {
                return;
            }
            UsageFile {
                updated_at: inner.last_refresh,
                favorite: favorite_of(&inner),
                providers: ProviderId::ALL
                    .iter()
                    .filter_map(|id| {
                        let p = &inner.providers[id];
                        p.connected.then(|| {
                            // Connected but never fetched: still listed, with its error.
                            let mut u = p.usage.clone().unwrap_or_else(|| StoredUsage::empty(*id));
                            u.error = p.error.clone();
                            u
                        })
                    })
                    .collect(),
            }
        };
        store::save_usage(&file);
    }

    /// Pushes the state to the window, the popover and the tray.
    fn notify(&self) {
        let view = self.view();
        tray::update(&self.app, &view);
        // The window and the popover.
        let _ = self.app.emit("state", &view);
    }
}

/// The starred provider, or the first connected one.
fn favorite_of(inner: &Inner) -> Option<ProviderId> {
    let connected = |id: &ProviderId| inner.providers[id].connected;
    inner
        .settings
        .favorite
        .filter(connected)
        .or_else(|| ProviderId::ALL.into_iter().find(connected))
}

/// The highest alert per provider in its current window, and when it fired (shown on the card).
fn last_alerts(marks: &[StoredMark]) -> HashMap<ProviderId, LastAlert> {
    let mut latest: HashMap<ProviderId, LastAlert> = HashMap::new();
    for m in marks.iter().filter(|m| m.level > 0) {
        let (Some(at), Some(id)) = (
            m.fired_at,
            m.key.split('/').next().and_then(ProviderId::from_core),
        ) else {
            continue;
        };
        if latest.get(&id).is_some_and(|l| l.level >= m.level) {
            continue;
        }
        latest.insert(id, LastAlert { level: m.level, at });
    }
    latest
}

/// The core's sample reading for the demo. A budget set in the demo applies like a real one.
fn demo_snapshot(id: ProviderId, budget: Option<f64>) -> UsageSnapshot {
    let mut s = usaige_core::demo::demo_snapshots()
        .into_iter()
        .find(|s| s.provider == id.as_str())
        .unwrap_or_else(|| UsageSnapshot {
            provider: id.as_str().into(),
            plan: None,
            account: None,
            meters: Vec::new(),
            fetched_at: now_unix(),
        });
    if id.has_budget() {
        if let Some(m) = s.meters.iter_mut().find(|m| m.unit == MeterUnit::Cents) {
            if let Some(used) = m.used {
                let limit = budget.or(m.limit);
                m.limit = limit;
                m.used_percent = limit.map(|l| used / l * 100.0);
            }
        }
    }
    s
}
