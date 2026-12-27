//! Installs an update: finds out how this copy of Usaige was installed, downloads the matching file of the release,
//! has the core check its signature, and puts it in place. `app.rs` decides when: downloading and installing are two
//! separate clicks, and nothing here runs on its own.
//!
//! - Windows: the installer, in passive mode. It needs no administrator and starts Usaige again.
//! - Linux .deb and .rpm: the system's package manager through `pkexec`, whose window asks for the password. Usaige
//!   never sees it.
//! - Linux AppImage: the file is replaced where it is, keeping its name. A copy that `install.sh` unpacked gets the new
//!   folder instead.
//!
//! Any other copy (built from source, another package, a folder the user can't write to) can't update itself.

use std::io::{self, Read};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use usaige_core::update::{built_in_keys, update_download, update_files, update_verify_reader};
use usaige_core::{UpdateDownload, UpdatePackage};

use crate::support::http::{self, DownloadError};
use crate::support::store;

/// How this copy was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    #[cfg(windows)]
    Installer,
    #[cfg(target_os = "linux")]
    Package(linux::Manager),
    /// The AppImage file.
    #[cfg(target_os = "linux")]
    AppImage(PathBuf),
    /// The folder of an unpacked AppImage.
    #[cfg(target_os = "linux")]
    Unpacked(PathBuf),
}

impl Installed {
    /// `None` when this copy can't update itself. Runs programs and touches the disk: not for the main thread.
    pub fn detect() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        #[cfg(windows)]
        // The installer puts its uninstaller next to the app; a copy built from source has none.
        return exe
            .with_file_name("uninstall.exe")
            .is_file()
            .then_some(Installed::Installer);
        #[cfg(target_os = "linux")]
        return linux::detect(&exe);
    }

    fn package(&self) -> UpdatePackage {
        match self {
            #[cfg(windows)]
            Installed::Installer => UpdatePackage::WindowsExe,
            #[cfg(target_os = "linux")]
            Installed::Package(linux::Manager::Apt) => UpdatePackage::LinuxDeb,
            #[cfg(target_os = "linux")]
            Installed::Package(_) => UpdatePackage::LinuxRpm,
            #[cfg(target_os = "linux")]
            Installed::AppImage(_) | Installed::Unpacked(_) => UpdatePackage::LinuxAppImage,
        }
    }

    pub fn needs_password(&self) -> bool {
        #[cfg(target_os = "linux")]
        return matches!(self, Installed::Package(_));
        #[cfg(windows)]
        return false;
    }

    /// The file that updates this copy to `version`; `None` when this build has no key to check it with.
    pub fn download(&self, version: &str) -> Option<UpdateDownload> {
        match test_release() {
            Some(test) => update_files(&test.releases, version, self.package()),
            None => update_download(version.into(), self.package()),
        }
    }
}

/// Debug builds can try an update without a real release:
/// `USAIGE_UPDATE_TEST="9.9.9 http://127.0.0.1:8000 <public key>"` offers that version from that server, which has
/// `v9.9.9/Usaige.AppImage` and `v9.9.9/Usaige.minisig`. Release builds ignore it.
pub struct TestRelease {
    pub version: String,
    releases: String,
    key: String,
}

pub fn test_release() -> Option<TestRelease> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let text = std::env::var("USAIGE_UPDATE_TEST").ok()?;
    let mut parts = text.split_whitespace().map(str::to_string);
    Some(TestRelease {
        version: parts.next()?,
        releases: parts.next()?,
        key: parts.next()?,
    })
}

/// A downloaded installer whose signature was right.
#[derive(Debug, Clone)]
pub struct Downloaded {
    pub path: PathBuf,
    signature: String,
    from: UpdateDownload,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    /// The release has no signed file for this copy.
    Missing,
    Stopped(String),
    Unsafe(String),
    NotInstalled(String),
    /// The user closed the password window.
    #[cfg_attr(windows, allow(dead_code))]
    Dismissed,
}

/// Where downloads wait for the user's second click. Only one is kept.
fn folder() -> PathBuf {
    #[cfg(windows)]
    return store::dir().join("update");
    #[cfg(not(windows))]
    return dirs::cache_dir()
        .map(|d| d.join("usaige"))
        .unwrap_or_else(store::dir)
        .join("update");
}

