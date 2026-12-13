//! Cursor: plan and on-demand usage for the current billing cycle.
//!
//! Sign-in follows Cursor's SDK login (`@cursor/sdk`). It is Cursor's public login for
//! third-party apps, and it gives Usaige its **own** credential: an API key named after Usaige, visible and
//! revocable in the user's Cursor dashboard.
//! 1. Open [`cursor_login_url`] (PKCE S256 challenge + one-time uuid) in the user's browser.
//! 2. Poll [`cursor_poll_request`] (verifier in the POST body, never in a URL) until the browser finishes.
//! 3. Use the one-time session token once: create the API key ([`cursor_create_key_request`]) and read the email
//!    ([`cursor_me_request`]). The session token is then dropped; only the API key is stored.
//!
//! Usage: exchange the API key for a short-lived token ([`cursor_exchange_request`]) and call
//! `DashboardService/GetCurrentPeriodUsage` and `GetPlanInfo` with it. These are Cursor's RPCs, not a documented
//! public API; parsing is lenient.

use serde_json::{json, Value};

use crate::model::{pretty_plan, HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::{self, is_safe_id, num};
use crate::timeutil::{json_timestamp, now_unix};
use crate::CoreError;

const WEB: &str = "https://cursor.com";
const API: &str = "https://api2.cursor.sh";
const NAME: &str = "Cursor";
const SIGNED_OUT: &str =
    "Usaige's Cursor key expired or was deleted. Click Connect to sign in again.";

// MARK: - Sign-in

/// The browser page that completes the login. `uuid` and `code_challenge` must be URL-safe (UUID, base64url).
#[uniffi::export]
pub fn cursor_login_url(uuid: String, code_challenge: String) -> Result<String, CoreError> {
    if !is_safe_id(&uuid) || !is_safe_id(&code_challenge) {
        return Err(CoreError::parse("Invalid login handshake."));
    }
    Ok(format!(
        "{WEB}/loginDeepControl?challenge={code_challenge}&uuid={uuid}&mode=login&redirectTarget=sdk"
    ))
}

#[uniffi::export]
pub fn cursor_poll_request(uuid: String, code_verifier: String) -> HttpRequest {
    HttpRequest::post_json(
        format!("{API}/auth/poll"),
        json!({ "uuid": uuid, "verifier": code_verifier }),
    )
}

/// `Ok(None)` while the user hasn't finished (404 / 202); the one-time session token once they have.
#[uniffi::export]
pub fn cursor_parse_poll(status: u16, body: String) -> Result<Option<String>, CoreError> {
    if status == 202 || (status == 404 && body.trim() == "Not found") {
        return Ok(None);
    }
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    Ok(root
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_string))
}

/// Creates Usaige's API key with the one-time session token. `expires_at_ms`: unix milliseconds.
#[uniffi::export]
pub fn cursor_create_key_request(
    session_token: String,
    name: String,
    expires_at_ms: i64,
) -> HttpRequest {
    rpc(
        "CreateUserApiKey",
        &session_token,
        json!({ "name": name, "expiresAt": expires_at_ms.to_string() }),
    )
}

#[uniffi::export]
pub fn cursor_parse_create_key(status: u16, body: String) -> Result<String, CoreError> {
    if status == 403 {
        return Err(CoreError::Http {
            status,
            message: "Cursor didn't allow creating an API key. Your team's settings may restrict API keys.".into(),
        });
    }
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    root.get("apiKey")
        .and_then(Value::as_str)
        .filter(|k| !k.is_empty())
        .map(str::to_string)
        .ok_or_else(|| CoreError::parse("Cursor returned no API key."))
}

#[uniffi::export]
pub fn cursor_me_request(token: String) -> HttpRequest {
    rpc("GetMe", &token, json!({}))
}

/// The account email from `GetMe`, when present.
#[uniffi::export]
pub fn cursor_parse_me(status: u16, body: String) -> Option<String> {
    let root = response::json(status, &body, NAME, SIGNED_OUT).ok()?;
    root.get("email")
        .and_then(Value::as_str)
        .filter(|e| !e.is_empty())
        .map(str::to_string)
}

// MARK: - Usage

/// Trades Usaige's API key for a short-lived access token.
#[uniffi::export]
pub fn cursor_exchange_request(api_key: String) -> HttpRequest {
    HttpRequest::post_json(format!("{API}/auth/exchange_user_api_key"), json!({})).bearer(&api_key)
}

