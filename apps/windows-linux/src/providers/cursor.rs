//! Cursor plan and on-demand usage. Sign-in follows Cursor's SDK login: the browser login creates an API key named
//! "Usaige (<computer name>)", visible and revocable in the Cursor dashboard. Only that key is stored.

use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use usaige_core::cursor::*;
use usaige_core::UsageSnapshot;

use super::ProviderError;
use crate::model::{now_unix, AccountId};
use crate::support::{http, secrets};

/// Cursor's SDK default.
const KEY_LIFETIME_SECONDS: i64 = 90 * 86_400;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredKey {
    api_key: String,
    /// Unix seconds.
    expires_at: i64,
    email: Option<String>,
}

pub async fn has_key(id: AccountId) -> bool {
    secrets::exists(id.key()).await
}

pub async fn sign_in(id: AccountId, app: &AppHandle) -> Result<(), ProviderError> {
    let pkce = Pkce::new();
    let uuid = uuid_v4();
    let url = cursor_login_url(uuid.clone(), pkce.challenge.clone())?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|_| ProviderError::new("Couldn't open your browser."))?;

    // Poll like the SDK: 1 s, growing to 10 s between tries.
    let mut delay = 1.0_f64;
    let session_token = loop {
        tokio::time::sleep(Duration::from_secs_f64(delay)).await;
        delay = (delay * 1.2).min(10.0);
        let r = http::send(cursor_poll_request(uuid.clone(), pkce.verifier.clone())).await;
        if r.status == 0 {
            continue; // offline for a moment
        }
        if let Some(token) = cursor_parse_poll(r.status, r.body)? {
            break token;
        }
    };

    // Use the one-time session token once: create Usaige's key and read the email, then drop it.
    let expires_at = now_unix() + KEY_LIFETIME_SECONDS;
    let name = format!("Usaige ({})", computer_name());
    let created = http::send(cursor_create_key_request(
        session_token.clone(),
        name,
        expires_at * 1000,
    ))
    .await;
    let api_key = cursor_parse_create_key(created.status, created.body)?;
    let me = http::send(cursor_me_request(session_token)).await;
    let key = StoredKey {
        api_key,
        expires_at,
        email: cursor_parse_me(me.status, me.body),
    };
    secrets::save(&key, id.key())
        .await
        .map_err(ProviderError::new)
}

pub async fn fetch(id: AccountId) -> Result<UsageSnapshot, ProviderError> {
    let Some(key) = secrets::load::<StoredKey>(id.key()).await else {
        return Err(ProviderError::signed_out(
            "Cursor isn't connected. Click Connect.",
        ));
    };
    let exchange = http::send(cursor_exchange_request(key.api_key)).await;
    let token = cursor_parse_exchange(exchange.status, exchange.body)?;
    let usage = http::send(cursor_period_usage_request(token.clone())).await;
    let mut snapshot = cursor_parse_period_usage(usage.status, usage.body)?;
    let plan = http::send(cursor_plan_info_request(token)).await;
    snapshot.plan = cursor_parse_plan_info(plan.status, plan.body);
    snapshot.account = key.email;
    Ok(snapshot)
}

/// Forgets the key locally. It stays listed in the Cursor dashboard until it expires or is deleted there.
pub async fn sign_out(id: AccountId) {
    secrets::delete(id.key()).await;
}

/// Who is signed in, to notice the same account being added twice.
pub async fn identity(id: AccountId) -> Option<String> {
    let key = secrets::load::<StoredKey>(id.key()).await?;
    key.email.map(|e| e.to_lowercase())
}

/// PKCE (RFC 7636) verifier and S256 challenge, new for every sign-in.
struct Pkce {
    verifier: String,
    challenge: String,
}

impl Pkce {
    fn new() -> Self {
        let verifier = URL_SAFE_NO_PAD.encode(random::<32>());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Pkce {
            verifier,
            challenge,
        }
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("system random numbers");
    bytes
}

/// A random (version 4) UUID, lowercase.
fn uuid_v4() -> String {
    let mut b = random::<16>();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The name in the API key ("Usaige (<name>)"), so the user can tell their computers apart in the dashboard.
fn computer_name() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(not(windows))]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .ok();
    name.map(|n| {
        n.trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect::<String>()
    })
    .filter(|n| !n.is_empty())
    .unwrap_or_else(|| if cfg!(windows) { "Windows" } else { "Linux" }.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_and_uuid_are_url_safe() {
        let p = Pkce::new();
        assert_eq!(p.verifier.len(), 43);
        assert_eq!(
            p.challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(p.verifier.as_bytes()))
        );
        let id = uuid_v4();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(cursor_login_url(id, p.challenge).is_ok());
    }
}
