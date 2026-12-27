//! ElevenLabs: credits used this period, from `GET https://api.elevenlabs.io/v1/user/subscription`.
//!
//! The user pastes an ElevenLabs API key (header `xi-api-key`); a restricted key needs the "User → Read"
//! permission. `character_count` / `character_limit` are the plan's credits (ElevenLabs still calls them
//! characters) and `next_character_count_reset_unix` is when they refill. `tier` becomes the plan name. A
//! non-zero `current_overage` in US dollars shows as an extra "Overage" meter.
//!
//! Built from ElevenLabs' API docs; not yet checked against a live answer.

use serde_json::Value;

use crate::model::{pretty_plan, HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::{self, num};
use crate::timeutil::{epoch_to_seconds, now_unix};
use crate::CoreError;

const NAME: &str = "ElevenLabs";
const SIGNED_OUT: &str = "ElevenLabs didn't accept Usaige's key. It may have been deleted, or it lacks the \"User → Read\" permission. Click Connect to add a new one.";

#[uniffi::export]
pub fn elevenlabs_subscription_request(api_key: String) -> HttpRequest {
    HttpRequest::get("https://api.elevenlabs.io/v1/user/subscription").header("xi-api-key", api_key)
}

#[uniffi::export]
pub fn elevenlabs_parse_subscription(
    status: u16,
    body: String,
) -> Result<UsageSnapshot, CoreError> {
    parse_at(status, &body, now_unix())
}

fn parse_at(status: u16, body: &str, now: i64) -> Result<UsageSnapshot, CoreError> {
    let root = response::json(status, body, NAME, SIGNED_OUT)?;
    let used = num(root.get("character_count"));
    let limit = num(root.get("character_limit"));
    let (Some(used), Some(limit)) = (used, limit) else {
        return Err(CoreError::parse(
            "ElevenLabs' subscription has an unexpected shape.",
        ));
    };
    let resets_at = root
        .get("next_character_count_reset_unix")
        .and_then(Value::as_i64)
        .map(epoch_to_seconds);
    let period = root
        .get("character_refresh_period")
        .or_else(|| root.get("billing_period"))
        .and_then(Value::as_str);
    let mut meters = vec![UsageMeter {
        id: "credits".into(),
        label: "Credits".into(),
        used_percent: (limit > 0.0).then_some(used / limit * 100.0),
        used: Some(used),
        limit: (limit > 0.0).then_some(limit),
        unit: MeterUnit::Requests,
        resets_at,
        window_seconds: window(period),
    }];

    if let Some(overage) = root.get("current_overage").filter(|o| o.is_object()) {
        let usd = overage
            .get("currency")
            .and_then(Value::as_str)
            .is_none_or(|c| c.eq_ignore_ascii_case("usd"));
        if let Some(amount) = num(overage.get("amount")).filter(|a| *a > 0.0 && usd) {
            meters.push(UsageMeter {
                id: "overage".into(),
                label: "Overage".into(),
                used_percent: None,
                used: Some(amount * 100.0),
                limit: None,
                unit: MeterUnit::Cents,
                resets_at,
                window_seconds: None,
            });
        }
    }

    Ok(UsageSnapshot {
        provider: "elevenlabs".into(),
        plan: root
            .get("tier")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(pretty_plan),
        account: None,
        meters,
        fetched_at: now,
    })
}

/// Rough length of a refill period (enough to draw "time left in the window").
fn window(period: Option<&str>) -> Option<i64> {
    let days = match period? {
        "monthly_period" => 30,
        "3_month_period" => 91,
        "6_month_period" => 182,
        "annual_period" => 365,
        _ => return None,
    };
    Some(days * 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/elevenlabs_subscription.json");
    const NOW: i64 = 1_797_187_200;

    #[test]
    fn request() {
        let r = elevenlabs_subscription_request("el-test".into());
        assert_eq!(r.url, "https://api.elevenlabs.io/v1/user/subscription");
        assert!(r
            .headers
            .iter()
            .any(|h| h.name == "xi-api-key" && h.value == "el-test"));
    }

    #[test]
    fn parses_documented_example() {
        let s = parse_at(200, FIXTURE, NOW).unwrap();
        assert_eq!(s.provider, "elevenlabs");
        assert_eq!(s.plan.as_deref(), Some("Starter"));
        assert_eq!(s.meters.len(), 1);
        let m = &s.meters[0];
        assert_eq!(m.used, Some(1000.0));
        assert_eq!(m.limit, Some(10_000.0));
        assert!((m.used_percent.unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(m.resets_at, Some(1_738_356_858));
        assert_eq!(m.window_seconds, Some(30 * 86_400));
    }

    /// A real answer for a free account (December 2026).
    #[test]
    fn parses_a_live_free_account() {
        let live = include_str!("../tests/fixtures/elevenlabs_subscription_free_live.json");
        let s = parse_at(200, live, NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Free"));
        assert_eq!(s.meters.len(), 1); // overage "0" adds no meter
        let m = &s.meters[0];
        assert_eq!(m.used, Some(0.0));
        assert_eq!(m.limit, Some(10_000.0));
        assert_eq!(m.used_percent, Some(0.0));
        assert_eq!(m.resets_at, Some(1_800_478_245));
        assert_eq!(m.window_seconds, Some(30 * 86_400));
    }

    #[test]
    fn overage_and_errors() {
        let json = r#"{"tier":"creator","character_count":120000,"character_limit":100000,
            "current_overage":{"amount":"4.50","currency":"usd"},"next_character_count_reset_unix":1797206400000}"#;
        let s = parse_at(200, json, NOW).unwrap();
        assert!((s.meters[0].used_percent.unwrap() - 120.0).abs() < 1e-9);
        assert_eq!(s.meters[0].resets_at, Some(1_797_206_400)); // milliseconds are tolerated
        assert_eq!(s.meters[1].id, "overage");
        assert_eq!(s.meters[1].used, Some(450.0));
        assert!(matches!(
            parse_at(401, "{}", NOW),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            parse_at(200, "{}", NOW),
            Err(CoreError::Parse { .. })
        ));
    }
}
