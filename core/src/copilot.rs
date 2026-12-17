//! GitHub Copilot: this month's GitHub AI Credits from GitHub's official billing REST API.
//!
//! Since June 2026 every Copilot plan bills in AI Credits (1 credit = $0.01) with a monthly allowance that resets
//! at 00:00 UTC on the 1st (Pro 1,500, Pro+ 7,000, Max 20,000). The user pastes a **fine-grained personal access
//! token** with the account permission "Plan" (read); Usaige keeps it in the OS secret store.
//! 1. `GET https://api.github.com/user` → the login (`copilot_user_request`).
//! 2. `GET /users/{login}/settings/billing/ai_credit/usage?year=&month=` → usage items for this month.
//!
//! The API reports usage, not the allowance, so the allowance is the user's budget in Usaige (in dollars, e.g. $15
//! for Pro). Only usage billed to the personal account is listed: Copilot paid by an organization isn't.

use serde_json::Value;

use crate::model::{HttpRequest, UsageSnapshot};
use crate::response::{self, is_safe_id, num};
use crate::spend::month_meter;
use crate::timeutil::{civil_from_days, now_unix};
use crate::CoreError;

const API: &str = "https://api.github.com";
const NAME: &str = "GitHub";
const SIGNED_OUT: &str =
    "GitHub didn't accept Usaige's token. It may have expired or been deleted. Click Connect to add a new one.";

fn github(url: String, token: &str) -> HttpRequest {
    HttpRequest::get(url)
        .bearer(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2026-03-10")
}

#[uniffi::export]
pub fn copilot_user_request(token: String) -> HttpRequest {
    github(format!("{API}/user"), &token)
}

/// The account's login from `GET /user`.
#[uniffi::export]
pub fn copilot_parse_user(status: u16, body: String) -> Result<String, CoreError> {
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    root.get("login")
        .and_then(Value::as_str)
        .filter(|l| is_safe_id(l))
        .map(str::to_string)
        .ok_or_else(|| CoreError::parse("GitHub returned no account name."))
}

/// This month's AI Credit usage. `login` comes from [`copilot_parse_user`].
#[uniffi::export]
pub fn copilot_usage_request(token: String, login: String) -> Result<HttpRequest, CoreError> {
    usage_request_at(&token, &login, now_unix())
}

fn usage_request_at(token: &str, login: &str, now: i64) -> Result<HttpRequest, CoreError> {
    if !is_safe_id(login) {
        return Err(CoreError::parse(
            "GitHub returned an unexpected account name.",
        ));
    }
    let (year, month, _) = civil_from_days(now.div_euclid(86_400));
    Ok(github(
        format!("{API}/users/{login}/settings/billing/ai_credit/usage?year={year}&month={month}"),
        token,
    ))
}

/// Credits used this month against the allowance (`allowance_cents`: the user's budget; 1 credit = 1 cent).
#[uniffi::export]
pub fn copilot_parse_usage(
    status: u16,
    body: String,
    allowance_cents: Option<f64>,
) -> Result<UsageSnapshot, CoreError> {
    parse_at(status, &body, allowance_cents, now_unix())
}

fn parse_at(
    status: u16,
    body: &str,
    allowance: Option<f64>,
    now: i64,
) -> Result<UsageSnapshot, CoreError> {
    match status {
        403 => {
            return Err(CoreError::Http {
                status,
                message: "The token can't read billing. Give it the account permission \"Plan\" (read).".into(),
            })
        }
        404 => {
            return Err(CoreError::Http {
                status,
                message: "GitHub has no Copilot usage billed to this account. Copilot paid by an organization isn't shown."
                    .into(),
            })
        }
        _ => {}
    }
    let root = response::json(status, body, NAME, SIGNED_OUT)?;
    let items = root
        .get("usageItems")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::parse("GitHub's Copilot usage has an unexpected shape."))?;
    let credits: f64 = items
        .iter()
        .filter(|i| {
            i.get("product")
                .and_then(Value::as_str)
                .is_none_or(|p| p.to_ascii_lowercase().contains("copilot"))
        })
        .map(item_credits)
        .sum();
    Ok(UsageSnapshot {
        provider: "copilot".into(),
        plan: allowance.and_then(plan_for),
        account: root.get("user").and_then(Value::as_str).map(str::to_string),
        meters: vec![month_meter(
            "credits",
            "AI credits",
            credits,
            allowance,
            now,
        )],
        fetched_at: now,
    })
}

/// Credits of one usage item: its quantity when it counts credits, else its gross amount in dollars × 100.
fn item_credits(item: &Value) -> f64 {
    let unit = item
        .get("unitType")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if unit.contains("credit") {
        if let Some(q) = num(item.get("grossQuantity")) {
            return q;
        }
    }
    num(item.get("grossAmount"))
        .map(|d| d * 100.0)
        .unwrap_or(0.0)
}

/// The plan an allowance belongs to, when it is one of the individual plans' allowances.
fn plan_for(allowance_cents: f64) -> Option<String> {
    let plan = match allowance_cents.round() as i64 {
        1_500 => "Pro",
        7_000 => "Pro+",
        20_000 => "Max",
        _ => return None,
    };
    Some(plan.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/copilot_ai_credit_usage.json");
    const NOW: i64 = 1_797_187_200; // 2026-12-13

    #[test]
    fn requests() {
        assert_eq!(
            copilot_user_request("t".into()).url,
            "https://api.github.com/user"
        );
        let r = usage_request_at("t", "octo-cat", NOW).unwrap();
        assert_eq!(
            r.url,
            "https://api.github.com/users/octo-cat/settings/billing/ai_credit/usage?year=2026&month=12"
        );
        assert!(r
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Bearer t"));
        assert!(usage_request_at("t", "../x", NOW).is_err());
        assert_eq!(
            copilot_parse_user(200, r#"{"login":"octocat"}"#.into()).unwrap(),
            "octocat"
        );
    }

    #[test]
    fn adds_up_credits() {
        let s = parse_at(200, FIXTURE, Some(1500.0), NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Pro"));
        assert_eq!(s.account.as_deref(), Some("octocat"));
        let m = &s.meters[0];
        assert_eq!(m.used, Some(1320.0));
        assert!((m.used_percent.unwrap() - 88.0).abs() < 1e-9);
        assert_eq!(m.resets_at, Some(1_798_761_600));
        // Without a credit unit, dollars become credits.
        let dollars = r#"{"usageItems":[{"product":"copilot","unitType":"requests","grossQuantity":4,"grossAmount":0.16}]}"#;
        assert!(
            (parse_at(200, dollars, None, NOW).unwrap().meters[0]
                .used
                .unwrap()
                - 16.0)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn errors() {
        assert!(matches!(
            parse_at(401, "{}", None, NOW),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            parse_at(403, "{}", None, NOW),
            Err(CoreError::Http { status: 403, .. })
        ));
        assert!(matches!(
            parse_at(404, "{}", None, NOW),
            Err(CoreError::Http { status: 404, .. })
        ));
        assert!(matches!(
            parse_at(200, "{}", None, NOW),
            Err(CoreError::Parse { .. })
        ));
    }
}
