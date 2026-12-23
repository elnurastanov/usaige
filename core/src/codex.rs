//! Codex (ChatGPT Plus / Pro / Business plans) through the user's own Codex CLI.
//!
//! Like Claude, Usaige never touches the credentials: Codex keeps its own sign-in, Usaige only runs it.
//! - **Status:** `codex login status` (exit code 0 = signed in).
//! - **Sign-in:** the unmodified `codex login`, which opens the browser itself.
//! - **Usage:** `codex app-server`, Codex's documented JSON-RPC interface for rich clients (newline-delimited JSON
//!   over stdio). Usaige introduces itself as `usaige` (its own name, never another client's), then asks
//!   `account/read` (email, plan) and `account/rateLimits/read` (the plan's windows), and stops the server. No
//!   thread is started, so no model is called.
//!
//! Field names follow the protocol schema published in the Codex repository
//! (`codex-rs/app-server-protocol/schema`): `rateLimits.primary|secondary = {usedPercent, windowDurationMins,
//! resetsAt}`; `account = {type: "chatgpt", email, planType}`.

use serde_json::{json, Value};

use crate::model::{pretty_plan, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::num;
use crate::timeutil::{json_timestamp, now_unix};
use crate::CoreError;

const INIT_ID: i64 = 1;
const ACCOUNT_ID: i64 = 2;
const LIMITS_ID: i64 = 3;

#[uniffi::export]
pub fn codex_status_args() -> Vec<String> {
    vec!["login".into(), "status".into()]
}

#[uniffi::export]
pub fn codex_login_args() -> Vec<String> {
    vec!["login".into()]
}

/// Signs Codex out. Usaige runs this only in the folder of an account it added.
#[uniffi::export]
pub fn codex_logout_args() -> Vec<String> {
    vec!["logout".into()]
}

/// `codex login status` exits 0 when signed in (with ChatGPT or an API key; the usage answer tells them apart).
#[uniffi::export]
pub fn codex_parse_login_status(exit_code: i32, output: String) -> bool {
    exit_code == 0 && !output.to_ascii_lowercase().contains("not logged in")
}

#[uniffi::export]
pub fn codex_usage_args() -> Vec<String> {
    vec!["app-server".into()]
}

/// The lines to write to the app server's stdin (keep it open until the answer arrives). `version`: Usaige's.
#[uniffi::export]
pub fn codex_usage_input(version: String) -> String {
    let lines = [
        json!({"method": "initialize", "id": INIT_ID, "params": {
            "clientInfo": {"name": "usaige", "title": "Usaige", "version": version},
            "capabilities": null
        }}),
        json!({"method": "initialized", "params": {}}),
        json!({"method": "account/read", "id": ACCOUNT_ID, "params": {"refreshToken": false}}),
        json!({"method": "account/rateLimits/read", "id": LIMITS_ID}),
    ];
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// True once stdout holds the rate-limit answer (or its error), so the app can stop the server.
#[uniffi::export]
pub fn codex_usage_complete(stdout: String) -> bool {
    // Both answers; they can come in either order (the limits often arrive first).
    let has = |id| stdout.lines().any(|l| reply(l, id).is_some());
    has(LIMITS_ID) && has(ACCOUNT_ID)
}

#[uniffi::export]
pub fn codex_parse_usage(stdout: String) -> Result<UsageSnapshot, CoreError> {
    let (mut account, mut limits) = (None, None);
    for line in stdout.lines() {
        if let Some(r) = reply(line, ACCOUNT_ID) {
            account = Some(r);
        }
        if let Some(r) = reply(line, LIMITS_ID) {
            limits = Some(r);
        }
    }
    let limits = limits.ok_or_else(|| CoreError::Network {
        message: "Codex didn't answer the usage request.".into(),
    })?;
    let account = account.and_then(|a| a.get("result").and_then(|r| r.get("account")).cloned());
    match account
        .as_ref()
        .and_then(|a| a.get("type"))
        .and_then(Value::as_str)
    {
        Some("chatgpt") | None => {}
        Some(_) => {
            return Err(CoreError::SignInRequired {
                message: "Codex isn't signed in with ChatGPT, so there are no plan limits to show."
                    .into(),
            })
        }
    }
    if let Some(error) = limits.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        if message.to_ascii_lowercase().contains("auth")
            || message.to_ascii_lowercase().contains("login")
        {
            return Err(CoreError::SignInRequired {
                message: "Codex is signed out. Click Connect to sign in.".into(),
            });
        }
        return Err(CoreError::parse(format!(
            "Codex couldn't read usage: {message}"
        )));
    }
    let result = limits.get("result").cloned().unwrap_or(Value::Null);
    let main = result
        .get("rateLimits")
        .filter(|r| r.is_object())
        .ok_or_else(|| CoreError::parse("Codex usage has an unexpected shape."))?;

    let mut meters = snapshot_meters(main, None);
    let main_id = main
        .get("limitId")
        .and_then(Value::as_str)
        .unwrap_or("codex");
    if let Some(others) = result.get("rateLimitsByLimitId").and_then(Value::as_object) {
        for (id, snap) in others {
            if id != main_id && snap.is_object() {
                meters.extend(snapshot_meters(snap, Some(id)));
            }
        }
    }
    if meters.is_empty() {
        return Err(CoreError::parse("Codex reported no limits for this plan."));
    }

    let plan = account
        .as_ref()
        .and_then(|a| a.get("planType"))
        .or_else(|| main.get("planType"))
        .and_then(Value::as_str)
        .filter(|p| *p != "unknown")
        .map(plan_name);
    Ok(UsageSnapshot {
        provider: "codex".into(),
        plan,
        account: account
            .as_ref()
            .and_then(|a| a.get("email"))
            .and_then(Value::as_str)
            .map(str::to_string),
        meters,
        fetched_at: now_unix(),
    })
}

/// Meters of one rate-limit bucket. `extra`: the bucket's id when it isn't the main one (labels get its name).
fn snapshot_meters(snap: &Value, extra: Option<&str>) -> Vec<UsageMeter> {
    let name = extra.map(|id| {
        snap.get("limitName")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .unwrap_or(id)
            .to_string()
    });
    ["primary", "secondary"]
        .iter()
        .filter_map(|key| {
            let w = snap.get(*key).filter(|w| w.is_object())?;
            let percent = num(w.get("usedPercent"))?;
            let minutes = num(w.get("windowDurationMins"))
                .map(|m| m as i64)
                .filter(|m| *m > 0);
            let window = window_label(minutes, key);
            let (id, label) = match &name {
                Some(n) => (
                    format!("{}_{key}", extra.unwrap_or_default()),
                    format!("{n} · {window}"),
                ),
                None => (window_id(minutes, key), window),
            };
            Some(UsageMeter {
                id,
                label,
                used_percent: Some(percent),
                used: None,
                limit: None,
                unit: MeterUnit::Percent,
                resets_at: json_timestamp(w.get("resetsAt")),
                window_seconds: minutes.map(|m| m * 60),
            })
        })
        .collect()
}

fn window_label(minutes: Option<i64>, key: &str) -> String {
    match minutes {
        Some(300) => "Session (5h)".into(),
        Some(10_080) => "Weekly".into(),
        // The free plan's window (December 2026).
        Some(43_200) => "Monthly".into(),
        Some(m) if m % 1440 == 0 => format!("{} days", m / 1440),
        Some(m) if m % 60 == 0 => format!("{}h window", m / 60),
        Some(m) => format!("{m} min window"),
        None if key == "primary" => "Session".into(),
        None => "Longer window".into(),
    }
}

fn window_id(minutes: Option<i64>, key: &str) -> String {
    match minutes {
        Some(300) => "session".into(),
        Some(10_080) => "weekly".into(),
        Some(43_200) => "monthly".into(),
        _ => key.into(),
    }
}

fn plan_name(raw: &str) -> String {
    match raw {
        "prolite" => "Pro Lite".into(),
        "promax" => "Pro Max".into(),
        "edu_plus" => "Edu Plus".into(),
        "edu_pro" => "Edu Pro".into(),
        other => pretty_plan(other),
    }
}

/// The JSON-RPC response with `id` on this line.
fn reply(line: &str, id: i64) -> Option<Value> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    (v.get("id").and_then(Value::as_i64) == Some(id) && v.get("method").is_none()).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real answer from Codex CLI 0.178.0 on a free ChatGPT account (December 2026; email and ids replaced).
    /// The limits answer comes before the account answer.
    #[test]
    fn parses_a_live_free_account() {
        let live = include_str!("../tests/fixtures/codex_app_server_free_live.jsonl");
        assert!(codex_usage_complete(live.into()));
        let without_account: String = live
            .lines()
            .filter(|l| !l.starts_with("{\"id\":2,"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!codex_usage_complete(without_account));
        let s = codex_parse_usage(live.into()).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Free"));
        assert_eq!(s.account.as_deref(), Some("you@example.com"));
        assert_eq!(s.meters.len(), 1);
        let m = &s.meters[0];
        assert_eq!((m.id.as_str(), m.label.as_str()), ("monthly", "Monthly"));
        assert_eq!(m.used_percent, Some(0.0));
        assert_eq!(m.window_seconds, Some(30 * 86_400));
        assert_eq!(m.resets_at, Some(1_800_107_238));
    }

    const OUTPUT: &str = include_str!("../tests/fixtures/codex_app_server.jsonl");

    #[test]
    fn input_introduces_usaige() {
        let input = codex_usage_input("0.4.0".into());
        let lines: Vec<Value> = input
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["params"]["clientInfo"]["name"], "usaige");
        assert_eq!(lines[1]["method"], "initialized");
        assert_eq!(lines[3]["method"], "account/rateLimits/read");
        assert_eq!(codex_usage_args(), ["app-server"]);
    }

    #[test]
    fn parses_limits_and_account() {
        assert!(codex_usage_complete(OUTPUT.into()));
        let s = codex_parse_usage(OUTPUT.into()).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Plus"));
        assert_eq!(s.account.as_deref(), Some("me@example.com"));
        let ids: Vec<&str> = s.meters.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["session", "weekly", "codex_spark_primary"]);
        assert_eq!(s.meters[0].label, "Session (5h)");
        assert_eq!(s.meters[0].used_percent, Some(61.0));
        assert_eq!(s.meters[0].resets_at, Some(1_797_190_800));
        assert_eq!(s.meters[0].window_seconds, Some(5 * 3600));
        assert_eq!(s.meters[1].used_percent, Some(96.0));
        assert_eq!(s.meters[2].label, "GPT-5.3-Codex-Spark · Session (5h)");
    }

    #[test]
    fn errors() {
        assert!(!codex_usage_complete(r#"{"id":1,"result":{}}"#.into()));
        assert!(matches!(
            codex_parse_usage("".into()),
            Err(CoreError::Network { .. })
        ));
        let api_key = "{\"id\":2,\"result\":{\"account\":{\"type\":\"apiKey\"},\"requiresOpenaiAuth\":true}}\n{\"id\":3,\"result\":{\"rateLimits\":{}}}";
        assert!(matches!(
            codex_parse_usage(api_key.into()),
            Err(CoreError::SignInRequired { .. })
        ));
        let failed = r#"{"id":3,"error":{"code":-32603,"message":"boom"}}"#;
        assert!(matches!(
            codex_parse_usage(failed.into()),
            Err(CoreError::Parse { .. })
        ));
        assert!(codex_parse_login_status(
            0,
            "Logged in using ChatGPT".into()
        ));
        assert!(!codex_parse_login_status(1, "Not logged in".into()));
    }
}
