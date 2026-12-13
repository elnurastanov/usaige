//! Anthropic: Claude Pro / Max / Team limits.
//!
//! Parses Claude's plan limits (`five_hour`, `seven_day`, per-model weekly windows, `extra_usage`). The same shape
//! comes from Claude Code's `get_usage` answer (`rate_limits`, see [`crate::claude_code`]) and claude.ai.

use serde_json::Value;

use crate::model::{pretty_plan, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::num;
use crate::timeutil::{json_timestamp, now_unix};
use crate::CoreError;

/// Turns a `rate_limits` object into a snapshot; `plan` as reported (prettified when lowercase).
pub(crate) fn parse_rate_limits(
    root: &Value,
    plan: Option<String>,
) -> Result<UsageSnapshot, CoreError> {
    if !root.is_object() {
        return Err(CoreError::parse("Claude usage has an unexpected shape."));
    }

    const HOURS_5: i64 = 5 * 3600;
    const DAYS_7: i64 = 7 * 86_400;
    let windows = [
        ("five_hour", "session", "Session (5h)", HOURS_5),
        ("seven_day", "weekly", "Weekly", DAYS_7),
        ("seven_day_opus", "weekly_opus", "Weekly · Opus", DAYS_7),
        (
            "seven_day_sonnet",
            "weekly_sonnet",
            "Weekly · Sonnet",
            DAYS_7,
        ),
    ];
    let mut meters: Vec<UsageMeter> = windows
        .iter()
        .filter_map(|(key, id, label, seconds)| window_meter(root.get(*key), id, label, *seconds))
        .collect();

    if let Some(extra) = root
        .get("extra_usage")
        .filter(|e| e.get("is_enabled").and_then(Value::as_bool) == Some(true))
    {
        if let Some(percent) = num(extra.get("utilization")) {
            meters.push(UsageMeter {
                id: "extra".into(),
                label: "Extra usage".into(),
                used_percent: Some(percent),
                used: None,
                limit: None,
                unit: MeterUnit::Percent,
                resets_at: None,
                window_seconds: None,
            });
        }
    }

    if meters.is_empty() {
        return Err(CoreError::parse(
            "Claude usage has no limits in it; the API may have changed.",
        ));
    }

    Ok(UsageSnapshot {
        provider: "anthropic".into(),
        plan: plan.map(|p| {
            if p.chars().any(char::is_uppercase) {
                p
            } else {
                pretty_plan(&p)
            }
        }),
        account: None,
        meters,
        fetched_at: now_unix(),
    })
}

fn window_meter(
    value: Option<&Value>,
    id: &str,
    label: &str,
    window_seconds: i64,
) -> Option<UsageMeter> {
    let window = value.filter(|v| v.is_object())?;
    let percent =
        num(window.get("utilization_precise")).or_else(|| num(window.get("utilization")))?;
    Some(UsageMeter {
        id: id.into(),
        label: label.into(),
        used_percent: Some(percent),
        used: None,
        limit: None,
        unit: MeterUnit::Percent,
        resets_at: json_timestamp(window.get("resets_at")),
        window_seconds: Some(window_seconds),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/anthropic_usage.json");

    fn parse(json: &str, plan: Option<&str>) -> Result<UsageSnapshot, CoreError> {
        parse_rate_limits(&serde_json::from_str(json).unwrap(), plan.map(String::from))
    }

    #[test]
    fn parses_session_and_weekly() {
        let snap = parse(FIXTURE, Some("Pro")).unwrap();
        assert_eq!(snap.plan.as_deref(), Some("Pro"));
        let ids: Vec<&str> = snap.meters.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["session", "weekly"]);
        assert_eq!(snap.meters[0].used_percent, Some(4.0));
        assert_eq!(snap.meters[1].used_percent, Some(3.5));
        assert_eq!(snap.meters[0].resets_at, Some(1_797_187_200));
        assert_eq!(snap.meters[0].window_seconds, Some(5 * 3600));
    }

    #[test]
    fn model_windows_and_extra_usage_are_included_when_present() {
        let json = r#"{
            "five_hour": {"utilization": 80, "resets_at": "2026-12-13T18:40:00Z"},
            "seven_day": {"utilization": 41, "resets_at": null},
            "seven_day_opus": {"utilization": 12.5},
            "seven_day_sonnet": null,
            "extra_usage": {"is_enabled": true, "utilization": 20}
        }"#;
        let snap = parse(json, Some("max")).unwrap();
        let ids: Vec<&str> = snap.meters.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["session", "weekly", "weekly_opus", "extra"]);
        assert_eq!(snap.plan.as_deref(), Some("Max"));
    }

    #[test]
    fn no_limits_is_an_error() {
        assert!(matches!(parse("{}", None), Err(CoreError::Parse { .. })));
    }
}
