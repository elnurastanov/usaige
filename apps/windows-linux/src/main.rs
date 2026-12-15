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

use std::sync::Arc;

use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use app::Model;
use model::{ProviderId, View};

pub const MAIN_WINDOW: &str = "main";

type ModelState<'a> = State<'a, Arc<Model>>;

#[tauri::command]
fn get_state(model: ModelState) -> View {
    model.view()
}

#[tauri::command]
fn connect(id: ProviderId, model: ModelState) {
    model.connect(id);
}

#[tauri::command]
fn cancel_sign_in(id: ProviderId, model: ModelState) {
    model.cancel_sign_in(id);
}

#[tauri::command]
async fn disconnect(id: ProviderId, model: ModelState<'_>) -> Result<(), ()> {
    model.inner().clone().disconnect(id).await;
    Ok(())
}

#[tauri::command]
async fn refresh_all(model: ModelState<'_>) -> Result<(), ()> {
    model.inner().clone().refresh_all().await;
    Ok(())
}

#[tauri::command]
fn set_favorite(id: ProviderId, model: ModelState) {
    model.set_favorite(id);
}

#[tauri::command]
fn set_collapsed(id: ProviderId, collapsed: bool, model: ModelState) {
    model.set_collapsed(id, collapsed);
}

#[tauri::command]
fn set_show_in_tray(show: bool, model: ModelState) {
    model.set_show_in_tray(show);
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

/// Opens the providers window (the popover's empty state links to it).
#[tauri::command]
fn open_window(app: AppHandle) {
    popover::hide(&app);
    show_window(&app);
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
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    tauri::Builder::default()
        // Starting Usaige again shows the running copy's window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            get_state,
            connect,
            cancel_sign_in,
            disconnect,
            refresh_all,
            set_favorite,
            set_collapsed,
            set_show_in_tray,
            hide_popover,
            resize_popover,
            popover_style,
            open_window,
        ])
        .setup(move |app| {
            let model = Model::new(app.handle().clone());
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
