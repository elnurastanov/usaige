//! Gemini (Google AI plans) through the user's own Antigravity CLI.
//!
//! Usaige runs `agy usage --json` (Antigravity CLI 1.5.22+). The answer (captured from a free Google account,
//! December 2026): `{"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [{"name": "Gemini Models",
//! "buckets": [{"id": "gemini-weekly", "name": "Weekly Limit Remaining", "window": "weekly",
//! "remaining_fraction": 1, "reset_time": "2026-12-24T13:32:23Z"}]}]}}}`. Models in a group share the limit.
//! The CLI keeps its own Google sign-in; Usaige never sees it. Not available when the CLI is signed in with a
//! Gemini API key.
//!
//! Other plans may have more groups and windows than the free one; anything else that looks like a quota row (a
//! used or remaining share or counts, a window, a reset time) is read too, so a changed shape degrades gently.

use serde_json::Value;

use crate::model::{MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::num;
use crate::timeutil::{json_timestamp, now_unix};
use crate::CoreError;

#[uniffi::export]
pub fn antigravity_usage_args() -> Vec<String> {
    vec!["usage".into(), "--json".into()]
}

#[uniffi::export]
pub fn antigravity_parse_usage(exit_code: i32, stdout: String) -> Result<UsageSnapshot, CoreError> {
    let text = stdout.trim();
    let root: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        // `--output-format stream-json` style: one object per line.
        Err(_) => Value::Array(
            text.lines()
                .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
                .collect(),
        ),
    };
    let lower = text.to_ascii_lowercase();
    if exit_code != 0 || root.as_array().is_some_and(Vec::is_empty) {
        if lower.contains("api key") {
            return Err(CoreError::SignInRequired {
                message: "Antigravity CLI is signed in with an API key, so it has no plan quotas to show.".into(),
            });
        }
        if lower.contains("sign in")
            || lower.contains("login")
            || lower.contains("log in")
            || lower.contains("auth")
        {
            return Err(CoreError::SignInRequired {
                message: "Antigravity CLI isn't signed in. Run agy and sign in with Google, then click Connect."
                    .into(),
            });
        }
        return Err(CoreError::parse(
            "Antigravity CLI didn't print usage. Update it to 1.5.22 or later.",
        ));
    }

    // An answer object with a status other than SUCCESS: show its message.
    let answers: Vec<&Value> = match &root {
        Value::Array(items) => items.iter().collect(),
        v => vec![v],
    };
    if let Some(failed) = answers.iter().find(|a| {
        a.get("status")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.eq_ignore_ascii_case("success"))
    }) {
        let message = failed
            .get("response")
            .or_else(|| failed.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("Antigravity CLI couldn't read usage.")
            .trim()
            .to_string();
        let lower = message.to_ascii_lowercase();
        if ["sign in", "log in", "login", "auth"]
            .iter()
            .any(|w| lower.contains(w))
        {
            return Err(CoreError::SignInRequired {
                message: "Antigravity CLI isn't signed in. Run agy and sign in with Google, then click Connect."
                    .into(),
            });
        }
        return Err(CoreError::parse(message));
    }

    let mut meters: Vec<UsageMeter> = Vec::new();
    // The documented answer: groups of models, each with its buckets.
    for answer in &answers {
        let groups = answer
            .pointer("/command/data/groups")
            .and_then(Value::as_array);
        for group in groups.into_iter().flatten() {
            let name = group.get("name").and_then(Value::as_str);
            let buckets = group.get("buckets").and_then(Value::as_array);
            meters.extend(
                buckets
                    .into_iter()
                    .flatten()
                    .filter_map(|b| meter(b, name.map(group_label))),
            );
        }
    }
    // Any other shape: rows found by meaning.
    if meters.is_empty() {
        let mut rows = Vec::new();
        collect_rows(&root, &mut rows, 0);
        meters = rows.iter().filter_map(|r| meter(r, None)).collect();
    }
    // Gemini first, shortest window first within a group.
    meters.sort_by_key(|m| {
        (
            !m.label.to_ascii_lowercase().starts_with("gemini"),
            m.window_seconds.unwrap_or(i64::MAX),
        )
    });
    let mut seen = std::collections::HashSet::new();
    meters.retain(|m| seen.insert(m.id.clone()));
    if meters.is_empty() {
        return Err(CoreError::parse(
            "Antigravity CLI's usage output isn't in a shape Usaige knows yet.",
        ));
    }
    let plan = ["plan", "tier", "subscription", "planName", "plan_name"]
        .iter()
        .find_map(|k| root.get(*k).and_then(Value::as_str))
        .map(str::to_string);
    Ok(UsageSnapshot {
        provider: "gemini".into(),
        plan,
        account: ["email", "account"]
            .iter()
            .find_map(|k| root.get(*k).and_then(Value::as_str))
            .map(str::to_string),
        meters,
        fetched_at: now_unix(),
    })
}

