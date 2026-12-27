//! Everything the window and the tray show, and the actions behind their buttons.
//!
//! State lives behind a mutex that is never held across an `await`. Every change is pushed to the window
//! (`state` event) and the tray.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};

use usaige_core::accounts::{account_name_problem, clean_account_name, provider_allows_accounts};
use usaige_core::alerts::{check_alerts, AlertMark};
use usaige_core::{MeterUnit, UsageSnapshot};

use crate::model::{
    now_unix, AccountId, LastAlert, ProviderId, ProviderState, StoredUsage, UpdateCheckView,
    UpdateProblem, UpdateStage, UpdateView, UpdatedView, View,
};
use crate::providers::{self, keys, ProviderError};
use crate::support::notify;
use crate::support::store::{
    self, AddedAccount, AlertsFile, FoundUpdate, Settings, StoredMark, UsageFile,
};
use crate::tray;
use crate::updater::{self, Downloaded, Installed, Problem};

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
    providers: HashMap<AccountId, Provider>,
    settings: Settings,
    last_refresh: Option<i64>,
    refreshing: bool,
    /// Started with `--demo` (or `USAIGE_DEMO=1`): sample data from the core, nothing fetched, nothing saved.
    demo: bool,
    /// The card the window scrolls to next (a clicked popover row or alert).
    focus: Option<AccountId>,
    /// Which alerts fired in each meter's current window.
    marks: Vec<StoredMark>,
    update_check: UpdateCheck,
    /// What "Update now" is doing, and for which version.
    updating: Option<Updating>,
    /// The update that brought this version, until the next "Check now".
    updated: Option<UpdatedView>,
}

struct Updating {
    version: String,
    stage: UpdateStage,
    /// Downloaded and checked, waiting for "Restart to update".
    file: Option<Downloaded>,
}

/// The update check since the app started; what it found is in `Settings`.
#[derive(Default)]
struct UpdateCheck {
    checking: bool,
    /// When GitHub last answered, also with an error (unix seconds).
    last_answer: Option<i64>,
    problem: Option<String>,
    manual: bool,
}

pub struct Model {
    app: AppHandle,
    inner: Mutex<Inner>,
    sign_ins: Mutex<HashMap<AccountId, JoinHandle<()>>>,
    /// Stops the "Add account" sign-in that is waiting for the browser.
    cancel_add: tokio::sync::Notify,
    /// How this copy was installed; empty until `start` has looked, `None` inside when it can't update itself.
    installed: OnceLock<Option<Installed>>,
    download: Mutex<Option<JoinHandle<()>>>,
}

/// Why an account wasn't added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AddProblem {
    /// Signed in to (or pasted the key of) an account that is already here as `existing`.
    Same {
        email: Option<String>,
        existing: String,
    },
    Cancelled,
    Failed {
        message: String,
    },
}

