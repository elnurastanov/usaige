//! Everything the window and the tray show, and the actions behind their buttons.
//!
//! State lives behind a mutex that is never held across an `await`. Every change is pushed to the window
//! (`state` event) and the tray.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};

use crate::model::{now_unix, ProviderId, ProviderState, StoredUsage, View};
use crate::providers;
use crate::support::store::{self, Settings, UsageFile};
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
}

pub struct Model {
    app: AppHandle,
    inner: Mutex<Inner>,
    sign_ins: Mutex<HashMap<ProviderId, JoinHandle<()>>>,
}

impl Model {
    /// Loads the last state from disk. Cursor also needs Usaige's key in the secret store (checked in `start`).
    pub fn new(app: AppHandle) -> Arc<Self> {
        let settings = store::load_settings();
        let saved = store::load_usage();
        let providers = ProviderId::ALL
            .iter()
            .map(|&id| {
                let connected = settings.connected.get(&id).copied().unwrap_or(false);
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
            }),
            sign_ins: Mutex::new(HashMap::new()),
        })
    }

    /// Checks stored keys, refreshes now and every 5 minutes, and redraws the tray every minute (the ring shows
    /// the time left until the reset, so it moves even when usage doesn't).
    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            for id in ProviderId::ALL {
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
                    }
                })
                .collect(),
            last_refresh: inner.last_refresh,
            refreshing: inner.refreshing,
            show_in_tray: inner.settings.show_in_tray,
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
        // Registered before the task can finish: it removes itself under the same lock.
        let task = tauri::async_runtime::spawn(async move {
            let result = tokio::time::timeout(SIGN_IN_TIMEOUT, providers::sign_in(id, &me.app))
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
        providers::sign_out(id).await;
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
        self.save_settings();
        self.persist();
        self.notify();
    }

    pub fn set_collapsed(&self, id: ProviderId, collapsed: bool) {
        self.lock().settings.collapsed.insert(id, collapsed);
        self.save_settings();
        self.notify();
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
    }

    // MARK: Internals

    async fn refresh(self: &Arc<Self>, id: ProviderId) {
        self.update(id, |p| p.busy = true);
        self.notify();
        match providers::fetch(id).await {
            Ok(snapshot) => self.update(id, |p| {
                p.busy = false;
                p.error = None;
                p.usage = Some(StoredUsage::from_snapshot(snapshot, id));
            }),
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
        self.notify();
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
            inner.settings.connected.insert(id, connected);
            if let Some(p) = inner.providers.get_mut(&id) {
                p.connected = connected;
            }
        }
        self.save_settings();
    }

    fn save_settings(&self) {
        let settings = self.lock().settings.clone();
        store::save_settings(&settings);
    }

    /// Writes the last usage so the next launch can show it right away.
    fn persist(&self) {
        let file = {
            let inner = self.lock();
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
