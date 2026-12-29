//! "Open at login": starts Usaige hidden (`--hidden`, tray only) when the user logs in.
//!
//! - Windows: the value `Usaige` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (what Settings → Apps →
//!   Startup lists and can switch off).
//! - Linux: `~/.config/autostart/app.usaige.desktop` (XDG autostart; GNOME, KDE, Xfce, … and niri/sway through
//!   their session tools). An AppImage points at the AppImage file itself (`$APPIMAGE`), not its temporary mount;
//!   an unpacked one at its `AppRun`. When that file is gone (moved, renamed), the next start repairs the entry.
//!
//! The system's own setting is the truth: the switch reads it every time instead of keeping a copy.

use std::path::PathBuf;

/// The program to start at login.
fn program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(target_os = "linux")]
    let exe = {
        let env = |name| std::env::var_os(name).map(PathBuf::from);
        imp::outer_program(exe, env("APPIMAGE"), env("APPDIR"))
    };
    Some(exe)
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
    use std::path::{Path, PathBuf};

    /// What starts `exe`: the AppImage file, the `AppRun` of an unpacked AppImage, or `exe` itself.
    pub(super) fn outer_program(
        exe: PathBuf,
        appimage: Option<PathBuf>,
        mount: Option<PathBuf>,
    ) -> PathBuf {
        // Both variables are inherited, so they can be about another AppImage that started this Usaige.
        if let (Some(file), Some(mount)) = (appimage, mount) {
            if file.is_absolute() && mount.is_absolute() && exe.starts_with(&mount) {
                return file;
            }
        }
        app_run(&exe).unwrap_or(exe)
    }

    /// The `AppRun` next to the program of an unpacked AppImage. Without it the bundled WebKit doesn't start.
    fn app_run(exe: &Path) -> Option<PathBuf> {
        let folder = exe.ancestors().nth(3)?;
        let run = folder.join("AppRun");
        (exe == folder.join("usr/bin/usaige") && run.is_file()).then_some(run)
    }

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

    /// Points an entry that can't start Usaige any more at this copy. Returns the new program when it did.
    pub fn repair() -> Result<Option<PathBuf>, String> {
        let Some(entry) = entry().filter(|_| is_enabled()) else {
            return Ok(None);
        };
        let Some(program) = program().filter(|p| p.is_file()) else {
            return Ok(None);
        };
        let failed = |e| format!("Couldn't repair {}: {e}", entry.display());
        let text = std::fs::read_to_string(&entry).map_err(failed)?;
        let Some(text) = repaired(&text, &program) else {
            return Ok(None);
        };
        std::fs::write(&entry, text).map_err(failed)?;
        Ok(Some(program))
    }

    /// `text` starting `program`, when its own program is gone or is the inside of an unpacked AppImage. `None`: leave
    /// it alone; that includes a working entry for another copy and a command the user wrote.
    pub(super) fn repaired(text: &str, program: &Path) -> Option<String> {
        let line = text.lines().find(|l| l.starts_with("Exec="))?;
        let quoted = line.strip_prefix("Exec=\"")?.strip_suffix("\" --hidden")?;
        let old = PathBuf::from(unescape(&unescape(quoted)));
        let broken = old.is_absolute() && (!old.exists() || app_run(&old).is_some());
        broken.then(|| text.replacen(line, &exec(&program.to_string_lossy()), 1))
    }

    /// Takes one level of backslashes away.
    fn unescape(s: &str) -> String {
        let mut chars = s.chars();
        let mut out = String::new();
        while let Some(c) = chars.next() {
            out.extend(if c == '\\' { chars.next() } else { Some(c) });
        }
        out
    }

    /// The `Exec` line. It quotes the path as the Desktop Entry spec asks.
    fn exec(exe: &str) -> String {
        let quoted = exe
            .replace('\\', "\\\\\\\\")
            .replace('"', "\\\\\"")
            .replace('`', "\\\\`")
            .replace('$', "\\\\$");
        format!("Exec=\"{quoted}\" --hidden")
    }

    /// The `.desktop` file.
    pub(super) fn desktop_entry(exe: &str) -> String {
        let exec = exec(exe);
        format!(
            "[Desktop Entry]\nType=Application\nName=Usaige\nComment=AI usage in your tray\n\
             {exec}\nIcon=usaige\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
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

/// Linux: makes an entry whose program is gone start this copy, so that a moved or renamed AppImage opens at login again.
#[cfg(target_os = "linux")]
pub fn repair() {
    match imp::repair() {
        Ok(Some(program)) => log::info!("open at login: now starts {}", program.display()),
        Ok(None) => {}
        Err(e) => log::warn!("open at login: {e}"),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::imp::{desktop_entry, outer_program, repaired};
    use std::fs;
    use std::path::{Path, PathBuf};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("usaige-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Folder(path)
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry(path: &Path) -> String {
        desktop_entry(&path.to_string_lossy())
    }

    #[test]
    fn repairs_an_entry_whose_program_is_gone() {
        let t = Folder::new("autostart-gone");
        let new = t.file("Usaige.AppImage");
        let old = t.0.join("Usaige_92d0 $1`\"\\.AppImage");
        assert_eq!(repaired(&entry(&old), &new), Some(entry(&new)));
        // Everything else in the file stays.
        let edited = entry(&old) + "X-Mine=1\n";
        assert_eq!(repaired(&edited, &new), Some(entry(&new) + "X-Mine=1\n"));
    }

    #[test]
    fn leaves_other_entries_alone() {
        let t = Folder::new("autostart-other");
        let new = t.file("Usaige.AppImage");
        // Another copy that is still there, also with characters that are escaped.
        let other = t.file("Usaige $1`\"\\.AppImage");
        assert_eq!(repaired(&entry(&other), &new), None);
        assert_eq!(repaired("Exec=sh -c \"sleep 5; usaige\"\n", &new), None);
        assert_eq!(repaired("", &new), None);
    }

    #[test]
    fn an_unpacked_appimage_starts_through_apprun() {
        let t = Folder::new("autostart-unpacked");
        let exe = t.file("app/usr/bin/usaige");
        assert_eq!(outer_program(exe.clone(), None, None), exe, "no AppRun");
        let run = t.file("app/AppRun");
        assert_eq!(outer_program(exe.clone(), None, None), run);
        assert_eq!(repaired(&entry(&exe), &run), Some(entry(&run)));
        assert_eq!(repaired(&entry(&run), &run), None);
    }

    #[test]
    fn only_uses_its_own_appimage() {
        let (file, mount) = ("/home/me/A.AppImage", "/tmp/.mount_A");
        let program = |exe: &str| outer_program(exe.into(), Some(file.into()), Some(mount.into()));
        assert_eq!(program("/tmp/.mount_A/usr/bin/usaige"), Path::new(file));
        assert_eq!(program("/usr/bin/usaige"), Path::new("/usr/bin/usaige"));
    }

    #[test]
    fn desktop_entry_quotes_the_path() {
        let e = desktop_entry("/home/me/Apps/Usaige $1.AppImage");
        assert!(e.contains("Exec=\"/home/me/Apps/Usaige \\\\$1.AppImage\" --hidden\n"));
        assert!(e.starts_with("[Desktop Entry]\nType=Application\n"));
    }
}
