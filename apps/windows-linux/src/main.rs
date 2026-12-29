//! Usaige for Windows and Linux: a tray app on the shared Rust core (`usaige-core`).
//!
//! Usaige keeps running in the background: closing the window only hides it, the tray item and the 5-minute
//! refresh keep working, and starting Usaige again (or Open Usaige in the tray menu) shows the window.

// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
#[cfg(target_os = "linux")]
mod blur;
mod model;
mod popover;
mod providers;
mod support;
mod tray;
mod updater;

use std::sync::Arc;

use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use app::Model;
use model::{AccountId, ProviderId, View};

pub const MAIN_WINDOW: &str = "main";

type ModelState<'a> = State<'a, Arc<Model>>;

#[tauri::command]
fn get_state(model: ModelState) -> View {
    model.view()
}

#[tauri::command]
fn connect(id: AccountId, model: ModelState) {
    model.connect(id);
}

/// Connects with a pasted key (Claude API, OpenAI API, OpenRouter, Copilot). Err: the text to show by the field.
#[tauri::command]
async fn connect_key(
    id: AccountId,
    key: String,
    budget_cents: Option<f64>,
    model: ModelState<'_>,
) -> Result<(), String> {
    model
        .inner()
        .clone()
        .connect_key(id, key, budget_cents)
        .await
}

#[tauri::command]
async fn set_budget(id: AccountId, cents: Option<f64>, model: ModelState<'_>) -> Result<(), ()> {
    model.inner().clone().set_budget(id, cents).await;
    Ok(())
}

#[tauri::command]
fn set_alerts(on: bool, model: ModelState) {
    model.set_alerts(on);
}

#[tauri::command]
fn set_alert_sound(on: bool, model: ModelState) {
    model.set_alert_sound(on);
}

#[tauri::command]
fn set_provider_alerts(id: AccountId, on: bool, model: ModelState) {
    model.set_provider_alerts(id, on);
}

/// Adds another account of a provider. Waits for the sign-in in the browser; `cancel_add` stops it.
#[tauri::command]
async fn add_account(
    provider: ProviderId,
    name: String,
    key: Option<String>,
    budget_cents: Option<f64>,
    model: ModelState<'_>,
) -> Result<(), app::AddProblem> {
    model
        .inner()
        .clone()
        .add_account(provider, name, key, budget_cents)
        .await
}

#[tauri::command]
fn cancel_add(model: ModelState) {
    model.cancel_add();
}

/// Why a name can't be used (another account of the provider has it), or null.
#[tauri::command]
fn name_problem(
    provider: ProviderId,
    name: String,
    except: Option<AccountId>,
    model: ModelState,
) -> Option<String> {
    model.name_problem(provider, &name, except)
}

#[tauri::command]
fn set_name(id: AccountId, name: String, model: ModelState) -> Result<(), String> {
    model.set_name(id, name)
}

/// The main metric; null goes back to Automatic.
#[tauri::command]
fn set_metric(id: AccountId, meter: Option<String>, model: ModelState) {
    model.set_metric(id, meter);
}

/// The window scrolled to the card it was asked to show.
#[tauri::command]
fn take_focus(model: ModelState) {
    model.take_focus();
}

#[tauri::command]
fn cancel_sign_in(id: AccountId, model: ModelState) {
    model.cancel_sign_in(id);
}

#[tauri::command]
async fn disconnect(id: AccountId, model: ModelState<'_>) -> Result<(), ()> {
    model.inner().clone().disconnect(id).await;
    Ok(())
}

#[tauri::command]
async fn refresh_all(model: ModelState<'_>) -> Result<(), ()> {
    model.inner().clone().refresh_all().await;
    Ok(())
}

#[tauri::command]
fn set_favorite(id: AccountId, model: ModelState) {
    model.set_favorite(id);
}

#[tauri::command]
fn set_collapsed(id: AccountId, collapsed: bool, model: ModelState) {
    model.set_collapsed(id, collapsed);
}

#[tauri::command]
fn set_show_in_tray(show: bool, model: ModelState) {
    model.set_show_in_tray(show);
}

#[tauri::command]
fn set_open_at_login(on: bool, model: ModelState) -> Result<(), String> {
    model.set_open_at_login(on)
}

#[tauri::command]
fn set_check_updates(on: bool, model: ModelState) {
    model.inner().set_check_updates(on);
}

#[tauri::command]
async fn check_updates_now(model: ModelState<'_>) -> Result<(), ()> {
    model.inner().check_for_update(true).await;
    Ok(())
}

