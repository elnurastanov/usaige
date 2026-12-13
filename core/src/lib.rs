//! Usaige core: provider logic shared by every Usaige app (macOS now; Windows, Linux and Android later).
//!
//! The core does **no I/O**. It describes what the platform app should run — command-line arguments for the user's
//! own Claude Code, HTTP requests ([`HttpRequest`]) for Cursor — and turns the answers into a normalized
//! [`UsageSnapshot`] or a [`CoreError`].
//!
//! Rules (SPEC §5): Usaige never signs in as another app and never reads other apps' credentials. Claude usage
//! comes from the user's installed Claude Code, which keeps its own sign-in; Cursor uses Cursor's SDK login, which
//! creates an API key named after Usaige.
//!
//! Everything exported here is available to Swift and Kotlin via UniFFI.

uniffi::setup_scaffolding!();

mod anthropic;
pub mod claude_code;
pub mod cursor;
mod error;
mod model;
mod response;
mod timeutil;

pub use error::CoreError;
pub use model::{HttpHeader, HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
