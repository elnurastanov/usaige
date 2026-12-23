//! Finds the user's own command-line tools (Claude Code, Codex, Antigravity) and gives them an empty folder to run
//! in. Usaige only runs them; it never reads their credentials.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(not(windows))]
use std::time::Duration;

use usaige_core::accounts::{cli_account_env, EnvVar};

use super::ProviderError;
use crate::model::AccountId;
#[cfg(not(windows))]
use crate::support::command::Run;
use crate::support::store;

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

/// Where a CLI keeps the sign-in of one account: its own usual place for a provider's first account, a folder
/// Usaige makes for an added one. The CLI keeps its own files there; Usaige only creates and deletes the folder.
pub struct Account {
    folder: Option<PathBuf>,
    /// Points the CLI at the folder; empty for a first account.
    pub env: Vec<EnvVar>,
}

impl Account {
    pub fn of(id: AccountId) -> Self {
        let folder = id
            .is_added()
            .then(|| store::dir().join("accounts").join(id.key()));
        let env = folder.as_ref().map_or_else(Vec::new, |f| {
            cli_account_env(
                id.provider.as_str().into(),
                f.to_string_lossy().into_owned(),
            )
        });
        Account { folder, env }
    }

    /// Creates the folder (owner-only).
    pub fn prepare(&self) -> Result<(), ProviderError> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        store::create_private_dir(folder)
            .map_err(|e| ProviderError::new(format!("Couldn't create the account's folder: {e}")))
    }

    /// Runs the CLI's own sign-out for the folder, then deletes it. Does nothing for a first account, whose sign-in
    /// belongs to the user's terminal.
    pub async fn remove(&self, sign_out: impl std::future::Future<Output = ()>) {
        let Some(folder) = self.folder.as_ref().filter(|f| f.exists()) else {
            return;
        };
        sign_out.await;
        if let Err(e) = std::fs::remove_dir_all(folder) {
            log::warn!("Can't delete an account's folder: {e}");
        }
    }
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
            env: &[],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProviderId;

    #[test]
    fn only_added_accounts_get_a_folder() {
        let first = Account::of(AccountId::first(ProviderId::Anthropic));
        assert!(first.folder.is_none() && first.env.is_empty());
        let added = Account::of(AccountId::added(ProviderId::Codex, 1));
        assert!(added.folder.unwrap().ends_with("accounts/codex-00000001"));
        assert_eq!(added.env[0].name, "CODEX_HOME");
    }

    /// Signing out must never run for the account in the user's terminal.
    #[tokio::test]
    async fn first_account_is_never_signed_out() {
        let first = Account::of(AccountId::first(ProviderId::Anthropic));
        first.remove(async { panic!("signed out") }).await;
    }
}