/// Deletes what earlier updates left behind.
pub fn clean_up(installed: Option<&Installed>) {
    let _ = std::fs::remove_dir_all(folder());
    #[cfg(target_os = "linux")]
    if let Some(installed) = installed {
        linux::clean_up(installed);
    }
    #[cfg(windows)]
    let _ = installed;
}

/// Downloads the file and checks its signature.
pub async fn fetch(
    from: UpdateDownload,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<Downloaded, Problem> {
    let problem = |e: DownloadError| match e {
        DownloadError::Missing => Problem::Missing,
        DownloadError::Failed(why) => Problem::Stopped(why),
    };
    let disk = |e: io::Error| Problem::Stopped(e.to_string());
    // The signature first: a release without one isn't worth downloading.
    let mut signature = Vec::new();
    http::download(&from.signature_url, 64 * 1024, &mut signature, |_, _| {})
        .await
        .map_err(problem)?;
    let signature = String::from_utf8(signature)
        .map_err(|_| Problem::Unsafe("the signature isn't text".into()))?;

    let folder = folder();
    let _ = std::fs::remove_dir_all(&folder);
    store::create_private_dir(&folder).map_err(disk)?;
    let path = folder.join(&from.file_name);
    let mut file = std::fs::File::create(&path).map_err(disk)?;
    http::download(&from.url, from.max_bytes, &mut file, progress)
        .await
        .map_err(problem)?;
    file.sync_all().map_err(disk)?;
    drop(file);

    let downloaded = Downloaded {
        path,
        signature,
        from,
    };
    let checked = downloaded.clone();
    tauri::async_runtime::spawn_blocking(move || checked.verify())
        .await
        .map_err(|e| Problem::Stopped(e.to_string()))??;
    Ok(downloaded)
}

impl Downloaded {
    /// Checks the file on disk and returns its SHA-256. A file that fails is deleted.
    fn verify(&self) -> Result<String, Problem> {
        let test = test_release();
        let keys: Vec<&str> = match &test {
            Some(test) => vec![&test.key],
            None => built_in_keys().collect(),
        };
        self.verify_with(&keys)
    }

    fn verify_with(&self, keys: &[&str]) -> Result<String, Problem> {
        let mut file = Hashing {
            file: std::fs::File::open(&self.path)
                .map_err(|e| Problem::Unsafe(format!("can't read the download: {e}")))?,
            hash: Sha256::new(),
        };
        match update_verify_reader(&mut file, &self.signature, &self.from, keys.iter().copied()) {
            Ok(()) => Ok(file
                .hash
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()),
            Err(e) => {
                let _ = std::fs::remove_file(&self.path);
                Err(Problem::Unsafe(e.to_string()))
            }
        }
    }

    /// Puts the update in place. Usaige must quit right after `Ok`, and `Restart` starts the new version.
    pub fn install(&self, installed: &Installed) -> Result<Restart, Problem> {
        // Again: it may have been waiting on the disk for days.
        let sha256 = self.verify()?;
        #[cfg(windows)]
        {
            let _ = (installed, sha256);
            // Passive: a progress window without questions. The installer waits for nothing and closes a Usaige that is
            // still running; /R starts the new one.
            std::process::Command::new(&self.path)
                .args(["/P", "/UPDATE", "/R"])
                .spawn()
                .map_err(|e| Problem::NotInstalled(e.to_string()))?;
            Ok(Restart(None))
        }
        #[cfg(target_os = "linux")]
        linux::install(self, installed, &sha256).map(|program| Restart(Some(program)))
    }
}

/// Reads a file and hashes what was read, so the checksum is of exactly the bytes whose signature was checked.
struct Hashing<R> {
    file: R,
    hash: Sha256,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buffer)?;
        self.hash.update(&buffer[..n]);
        Ok(n)
    }
}

/// The program to start once this Usaige has quit; `None` when the installer does it.
pub struct Restart(Option<PathBuf>);

impl Restart {
    /// Call right before quitting. Waits for this Usaige to be gone first: a second copy would only show its window.
    pub fn schedule(self) {
        #[cfg(target_os = "linux")]
        if let Some(program) = self.0 {
            linux::start_after_exit(&program);
        }
        #[cfg(windows)]
        let _ = self.0;
    }
}

