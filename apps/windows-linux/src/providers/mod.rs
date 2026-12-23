//! Providers Usaige can show usage for.
//!
//! Rules (SPEC §5): Usaige never signs in as another app and never reads other apps' credentials.

mod claude;
mod cli;
mod codex;
mod cursor;
mod gemini;
pub mod keys;

use tauri::AppHandle;
use usaige_core::{CoreError, UsageSnapshot};

use crate::model::{AccountId, ProviderId};

/// A failure with the text to show the user.
#[derive(Debug)]
pub struct ProviderError {
    pub message: String,
    /// The provider ended the sign-in: the card goes back to Connect.
    pub needs_sign_in: bool,
}

impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        ProviderError {
            message: message.into(),
            needs_sign_in: false,
        }
    }

    pub fn signed_out(message: impl Into<String>) -> Self {
        ProviderError {
            message: message.into(),
            needs_sign_in: true,
        }
    }
}

impl From<CoreError> for ProviderError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::SignInRequired { message } => ProviderError::signed_out(message),
            CoreError::Http { status, message } => ProviderError::new(if status >= 500 {
                message
            } else {
                format!("{message} (HTTP {status})")
            }),
            CoreError::Network { message } | CoreError::Parse { message } => {
                ProviderError::new(message)
            }
        }
    }
}

/// Connects the provider (may open the browser) and returns when it is ready to read usage. Providers with a
/// pasted key connect through [`keys::connect`] instead.
pub async fn sign_in(id: AccountId, app: &AppHandle) -> Result<(), ProviderError> {
    match id.provider {
        ProviderId::Anthropic => claude::sign_in(id).await,
        ProviderId::Cursor => cursor::sign_in(id, app).await,
        ProviderId::Codex => codex::sign_in(id).await,
        ProviderId::Gemini => gemini::sign_in().await,
        _ => Err(ProviderError::new(format!(
            "Paste a key to connect {}.",
            id.provider.display_name()
        ))),
    }
}

/// `budget_cents`: the user's monthly budget (Claude API, OpenAI API, Copilot's allowance).
pub async fn fetch(
    id: AccountId,
    budget_cents: Option<f64>,
) -> Result<UsageSnapshot, ProviderError> {
    match id.provider {
        ProviderId::Anthropic => claude::fetch(id).await,
        ProviderId::Cursor => cursor::fetch(id).await,
        ProviderId::Codex => codex::fetch(id).await,
        ProviderId::Gemini => gemini::fetch().await,
        _ => keys::fetch(id, budget_cents).await,
    }
}

/// Forgets what Usaige stored for this account. The provider account itself is untouched.
pub async fn sign_out(id: AccountId) {
    match id.provider {
        // Nothing to forget: Usaige stores no credentials for these. Their CLIs stay signed in.
        ProviderId::Anthropic | ProviderId::Codex | ProviderId::Gemini => {}
        ProviderId::Cursor => cursor::sign_out(id).await,
        _ => keys::sign_out(id).await,
    }
}

/// Whether what Usaige stored for the provider is still there (Cursor's key, a pasted key).
pub async fn has_credentials(id: AccountId) -> bool {
    match id.provider {
        ProviderId::Anthropic | ProviderId::Codex | ProviderId::Gemini => true,
        ProviderId::Cursor => cursor::has_key(id).await,
        _ => keys::has_key(id).await,
    }
}

/// Who is signed in, to notice the same account being added twice. Compared in memory only; `None` when unknown.
pub async fn identity(id: AccountId) -> Option<String> {
    match id.provider {
        ProviderId::Anthropic => claude::identity(id).await,
        ProviderId::Codex => codex::identity(id).await,
        ProviderId::Gemini => None,
        ProviderId::Cursor => cursor::identity(id).await,
        _ => keys::identity(id).await,
    }
}

/// Undoes an added account: forgets its key, or signs its CLI out and deletes the folder Usaige made for it.
pub async fn remove(id: AccountId) {
    match id.provider {
        ProviderId::Anthropic => claude::remove(id).await,
        ProviderId::Codex => codex::remove(id).await,
        _ => sign_out(id).await,
    }
}

/// A fresh random number for a new account's key.
pub fn random_u32() -> u32 {
    getrandom::u32().expect("system random numbers")
}
