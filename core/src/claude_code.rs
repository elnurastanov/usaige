//! Claude usage through the user's own Claude Code.
//!
//! Usaige never touches Claude's credentials. Claude Code keeps its own sign-in; Usaige only runs it:
//! - **Status:** `claude auth status --json` → `{"loggedIn": true, …}` ([`claude_code_parse_auth_status`]).
//! - **Sign-in:** the unmodified `claude auth login --claudeai` ([`claude_code_login_args`]); Claude Code opens
//!   the browser and receives the result itself.
//! - **Usage:** a background session that never sends a prompt (so no model call and no cost), with hooks, tools,
//!   MCP servers, slash commands and session history turned off ([`claude_code_usage_args`]). Usaige writes two
//!   control requests to its stdin ([`claude_code_usage_input`]) — `initialize` (account) and `get_usage`
//!   (plan limits) — and reads the answers from stdout ([`claude_code_parse_usage`]).
//!
//! `get_usage` is marked experimental by Anthropic's Agent SDK; parsing is lenient and a changed shape becomes a
//! `Parse` error.

use serde_json::{json, Value};

use crate::anthropic::parse_rate_limits;
use crate::model::{pretty_plan, UsageSnapshot};
use crate::CoreError;

const INIT_ID: &str = "usaige-init";
const USAGE_ID: &str = "usaige-usage";

/// Arguments for `claude auth status`.
#[uniffi::export]
pub fn claude_code_status_args() -> Vec<String> {
    to_strings(&["auth", "status", "--json"])
}

/// Arguments for Claude Code's own sign-in (Claude subscription).
#[uniffi::export]
pub fn claude_code_login_args() -> Vec<String> {
    to_strings(&["auth", "login", "--claudeai"])
}

/// Arguments that sign Claude Code out. Usaige runs this only in the folder of an account it added.
#[uniffi::export]
pub fn claude_code_logout_args() -> Vec<String> {
    to_strings(&["auth", "logout"])
}

/// True when `claude auth status --json` says the user is signed in.
#[uniffi::export]
pub fn claude_code_parse_auth_status(exit_code: i32, stdout: String) -> bool {
    exit_code == 0
        && serde_json::from_str::<Value>(stdout.trim())
            .ok()
            .and_then(|v| v.get("loggedIn").and_then(Value::as_bool))
            .unwrap_or(false)
}

/// Arguments for the usage session: print mode with JSON streams, nothing that could run user code or write files.
#[uniffi::export]
pub fn claude_code_usage_args() -> Vec<String> {
    to_strings(&[
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true}"#,
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--tools",
        "",
        "--disable-slash-commands",
    ])
}

/// The lines to write to the usage session's stdin (keep stdin open until the answer arrives).
#[uniffi::export]
pub fn claude_code_usage_input() -> String {
    let init = json!({"type": "control_request", "request_id": INIT_ID, "request": {"subtype": "initialize"}});
    let usage = json!({
        "type": "control_request",
        "request_id": USAGE_ID,
        "request": {"subtype": "get_usage", "skip_behaviors": true}
    });
    format!("{init}\n{usage}\n")
}

/// True once `stdout` holds the answer to the usage request, so the app can stop the session.
#[uniffi::export]
pub fn claude_code_usage_complete(stdout: String) -> bool {
    stdout
        .lines()
        .any(|line| control_response(line, USAGE_ID).is_some())
}

