//! Usaige's own secrets (the Cursor API keys Usaige created and the keys the user pasted, one per account) in the OS secret store: Windows Credential
//! Manager, or the Secret Service on Linux (GNOME Keyring, KWallet, KeePassXC). Service `app.usaige`.
//! Usaige never reads other apps' secrets.
//!
//! Linux without a Secret Service (many tiling window manager setups): the key goes to an owner-only file
//! (`0600` in a `0700` folder) instead, like an SSH key.

use std::sync::{Arc, Mutex};

use keyring_core::{CredentialStore, Entry};
use serde::{de::DeserializeOwned, Serialize};

const SERVICE: &str = "app.usaige";

pub async fn load<T: DeserializeOwned + Send + 'static>(account: String) -> Option<T> {
    let text = blocking(move || platform::load(&account)).await.ok()??;
    serde_json::from_str(&text).ok()
}

pub async fn save<T: Serialize>(value: &T, account: String) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|e| e.to_string())?;
    blocking(move || platform::save(&account, &text))
        .await
        .map_err(|_| "Couldn't save the key.".to_string())?
}

pub async fn delete(account: String) {
    let _ = blocking(move || platform::delete(&account)).await;
}

pub async fn exists(account: String) -> bool {
    blocking(move || platform::load(&account))
        .await
        .ok()
        .flatten()
        .is_some()
}

/// The keyring calls block (D-Bus, Credential Manager): keep them off the async threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, tauri::Error> {
    tauri::async_runtime::spawn_blocking(f).await
}

fn entry(account: &str) -> keyring_core::Result<Entry> {
    // Connect to the platform store once; after a failure (no Secret Service yet) try again next time.
    static READY: Mutex<bool> = Mutex::new(false);
    let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
    if !*ready {
        keyring_core::set_default_store(platform::store()?);
        *ready = true;
    }
    drop(ready);
    Entry::new(SERVICE, account)
}

#[cfg(windows)]
mod platform {
    use super::{entry, Arc, CredentialStore};

    pub fn store() -> keyring_core::Result<Arc<CredentialStore>> {
        Ok(windows_native_keyring_store::Store::new()?)
    }

    pub fn load(account: &str) -> Option<String> {
        entry(account).ok()?.get_password().ok()
    }

    pub fn save(account: &str, text: &str) -> Result<(), String> {
        entry(account)
            .and_then(|e| e.set_password(text))
            .map_err(|e| format!("Couldn't save to Windows Credential Manager: {e}"))
    }

    pub fn delete(account: &str) {
        if let Ok(e) = entry(account) {
            let _ = e.delete_credential();
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{entry, Arc, CredentialStore};
    use crate::support::store;
    use keyring_core::Error;

    pub fn store() -> keyring_core::Result<Arc<CredentialStore>> {
        Ok(zbus_secret_service_keyring_store::Store::new()?)
    }

    /// No Secret Service on this desktop (or it refused): use the owner-only file.
    fn unavailable(e: &Error) -> bool {
        matches!(
            e,
            Error::PlatformFailure(_) | Error::NoStorageAccess(_) | Error::NoDefaultStore
        )
    }

    fn file(account: &str) -> std::path::PathBuf {
        store::dir().join(format!("{account}-key.json"))
    }

    pub fn load(account: &str) -> Option<String> {
        match entry(account).and_then(|e| e.get_password()) {
            Ok(text) => Some(text),
            Err(_) => std::fs::read_to_string(file(account)).ok(),
        }
    }

    pub fn save(account: &str, text: &str) -> Result<(), String> {
        match entry(account).and_then(|e| e.set_password(text)) {
            Ok(()) => {
                // A key saved before a Secret Service was available is replaced by this one.
                let _ = std::fs::remove_file(file(account));
                Ok(())
            }
            Err(e) if unavailable(&e) => store::write_private(&file(account), text.as_bytes())
                .map_err(|e| format!("Couldn't save the key: {e}")),
            Err(e) => Err(format!("Couldn't save to the Secret Service: {e}")),
        }
    }

    pub fn delete(account: &str) {
        if let Ok(e) = entry(account) {
            let _ = e.delete_credential();
        }
        let _ = std::fs::remove_file(file(account));
    }
}

#[cfg(test)]
mod tests {
    /// Saves, reads and deletes a throwaway item in this computer's secret store (or the Linux fallback file):
    /// `cargo test -- --ignored live`.
    #[tokio::test]
    #[ignore]
    async fn live_secret_store_round_trip() {
        let account = || "selftest".to_string();
        super::save(&vec!["value".to_string()], account())
            .await
            .unwrap();
        assert!(super::exists(account()).await);
        let back: Vec<String> = super::load(account()).await.unwrap();
        assert_eq!(back, ["value"]);
        super::delete(account()).await;
        assert!(!super::exists(account()).await);
    }
}
