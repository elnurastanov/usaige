//! Google AI plan quotas from the user's own Antigravity CLI (`agy usage --json`), which keeps its own sign-in.
//! Usaige only runs `agy`; it never reads Antigravity's credentials.

use std::time::Duration;

use usaige_core::antigravity::*;
use usaige_core::UsageSnapshot;

use super::{cli, ProviderError};
use crate::support::command::Run;

const NOT_INSTALLED: &str =
    "Antigravity CLI isn't installed. Install it (1.5.22 or later) and sign in with Google, then click Connect.";

/// Antigravity's sign-in happens in the CLI itself; Connect checks that it answers.
pub async fn sign_in() -> Result<(), ProviderError> {
    fetch().await.map(|_| ())
}

pub async fn fetch() -> Result<UsageSnapshot, ProviderError> {
    let agy = cli::find("agy", NOT_INSTALLED).await?;
    let out = Run {
        program: &agy,
        args: &antigravity_usage_args(),
        input: None,
        working_dir: Some(&cli::empty_folder("usaige-agy")),
        env: &[],
        timeout: Duration::from_secs(45),
        is_done: None,
        include_errors: true,
    }
    .output()
    .await
    .map_err(|e| ProviderError::new(e.to_string()))?;
    Ok(antigravity_parse_usage(out.exit_code, out.stdout)?)
}
