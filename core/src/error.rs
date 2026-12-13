/// Errors every provider call can return. Apps show `message` to the user as-is.
#[derive(Debug, thiserror::Error, uniffi::Error, PartialEq)]
pub enum CoreError {
    /// Not signed in, or the session ended: the app should offer "Sign in".
    #[error("{message}")]
    SignInRequired { message: String },
    /// The provider answered with an unexpected HTTP status.
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    /// No answer at all (offline, DNS, TLS, timeout), or no usage in Claude Code's answer.
    #[error("{message}")]
    Network { message: String },
    /// The answer didn't have the expected shape; the provider probably changed its API.
    #[error("{message}")]
    Parse { message: String },
}

impl CoreError {
    pub(crate) fn parse(message: impl Into<String>) -> Self {
        CoreError::Parse {
            message: message.into(),
        }
    }
}