#[tauri::command]
fn open_update(model: ModelState) {
    model.open_update();
}

/// "Update now" and "Try again": downloads the update and checks it.
#[tauri::command]
fn download_update(model: ModelState) {
    model.inner().download_update();
}

#[tauri::command]
fn cancel_update(model: ModelState) {
    model.cancel_update();
}

/// "Restart to update".
#[tauri::command]
async fn install_update(model: ModelState<'_>) -> Result<(), ()> {
    model.inner().install_update().await;
    Ok(())
}

#[tauri::command]
fn hide_popover(app: AppHandle) {
    popover::hide(&app);
}

#[tauri::command]
fn resize_popover(height: f64, app: AppHandle) {
    popover::resize(&app, height);
}

#[tauri::command]
fn popover_style(app: AppHandle) -> popover::Style {
    popover::style(&app)
}

/// Opens the providers window (the popover's empty state and its rows link to it), at `account` when given.
#[tauri::command]
fn open_window(account: Option<AccountId>, app: AppHandle, model: ModelState) {
    popover::hide(&app);
    if let Some(id) = account {
        model.focus(id);
    }
    show_window(&app);
}

/// What a click on the update's line in the tray menu does (GNOME).
#[cfg(target_os = "linux")]
pub fn update_from_menu(app: &AppHandle, stage: model::UpdateStage) {
    use model::UpdateStage;
    let model = app.state::<Arc<Model>>().inner().clone();
    match stage {
        UpdateStage::Available | UpdateStage::Failed { .. } => {
            // From a tokio task: the menu runs on the tray's own thread.
            tauri::async_runtime::spawn(async move { model.download_update() });
        }
        UpdateStage::Page => model.open_update(),
        UpdateStage::Ready => {
            tauri::async_runtime::spawn(async move { model.install_update().await });
        }
        UpdateStage::Downloading { .. } | UpdateStage::Installing => {}
    }
}

/// Refreshes every connected provider without waiting (tray menu).
pub fn refresh_in_background(app: &AppHandle) {
    let model = app.state::<Arc<Model>>().inner().clone();
    tauri::async_runtime::spawn(async move { model.refresh_all().await });
}

/// Shows the providers window (creating it if needed) and brings it to the front.
pub fn show_window(app: &AppHandle) {
    let window = match app.get_webview_window(MAIN_WINDOW) {
        Some(w) => w,
        None => match create_window(app) {
            Ok(w) => w,
            Err(e) => {
                log::error!("Can't open the window: {e}");
                return;
            }
        },
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn create_window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Usaige")
        .inner_size(560.0, 640.0)
        .min_inner_size(440.0, 420.0)
        .center()
        .build()
}

fn main() {
    support::logfile::init();
    // `--hidden`: started at login (support::autostart), tray only.
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    // Sample data for every provider, nothing fetched or saved (SPEC §10). Debug builds only.
    let demo = cfg!(debug_assertions)
        && (std::env::args().any(|a| a == "--demo")
            || std::env::var("USAIGE_DEMO").is_ok_and(|v| v == "1"));
    tauri::Builder::default()
        // Starting Usaige again shows the running copy's window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            get_state,
            connect,
            connect_key,
            add_account,
            cancel_add,
            name_problem,
            set_name,
            set_metric,
            set_budget,
            set_alerts,
            set_alert_sound,
            set_provider_alerts,
            take_focus,
            cancel_sign_in,
            disconnect,
            refresh_all,
            set_favorite,
            set_collapsed,
            set_show_in_tray,
            set_open_at_login,
            set_check_updates,
            check_updates_now,
            open_update,
            download_update,
            cancel_update,
            install_update,
            hide_popover,
            resize_popover,
            popover_style,
            open_window,
        ])
        .setup(move |app| {
            // Not from a debug build: it would make login start the build folder's copy.
            #[cfg(target_os = "linux")]
            if !demo && !cfg!(debug_assertions) {
                support::autostart::repair();
            }
            let model = Model::new(app.handle().clone(), demo);
            app.manage(model.clone());
            tray::create(app.handle(), &model.view())?;
            if !start_hidden {
                show_window(app.handle());
            }
            model.start();
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Keep running in the tray when the window closes.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Focused(false) if window.label() == popover::POPOVER => {
                if let Some(w) = window.app_handle().get_webview_window(popover::POPOVER) {
                    popover::blurred(&w);
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("Usaige failed to start")
        .run(|_app, event| {
            // No windows left must not quit the app; only Quit Usaige does.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
