//! ChatGPT plan limits from the user's own Codex CLI (`codex app-server`), which keeps its own sign-in.
//! Usaige only runs `codex` (introducing itself as "usaige"); it never reads Codex's credentials.

use std::path::Path;
use std::time::Duration;

use usaige_core::codex::*;
use usaige_core::{CoreError, UsageSnapshot};

use super::{cli, ProviderError};
use crate::support::command::Run;

const NOT_INSTALLED: &str = "Codex isn't installed. Install the Codex CLI, then click Connect.";
const FOLDER: &str = "usaige-codex";

/// Signed in already → done. Otherwise runs Codex's own `codex login`, which opens the browser.
pub async fn sign_in() -> Result<(), ProviderError> {
    let codex = cli::find("codex", NOT_INSTALLED).await?;
    if is_signed_in(&codex).await {
        return Ok(());
    }
    Run {
        program: &codex,
        args: &codex_login_args(),
        input: Some(""),
        working_dir: Some(&cli::empty_folder(FOLDER)),
        timeout: Duration::from_secs(300),
        is_done: None,
        include_errors: false,
    }
    .output()
    .await
    .map_err(|e| ProviderError::new(e.to_string()))?;
    if is_signed_in(&codex).await {
        Ok(())
    } else {
        Err(ProviderError::new("Codex sign-in wasn't completed."))
    }
}

pub async fn fetch() -> Result<UsageSnapshot, ProviderError> {
    let codex = cli::find("codex", NOT_INSTALLED).await?;
    let result = Run {
        program: &codex,
        args: &codex_usage_args(),
        input: Some(&codex_usage_input(env!("CARGO_PKG_VERSION").into())),
        working_dir: Some(&cli::empty_folder(FOLDER)),
        timeout: Duration::from_secs(45),
        is_done: Some(|out| codex_usage_complete(out.to_string())),
        include_errors: false,
    }
    .output()
    .await;
    let parsed = match result {
        Ok(out) => codex_parse_usage(out.stdout).map_err(ProviderError::from),
        Err(e) => Err(ProviderError::new(e.to_string())),
    };
    match parsed {
        Ok(snapshot) => Ok(snapshot),
        Err(e) if !e.needs_sign_in && !is_signed_in(&codex).await => {
            Err(ProviderError::from(CoreError::SignInRequired {
                message: "Codex is signed out. Click Connect to sign in.".into(),
            }))
        }
        Err(e) => Err(e),
    }
}

async fn is_signed_in(codex: &Path) -> bool {
    let result = Run {
        program: codex,
        args: &codex_status_args(),
        input: None,
        working_dir: Some(&cli::empty_folder(FOLDER)),
        timeout: Duration::from_secs(30),
        is_done: None,
        // `codex login status` reports on stderr.
        include_errors: true,
    }
    .output()
    .await;
    match result {
        Ok(out) => codex_parse_login_status(out.exit_code, out.stdout),
        Err(_) => false,
    }
}