#[cfg(target_os = "linux")]
pub mod linux {
    use std::ffi::{OsStr, OsString};
    use std::fs;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Manager {
        Apt,
        Dnf,
        Zypper,
    }

    /// A command with the environment Usaige was started in: without what the AppImage's start-up code set for this
    /// version. Left in, the new version would look for themes and modules in the old one's folder.
    fn command(program: &Path) -> Command {
        let mut command = Command::new(program);
        if let Some(mount) = std::env::var_os("APPDIR").filter(|d| !d.is_empty()) {
            for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "GTK_THEME"] {
                command.env_remove(name);
            }
            for (name, value) in std::env::vars_os() {
                match without_folder(&value, Path::new(&mount)) {
                    Some(rest) if rest.is_empty() => command.env_remove(name),
                    Some(rest) => command.env(name, rest),
                    None => &mut command,
                };
            }
        }
        command
    }

    /// A `:`-separated list without the paths inside `folder`; `None` when it has none.
    pub(super) fn without_folder(list: &OsStr, folder: &Path) -> Option<OsString> {
        let all: Vec<PathBuf> = std::env::split_paths(list).collect();
        let rest: Vec<&PathBuf> = all.iter().filter(|p| !p.starts_with(folder)).collect();
        (rest.len() < all.len()).then(|| std::env::join_paths(rest).unwrap_or_default())
    }

    pub fn detect(exe: &Path) -> Option<Installed> {
        let env = |name| std::env::var_os(name).map(PathBuf::from);
        if let Some(found) = appimage(exe, env("APPIMAGE"), env("APPDIR")) {
            return Some(found);
        }
        if exe != Path::new("/usr/bin/usaige") || !on_path("pkexec") {
            return None;
        }
        // The package must own the file: other distributions may ship Usaige in packages of their own.
        let owner = |program: &str, args: &[&str]| {
            let out = Command::new(program).args(args).arg(exe).output().ok()?;
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            out.status.success().then_some(text)
        };
        if on_path("apt-get")
            && owner("dpkg-query", &["-S"]).is_some_and(|o| o.starts_with("usaige:"))
        {
            return Some(Installed::Package(Manager::Apt));
        }
        let manager = [("dnf", Manager::Dnf), ("zypper", Manager::Zypper)]
            .into_iter()
            .find(|(program, _)| on_path(program))?
            .1;
        owner("rpm", &["-q", "--qf", "%{NAME}", "-f"])
            .is_some_and(|o| o == "usaige")
            .then_some(Installed::Package(manager))
    }

    /// An AppImage file or an unpacked one, when the user may replace it.
    pub(super) fn appimage(
        exe: &Path,
        file: Option<PathBuf>,
        mount: Option<PathBuf>,
    ) -> Option<Installed> {
        // Both variables are inherited, so they can be about another AppImage that started this Usaige (a terminal, a
        // launcher). They are ours only when our program is inside that mount.
        if let (Some(file), Some(mount)) = (file, mount) {
            if exe.starts_with(&mount) && file.is_file() {
                return writable(file.parent()?).then_some(Installed::AppImage(file));
            }
        }
        let folder = exe.ancestors().nth(3)?;
        (exe == folder.join("usr/bin/usaige")
            && folder.join("AppRun").is_file()
            && writable(folder.parent()?))
        .then(|| Installed::Unpacked(folder.to_path_buf()))
    }

    fn on_path(program: &str) -> bool {
        ["/usr/bin", "/bin"]
            .iter()
            .any(|dir| Path::new(dir).join(program).exists())
    }

    /// Where the new version is prepared: next to the old one, so that swapping them is a rename.
    fn staging(next_to: &Path) -> PathBuf {
        next_to.join(".usaige-update")
    }

    fn writable(folder: &Path) -> bool {
        let staging = staging(folder);
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir(&staging).is_ok() && fs::remove_dir(&staging).is_ok()
    }

    pub fn clean_up(installed: &Installed) {
        if let Installed::AppImage(path) | Installed::Unpacked(path) = installed {
            if let Some(parent) = path.parent() {
                let _ = fs::remove_dir_all(staging(parent));
            }
        }
    }

    /// Returns the program to start.
    pub(super) fn install(
        update: &Downloaded,
        installed: &Installed,
        sha256: &str,
    ) -> Result<PathBuf, Problem> {
        let io = |e: io::Error| Problem::NotInstalled(e.to_string());
        match installed {
            Installed::Package(manager) => {
                install_package(&update.path, *manager, sha256)?;
                Ok("/usr/bin/usaige".into())
            }
            Installed::AppImage(file) => {
                replace_file(&update.path, file).map_err(io)?;
                Ok(file.clone())
            }
            Installed::Unpacked(folder) => {
                replace_folder(&update.path, folder).map_err(io)?;
                Ok(folder.join("AppRun"))
            }
        }
    }

    /// Everything the administrator part does. It works on its own copy and compares that with the checksum of the file
    /// whose signature was right, so nothing can swap the file in between.
    const AS_ROOT: &str = r#"
