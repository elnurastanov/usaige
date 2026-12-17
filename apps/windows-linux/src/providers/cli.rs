//! Finds the user's own command-line tools (Claude Code, Codex, Antigravity) and gives them an empty folder to run
//! in. Usaige only runs them; it never reads their credentials.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(not(windows))]
use std::time::Duration;

use super::ProviderError;
#[cfg(not(windows))]
use crate::support::command::Run;

static CACHED: Mutex<Option<HashMap<&'static str, PathBuf>>> = Mutex::new(None);

/// The program's path, or `missing` as the error.
pub async fn find(name: &'static str, missing: &str) -> Result<PathBuf, ProviderError> {
    let cached = CACHED
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get(name).cloned())
        .filter(|p| is_executable(p));
    if let Some(path) = cached {
        return Ok(path);
    }
    let found = locate(name)
        .await
        .ok_or_else(|| ProviderError::new(missing))?;
    CACHED
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(name, found.clone());
    Ok(found)
}

/// An empty, owner-only folder to run in, so no project settings are loaded.
pub fn empty_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(name);
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

/// Known install folders first, then PATH, then (Linux) the user's login shell (`command -v <name>`), which
/// knows about nvm and similar setups that only exist in an interactive shell.
async fn locate(name: &str) -> Option<PathBuf> {
    if let Some(found) = candidates(name).into_iter().find(|p| is_executable(p)) {
        return Some(found);
    }
    if let Some(found) = search_path(name) {
        return Some(found);
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let args = vec!["-ilc".to_string(), format!("command -v {name}")];
        let out = Run {
            program: Path::new(&shell),
            args: &args,
            input: None,
            working_dir: None,
            timeout: Duration::from_secs(10),
            is_done: None,
            include_errors: false,
        }
        .output()
        .await
        .ok()?;
        out.stdout
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| l.starts_with('/'))
            .map(PathBuf::from)
            .filter(|p| is_executable(p))
    }
    #[cfg(windows)]
    None
}

fn candidates(name: &str) -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    #[cfg(windows)]
    {
        let exe = format!("{name}.exe");
        let mut list = vec![home.join(".local").join("bin").join(&exe)];
        if let Some(roaming) = dirs::data_dir() {
            list.push(roaming.join("npm").join(format!("{name}.cmd")));
        }
        list.push(home.join(".bun").join("bin").join(&exe));
        list.push(home.join(".antigravity").join("bin").join(&exe));
        list
    }
    #[cfg(not(windows))]
    {
        let mut list = vec![home.join(".local/bin").join(name)];
        if name == "claude" {
            list.push(home.join(".claude/local/claude"));
        }
        list.extend([
            PathBuf::from("/usr/local/bin").join(name),
            PathBuf::from("/usr/bin").join(name),
            home.join(".bun/bin").join(name),
            home.join(".npm-global/bin").join(name),
            home.join(".volta/bin").join(name),
            home.join(".antigravity/bin").join(name),
        ]);
        list
    }
}

fn search_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{name}.exe"), format!("{name}.cmd")]
    } else {
        vec![name.to_string()]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    meta.is_file()
}
