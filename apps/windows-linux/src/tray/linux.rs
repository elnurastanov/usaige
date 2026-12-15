//! Linux tray: Usaige's own StatusNotifierItem (KDE, GNOME with the AppIndicator extension, waybar, quickshell, …).
//! Left click toggles the popover, middle click opens the window, right click shows the menu (the tray host draws
//! it from the item's D-Bus menu).

use std::sync::Mutex;

use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem, ToolTip, TrayMethods};
use tauri::AppHandle;

use super::{
    app_icon_png, icon_and_tooltip, menu_lines, refresh_enabled, refresh_text, Look, SIZE,
};
use crate::model::{now_unix, View};
use crate::popover::{self, Anchor};

struct Tray {
    app: AppHandle,
    view: View,
}

/// The running tray item; `None` while "Show in tray" is off or no tray host was found.
static HANDLE: Mutex<Option<ksni::Handle<Tray>>> = Mutex::new(None);
/// Serializes starting and stopping the item.
static SWITCH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn create(app: &AppHandle, view: &View) {
    update(app, view);
}

pub fn update(app: &AppHandle, view: &View) {
    let (app, view) = (app.clone(), view.clone());
    tauri::async_runtime::spawn(async move {
        let _guard = SWITCH.lock().await;
        let running = HANDLE.lock().unwrap().clone();
        match (running, view.show_in_tray) {
            (Some(handle), true) => {
                handle.update(|t| t.view = view).await;
            }
            (Some(handle), false) => {
                *HANDLE.lock().unwrap() = None;
                handle.shutdown().await;
            }
            (None, true) => match (Tray { app, view }).spawn().await {
                Ok(handle) => *HANDLE.lock().unwrap() = Some(handle),
                Err(e) => log::warn!("No tray: {e}"),
            },
            (None, false) => {}
        }
    });
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "usaige".into()
    }

    fn title(&self) -> String {
        "Usaige".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let Some((ring, _)) = icon_and_tooltip(&self.view) else {
            return vec![icon(SIZE, &app_icon_rgba())];
        };
        // Several sizes, so the host picks one instead of scaling (and blurring) a single image.
        [16, 22, 24, 32, 48, 64]
            .into_iter()
            .map(|size| icon(size, &ring.draw(size, &Look::PANEL)))
            .collect()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: icon_and_tooltip(&self.view)
                .map(|(_, tip)| tip)
                .unwrap_or_else(|| "Usaige".into()),
            ..Default::default()
        }
    }

    fn activate(&mut self, x: i32, y: i32) {
        popover::toggle(&self.app, Anchor::Point { x, y });
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        crate::show_window(&self.app);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let (_, texts) = menu_lines(&self.view, now_unix());
        let mut items: Vec<MenuItem<Self>> = texts
            .into_iter()
            .map(|label| {
                StandardItem {
                    label,
                    enabled: false,
                    ..Default::default()
                }
                .into()
            })
            .collect();
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: refresh_text(&self.view).into(),
                enabled: refresh_enabled(&self.view),
                activate: Box::new(|t: &mut Self| crate::refresh_in_background(&t.app)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Open Usaige".into(),
                activate: Box::new(|t: &mut Self| crate::show_window(&t.app)),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit Usaige".into(),
                activate: Box::new(|t: &mut Self| t.app.exit(0)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

/// RGBA → ARGB32 in network byte order, as StatusNotifierItem wants it.
fn icon(size: usize, rgba: &[u8]) -> Icon {
    Icon {
        width: size as i32,
        height: size as i32,
        data: argb(rgba),
    }
}

fn argb(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| [a, r, g, b])
        .collect()
}

fn app_icon_rgba() -> Vec<u8> {
    tauri::image::Image::from_bytes(app_icon_png())
        .map(|i| i.rgba().to_vec())
        .unwrap_or_else(|_| vec![0; SIZE * SIZE * 4])
}
