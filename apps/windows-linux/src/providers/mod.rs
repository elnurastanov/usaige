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

use crate::model::ProviderId;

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
pub async fn sign_in(id: ProviderId, app: &AppHandle) -> Result<(), ProviderError> {
    match id {
        ProviderId::Anthropic => claude::sign_in().await,
        ProviderId::Cursor => cursor::sign_in(app).await,
        ProviderId::Codex => codex::sign_in().await,
        ProviderId::Gemini => gemini::sign_in().await,
        _ => Err(ProviderError::new(format!(
            "Paste a key to connect {}.",
            id.display_name()
        ))),
    }
}

/// `budget_cents`: the user's monthly budget (Claude API, OpenAI API, Copilot's allowance).
pub async fn fetch(
    id: ProviderId,
    budget_cents: Option<f64>,
) -> Result<UsageSnapshot, ProviderError> {
    match id {
        ProviderId::Anthropic => claude::fetch().await,
        ProviderId::Cursor => cursor::fetch().await,
        ProviderId::Codex => codex::fetch().await,
        ProviderId::Gemini => gemini::fetch().await,
        _ => keys::fetch(id, budget_cents).await,
    }
}

/// Forgets what Usaige stored for this provider. The provider account itself is untouched.
pub async fn sign_out(id: ProviderId) {
    match id {
        // Nothing to forget: Usaige stores no credentials for these. Their CLIs stay signed in.
        ProviderId::Anthropic | ProviderId::Codex | ProviderId::Gemini => {}
        ProviderId::Cursor => cursor::sign_out().await,
        _ => keys::sign_out(id).await,
    }
}

/// Whether what Usaige stored for the provider is still there (Cursor's key, a pasted key).
pub async fn has_credentials(id: ProviderId) -> bool {
    match id {
        ProviderId::Anthropic | ProviderId::Codex | ProviderId::Gemini => true,
        ProviderId::Cursor => cursor::has_key().await,
        _ => keys::has_key(id).await,
    }
}
