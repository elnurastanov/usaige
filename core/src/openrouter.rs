//! OpenRouter: spend and limits of the user's own API key, from `GET https://openrouter.ai/api/v1/key`.
//!
//! Any OpenRouter API key works (a free one too); Usaige keeps it in the OS secret store. The key's own spending
//! cap, set on OpenRouter, becomes the meter's limit, so OpenRouter needs no budget in Usaige. Amounts are dollars.
//! - `effective_budget` (when set) or `limit` / `limit_remaining` / `limit_reset` → "Key limit"
//! - `usage_monthly` → "This month" (UTC month)
//! - `free_model_daily_requests` → "Free requests today" (free models, resets at midnight UTC; 50 a day on a new
//!   free key). A limit of 0 means no limit.

use serde_json::Value;

use crate::model::{HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::{self, num};
use crate::spend::month_meter;
use crate::timeutil::{
    day_start, json_timestamp, month_start, next_month_start, next_week_start, now_unix,
};
use crate::CoreError;

const NAME: &str = "OpenRouter";
const SIGNED_OUT: &str =
    "OpenRouter didn't accept Usaige's key. It may have been deleted. Click Connect to add a new one.";

#[uniffi::export]
pub fn openrouter_key_request(api_key: String) -> HttpRequest {
    HttpRequest::get("https://openrouter.ai/api/v1/key").bearer(&api_key)
}

#[uniffi::export]
pub fn openrouter_parse_key(status: u16, body: String) -> Result<UsageSnapshot, CoreError> {
    parse_at(status, &body, now_unix())
}

fn parse_at(status: u16, body: &str, now: i64) -> Result<UsageSnapshot, CoreError> {
    let root = response::json(status, body, NAME, SIGNED_OUT)?;
    let data = root
        .get("data")
        .filter(|d| d.is_object())
        .ok_or_else(|| CoreError::parse("OpenRouter's key info has an unexpected shape."))?;
    let free_tier = data.get("is_free_tier").and_then(Value::as_bool) == Some(true);
    let mut meters = Vec::new();

    if let Some(m) =
        budget_meter(data.get("effective_budget"), now).or_else(|| key_limit_meter(data, now))
    {
        meters.push(m);
    }

    if let Some(free) = data
        .get("free_model_daily_requests")
        .filter(|f| f.is_object())
    {
        let (used, limit) = (
            num(free.get("used")),
            num(free.get("limit")).filter(|l| *l > 0.0),
        );
        if let (Some(used), Some(limit)) = (used, limit) {
            if free_tier || used > 0.0 {
                let today = day_start(now);
                meters.push(UsageMeter {
                    id: "free_requests".into(),
                    label: "Free requests today".into(),
                    used_percent: Some(used / limit * 100.0),
                    used: Some(used),
                    limit: Some(limit),
                    unit: MeterUnit::Requests,
                    resets_at: Some(today + 86_400),
                    window_seconds: Some(86_400),
                });
            }
        }
    }

    if let Some(month) = num(data.get("usage_monthly")) {
        meters.push(month_meter("month", "This month", month * 100.0, None, now));
    }
    if meters.is_empty() {
        return Err(CoreError::parse(
            "OpenRouter's key info has no usage in it.",
        ));
    }
    Ok(UsageSnapshot {
        provider: "openrouter".into(),
        plan: Some(if free_tier { "Free tier" } else { "API key" }.into()),
        account: None,
        meters,
        fetched_at: now,
    })
}

/// A budget from `effective_budget`: `limit_usd`, `spend_usd`, `resets_at`, `reset_interval`.
fn budget_meter(budget: Option<&Value>, now: i64) -> Option<UsageMeter> {
    let b = budget.filter(|b| b.is_object())?;
    let limit = num(b.get("limit_usd")).filter(|l| *l > 0.0)? * 100.0;
    let spent = num(b.get("spend_usd"))
        .map(|s| s * 100.0)
        .or_else(|| num(b.get("remaining_usd")).map(|r| limit - r * 100.0))?
        .max(0.0);
    let interval = b.get("reset_interval").and_then(Value::as_str);
    let resets_at = json_timestamp(b.get("resets_at")).or_else(|| next_reset(interval, now));
    Some(limit_meter(
        "Budget",
        spent,
        limit,
        resets_at,
        window(interval, now),
    ))
}

/// The key's own credit limit.
fn key_limit_meter(data: &Value, now: i64) -> Option<UsageMeter> {
    let limit = num(data.get("limit")).filter(|l| *l > 0.0)? * 100.0;
    let interval = data.get("limit_reset").and_then(Value::as_str);
    let spent = match num(data.get("limit_remaining")) {
        Some(remaining) => limit - remaining * 100.0,
        None => {
            let key = match interval {
                Some("daily") => "usage_daily",
                Some("weekly") => "usage_weekly",
                Some("monthly") => "usage_monthly",
                _ => "usage",
            };
            num(data.get(key))? * 100.0
        }
    }
    .max(0.0);
    Some(limit_meter(
        "Key limit",
        spent,
        limit,
        next_reset(interval, now),
        window(interval, now),
    ))
}

fn limit_meter(
    label: &str,
    spent: f64,
    limit: f64,
    resets_at: Option<i64>,
    window: Option<i64>,
) -> UsageMeter {
    UsageMeter {
        id: "key_limit".into(),
        label: label.into(),
        used_percent: Some(spent / limit * 100.0),
        used: Some(spent),
        limit: Some(limit),
        unit: MeterUnit::Cents,
        resets_at,
        window_seconds: window,
    }
}

fn next_reset(interval: Option<&str>, now: i64) -> Option<i64> {
    match interval? {
        "daily" => Some(day_start(now) + 86_400),
        "weekly" => Some(next_week_start(now)),
        "monthly" => Some(next_month_start(now)),
        _ => None,
    }
}

fn window(interval: Option<&str>, now: i64) -> Option<i64> {
    match interval? {
        "daily" => Some(86_400),
        "weekly" => Some(7 * 86_400),
        "monthly" => Some(next_month_start(now) - month_start(now)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/openrouter_key.json");
    const NOW: i64 = 1_797_187_200; // 2026-12-13T18:40:00Z

    /// A real answer for a new free key (December 2026; ids redacted): $0 limits, 50 free requests a day.
    #[test]
    fn parses_a_live_free_key() {
        let live = include_str!("../tests/fixtures/openrouter_key_free_live.json");
        let s = parse_at(200, live, NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Free tier"));
        let ids: Vec<&str> = s.meters.iter().map(|m| m.id.as_str()).collect();
        // A $0 limit isn't a budget: no "Key limit" meter.
        assert_eq!(ids, ["free_requests", "month"]);
        assert_eq!(s.meters[0].limit, Some(50.0));
        assert_eq!(s.meters[0].used_percent, Some(0.0));
        assert_eq!(s.meters[1].used, Some(0.0));
    }

    #[test]
    fn parses_key_with_monthly_limit() {
        let s = parse_at(200, FIXTURE, NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("API key"));
        let ids: Vec<&str> = s.meters.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["key_limit", "free_requests", "month"]);
        let limit = &s.meters[0];
        assert!((limit.used.unwrap() - 1240.0).abs() < 1e-6);
        assert_eq!(limit.limit, Some(5000.0));
        assert!((limit.used_percent.unwrap() - 24.8).abs() < 1e-6);
        assert_eq!(limit.resets_at, Some(1_798_761_600)); // 2027-01-01
        assert_eq!(s.meters[1].used, Some(3.0));
        assert!((s.meters[2].used.unwrap() - 1240.0).abs() < 1e-6);
        assert_eq!(s.meters[2].used_percent, None);
    }

    #[test]
    fn free_key_without_limit() {
        let json = r#"{"data":{"limit":null,"limit_remaining":null,"limit_reset":null,"usage":0,"usage_monthly":0,
            "is_free_tier":true,"effective_budget":null,"free_model_daily_requests":{"used":0,"limit":50,"remaining":50}}}"#;
        let s = parse_at(200, json, NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Free tier"));
        let ids: Vec<&str> = s.meters.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["free_requests", "month"]);
        assert_eq!(s.meters[0].resets_at, Some(1_797_206_400)); // tomorrow 00:00 UTC
    }

    #[test]
    fn effective_budget_wins() {
        let json = r#"{"data":{"limit":100,"limit_remaining":90,"usage_monthly":3,
            "effective_budget":{"limit_usd":20,"spend_usd":19,"remaining_usd":1,"reset_interval":"weekly","resets_at":null}}}"#;
        let s = parse_at(200, json, NOW).unwrap();
        assert_eq!(s.meters[0].label, "Budget");
        assert!((s.meters[0].used_percent.unwrap() - 95.0).abs() < 1e-9);
        assert_eq!(s.meters[0].resets_at, Some(1_797_206_400)); // Monday 2026-12-14
    }

    #[test]
    fn errors() {
        assert!(matches!(
            parse_at(401, r#"{"error":{"code":401,"message":"No auth"}}"#, NOW),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            parse_at(200, "{}", NOW),
            Err(CoreError::Parse { .. })
        ));
    }
}
