//! Usage alerts as system notifications (SPEC §3.5): 80 % silent, 95 % with the system sound when the user allows
//! it. Clicking one opens the providers window at that provider.
//!
//! Linux: the freedesktop Notifications service (GNOME, KDE, most notification daemons). Windows: a toast under
//! Usaige's app id (set on its Start menu shortcut by the installer).

use tauri::{AppHandle, Manager};
use usaige_core::alerts::UsageAlert;

use crate::model::ProviderId;

pub fn show(app: &AppHandle, alert: &UsageAlert, provider: ProviderId) {
    let app = app.clone();
    let alert = alert.clone();
    // Both libraries block (D-Bus, WinRT); the Linux one also waits for the click.
    std::thread::spawn(move || platform::show(app, alert, provider));
}

fn open(app: &AppHandle, provider: ProviderId) {
    let model = app.state::<std::sync::Arc<crate::app::Model>>();
    model.focus(provider);
    crate::show_window(app);
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use notify_rust::{Hint, Notification, Timeout};

    pub fn show(app: AppHandle, alert: UsageAlert, provider: ProviderId) {
        let mut n = Notification::new();
        n.appname("Usaige")
            .summary(&alert.title)
            .body(&alert.body)
            .icon("usaige")
            .hint(Hint::DesktopEntry("usaige".into()))
            .action("default", "Open Usaige")
            .timeout(Timeout::Default);
        if alert.sound {
            n.sound_name("message-new-instant");
        } else {
            n.hint(Hint::SuppressSound(true));
        }
        match n.show() {
            Ok(handle) => handle.wait_for_action(|action| {
                if action == "default" {
                    open(&app, provider);
                }
            }),
            Err(e) => log::warn!("Can't show the alert: {e}"),
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use tauri_winrt_notification::{Sound, Toast};

    pub fn show(app: AppHandle, alert: UsageAlert, provider: ProviderId) {
        let result = Toast::new(&app.config().identifier)
            .title(&alert.title)
            .text1(&alert.body)
            .sound(alert.sound.then_some(Sound::Default))
            .on_activated(move |_| {
                open(&app, provider);
                Ok(())
            })
            .show();
        if let Err(e) = result {
            log::warn!("Can't show the alert: {e}");
        }
    }
}
