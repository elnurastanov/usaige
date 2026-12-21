//! "Open at login": starts Usaige hidden (`--hidden`, tray only) when the user logs in.
//!
//! - Windows: the value `Usaige` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (what Settings → Apps →
//!   Startup lists and can switch off).
//! - Linux: `~/.config/autostart/app.usaige.desktop` (XDG autostart; GNOME, KDE, Xfce, … and niri/sway through
//!   their session tools). An AppImage points at the AppImage file itself (`$APPIMAGE`), not its temporary mount.
//!
//! The system's own setting is the truth: the switch reads it every time instead of keeping a copy.

use std::path::PathBuf;

/// The program to start at login.
fn program() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(appimage));
    }
    std::env::current_exe().ok()
}

#[cfg(windows)]
mod imp {
    use super::program;
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const NAME: &str = "Usaige";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_enabled() -> bool {
        let (key, name) = (wide(RUN), wide(NAME));
        let mut size: u32 = 0;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        status == 0
    }

    pub fn set(on: bool) -> Result<(), String> {
        let (key, name) = (wide(RUN), wide(NAME));
        let status = if on {
            let exe = program().ok_or("Can't find Usaige's own program file.")?;
            let command = wide(&format!("\"{}\" --hidden", exe.display()));
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    command.as_ptr().cast(),
                    (command.len() * 2) as u32,
                )
            }
        } else {
            match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
                2 => 0, // ERROR_FILE_NOT_FOUND: already off
                s => s,
            }
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!(
                "Windows didn't save the startup setting (error {status})."
            ))
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::program;
    use std::path::PathBuf;

    fn entry() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(config.join("autostart").join("app.usaige.desktop"))
    }

    pub fn is_enabled() -> bool {
        entry().is_some_and(|e| {
            std::fs::read_to_string(e).is_ok_and(|text| !text.contains("Hidden=true"))
        })
    }

    pub fn set(on: bool) -> Result<(), String> {
        let entry = entry().ok_or("Can't find your config folder ($HOME is not set).")?;
        if !on {
            return match std::fs::remove_file(&entry) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("Couldn't remove {}: {e}", entry.display()))
                }
                _ => Ok(()),
            };
        }
        let exe = program().ok_or("Can't find Usaige's own program file.")?;
        std::fs::create_dir_all(entry.parent().unwrap_or(&entry))
            .and_then(|_| std::fs::write(&entry, desktop_entry(&exe.to_string_lossy())))
            .map_err(|e| format!("Couldn't write {}: {e}", entry.display()))
    }

    /// The `.desktop` file. `Exec` quotes the path as the Desktop Entry spec asks.
    pub(super) fn desktop_entry(exe: &str) -> String {
        let quoted = exe
            .replace('\\', "\\\\\\\\")
            .replace('"', "\\\\\"")
            .replace('`', "\\\\`")
            .replace('$', "\\\\$");
        format!(
            "[Desktop Entry]\nType=Application\nName=Usaige\nComment=AI usage in your tray\n\
             Exec=\"{quoted}\" --hidden\nIcon=usaige\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        )
    }
}

/// Whether Usaige starts at login.
pub fn is_enabled() -> bool {
    imp::is_enabled()
}

/// Turns starting at login on or off. Err: a message for the user.
pub fn set(on: bool) -> Result<(), String> {
    imp::set(on)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn desktop_entry_quotes_the_path() {
        let e = super::imp::desktop_entry("/home/me/Apps/Usaige $1.AppImage");
        assert!(e.contains("Exec=\"/home/me/Apps/Usaige \\\\$1.AppImage\" --hidden\n"));
        assert!(e.starts_with("[Desktop Entry]\nType=Application\n"));
    }
}