#[uniffi::export]
pub fn cursor_parse_exchange(status: u16, body: String) -> Result<String, CoreError> {
    if matches!(status, 400 | 401 | 403) {
        return Err(CoreError::SignInRequired {
            message: SIGNED_OUT.into(),
        });
    }
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    root.get("accessToken")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or_else(|| CoreError::parse("Cursor returned no access token."))
}

#[uniffi::export]
pub fn cursor_period_usage_request(token: String) -> HttpRequest {
    rpc("GetCurrentPeriodUsage", &token, json!({}))
}

#[uniffi::export]
pub fn cursor_plan_info_request(token: String) -> HttpRequest {
    rpc("GetPlanInfo", &token, json!({}))
}

/// Parses `GetCurrentPeriodUsage` (amounts in cents).
#[uniffi::export]
pub fn cursor_parse_period_usage(status: u16, body: String) -> Result<UsageSnapshot, CoreError> {
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    if !root.is_object() {
        return Err(CoreError::parse("Cursor usage has an unexpected shape."));
    }
    let end = json_timestamp(root.get("billingCycleEnd"));
    let cycle = Cycle {
        end,
        seconds: match (json_timestamp(root.get("billingCycleStart")), end) {
            (Some(start), Some(end)) if end > start => Some(end - start),
            _ => None,
        },
    };
    let mut meters = Vec::new();

    if let Some(plan) = root.get("planUsage").filter(|p| p.is_object()) {
        let limit = num(plan.get("limit")).filter(|l| *l > 0.0);
        let used = match (limit, num(plan.get("remaining"))) {
            (Some(l), Some(r)) => Some((l - r).max(0.0)),
            _ => num(plan.get("used")),
        };
        let percent = num(plan.get("totalPercentUsed")).or_else(|| percent_of(used, limit));
        if percent.is_some() || used.is_some() {
            meters.push(meter(
                "plan",
                "Included usage",
                percent,
                used,
                limit,
                MeterUnit::Cents,
                cycle,
            ));
        }
        if let Some(p) = num(plan.get("autoPercentUsed")) {
            meters.push(meter(
                "auto",
                "Auto",
                Some(p),
                None,
                None,
                MeterUnit::Percent,
                cycle,
            ));
        }
        if let Some(p) = num(plan.get("apiPercentUsed")) {
            meters.push(meter(
                "api",
                "API models",
                Some(p),
                None,
                None,
                MeterUnit::Percent,
                cycle,
            ));
        }
    }

    if let Some(spend) = root.get("spendLimitUsage").filter(|s| s.is_object()) {
        for (limit_key, remaining_key, id, label) in [
            (
                "individualLimit",
                "individualRemaining",
                "on_demand",
                "On-demand",
            ),
            (
                "pooledLimit",
                "pooledRemaining",
                "team_on_demand",
                "Team on-demand",
            ),
        ] {
            if let (Some(limit), Some(remaining)) =
                (num(spend.get(limit_key)), num(spend.get(remaining_key)))
            {
                if limit > 0.0 {
                    let used = (limit - remaining).max(0.0);
                    meters.push(meter(
                        id,
                        label,
                        percent_of(Some(used), Some(limit)),
                        Some(used),
                        Some(limit),
                        MeterUnit::Cents,
                        cycle,
                    ));
                }
            }
        }
    }

    Ok(UsageSnapshot {
        provider: "cursor".into(),
        plan: None,
        account: None,
        meters,
        fetched_at: now_unix(),
    })
}

/// Plan name from `GetPlanInfo`, e.g. "Pro".
#[uniffi::export]
pub fn cursor_parse_plan_info(status: u16, body: String) -> Option<String> {
    let root = response::json(status, &body, NAME, SIGNED_OUT).ok()?;
    let name = root.get("planInfo")?.get("planName")?.as_str()?.trim();
    (!name.is_empty()).then(|| pretty_plan(name))
}

// MARK: - Helpers

/// A Connect (JSON) call to Cursor's `DashboardService`.
fn rpc(method: &str, token: &str, body: Value) -> HttpRequest {
    HttpRequest::post_json(format!("{API}/aiserver.v1.DashboardService/{method}"), body)
        .bearer(token)
        .header("Connect-Protocol-Version", "1")
}

fn meter(
    id: &str,
    label: &str,
    used_percent: Option<f64>,
    used: Option<f64>,
    limit: Option<f64>,
    unit: MeterUnit,
    cycle: Cycle,
) -> UsageMeter {
    UsageMeter {
        id: id.into(),
        label: label.into(),
        used_percent,
        used,
        limit,
        unit,
        resets_at: cycle.end,
        window_seconds: cycle.seconds,
    }
}

