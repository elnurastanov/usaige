//! Linux tray: Usaige's own StatusNotifierItem (KDE, GNOME with the AppIndicator extension, waybar, quickshell, …).
//! Left click toggles the popover, middle click opens the window, right click shows the menu (the tray host draws
//! it from the item's D-Bus menu): Open Usaige and Quit Usaige, and on GNOME the usage too (`usage_in_menu`).

use std::sync::Mutex;

use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem, ToolTip, TrayMethods};
use tauri::AppHandle;

use super::{app_icon_png, icon_and_tooltip, Look, SIZE};
use crate::model::{self, now_unix, UpdateProblem, UpdateStage, View};
use crate::popover::{self, Anchor};

struct Tray {
    app: AppHandle,
    view: View,
    /// See `usage_in_menu`.
    usage_in_menu: bool,
}

/// Whether the menu lists the usage: on GNOME only. Its tray (the AppIndicator extension) opens the menu on a left
/// click as well, and only a double click reaches the popover, which GNOME then puts in the middle of the screen; so
/// there the menu is where the usage is. Elsewhere a left click opens the popover by the icon, and the menu has only
/// Open Usaige and Quit Usaige.
fn usage_in_menu() -> bool {
    is_gnome(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
}

/// `XDG_CURRENT_DESKTOP` is a `:`-separated list, e.g. `ubuntu:GNOME` on Ubuntu.
fn is_gnome(desktop: Option<&str>) -> bool {
    desktop.is_some_and(|d| d.split(':').any(|name| name.eq_ignore_ascii_case("gnome")))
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
            (None, true) => match (Tray {
                app,
                view,
                usage_in_menu: usage_in_menu(),
            })
            .spawn()
            .await
            {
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
        let tip = icon_and_tooltip(&self.view).map_or_else(|| "Usaige".into(), |(_, tip)| tip);
        let (title, description) = tip.split_once('\n').unwrap_or((&tip, ""));
        ToolTip {
            title: title.into(),
            description: description.into(),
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
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        if self.usage_in_menu {
            let lines = usage_lines(&self.view, now_unix());
            items.extend(lines.into_iter().map(|label| {
                StandardItem {
                    label,
                    enabled: false,
                    ..Default::default()
                }
                .into()
            }));
            items.push(MenuItem::Separator);
            if let Some(update) = &self.view.update {
                let stage = update.stage;
                items.push(
                    StandardItem {
                        label: update_line(&update.version, stage),
                        enabled: !matches!(
                            stage,
                            UpdateStage::Downloading { .. } | UpdateStage::Installing
                        ),
                        activate: Box::new(move |t: &mut Self| {
                            crate::update_from_menu(&t.app, stage)
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            let refreshing = self.view.refreshing;
            items.push(
                StandardItem {
                    label: if refreshing {
                        "Refreshing…"
                    } else {
                        "Refresh now"
                    }
                    .into(),
                    enabled: !refreshing && self.view.providers.iter().any(|p| p.connected),
                    activate: Box::new(|t: &mut Self| crate::refresh_in_background(&t.app)),
                    ..Default::default()
                }
                .into(),
            );
        }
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

/// The menu line of a newer release; a click does what it says.
fn update_line(version: &str, stage: UpdateStage) -> String {
    match stage {
        UpdateStage::Available => format!("Update to Usaige {version}"),
        UpdateStage::Page => format!("Usaige {version} is available"),
        UpdateStage::Downloading { .. } => format!("Downloading Usaige {version}…"),
        UpdateStage::Ready => format!("Restart to update to {version}"),
        UpdateStage::Installing => format!("Installing Usaige {version}…"),
        UpdateStage::Failed { problem } => match problem {
            UpdateProblem::Stopped => "Download stopped: try again".into(),
            UpdateProblem::Unsafe => "Update failed the safety check: try again".into(),
            UpdateProblem::NotInstalled => format!("Couldn't install {version}: try again"),
        },
    }
}

/// The usage lines (disabled items): per connected provider, favorite first, a header and one line per meter.
fn usage_lines(view: &View, now: i64) -> Vec<String> {
    let providers = view.connected_favorite_first();
    if providers.is_empty() {
        return vec!["No providers connected: open Usaige and click Connect".into()];
    }
    let mut lines = Vec::new();
    for p in providers {
        let mut header = p.title.clone();
        if let Some(plan) = p.usage.as_ref().and_then(|u| u.plan.as_ref()) {
            header.push_str(&format!(" · {plan}"));
        }
        lines.push(header);
        for m in p.ordered_meters() {
            lines.push(format!("    {}: {}", m.label, model::meter_summary(m, now)));
        }
        if let Some(error) = &p.error {
            lines.push(format!("    ⚠ {}", shorten(error, 70)));
        }
    }
    lines
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max).collect::<String>())
    } else {
        text.to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_desktops() {
        for desktop in ["GNOME", "ubuntu:GNOME", "GNOME-Classic:GNOME", "gnome"] {
            assert!(is_gnome(Some(desktop)), "{desktop}");
        }
        for desktop in [
            "KDE",
            "niri",
            "Hyprland",
            "X-Cinnamon",
            "GNOME-Flashback",
            "",
        ] {
            assert!(!is_gnome(Some(desktop)), "{desktop}");
        }
        assert!(!is_gnome(None));
    }

    #[test]
    fn long_errors_are_shortened() {
        assert_eq!(shorten("abc", 5), "abc");
        assert_eq!(shorten("abcdef", 3), "abc…");
    }
}
