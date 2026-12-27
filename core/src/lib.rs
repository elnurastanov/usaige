//! Usaige core: provider logic shared by every Usaige app (macOS now; Windows, Linux and Android later).
//!
//! The core does **no I/O**. It describes what the platform app should run — command-line arguments for the user's
//! own Claude Code, Codex and Antigravity CLIs, HTTP requests ([`HttpRequest`]) for Cursor and the key-based
//! providers — and turns the answers into a normalized [`UsageSnapshot`] or a [`CoreError`]. It also decides when
//! to alert ([`alerts`]) and adds up spend ([`spend`]).
//!
//! Rules (SPEC §5): Usaige never signs in as another app and never reads other apps' credentials. Claude usage
//! comes from the user's installed Claude Code, which keeps its own sign-in; Cursor uses Cursor's SDK login, which
//! creates an API key named after Usaige.
//!
//! Everything exported here is available to Swift and Kotlin via UniFFI.

uniffi::setup_scaffolding!();

pub mod accounts;
pub mod alerts;
mod anthropic;
pub mod antigravity;
pub mod claude_api;
pub mod claude_code;
pub mod codex;
pub mod copilot;
pub mod cursor;
pub mod deepseek;
pub mod demo;
pub mod elevenlabs;
mod error;
pub mod higgsfield;
mod model;
pub mod openai_api;
pub mod openrouter;
mod response;
pub mod spend;
mod timeutil;
pub mod update;
pub mod xai;

pub use error::CoreError;
pub use model::{HttpHeader, HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
pub use spend::{CostPage, DailyCost};
pub use update::{UpdateDownload, UpdateInfo, UpdatePackage};
