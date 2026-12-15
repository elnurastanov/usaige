//! Windows tray: Tauri's tray icon. Left click toggles the popover above the icon, right click opens the menu.

use std::sync::Mutex;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

use super::{app_icon_png, icon_and_tooltip, menu_lines, refresh_enabled, refresh_text, Look};
use crate::model::{now_unix, View};
use crate::popover::{self, Anchor};
use crate::support::win32;

const TRAY: &str = "main";

/// Menu items whose text changes every minute (countdowns), kept so the menu can be updated in place instead of
/// rebuilt; a rebuilt menu would close while the user is reading it.
struct MenuState {
    /// The menu's shape: rebuilt only when this changes.
    shape: Vec<String>,
    lines: Vec<MenuItem<Wry>>,
    refresh: MenuItem<Wry>,
}

static MENU: Mutex<Option<MenuState>> = Mutex::new(None);

pub fn create(app: &AppHandle, view: &View) -> tauri::Result<()> {
    let menu = build_menu(app, view)?;
    TrayIconBuilder::with_id(TRAY)
        .icon(app_icon())
        .tooltip("Usaige")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => crate::show_window(app),
            "refresh" => crate::refresh_in_background(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let scale = 1.0;
                let position = rect.position.to_physical::<i32>(scale);
                let size = rect.size.to_physical::<u32>(scale);
                popover::toggle(
                    tray.app_handle(),
                    Anchor::Icon {
                        x: position.x,
                        y: position.y,
                        width: size.width as i32,
                        height: size.height as i32,
                    },
                );
            }
        })
        .build(app)?;
    apply(app, view);
    Ok(())
}

/// Redraws the tray item. Callable from any thread: the work runs on the main thread, where the tray and menu
/// live. (Tray calls from other threads wait for the main thread, which may itself be running a command that
/// updates the tray; running everything there keeps the two from waiting on each other.)
pub fn update(app: &AppHandle, view: &View) {
    let (handle, view) = (app.clone(), view.clone());
    let _ = app.run_on_main_thread(move || apply(&handle, &view));
}

fn apply(app: &AppHandle, view: &View) {
    let Some(tray) = app.tray_by_id(TRAY) else {
        return;
    };
    let _ = tray.set_visible(view.show_in_tray);
    match icon_and_tooltip(view) {
        Some((ring, tip)) => {
            // Drawn at the taskbar's icon size and in its colours; asked again at every redraw (each minute), so
            // scaling and light/dark changes show up.
            let size = win32::tray_icon_size();
            let rgba = ring.draw(size, &Look::taskbar(win32::light_taskbar()));
            let _ = tray.set_icon(Some(Image::new_owned(rgba, size as u32, size as u32)));
            let _ = tray.set_tooltip(Some(tip));
        }
        None => {
            let _ = tray.set_icon(Some(app_icon()));
            let _ = tray.set_tooltip(Some("Usaige"));
        }
    }

    let (shape, texts) = menu_lines(view, now_unix());
    let state = MENU.lock().unwrap();
    match state.as_ref() {
        Some(s) if s.shape == shape => {
            for (item, text) in s.lines.iter().zip(&texts) {
                let _ = item.set_text(text);
            }
            let _ = s.refresh.set_text(refresh_text(view));
            let _ = s.refresh.set_enabled(refresh_enabled(view));
        }
        _ => {
            drop(state);
            if let Ok(menu) = build_menu(app, view) {
                let _ = tray.set_menu(Some(menu));
            }
        }
    }
}

fn build_menu(app: &AppHandle, view: &View) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let (shape, texts) = menu_lines(view, now_unix());
    let mut lines = Vec::new();
    for text in &texts {
        let item = MenuItem::new(app, text, false, None::<&str>)?;
        menu.append(&item)?;
        lines.push(item);
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let refresh = MenuItem::with_id(
        app,
        "refresh",
        refresh_text(view),
        refresh_enabled(view),
        None::<&str>,
    )?;
    menu.append(&refresh)?;
    menu.append(&MenuItem::with_id(
        app,
        "open",
        "Open Usaige",
        true,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        "Quit Usaige",
        true,
        None::<&str>,
    )?)?;
    *MENU.lock().unwrap() = Some(MenuState {
        shape,
        lines,
        refresh,
    });
    Ok(menu)
}

fn app_icon() -> Image<'static> {
    Image::from_bytes(app_icon_png()).expect("bundled tray icon")
}