/// The billing cycle every Cursor meter shares: when it ends and how long it is.
#[derive(Clone, Copy)]
struct Cycle {
    end: Option<i64>,
    seconds: Option<i64>,
}

fn percent_of(used: Option<f64>, limit: Option<f64>) -> Option<f64> {
    match (used, limit) {
        (Some(u), Some(l)) if l > 0.0 => Some(u / l * 100.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_steps() {
        let url = cursor_login_url("0b7c-1".into(), "CH_x-y".into()).unwrap();
        assert_eq!(url, "https://cursor.com/loginDeepControl?challenge=CH_x-y&uuid=0b7c-1&mode=login&redirectTarget=sdk");
        assert!(cursor_login_url("a&b".into(), "c".into()).is_err());

        let poll = cursor_poll_request("u".into(), "v".into());
        assert_eq!(poll.method, "POST");
        assert_eq!(poll.url, "https://api2.cursor.sh/auth/poll");
        assert_eq!(poll.body.as_deref(), Some(r#"{"uuid":"u","verifier":"v"}"#));
        assert_eq!(cursor_parse_poll(404, "Not found".into()).unwrap(), None);
        assert_eq!(
            cursor_parse_poll(200, r#"{"accessToken":"t","refreshToken":"r"}"#.into())
                .unwrap()
                .as_deref(),
            Some("t")
        );
        assert!(cursor_parse_poll(
            404,
            r#"{"message":"Route POST:/auth/poll not found"}"#.into()
        )
        .is_err());

        let key = cursor_create_key_request("t".into(), "Usaige (mac)".into(), 1_800_000_000_000);
        assert!(key
            .url
            .ends_with("aiserver.v1.DashboardService/CreateUserApiKey"));
        assert_eq!(
            key.body.as_deref(),
            Some(r#"{"expiresAt":"1800000000000","name":"Usaige (mac)"}"#)
        );
        assert!(key
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Bearer t"));
        assert!(!key
            .headers
            .iter()
            .any(|h| h.name.to_lowercase().starts_with("x-cursor")));
        assert_eq!(
            cursor_parse_create_key(200, r#"{"apiKey":"key_1"}"#.into()).unwrap(),
            "key_1"
        );
        assert!(matches!(
            cursor_parse_create_key(403, "{}".into()),
            Err(CoreError::Http { status: 403, .. })
        ));
        assert_eq!(
            cursor_parse_me(200, r#"{"email":"a@b.c"}"#.into()).as_deref(),
            Some("a@b.c")
        );
    }

    #[test]
    fn exchange() {
        assert_eq!(
            cursor_parse_exchange(200, r#"{"accessToken":"jwt"}"#.into()).unwrap(),
            "jwt"
        );
        assert!(matches!(
            cursor_parse_exchange(
                401,
                r#"{"code":"error","message":"Invalid User API Key"}"#.into()
            ),
            Err(CoreError::SignInRequired { .. })
        ));
    }

    #[test]
    fn parses_period_usage() {
        let json = r#"{"billingCycleStart":"1761955200000","billingCycleEnd":"1764547200000","enabled":true,
            "planUsage":{"apiPercentUsed":40,"autoPercentUsed":20,"limit":40000,"remaining":30000,"totalPercentUsed":25},
            "spendLimitUsage":{"individualLimit":50000,"individualRemaining":38000,"limitType":"user"}}"#;
        let snap = cursor_parse_period_usage(200, json.into()).unwrap();
        let ids: Vec<&str> = snap.meters.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["plan", "auto", "api", "on_demand"]);
        assert_eq!(snap.meters[0].used, Some(10_000.0));
        assert_eq!(snap.meters[0].used_percent, Some(25.0));
        assert_eq!(snap.meters[0].resets_at, Some(1_764_547_200));
        assert_eq!(snap.meters[0].window_seconds, Some(30 * 86_400));
        assert_eq!(snap.meters[3].used_percent, Some(24.0));
        assert_eq!(
            cursor_parse_plan_info(200, r#"{"planInfo":{"planName":"pro"}}"#.into()).as_deref(),
            Some("Pro")
        );
        assert!(matches!(
            cursor_parse_period_usage(200, "[]".into()),
            Err(CoreError::Parse { .. })
        ));
    }
}
