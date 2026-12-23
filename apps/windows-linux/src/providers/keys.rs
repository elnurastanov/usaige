//! Providers read with a key the user pastes into Usaige: Claude API and OpenAI API (admin keys, cost reports),
//! OpenRouter, DeepSeek and ElevenLabs (API keys), xAI (a management key), Higgsfield (`KEY_ID:KEY_SECRET`) and
//! Copilot (a fine-grained GitHub token with "Plan" read). The key is Usaige's own
//! copy, in the OS secret store (service `app.usaige`, account = the account key). Usaige never reads other apps' keys.

use serde::{Deserialize, Serialize};
use usaige_core::claude_api::*;
use usaige_core::copilot::*;
use usaige_core::deepseek::*;
use usaige_core::elevenlabs::*;
use usaige_core::higgsfield::*;
use usaige_core::openai_api::*;
use usaige_core::openrouter::*;
use usaige_core::spend::spend_snapshot;
use usaige_core::xai::*;
use usaige_core::{DailyCost, UsageSnapshot};

use super::ProviderError;
use crate::model::{AccountId, ProviderId};
use crate::support::{http, secrets};

/// Cost reports come in pages of 31 days; a month never needs more than a few.
const MAX_PAGES: usize = 5;

#[derive(Serialize, Deserialize)]
struct StoredKey {
    key: String,
    /// Copilot: the GitHub login the token belongs to. xAI: the team the management key is scoped to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login: Option<String>,
}

pub async fn has_key(id: AccountId) -> bool {
    secrets::exists(id.key()).await
}

/// Checks the key by reading usage with it, then keeps it.
pub async fn connect(
    id: AccountId,
    key: &str,
    budget_cents: Option<f64>,
) -> Result<UsageSnapshot, ProviderError> {
    let mut stored = StoredKey {
        key: key.trim().to_string(),
        login: None,
    };
    if stored.key.is_empty() {
        return Err(ProviderError::new("Paste a key first."));
    }
    let snapshot = fetch_with(id.provider, &mut stored, budget_cents).await?;
    secrets::save(&stored, id.key())
        .await
        .map_err(ProviderError::new)?;
    Ok(snapshot)
}

pub async fn fetch(
    id: AccountId,
    budget_cents: Option<f64>,
) -> Result<UsageSnapshot, ProviderError> {
    let Some(mut stored) = secrets::load::<StoredKey>(id.key()).await else {
        return Err(ProviderError::signed_out(format!(
            "{} isn't connected. Click Connect.",
            id.provider.display_name()
        )));
    };
    fetch_with(id.provider, &mut stored, budget_cents).await
}

/// Forgets Usaige's copy of the key. The key itself stays valid until it is deleted at the provider.
pub async fn sign_out(id: AccountId) {
    secrets::delete(id.key()).await;
}

/// Whose key it is, to notice the same account being added twice. Copilot and xAI: the login or team, which two
/// different keys can share. Others: the key itself.
pub async fn identity(id: AccountId) -> Option<String> {
    let stored = secrets::load::<StoredKey>(id.key()).await?;
    Some(stored.login.map_or(stored.key, |l| l.to_lowercase()))
}

async fn fetch_with(
    id: ProviderId,
    stored: &mut StoredKey,
    budget_cents: Option<f64>,
) -> Result<UsageSnapshot, ProviderError> {
    let key = stored.key.clone();
    match id {
        ProviderId::OpenRouter => {
            let r = http::send(openrouter_key_request(key)).await;
            check_reached(r.status)?;
            Ok(openrouter_parse_key(r.status, r.body)?)
        }
        ProviderId::DeepSeek => {
            let r = http::send(deepseek_balance_request(key)).await;
            check_reached(r.status)?;
            Ok(deepseek_parse_balance(r.status, r.body)?)
        }
        ProviderId::ElevenLabs => {
            let r = http::send(elevenlabs_subscription_request(key)).await;
            check_reached(r.status)?;
            Ok(elevenlabs_parse_subscription(r.status, r.body)?)
        }
        ProviderId::Xai => {
            if stored.login.is_none() {
                let r = http::send(xai_validation_request(key.clone())).await;
                check_reached(r.status)?;
                stored.login = Some(xai_parse_team(r.status, r.body)?);
            }
            let team = stored.login.clone().unwrap_or_default();
            let (invoice, balance) = tokio::join!(
                http::send(xai_invoice_request(key.clone(), team.clone())),
                http::send(xai_balance_request(key, team)),
            );
            check_reached(invoice.status)?;
            Ok(xai_parse_usage(
                invoice.status,
                invoice.body,
                balance.status,
                balance.body,
            )?)
        }
        ProviderId::Higgsfield => {
            if !higgsfield_key_is_valid(key.clone()) {
                return Err(ProviderError::new(
                    "Paste the key as KEY_ID:KEY_SECRET, with the colon.",
                ));
            }
            let mut days: Vec<DailyCost> = Vec::new();
            let mut page: Option<String> = None;
            for _ in 0..MAX_PAGES {
                let r = http::send(higgsfield_usage_request(key.clone(), page.clone())).await;
                check_reached(r.status)?;
                let parsed = higgsfield_parse_usage(r.status, r.body)?;
                days.extend(parsed.days);
                page = parsed.next_page;
                if page.is_none() {
                    break;
                }
            }
            Ok(spend_snapshot(
                id.as_str().into(),
                Some("API".into()),
                days,
                budget_cents,
            ))
        }
        ProviderId::ClaudeApi | ProviderId::OpenaiApi => {
            let mut days: Vec<DailyCost> = Vec::new();
            let mut page: Option<String> = None;
            for _ in 0..MAX_PAGES {
                let request = if id == ProviderId::ClaudeApi {
                    claude_api_cost_request(key.clone(), page.clone())
                } else {
                    openai_api_cost_request(key.clone(), page.clone())
                };
                let r = http::send(request).await;
                check_reached(r.status)?;
                let parsed = if id == ProviderId::ClaudeApi {
                    claude_api_parse_cost(r.status, r.body)?
                } else {
                    openai_api_parse_cost(r.status, r.body)?
                };
                days.extend(parsed.days);
                page = parsed.next_page;
                if page.is_none() {
                    break;
                }
            }
            Ok(spend_snapshot(
                id.as_str().into(),
                Some("Admin key".into()),
                days,
                budget_cents,
            ))
        }
        ProviderId::Copilot => {
            if stored.login.is_none() {
                let r = http::send(copilot_user_request(key.clone())).await;
                check_reached(r.status)?;
                stored.login = Some(copilot_parse_user(r.status, r.body)?);
            }
            let login = stored.login.clone().unwrap_or_default();
            let r = http::send(copilot_usage_request(key, login)?).await;
            check_reached(r.status)?;
            Ok(copilot_parse_usage(r.status, r.body, budget_cents)?)
        }
        _ => Err(ProviderError::new(format!(
            "{} doesn't use a key.",
            id.display_name()
        ))),
    }
}

fn check_reached(status: u16) -> Result<(), ProviderError> {
    if status == 0 {
        Err(ProviderError::new(
            "Couldn't reach the provider. Check your connection.",
        ))
    } else {
        Ok(())
    }
}