impl Model {
    /// Loads the last state from disk. Cursor also needs Usaige's key in the secret store (checked in `start`).
    pub fn new(app: AppHandle, demo: bool) -> Arc<Self> {
        let mut settings = store::load_settings();
        if demo {
            demo_accounts(&mut settings);
        }
        let (updated, updating) = last_update(settings.installing_update.take());
        let saved = if demo {
            UsageFile::default()
        } else {
            store::load_usage()
        };
        let providers = settings
            .ids()
            .into_iter()
            .map(|id| {
                let connected = demo || settings.is_connected(id);
                let usage = saved
                    .providers
                    .iter()
                    .find(|u| u.id() == id && connected)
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
                update_check: UpdateCheck::default(),
                updating,
                updated,
            }),
            sign_ins: Mutex::new(HashMap::new()),
            cancel_add: tokio::sync::Notify::new(),
            installed: OnceLock::new(),
            download: Mutex::new(None),
        })
    }

    /// Checks stored keys, refreshes now and every 5 minutes, checks for updates now and every hour, and redraws the tray every minute (the ring shows
    /// the time left until the reset, so it moves even when usage doesn't).
    pub fn start(self: &Arc<Self>) {
        // On its own, so a slow provider never holds it up. Looks every 5 minutes whether an hour has passed: that
        // also catches up soon after sleep, and tries again soon after the computer was offline.
        let updates = self.clone();
        tauri::async_runtime::spawn(async move {
            updates.prepare_updates().await;
            let mut look = tokio::time::interval(REFRESH_INTERVAL);
            look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                look.tick().await;
                updates.check_for_update_if_due().await;
            }
        });
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let demo = me.lock().demo;
            let ids = me.lock().settings.ids();
            for id in ids.into_iter().filter(|_| !demo) {
                let connected = me.is_connected(id);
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
            providers: inner
                .settings
                .ids()
                .into_iter()
                .filter_map(|id| Some((id, inner.providers.get(&id)?)))
                .map(|(id, p)| {
                    let can_name = provider_allows_accounts(id.provider.as_str().into());
                    ProviderState {
                        id,
                        provider: id.provider,
                        name: id.provider.display_name(),
                        account_name: inner.settings.name(id),
                        title: title(&inner, id),
                        added: id.is_added(),
                        can_name,
                        offers_another: can_name && offers_another(&inner, id),
                        metric: inner.settings.metric(id).filter(|metric| {
                            p.usage
                                .as_ref()
                                .is_some_and(|u| u.meters.iter().any(|m| m.id == *metric))
                        }),
                        connected: p.connected,
                        signing_in: p.signing_in,
                        busy: p.busy,
                        usage: p.usage.clone().filter(|_| p.connected),
                        error: p.error.clone(),
                        favorite: favorite == Some(id),
                        collapsed: inner.settings.is_collapsed(id),
                        pay_as_you_go: id.provider.is_pay_as_you_go(),
                        uses_key: id.provider.uses_pasted_key(),
                        has_budget: id.provider.has_budget(),
                        budget: inner.settings.budget(id),
                        alerts: inner.settings.alerts(id),
                        last_alert: last_alerts.get(&id).copied(),
                    }
                })
                .collect(),
            last_refresh: inner.last_refresh,
            refreshing: inner.refreshing,
            show_in_tray: inner.settings.show_in_tray,
            open_at_login: !inner.demo && crate::support::autostart::is_enabled(),
            check_updates: inner.settings.check_updates,
            update: self.update_view(&inner),
            updated: inner.updated.clone(),
            update_check: UpdateCheckView {
                checking: inner.update_check.checking,
                last_check: inner.settings.last_update_check,
                problem: inner.update_check.problem.clone(),
                manual: inner.update_check.manual,
            },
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
    pub fn connect(self: &Arc<Self>, id: AccountId) {
        let mut sign_ins = self.sign_ins.lock().unwrap();
        if sign_ins.contains_key(&id) || !self.lock().providers.contains_key(&id) {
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
                    return Ok(());
                }
                providers::sign_in(id, &me.app).await?;
                // An added account that came back as one of the others: undo it.
                if let Some(AddProblem::Same { existing, .. }) = me.same_account(id).await {
                    providers::remove(id).await;
                    return Err(ProviderError::new(format!(
                        "That is the same account as {existing}. Click Connect to try again."
                    )));
                }
                Ok(())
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
                    log::warn!("{} sign-in failed: {}", id.key(), e.message);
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
        id: AccountId,
        key: String,
        budget_cents: Option<f64>,
    ) -> Result<(), String> {
        if !id.provider.uses_pasted_key() || !self.lock().providers.contains_key(&id) {
            return Err(format!("{} doesn't use a key.", id.provider.display_name()));
        }
        if budget_cents.is_some() {
            self.lock().settings.set_budget(id, budget_cents);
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
    pub async fn set_budget(self: &Arc<Self>, id: AccountId, cents: Option<f64>) {
        self.lock()
            .settings
            .set_budget(id, cents.filter(|c| *c > 0.0));
        self.save_settings();
        self.notify();
        if self.is_connected(id) {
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

    pub fn set_provider_alerts(&self, id: AccountId, on: bool) {
        self.lock().settings.set_alerts(id, on);
        self.save_settings();
        self.notify();
    }

    /// The window scrolls to this account's card (once: the window clears it with `take_focus`).
    pub fn focus(&self, id: AccountId) {
        self.lock().focus = Some(id);
        self.notify();
    }

    pub fn take_focus(&self) {
        self.lock().focus = None;
    }

    pub fn cancel_sign_in(&self, id: AccountId) {
        if let Some(task) = self.sign_ins.lock().unwrap().remove(&id) {
            // Dropping the sign-in stops Claude Code's login and the Cursor polling.
            task.abort();
            self.update(id, |p| p.signing_in = false);
            self.notify();
        }
    }

    /// Forgets what Usaige stored for the account. The provider account is untouched. An added account goes away
    /// altogether: its key or sign-in folder, its settings and its card.
    pub async fn disconnect(self: &Arc<Self>, id: AccountId) {
        if id.is_added() {
            return self.remove_account(id).await;
        }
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

    // MARK: Several accounts

    /// Why `name` can't be used for an account of `provider` (another one has it), or `None`.
    pub fn name_problem(
        &self,
        provider: ProviderId,
        name: &str,
        except: Option<AccountId>,
    ) -> Option<String> {
        let inner = self.lock();
        let others = inner
            .settings
            .ids()
            .into_iter()
            .filter(|id| id.provider == provider && Some(*id) != except)
            .filter_map(|id| inner.settings.name(id))
            .collect();
        account_name_problem(name.into(), others, provider.display_name().into())
    }

    /// Adds another account: signs in to it (browser) or, for pasted-key providers, checks its key. Nothing is kept
    /// when that fails, is cancelled, or turns out to be an account that is already here.
    pub async fn add_account(
        self: &Arc<Self>,
        provider: ProviderId,
        name: String,
        key: Option<String>,
        budget_cents: Option<f64>,
    ) -> Result<(), AddProblem> {
        let failed = |message: String| AddProblem::Failed { message };
        let name = clean_account_name(name);
        if name.is_empty() || !provider_allows_accounts(provider.as_str().into()) {
            return Err(failed("Name the account first.".into()));
        }
        if let Some(problem) = self.name_problem(provider, &name, None) {
            return Err(failed(problem));
        }
        let id = AccountId::added(provider, providers::random_u32());
        let budget = budget_cents.filter(|c| provider.has_budget() && *c > 0.0);
        if !self.lock().demo {
            let work = async {
                match key {
                    Some(key) => keys::connect(id, &key, budget).await.map(|_| ()),
                    None => {
                        tokio::time::timeout(SIGN_IN_TIMEOUT, providers::sign_in(id, &self.app))
                            .await
                            .unwrap_or_else(|_| {
                                Err(ProviderError::new("Sign-in took too long. Try again."))
                            })
                    }
                }
                .map_err(|e| failed(e.message))?;
                self.same_account(id).await.map_or(Ok(()), Err)
            };
            // Dropping the sign-in stops the CLI's login and the Cursor polling.
            let result = tokio::select! {
                r = work => r,
                _ = self.cancel_add.notified() => Err(AddProblem::Cancelled),
            };
            if let Err(problem) = result {
                providers::remove(id).await;
                return Err(problem);
            }
        }
        {
            let mut inner = self.lock();
            let mut account = AddedAccount::new(id, name);
            account.connected = true;
            account.budget = budget;
            inner.settings.accounts.push(account);
            inner.providers.insert(
                id,
                Provider {
                    connected: true,
                    ..Default::default()
                },
            );
            inner.focus = Some(id);
        }
        self.save_settings();
        if !provider.uses_pasted_key() {
            crate::show_window(&self.app);
        }
        self.notify();
        self.refresh(id).await;
        self.persist();
        Ok(())
    }

    pub fn cancel_add(&self) {
        self.cancel_add.notify_waiters();
    }

    /// Whether `id` is signed in to an account another card of the same provider already shows.
    async fn same_account(&self, id: AccountId) -> Option<AddProblem> {
        if !id.is_added() {
            return None;
        }
        let identity = providers::identity(id).await?;
        let others: Vec<AccountId> = {
            let inner = self.lock();
            let ids = inner.settings.ids().into_iter();
            ids.filter(|o| o.provider == id.provider && *o != id)
                .filter(|o| inner.providers.get(o).is_some_and(|p| p.connected))
                .collect()
        };
        for other in others {
            if providers::identity(other).await.as_ref() == Some(&identity) {
                let inner = self.lock();
                let usage = inner.providers.get(&other).and_then(|p| p.usage.as_ref());
                return Some(AddProblem::Same {
                    email: usage.and_then(|u| u.account.clone()),
                    existing: inner
                        .settings
                        .name(other)
                        .unwrap_or_else(|| other.provider.display_name().into()),
                });
            }
        }
        None
    }

    /// Names an account. An empty name takes a provider's first account back to just "Claude".
    pub fn set_name(&self, id: AccountId, name: String) -> Result<(), String> {
        let name = clean_account_name(name);
        if let Some(problem) = self.name_problem(id.provider, &name, Some(id)) {
            return Err(problem);
        }
        self.lock()
            .settings
            .set_name(id, (!name.is_empty()).then_some(name));
        self.save_settings();
        self.notify();
        Ok(())
    }

    /// Chooses the main metric (tray icon, ring, popover row); `None` goes back to Automatic.
    pub fn set_metric(&self, id: AccountId, meter: Option<String>) {
        self.lock().settings.set_metric(id, meter);
        self.save_settings();
        self.notify();
    }

    async fn remove_account(self: &Arc<Self>, id: AccountId) {
        self.cancel_sign_in(id);
        let demo = {
            let mut inner = self.lock();
            inner.providers.remove(&id);
            inner.settings.accounts.retain(|a| a.id != id);
            if inner.settings.starred() == Some(id) {
                inner.settings.set_starred(None);
            }
            let prefix = format!("{}/", id.key());
            inner.marks.retain(|m| !m.key.starts_with(&prefix));
            inner.demo
        };
        self.save_settings();
        self.persist();
        self.notify();
        if !demo {
            self.save_marks();
            providers::remove(id).await;
        }
    }

    pub fn set_favorite(&self, id: AccountId) {
        self.lock().settings.set_starred(Some(id));
        // In the demo this is kept in memory only (`save_settings` skips the demo).
        self.save_settings();
        self.persist();
        self.notify();
    }

    pub fn set_collapsed(&self, id: AccountId, collapsed: bool) {
        self.lock().settings.set_collapsed(id, collapsed);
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
        let connected: Vec<AccountId> = {
            let mut inner = self.lock();
            if inner.refreshing {
                return;
            }
            inner.refreshing = true;
            let ids = inner.settings.ids().into_iter();
            ids.filter(|id| inner.providers.get(id).is_some_and(|p| p.connected))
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
    }

    pub fn set_check_updates(self: &Arc<Self>, on: bool) {
        {
            let mut inner = self.lock();
            inner.settings.check_updates = on;
            inner.update_check.manual = false;
            inner.update_check.problem = None;
            if on {
                inner.update_check.last_answer = None; // look right away
            } else {
                inner.settings.found_update = None;
            }
        }
        if !on {
            self.cancel_update();
        }
        self.save_settings();
        self.notify();
        if on {
            let me = self.clone();
            tauri::async_runtime::spawn(async move { me.check_for_update_if_due().await });
        }
    }

    /// Opens the release page of the update the check found, else of the one just installed (never anything else).
    pub fn open_update(&self) {
        let url = {
            let inner = self.lock();
            let found = inner.settings.found_update.as_ref().map(|f| f.url.clone());
            found.or_else(|| inner.updated.as_ref().map(|u| u.url.clone()))
        };
        if let Some(url) = url {
            use tauri_plugin_opener::OpenerExt;
            if let Err(e) = self.app.opener().open_url(url, None::<&str>) {
                log::warn!("can't open the release page: {e}");
            }
        }
    }

    /// The hourly check, when it is on and an hour has passed since GitHub last answered.
    async fn check_for_update_if_due(self: &Arc<Self>) {
        let due = {
            let inner = self.lock();
            inner.settings.check_updates
                && usaige_core::update::update_check_due(now_unix(), inner.update_check.last_answer)
        };
        if due {
            self.check_for_update(false).await;
        }
    }

    /// Asks GitHub for the latest release. `manual`: "Check now", which works also while the hourly check is off.
    pub async fn check_for_update(self: &Arc<Self>, manual: bool) {
        {
            let mut inner = self.lock();
            let busy = inner.updating.as_ref().is_some_and(|u| {
                matches!(
                    u.stage,
                    UpdateStage::Downloading { .. } | UpdateStage::Installing
                )
            });
            if inner.demo || inner.update_check.checking || busy {
                return;
            }
            inner.update_check.checking = true;
            if manual {
                inner.updated = None;
            }
        }
        self.notify();
        let r = crate::support::http::send(usaige_core::update::update_check_request()).await;
        let status = r.status;
        let current = env!("CARGO_PKG_VERSION");
        let result = usaige_core::update::update_parse_latest(status, r.body, current.to_string());
        {
            let mut inner = self.lock();
            inner.update_check.checking = false;
            if status != 0 {
                inner.update_check.last_answer = Some(now_unix());
            }
            // Switched off while the hourly check was asking: its answer isn't wanted any more.
            if manual || inner.settings.check_updates {
                match result {
                    Ok(found) => {
                        inner.update_check.problem = None;
                        inner.update_check.manual = manual;
                        inner.settings.last_update_check = Some(now_unix());
                        inner.settings.found_update =
                            found.map(|u| crate::support::store::FoundUpdate {
                                version: u.version,
                                url: u.url,
                                from: current.to_string(),
                            });
                        // The release may have been signed since.
                        if inner
                            .updating
                            .as_ref()
                            .is_some_and(|u| u.stage == UpdateStage::Page)
                        {
                            inner.updating = None;
                        }
                    }
                    Err(e) => {
                        log::warn!("update check failed (HTTP {status}): {e}");
                        inner.update_check.problem =
                            Some(usaige_core::update::update_check_problem(status));
                    }
                }
            }
        }
        self.save_settings();
        self.notify();
    }

    // MARK: Updating

    /// Finds out how this copy was installed and clears away what the last update left.
    async fn prepare_updates(self: &Arc<Self>) {
        let demo = self.lock().demo;
        let installed = tauri::async_runtime::spawn_blocking(move || {
            let installed = Installed::detect().filter(|_| !demo);
            if !demo {
                updater::clean_up(installed.as_ref());
            }
            installed
        })
        .await
        .unwrap_or_default();
        log::info!("updates: {installed:?}");
        let _ = self.installed.set(installed);
        let test = updater::test_release().filter(|t| t.version != env!("CARGO_PKG_VERSION"));
        if let Some(test) = test {
            self.lock().settings.found_update = Some(FoundUpdate {
                version: test.version,
                url: "https://github.com/elnurastanov/usaige/releases/latest".into(),
                from: env!("CARGO_PKG_VERSION").into(),
            });
        }
        // `new` took the note about the last update out of the settings.
        self.save_settings();
        self.notify();
    }

    /// The newer release and the stage of its update. `None` also until `prepare_updates` is done.
    fn update_view(&self, inner: &Inner) -> Option<UpdateView> {
        let installed = self.installed.get()?.as_ref();
        let found = inner.settings.found_update.as_ref()?;
        if inner.demo || found.from != env!("CARGO_PKG_VERSION") {
            return None;
        }
        let stage = match &inner.updating {
            _ if installed.and_then(|i| i.download(&found.version)).is_none() => UpdateStage::Page,
            Some(u) if u.version == found.version => u.stage,
            _ => UpdateStage::Available,
        };
        Some(UpdateView {
            version: found.version.clone(),
            url: found.url.clone(),
            stage,
            needs_password: installed.is_some_and(Installed::needs_password),
        })
    }

    /// "Update now" and "Try again": downloads the update and checks it. Installing takes another click.
    pub fn download_update(self: &Arc<Self>) {
        let Some(from) = self.installed.get().cloned().flatten() else {
            return;
        };
        let from = {
            let mut inner = self.lock();
            let Some(update) = self.update_view(&inner) else {
                return;
            };
            if !matches!(
                update.stage,
                UpdateStage::Available | UpdateStage::Failed { .. }
            ) {
                return;
            }
            let Some(from) = from.download(&update.version) else {
                return;
            };
            inner.updating = Some(Updating {
                version: update.version,
                stage: UpdateStage::Downloading {
                    done: 0,
                    total: None,
                },
                file: None,
            });
            from
        };
        self.notify();
        let me = self.clone();
        let task = tauri::async_runtime::spawn(async move {
            let mut last: Option<Instant> = None;
            let result = updater::fetch(from, |done, total| {
                // Not with every piece, and not as a whole new state: only the progress line changes.
                if last.is_none_or(|t| t.elapsed() > Duration::from_millis(150))
                    || Some(done) == total
                {
                    last = Some(Instant::now());
                    let stage = UpdateStage::Downloading { done, total };
                    me.set_update_stage(stage, None);
                    let _ = me.app.emit("update-progress", stage);
                }
            })
            .await;
            match result {
                Ok(file) => me.set_update_stage(UpdateStage::Ready, Some(file)),
                Err(problem) => me.update_failed(problem),
            }
            me.notify();
        });
        *self.download.lock().unwrap() = Some(task);
    }

    /// Stops a download that is running. What there is of it is deleted.
    pub fn cancel_update(self: &Arc<Self>) {
        {
            let mut inner = self.lock();
            if !inner
                .updating
                .as_ref()
                .is_some_and(|u| matches!(u.stage, UpdateStage::Downloading { .. }))
            {
                return;
            }
            inner.updating = None;
        }
        if let Some(task) = self.download.lock().unwrap().take() {
            task.abort();
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                let _ = task.await;
                // Unless "Update now" was clicked again meanwhile: that download starts by clearing the folder itself.
                if me.lock().updating.is_none() {
                    updater::clean_up(None);
                }
            });
        }
        self.notify();
    }

    /// "Restart to update": installs the downloaded update, quits and starts the new version. Only ever from a click.
    pub async fn install_update(self: &Arc<Self>) {
        let Some(installed) = self.installed.get().cloned().flatten() else {
            return;
        };
        let file = {
            let mut inner = self.lock();
            let note = inner.settings.found_update.clone();
            let Some(u) = inner.updating.as_mut() else {
                return;
            };
            if u.stage != UpdateStage::Ready
                || note.as_ref().map(|f| &f.version) != Some(&u.version)
            {
                return;
            }
            let Some(file) = u.file.clone() else { return };
            u.stage = UpdateStage::Installing;
            inner.settings.installing_update = note;
            file
        };
        self.save_settings();
        self.notify();
        let result = tauri::async_runtime::spawn_blocking(move || file.install(&installed))
            .await
            .unwrap_or_else(|e| Err(Problem::NotInstalled(e.to_string())));
        match result {
            Ok(restart) => {
                log::info!("the update is installed, restarting");
                restart.schedule();
                self.app.exit(0);
            }
            Err(problem) => {
                self.lock().settings.installing_update = None;
                self.update_failed(problem);
                self.save_settings();
                self.notify();
            }
        }
    }

    fn update_failed(&self, problem: Problem) {
        log::warn!("update: {problem:?}");
        let failed = |problem| UpdateStage::Failed { problem };
        self.set_update_stage(
            match problem {
                Problem::Missing => UpdateStage::Page,
                Problem::Stopped(_) => failed(UpdateProblem::Stopped),
                Problem::Unsafe(_) => failed(UpdateProblem::Unsafe),
                Problem::NotInstalled(_) => failed(UpdateProblem::NotInstalled),
                Problem::Dismissed => UpdateStage::Ready,
            },
            None,
        );
    }

    /// `file` replaces the downloaded file only when there is one.
    fn set_update_stage(&self, stage: UpdateStage, file: Option<Downloaded>) {
        if let Some(u) = self.lock().updating.as_mut() {
            u.stage = stage;
            if file.is_some() {
                u.file = file;
            }
        }
    }

    // MARK: Internals

    async fn refresh(self: &Arc<Self>, id: AccountId) {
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
    async fn apply(self: &Arc<Self>, id: AccountId, result: Result<UsageSnapshot, ProviderError>) {
        if !self.is_connected(id) {
            // Disconnected or removed while the answer was on its way.
            return self.update(id, |p| p.busy = false);
        }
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
                log::warn!("{} refresh failed: {}", id.key(), e.message);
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
    fn check_alerts(&self, id: AccountId, snapshot: &UsageSnapshot) {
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
                id.key(),
                title(&inner, id),
                snapshot.clone(),
                marks,
                inner.settings.alert_sound,
                now,
            );
            let fired: Vec<String> = result
                .alerts
                .iter()
                .map(|a| format!("{}/{}", a.account, a.meter_id))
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
            let show = inner.settings.alerts_enabled && inner.settings.alerts(id);
            (result.alerts, show, inner.demo)
        };
        if !demo {
            self.save_marks();
        }
        if show {
            for alert in &alerts {
                notify::show(&self.app, alert, id);
            }
        }
    }

    fn save_marks(&self) {
        let marks = self.lock().marks.clone();
        store::save_alerts(&AlertsFile { marks });
    }

    fn budget(&self, id: AccountId) -> Option<f64> {
        self.lock().settings.budget(id)
    }

    /// False also for an added account that was removed.
    fn is_connected(&self, id: AccountId) -> bool {
        self.lock().providers.get(&id).is_some_and(|p| p.connected)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    fn update(&self, id: AccountId, change: impl FnOnce(&mut Provider)) {
        if let Some(p) = self.lock().providers.get_mut(&id) {
            change(p);
        }
    }

    fn set_connected(&self, id: AccountId, connected: bool) {
        {
            let mut inner = self.lock();
            if !inner.demo {
                inner.settings.set_connected(id, connected);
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
                favorite: favorite_of(&inner).map(|id| id.provider),
                providers: inner
                    .settings
                    .ids()
                    .into_iter()
                    .filter_map(|id| {
                        let p = inner.providers.get(&id)?;
                        p.connected.then(|| {
                            // Connected but never fetched: still listed, with its error.
                            let mut u = p.usage.clone().unwrap_or_else(|| StoredUsage::empty(id));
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

/// What became of the update that was being installed when Usaige last quit.
fn last_update(note: Option<FoundUpdate>) -> (Option<UpdatedView>, Option<Updating>) {
    let current = env!("CARGO_PKG_VERSION");
    match note {
        Some(n) if n.version == current => (
            Some(UpdatedView {
                version: n.version,
                url: n.url,
            }),
            None,
        ),
        Some(n) if n.from == current => (
            None,
            Some(Updating {
                version: n.version,
                stage: UpdateStage::Failed {
                    problem: UpdateProblem::NotInstalled,
                },
                file: None,
            }),
        ),
        _ => (None, None),
    }
}

/// "Claude", or "Claude Work" when the account has a name.
fn title(inner: &Inner, id: AccountId) -> String {
    let provider = id.provider.display_name();
    match inner.settings.name(id) {
        Some(name) => format!("{provider} {name}"),
        None => provider.into(),
    }
}

/// "Add account" sits on the provider's last card once one of its accounts is connected.
fn offers_another(inner: &Inner, id: AccountId) -> bool {
    let ids = inner.settings.ids();
    let accounts: Vec<&AccountId> = ids.iter().filter(|a| a.provider == id.provider).collect();
    accounts.last() == Some(&&id)
        && accounts
            .iter()
            .any(|a| inner.providers.get(a).is_some_and(|p| p.connected))
}

/// The starred account, or the first connected one.
fn favorite_of(inner: &Inner) -> Option<AccountId> {
    let connected = |id: &AccountId| inner.providers.get(id).is_some_and(|p| p.connected);
    inner
        .settings
        .starred()
        .filter(connected)
        .or_else(|| inner.settings.ids().into_iter().find(connected))
}

/// The highest alert per account in its current window, and when it fired (shown on the card).
fn last_alerts(marks: &[StoredMark]) -> HashMap<AccountId, LastAlert> {
    let mut latest: HashMap<AccountId, LastAlert> = HashMap::new();
    for m in marks.iter().filter(|m| m.level > 0) {
        let (Some(at), Some(id)) = (
            m.fired_at,
            m.key.split('/').next().and_then(AccountId::parse),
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
fn demo_snapshot(id: AccountId, budget: Option<f64>) -> UsageSnapshot {
    let provider = id.provider.as_str();
    let found = if id.is_added() {
        usaige_core::demo::demo_second_account(provider.into())
    } else {
        usaige_core::demo::demo_snapshots()
            .into_iter()
            .find(|s| s.provider == provider)
    };
    let mut s = found.unwrap_or_else(|| UsageSnapshot {
        provider: provider.into(),
        plan: None,
        account: None,
        meters: Vec::new(),
        fetched_at: now_unix(),
    });
    if id.provider.has_budget() {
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

/// The demo's accounts: two of Claude and two of OpenAI API, whatever the user has.
fn demo_accounts(settings: &mut Settings) {
    use ProviderId::{Anthropic, OpenaiApi};
    settings.metrics.clear();
    settings.names = [
        (Anthropic, "Personal".to_string()),
        (OpenaiApi, "Own".to_string()),
    ]
    .into();
    settings.accounts = vec![
        AddedAccount::new(AccountId::added(Anthropic, 1), "Work".into()),
        AddedAccount::new(AccountId::added(OpenaiApi, 1), "Client".into()),
    ];
    settings.favorite_account = None;
}
