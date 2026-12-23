//! Claude limits from the user's own Claude Code, which keeps its own sign-in.
//! Usaige only runs `claude`; it never reads Claude's credentials.

use std::path::{Path, PathBuf};
use std::time::Duration;

use usaige_core::accounts::claude_code_identity;
use usaige_core::claude_code::*;
use usaige_core::{CoreError, UsageSnapshot};

use super::{cli, ProviderError};
use crate::model::AccountId;
use crate::support::command::{Failure, Output, Run};

const NOT_INSTALLED: &str =
    "Claude Code isn't installed. Install it from claude.com/claude-code, then click Connect.";

/// Signed in already → done. Otherwise runs Claude Code's own `claude auth login`, which opens the browser.
pub async fn sign_in(id: AccountId) -> Result<(), ProviderError> {
    let account = cli::Account::of(id);
    let claude = executable().await?;
    account.prepare()?;
    if is_signed_in(&claude, &account).await {
        return Ok(());
    }
    // Keep stdin open: Claude Code can also ask for a pasted code there.
    Run {
        program: &claude,
        args: &claude_code_login_args(),
        input: Some(""),
        working_dir: Some(&working_dir()),
        env: &account.env,
        timeout: Duration::from_secs(300),
        is_done: None,
        include_errors: false,
    }
    .output()
    .await
    .map_err(command_error)?;
    if is_signed_in(&claude, &account).await {
        Ok(())
    } else {
        Err(ProviderError::new("Claude Code sign-in wasn't completed."))
    }
}

pub async fn fetch(id: AccountId) -> Result<UsageSnapshot, ProviderError> {
    let account = cli::Account::of(id);
    let claude = executable().await?;
    let result = Run {
        program: &claude,
        args: &claude_code_usage_args(),
        input: Some(&claude_code_usage_input()),
        working_dir: Some(&working_dir()),
        env: &account.env,
        timeout: Duration::from_secs(45),
        is_done: Some(|out| claude_code_usage_complete(out.to_string())),
        include_errors: false,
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
        Err(e) if !e.needs_sign_in && !is_signed_in(&claude, &account).await => {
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

/// Who is signed in, to notice the same account being added twice.
pub async fn identity(id: AccountId) -> Option<String> {
    let claude = executable().await.ok()?;
    let out = status(&claude, &cli::Account::of(id)).await.ok()?;
    claude_code_identity(out.stdout)
}

/// Undoes an added account: signs Claude Code out of it and deletes its folder.
pub async fn remove(id: AccountId) {
    let account = cli::Account::of(id);
    let sign_out = async {
        let Ok(claude) = executable().await else {
            return;
        };
        let _ = Run {
            program: &claude,
            args: &claude_code_logout_args(),
            input: None,
            working_dir: Some(&working_dir()),
            env: &account.env,
            timeout: Duration::from_secs(30),
            is_done: None,
            include_errors: false,
        }
        .output()
        .await;
    };
    account.remove(sign_out).await;
}

async fn is_signed_in(claude: &Path, account: &cli::Account) -> bool {
    match status(claude, account).await {
        Ok(out) => claude_code_parse_auth_status(out.exit_code, out.stdout),
        Err(_) => false,
    }
}

async fn status(claude: &Path, account: &cli::Account) -> Result<Output, Failure> {
    Run {
        program: claude,
        args: &claude_code_status_args(),
        input: None,
        working_dir: Some(&working_dir()),
        env: &account.env,
        timeout: Duration::from_secs(30),
        is_done: None,
        include_errors: false,
    }
    .output()
    .await
}

fn working_dir() -> PathBuf {
    cli::empty_folder("usaige-claude")
}

async fn executable() -> Result<PathBuf, ProviderError> {
    cli::find("claude", NOT_INSTALLED).await
}

#[cfg(test)]
mod tests {
    /// Reads usage from this computer's Claude Code (no prompt, no cost): `cargo test -- --ignored live`.
    #[tokio::test]
    #[ignore]
    async fn live_fetch() {
        let id = crate::model::AccountId::first(crate::model::ProviderId::Anthropic);
        let snapshot = super::fetch(id).await.map_err(|e| e.message).unwrap();
        assert!(!snapshot.meters.is_empty());
        for m in &snapshot.meters {
            println!(
                "{}: {:?}% resets {:?}",
                m.label, m.used_percent, m.resets_at
            );
        }
    }
}
