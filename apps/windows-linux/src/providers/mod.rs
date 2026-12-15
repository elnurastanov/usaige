//! Providers Usaige can show usage for.
//!
//! Rules (SPEC §5): Usaige never signs in as another app and never reads other apps' credentials.

mod claude;
mod cursor;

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
            CoreError::Http { status, message } => {
                ProviderError::new(format!("The provider answered HTTP {status}. {message}"))
            }
            CoreError::Network { message } | CoreError::Parse { message } => {
                ProviderError::new(message)
            }
        }
    }
}

/// Connects the provider (may open the browser) and returns when it is ready to read usage.
pub async fn sign_in(id: ProviderId, app: &AppHandle) -> Result<(), ProviderError> {
    match id {
        ProviderId::Anthropic => claude::sign_in().await,
        ProviderId::Cursor => cursor::sign_in(app).await,
    }
}

pub async fn fetch(id: ProviderId) -> Result<UsageSnapshot, ProviderError> {
    match id {
        ProviderId::Anthropic => claude::fetch().await,
        ProviderId::Cursor => cursor::fetch().await,
    }
}

/// Forgets what Usaige stored for this provider. The provider account itself is untouched.
pub async fn sign_out(id: ProviderId) {
    match id {
        // Nothing to forget: Usaige stores no Claude credentials. Claude Code stays signed in.
        ProviderId::Anthropic => {}
        ProviderId::Cursor => cursor::sign_out().await,
    }
}

/// Whether what Usaige stored for the provider is still there (Cursor's key).
pub async fn has_credentials(id: ProviderId) -> bool {
    match id {
        ProviderId::Anthropic => true,
        ProviderId::Cursor => cursor::has_key().await,
    }
}