set -e
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
chmod 755 "$folder"
file="$folder/$(basename "$1")"
cp -- "$1" "$file"
echo "$2  $file" | sha256sum -c --quiet - || exit 1
case "$3" in
  apt) DEBIAN_FRONTEND=noninteractive apt-get install -y "$file" || exit 1 ;;
  dnf) dnf install -y "$file" || exit 1 ;;
  zypper) zypper --non-interactive install --allow-unsigned-rpm "$file" || exit 1 ;;
esac
"#;

    fn install_package(file: &Path, manager: Manager, sha256: &str) -> Result<(), Problem> {
        let manager = match manager {
            Manager::Apt => "apt",
            Manager::Dnf => "dnf",
            Manager::Zypper => "zypper",
        };
        // Without its own agent pkexec asks in the desktop's password window or not at all, never in a terminal.
        let out = Command::new("pkexec")
            .args(["--disable-internal-agent", "/bin/sh", "-c", AS_ROOT, "sh"])
            .arg(file)
            .args([sha256, manager])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Problem::NotInstalled(e.to_string()))?;
        match out.status.code() {
            Some(0) => Ok(()),
            Some(126) => Err(Problem::Dismissed),
            code => {
                let errors = String::from_utf8_lossy(&out.stderr);
                let last = errors.lines().last().unwrap_or_default();
                Err(Problem::NotInstalled(format!(
                    "{manager} ended with {code:?}: {last}"
                )))
            }
        }
    }

    /// Replaces the AppImage file, keeping its name and permissions.
    pub(super) fn replace_file(new: &Path, old: &Path) -> io::Result<()> {
        let staging = staging(old.parent().ok_or(io::ErrorKind::NotFound)?);
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir(&staging)?;
        let copy = staging.join("new");
        let result = (|| {
            fs::copy(new, &copy)?;
            fs::set_permissions(&copy, fs::metadata(old)?.permissions())?;
            fs::File::open(&copy)?.sync_all()?;
            fs::rename(&copy, old)
        })();
        let _ = fs::remove_dir_all(&staging);
        result
    }

    /// Unpacks the AppImage and swaps it for the folder this Usaige runs from.
    fn replace_folder(appimage: &Path, folder: &Path) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let staging = staging(folder.parent().ok_or(io::ErrorKind::NotFound)?);
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir(&staging)?;
        fs::set_permissions(appimage, fs::Permissions::from_mode(0o700))?;
        let status = command(appimage)
            .arg("--appimage-extract")
            .current_dir(&staging)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        let new = staging.join("squashfs-root");
        if !status.success() || !new.join("AppRun").is_file() {
            let _ = fs::remove_dir_all(&staging);
            return Err(io::Error::other("couldn't unpack the AppImage"));
        }
        swap_folders(&new, folder, &staging.join("old"))
        // The old folder stays in `staging` until the next start: this Usaige still runs from it.
    }

    pub(super) fn swap_folders(new: &Path, current: &Path, old: &Path) -> io::Result<()> {
        fs::rename(current, old)?;
        fs::rename(new, current).inspect_err(|_| {
            let _ = fs::rename(old, current);
        })
    }

    /// Starts `program` when this process has ended, or after 20 seconds.
    pub(super) fn start_after_exit(program: &Path) {
        const WAIT: &str = r#"
n=0
# A process that has ended stays listed as a zombie until its parent notices.
running() { kill -0 "$1" 2>/dev/null && ! grep -q '^State:.*Z' "/proc/$1/status"; }
while running "$1" && [ "$n" -lt 100 ]; do sleep 0.2; n=$((n + 1)); done
exec "$2"
"#;
        let started = command(Path::new("/bin/sh"))
            .args(["-c", WAIT, "sh", &std::process::id().to_string()])
            .arg(program)
            .current_dir(dirs::home_dir().unwrap_or_else(|| "/".into()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        if let Err(e) = started {
            log::error!("can't start the new version: {e}");
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::fs;

    use super::linux::{appimage, replace_file, swap_folders, without_folder};
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("usaige-updater-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_the_appimage() {
        let t = Folder::new("find");
        let file = t.0.join("My Usaige.AppImage");
        fs::write(&file, "x").unwrap();
        let mount = PathBuf::from("/tmp/.mount_Usaige");
        let exe = mount.join("usr/bin/usaige");
        assert_eq!(
            appimage(&exe, Some(file.clone()), Some(mount.clone())),
            Some(Installed::AppImage(file.clone()))
        );
        // The variables of another AppImage that started Usaige: its file must never be replaced.
        let installed = Path::new("/usr/bin/usaige");
        assert_eq!(appimage(installed, Some(file), Some(mount)), None);
    }

    #[test]
    fn finds_the_unpacked_folder() {
        let t = Folder::new("unpacked");
        let app = t.0.join("app");
        let exe = app.join("usr/bin/usaige");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        assert_eq!(appimage(&exe, None, None), None, "no AppRun");
        fs::write(app.join("AppRun"), "").unwrap();
        assert_eq!(
            appimage(&exe, None, None),
            Some(Installed::Unpacked(app.clone()))
        );
        assert_eq!(appimage(&app.join("usr/bin/other"), None, None), None);
        // Built from source.
        let built = t.0.join("target/release/usaige");
        assert_eq!(appimage(&built, None, None), None);
    }

    #[test]
    fn replaces_a_file_in_place() {
        use std::os::unix::fs::PermissionsExt;
        let t = Folder::new("replace");
        let (new, old) = (t.0.join("new"), t.0.join("Usaige.AppImage"));
        fs::write(&new, "new").unwrap();
        fs::write(&old, "old").unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).unwrap();
        replace_file(&new, &old).unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), "new");
        let mode = fs::metadata(&old).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2, "nothing left over");
    }

    #[test]
    fn keeps_the_old_folder_when_swapping_fails() {
        let t = Folder::new("swap");
        let (new, current, old) = (t.0.join("new"), t.0.join("app"), t.0.join("old"));
        fs::create_dir(&current).unwrap();
        fs::write(current.join("AppRun"), "old").unwrap();
        assert!(swap_folders(&new, &current, &old).is_err(), "no new folder");
        assert_eq!(fs::read_to_string(current.join("AppRun")).unwrap(), "old");
        fs::create_dir(&new).unwrap();
        fs::write(new.join("AppRun"), "new").unwrap();
        swap_folders(&new, &current, &old).unwrap();
        assert_eq!(fs::read_to_string(current.join("AppRun")).unwrap(), "new");
    }

    #[test]
    fn cleans_the_environment() {
        let clean = |list: &str| {
            without_folder(list.as_ref(), Path::new("/tmp/.mount_U"))
                .map(|l| l.into_string().unwrap())
        };
        assert_eq!(clean("/tmp/.mount_U//usr/lib/gio"), Some("".into()));
        assert_eq!(
            clean("/tmp/.mount_U/usr/share:/usr/share:/x"),
            Some("/usr/share:/x".into())
        );
        assert_eq!(clean("/usr/share:/tmp/.mount_Other"), None);
        assert_eq!(clean("dark"), None);
    }

    #[test]
    fn deletes_a_file_with_a_bad_signature() {
        let t = Folder::new("bad");
        let path = t.0.join("Usaige.AppImage");
        fs::write(&path, "x").unwrap();
        let update = Downloaded {
            path: path.clone(),
            signature: "nonsense".into(),
            from: update_files("https://example.com", "1.3.0", UpdatePackage::LinuxAppImage)
                .unwrap(),
        };
        assert!(matches!(update.verify_with(&[]), Err(Problem::Unsafe(_))));
        assert!(!path.exists());
    }
}
