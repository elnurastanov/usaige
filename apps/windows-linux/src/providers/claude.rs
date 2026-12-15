//! Claude limits from the user's own Claude Code, which keeps its own sign-in.
//! Usaige only runs `claude`; it never reads Claude's credentials.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use usaige_core::claude_code::*;
use usaige_core::{CoreError, UsageSnapshot};

use super::ProviderError;
use crate::support::command::{Failure, Run};

const NOT_INSTALLED: &str =
    "Claude Code isn't installed. Install it from claude.com/claude-code, then click Connect.";

/// Signed in already → done. Otherwise runs Claude Code's own `claude auth login`, which opens the browser.
pub async fn sign_in() -> Result<(), ProviderError> {
    let claude = executable().await?;
    if is_signed_in(&claude).await {
        return Ok(());
    }
    // Keep stdin open: Claude Code can also ask for a pasted code there.
    Run {
        program: &claude,
        args: &claude_code_login_args(),
        input: Some(""),
        working_dir: Some(&working_dir()),
        timeout: Duration::from_secs(300),
        is_done: None,
    }
    .output()
    .await
    .map_err(command_error)?;
    if is_signed_in(&claude).await {
        Ok(())
    } else {
        Err(ProviderError::new("Claude Code sign-in wasn't completed."))
    }
}

pub async fn fetch() -> Result<UsageSnapshot, ProviderError> {
    let claude = executable().await?;
    let result = Run {
        program: &claude,
        args: &claude_code_usage_args(),
        input: Some(&claude_code_usage_input()),
        working_dir: Some(&working_dir()),
        timeout: Duration::from_secs(45),
        is_done: Some(|out| claude_code_usage_complete(out.to_string())),
    }
    .output()
    .await;
    let parsed = match result {
        Ok(out) => claude_code_parse_usage(out.stdout).map_err(ProviderError::from),
        Err(e) => Err(command_error(e)),
    };
    match parsed {
        Ok(snapshot) => Ok(snapshot),
        // No answer: say "signed out" when that is the reason.
        Err(e) if !e.needs_sign_in && !is_signed_in(&claude).await => {
            Err(ProviderError::from(CoreError::SignInRequired {
                message: "Claude Code is signed out. Click Connect to sign in.".into(),
            }))
        }
        Err(e) => Err(e),
    }
}

fn command_error(e: Failure) -> ProviderError {
    ProviderError::new(e.to_string())
}

async fn is_signed_in(claude: &Path) -> bool {
    let result = Run {
        program: claude,
        args: &claude_code_status_args(),
        input: None,
        working_dir: Some(&working_dir()),
        timeout: Duration::from_secs(30),
        is_done: None,
    }
    .output()
    .await;
    match result {
        Ok(out) => claude_code_parse_auth_status(out.exit_code, out.stdout),
        Err(_) => false,
    }
}

/// An empty folder to run in, so no project settings or CLAUDE.md are loaded.
fn working_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("usaige-claude");
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

static CACHED: Mutex<Option<PathBuf>> = Mutex::new(None);

async fn executable() -> Result<PathBuf, ProviderError> {
    if let Some(path) = CACHED.lock().unwrap().clone().filter(|p| is_executable(p)) {
        return Ok(path);
    }
    let found = locate()
        .await
        .ok_or_else(|| ProviderError::new(NOT_INSTALLED))?;
    *CACHED.lock().unwrap() = Some(found.clone());
    Ok(found)
}

/// Known install folders first, then PATH, then (Linux) the user's login shell (`command -v claude`), which
/// knows about nvm and similar setups that only exist in an interactive shell.
async fn locate() -> Option<PathBuf> {
    if let Some(found) = candidates().into_iter().find(|p| is_executable(p)) {
        return Some(found);
    }
    if let Some(found) = search_path() {
        return Some(found);
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let args = vec!["-ilc".to_string(), "command -v claude".to_string()];
        let out = Run {
            program: Path::new(&shell),
            args: &args,
            input: None,
            working_dir: None,
            timeout: Duration::from_secs(10),
            is_done: None,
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

fn candidates() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    #[cfg(windows)]
    {
        let mut list = vec![home.join(".local").join("bin").join("claude.exe")];
        if let Some(roaming) = dirs::data_dir() {
            list.push(roaming.join("npm").join("claude.cmd"));
        }
        list.push(home.join(".bun").join("bin").join("claude.exe"));
        list
    }
    #[cfg(not(windows))]
    {
        vec![
            home.join(".local/bin/claude"),
            home.join(".claude/local/claude"),
            PathBuf::from("/usr/local/bin/claude"),
            PathBuf::from("/usr/bin/claude"),
            home.join(".bun/bin/claude"),
            home.join(".npm-global/bin/claude"),
            home.join(".volta/bin/claude"),
        ]
    }
}

fn search_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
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
    /// Reads usage from this computer's Claude Code (no prompt, no cost): `cargo test -- --ignored live`.
    #[tokio::test]
    #[ignore]
    async fn live_fetch() {
        let snapshot = super::fetch().await.map_err(|e| e.message).unwrap();
        assert!(!snapshot.meters.is_empty());
        for m in &snapshot.meters {
            println!(
                "{}: {:?}% resets {:?}",
                m.label, m.used_percent, m.resets_at
            );
        }
    }
}