/// Objects anywhere in the answer that look like a quota row (they carry a used/remaining share or counts).
fn collect_rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>, depth: u8) {
    if depth > 6 {
        return;
    }
    match v {
        Value::Object(map) => {
            if used_percent(v).is_some() {
                out.push(v);
                return;
            }
            for child in map.values() {
                collect_rows(child, out, depth + 1);
            }
        }
        Value::Array(items) => items.iter().for_each(|i| collect_rows(i, out, depth + 1)),
        _ => {}
    }
}

fn first<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| v.get(*k).filter(|x| !x.is_null()))
}

fn used_percent(v: &Value) -> Option<f64> {
    if let Some(p) = num(first(
        v,
        &[
            "usedPercent",
            "used_percent",
            "percentUsed",
            "percent_used",
            "utilization",
        ],
    )) {
        return Some(p);
    }
    if let Some(p) = num(first(
        v,
        &[
            "remainingPercent",
            "remaining_percent",
            "percentRemaining",
            "percent_remaining",
            "percentLeft",
            "percent_left",
        ],
    )) {
        return Some(100.0 - p);
    }
    if let Some(f) = num(first(
        v,
        &[
            "remainingFraction",
            "remaining_fraction",
            "fractionRemaining",
        ],
    )) {
        return Some((1.0 - f) * 100.0);
    }
    let limit = num(first(v, &["limit", "max", "quota", "total"])).filter(|l| *l > 0.0)?;
    if let Some(used) = num(first(v, &["used", "usage", "consumed"])) {
        return Some(used / limit * 100.0);
    }
    num(first(v, &["remaining", "left"])).map(|r| (limit - r) / limit * 100.0)
}

/// "Gemini Models" → "Gemini", "Claude and GPT Models" → "Claude and GPT".
fn group_label(name: &str) -> String {
    let name = name.trim();
    name.strip_suffix(" Models")
        .or_else(|| name.strip_suffix(" models"))
        .unwrap_or(name)
        .to_string()
}