/// Parses the usage session's stdout into a snapshot (plan from the subscription, account from `initialize`).
#[uniffi::export]
pub fn claude_code_parse_usage(stdout: String) -> Result<UsageSnapshot, CoreError> {
    let mut account: Option<String> = None;
    let mut usage: Option<Value> = None;
    for line in stdout.lines() {
        if let Some(r) = control_response(line, INIT_ID) {
            account = r
                .pointer("/response/account/email")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if let Some(r) = control_response(line, USAGE_ID) {
            usage = Some(r);
        }
    }
    let usage = usage.ok_or_else(|| CoreError::Network {
        message: "Claude Code didn't answer the usage request.".into(),
    })?;
    if usage.get("subtype").and_then(Value::as_str) != Some("success") {
        let detail = usage
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(CoreError::parse(format!(
            "Claude Code couldn't read usage: {detail}"
        )));
    }
    let body = usage.get("response").cloned().unwrap_or(Value::Null);
    if body.get("rate_limits_available").and_then(Value::as_bool) == Some(false) {
        return Err(CoreError::SignInRequired {
            message: "Claude Code isn't signed in with a Claude subscription, so there are no plan limits to show."
                .into(),
        });
    }
    let plan = body
        .get("subscription_type")
        .and_then(Value::as_str)
        .map(pretty_plan);
    let mut snapshot = parse_rate_limits(body.get("rate_limits").unwrap_or(&Value::Null), plan)?;
    snapshot.account = account;
    Ok(snapshot)
}

/// The `response` object of a `control_response` line with `request_id`.
fn control_response(line: &str, request_id: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("control_response") {
        return None;
    }
    let r = v.get("response")?;
    (r.get("request_id").and_then(Value::as_str) == Some(request_id)).then(|| r.clone())
}

fn to_strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = r#"{"type":"system","subtype":"init"}
{"type":"control_response","response":{"subtype":"success","request_id":"usaige-init","response":{"account":{"email":"me@example.com","subscriptionType":"Claude Pro"}}}}
{"type":"control_response","response":{"subtype":"success","request_id":"usaige-usage","response":{"session":{"total_cost_usd":0},"subscription_type":"pro","rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":54,"utilization_precise":53.7,"resets_at":"2026-12-13T18:40:00.032673+00:00"},"seven_day":{"utilization":11,"utilization_precise":10.1,"resets_at":"2026-12-17T05:00:00.032696+00:00"},"seven_day_opus":null,"brass_thimble":{"x":1}}}}}
"#;

    #[test]
    fn input_has_both_requests_and_args_are_locked_down() {
        let input = claude_code_usage_input();
        assert_eq!(input.lines().count(), 2);
        assert!(input.contains(r#""subtype":"get_usage""#));
        assert!(input.contains(r#""skip_behaviors":true"#));
        let args = claude_code_usage_args();
        for flag in [
            "--no-session-persistence",
            "--strict-mcp-config",
            "--disable-slash-commands",
        ] {
            assert!(args.contains(&flag.to_string()), "{flag}");
        }
        assert!(args.contains(&r#"{"disableAllHooks":true}"#.to_string()));
    }

    #[test]
    fn parses_usage_and_account() {
        assert!(claude_code_usage_complete(OUTPUT.into()));
        let snap = claude_code_parse_usage(OUTPUT.into()).unwrap();
        assert_eq!(snap.plan.as_deref(), Some("Pro"));
        assert_eq!(snap.account.as_deref(), Some("me@example.com"));
        assert_eq!(snap.meters[0].id, "session");
        assert_eq!(snap.meters[0].used_percent, Some(53.7));
        assert_eq!(snap.meters[1].used_percent, Some(10.1));
        assert_eq!(snap.meters.len(), 2);
    }

    #[test]
    fn errors() {
        assert!(!claude_code_usage_complete("{\"type\":\"system\"}".into()));
        assert!(matches!(
            claude_code_parse_usage("".into()),
            Err(CoreError::Network { .. })
        ));
        let api_key = r#"{"type":"control_response","response":{"subtype":"success","request_id":"usaige-usage","response":{"rate_limits_available":false,"rate_limits":null}}}"#;
        assert!(matches!(
            claude_code_parse_usage(api_key.into()),
            Err(CoreError::SignInRequired { .. })
        ));
        let failed = r#"{"type":"control_response","response":{"subtype":"error","request_id":"usaige-usage","error":"boom"}}"#;
        assert!(matches!(
            claude_code_parse_usage(failed.into()),
            Err(CoreError::Parse { .. })
        ));
    }

    #[test]
    fn auth_status() {
        assert!(claude_code_parse_auth_status(
            0,
            r#"{"loggedIn": true, "authMethod": "claude.ai"}"#.into()
        ));
        assert!(!claude_code_parse_auth_status(
            0,
            r#"{"loggedIn": false}"#.into()
        ));
        assert!(!claude_code_parse_auth_status(
            1,
            r#"{"loggedIn": true}"#.into()
        ));
        assert!(!claude_code_parse_auth_status(0, "not json".into()));
    }
}