fn meter(row: &Value, group: Option<String>) -> Option<UsageMeter> {
    let percent = used_percent(row)?;
    let group = group.unwrap_or_else(|| {
        first(
            row,
            &[
                "modelGroup",
                "model_group",
                "group",
                "model",
                "name",
                "displayName",
                "display_name",
            ],
        )
        .and_then(Value::as_str)
        .unwrap_or("Gemini")
        .to_string()
    });
    let minutes = num(first(
        row,
        &["windowDurationMins", "window_minutes", "windowMinutes"],
    ))
    .map(|m| m as i64);
    let window_text = first(
        row,
        &[
            "window",
            "limitType",
            "limit_type",
            "period",
            "type",
            "kind",
            "limit",
            "duration",
        ],
    )
    .and_then(Value::as_str)
    .unwrap_or_default()
    .to_ascii_lowercase();
    let (window, seconds) = match minutes {
        Some(300) => ("5h", Some(5 * 3600)),
        Some(10_080) => ("Weekly", Some(7 * 86_400)),
        _ if window_text.contains("week") || window_text.contains("7") => {
            ("Weekly", Some(7 * 86_400))
        }
        _ if window_text.contains('5')
            || window_text.contains("five")
            || window_text.contains("hour") =>
        {
            ("5h", Some(5 * 3600))
        }
        _ if window_text.contains("day") => ("Daily", Some(86_400)),
        _ => ("Limit", None),
    };
    let slug: String = group
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    Some(UsageMeter {
        id: format!("{slug}_{}", window.to_ascii_lowercase()),
        label: format!("{group} · {window}"),
        used_percent: Some(percent.clamp(0.0, 1000.0)),
        used: None,
        limit: None,
        unit: MeterUnit::Percent,
        resets_at: json_timestamp(first(
            row,
            &[
                "resetsAt",
                "resets_at",
                "resetTime",
                "reset_time",
                "resetAt",
                "reset_at",
                "reset",
            ],
        )),
        window_seconds: seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from `agy usage --json` on a free Google account.
    const REAL: &str = include_str!("../tests/fixtures/antigravity_usage.json");

    #[test]
    fn parses_the_real_answer() {
        let s = antigravity_parse_usage(0, REAL.into()).unwrap();
        assert_eq!(s.plan, None);
        assert_eq!(s.meters.len(), 1);
        let m = &s.meters[0];
        assert_eq!(m.label, "Gemini · Weekly");
        assert_eq!(m.id, "gemini_weekly");
        assert_eq!(m.used_percent, Some(0.0));
        assert_eq!(m.window_seconds, Some(7 * 86_400));
        assert_eq!(m.resets_at, Some(1_798_119_143)); // 2026-12-24T13:32:23Z
                                                      // The app also collects stderr, after stdout.
        let with_log = format!("{REAL}\nsome log line on stderr\n");
        assert_eq!(
            antigravity_parse_usage(0, with_log).unwrap().meters.len(),
            1
        );
    }

    #[test]
    fn more_groups_and_windows() {
        let json = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[
                {"id":"gemini-5h","name":"5 Hour Limit Remaining","window":"5h","remaining_fraction":0.4,"reset_time":"2026-12-17T18:00:00Z"},
                {"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.9,"reset_time":"2026-12-24T13:32:23Z"}]},
            {"name":"Claude and GPT Models","buckets":[
                {"id":"other-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.5}]}]}}}"#;
        let s = antigravity_parse_usage(0, json.into()).unwrap();
        let labels: Vec<&str> = s.meters.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Gemini · 5h", "Gemini · Weekly", "Claude and GPT · Weekly"]
        );
        assert!((s.meters[0].used_percent.unwrap() - 60.0).abs() < 1e-9);
    }

    #[test]
    fn failed_status() {
        let json = r#"{"status":"ERROR","response":"Please log in to use Antigravity."}"#;
        assert!(matches!(
            antigravity_parse_usage(0, json.into()),
            Err(CoreError::SignInRequired { .. })
        ));
        let json = r#"{"status":"ERROR","response":"Quota service unavailable"}"#;
        assert!(matches!(
            antigravity_parse_usage(0, json.into()),
            Err(CoreError::Parse { .. })
        ));
    }

    #[test]
    fn other_plausible_shapes() {
        let counts = r#"[{"model":"Gemini Pro","window":"weekly","used":30,"limit":120,"resets_at":1797465600}]"#;
        let s = antigravity_parse_usage(0, counts.into()).unwrap();
        assert_eq!(s.meters[0].used_percent, Some(25.0));
        let lines =
            "{\"group\":\"Gemini\",\"limitType\":\"FIVE_HOUR\",\"remainingFraction\":0.25}\n";
        let s = antigravity_parse_usage(0, lines.into()).unwrap();
        assert_eq!(s.meters[0].used_percent, Some(75.0));
        assert_eq!(s.meters[0].window_seconds, Some(5 * 3600));
    }

    #[test]
    fn errors() {
        assert!(matches!(
            antigravity_parse_usage(1, "Please sign in first".into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            antigravity_parse_usage(1, "usage is unavailable with a Gemini API key".into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            antigravity_parse_usage(0, "{}".into()),
            Err(CoreError::Parse { .. })
        ));
    }
}
