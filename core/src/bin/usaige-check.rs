//! Runs a provider's real answer through Usaige's parser, to check a parser against live data.
//!
//! ```text
//! cargo run -q -p usaige-core --bin usaige-check -- <provider> <answer.json> [<second answer.json>]
//! cargo run -q -p usaige-core --bin usaige-check -- redact <answer.json>
//! ```
//!
//! `<provider>`: deepseek, elevenlabs, higgsfield, openrouter, claude_api, openai_api, copilot, cursor,
//! xai-team, xai (invoice preview, then prepaid balance). The answer is the raw HTTP body; the status is taken as
//! 200 unless the file name ends in `.<status>.json` (e.g. `answer.401.json`).
//!
//! `redact` prints the answer with ids, emails, names and keys replaced and numbers kept, ready to save as a test
//! fixture. Always look it over before sharing it: the redaction is a heuristic.
//!
//! `scripts/check-provider.sh` fetches the answer with your key and runs both steps; this tool never sees a key.

use std::process::ExitCode;

use serde_json::Value;
use usaige_core::{CoreError, CostPage, MeterUnit, UsageSnapshot};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(what), Some(file)) = (args.first(), args.get(1)) else {
        eprintln!("usage: usaige-check <provider|redact> <answer.json> [<second answer.json>]");
        return ExitCode::from(2);
    };
    let (status, body) = match read(file) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{file}: {e}");
            return ExitCode::from(2);
        }
    };
    if what == "redact" {
        return match serde_json::from_str::<Value>(&body) {
            Ok(v) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&redact(None, v)).unwrap_or_default()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Not JSON: {e}");
                ExitCode::FAILURE
            }
        };
    }

    use usaige_core::*;
    let result: Result<Out, CoreError> = match what.as_str() {
        "deepseek" => deepseek::deepseek_parse_balance(status, body).map(Out::Snapshot),
        "elevenlabs" => elevenlabs::elevenlabs_parse_subscription(status, body).map(Out::Snapshot),
        "openrouter" => openrouter::openrouter_parse_key(status, body).map(Out::Snapshot),
        "cursor" => cursor::cursor_parse_period_usage(status, body).map(Out::Snapshot),
        "copilot" => copilot::copilot_parse_usage(status, body, None).map(Out::Snapshot),
        "higgsfield" => {
            higgsfield::higgsfield_parse_usage(status, body).map(|p| Out::Spend("higgsfield", p))
        }
        "claude_api" => {
            claude_api::claude_api_parse_cost(status, body).map(|p| Out::Spend("claude_api", p))
        }
        "openai_api" => {
            openai_api::openai_api_parse_cost(status, body).map(|p| Out::Spend("openai_api", p))
        }
        "xai-team" => xai::xai_parse_team(status, body).map(Out::Text),
        "xai" => {
            let (b_status, b_body) = match args.get(2).map(|f| read(f)) {
                Some(Ok(r)) => r,
                Some(Err(e)) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
                None => (0, String::new()),
            };
            xai::xai_parse_usage(status, body, b_status, b_body).map(Out::Snapshot)
        }
        other => {
            eprintln!("Unknown provider \"{other}\".");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(out) => {
            print(out);
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("Parser error ({}): {e}", kind(&e));
            if let Some(said) = provider_message(&std::fs::read_to_string(file).unwrap_or_default())
            {
                println!("The provider said: {said}");
            }
            ExitCode::FAILURE
        }
    }
}

/// The provider's own error text (`message`, `error.message`, `error`, `detail`), with anything that looks like a
/// key masked, to tell a wrong key type from a missing permission.
fn provider_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let text = [
        v.get("message"),
        v.get("error").and_then(|e| e.get("message")),
        v.get("error"),
        v.get("detail"),
    ]
    .into_iter()
    .flatten()
    .find_map(Value::as_str)?;
    let masked: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            let looks_like_key = w.len() >= 16
                && w.chars().filter(|c| c.is_ascii_alphanumeric()).count() >= 12
                && !w
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == '.' || c == ',');
            if looks_like_key {
                "[key]".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    Some(masked.join(" ").chars().take(300).collect())
}

enum Out {
    Snapshot(UsageSnapshot),
    Spend(&'static str, CostPage),
    Text(String),
}

fn read(file: &str) -> Result<(u16, String), String> {
    let body = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let status = file
        .strip_suffix(".json")
        .and_then(|f| f.rsplit_once('.'))
        .and_then(|(_, s)| s.parse::<u16>().ok())
        .unwrap_or(200);
    Ok((status, body))
}

fn kind(e: &CoreError) -> &'static str {
    match e {
        CoreError::SignInRequired { .. } => "sign in required",
        CoreError::Http { .. } => "HTTP",
        CoreError::Network { .. } => "network",
        CoreError::Parse { .. } => "unexpected shape",
    }
}

fn print(out: Out) {
    match out {
        Out::Text(t) => println!("OK: {t}"),
        Out::Spend(provider, page) => {
            println!(
                "OK: {} day(s), next page: {:?}",
                page.days.len(),
                page.next_page
            );
            let snapshot =
                usaige_core::spend::spend_snapshot(provider.into(), None, page.days, None);
            print(Out::Snapshot(snapshot));
        }
        Out::Snapshot(s) => {
            println!(
                "OK: {} · plan {} · account {}",
                s.provider,
                s.plan.as_deref().unwrap_or("–"),
                if s.account.is_some() {
                    "(present)"
                } else {
                    "–"
                }
            );
            for m in &s.meters {
                let amount = |v: f64| match m.unit {
                    MeterUnit::Cents | MeterUnit::Balance => format!("${:.2}", v / 100.0),
                    MeterUnit::Requests => format!("{v:.0}"),
                    MeterUnit::Percent => format!("{v:.1}%"),
                };
                let mut line = format!("  {:<14} {:<22}", m.id, m.label);
                if let Some(p) = m.used_percent {
                    line.push_str(&format!(" {p:.1}%"));
                }
                if let Some(u) = m.used {
                    if m.unit == MeterUnit::Balance {
                        line.push_str(&format!(" {} left", amount(u)));
                    } else {
                        line.push_str(&format!(" used {}", amount(u)));
                    }
                }
                if let Some(l) = m.limit {
                    line.push_str(&format!(" of {}", amount(l)));
                }
                if let Some(r) = m.resets_at {
                    let hours = (r - s.fetched_at) as f64 / 3600.0;
                    line.push_str(&format!(" · resets in {hours:.1} h"));
                }
                println!("{line}");
            }
        }
    }
}

/// Field names whose text values are kept: they describe the shape, not the account.
const KEEP: &[&str] = &[
    "currency",
    "unit",
    "status",
    "tier",
    "scope",
    "billing_period",
    "character_refresh_period",
    "changeOrigin",
    "topupStatus",
    "limit_reset",
    "reset_interval",
    "plan",
    "object",
    "type",
    "model",
    "timeframe",
];

fn redact(key: Option<&str>, value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    let v = redact(Some(&k), v);
                    (k, v)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(|v| redact(key, v)).collect()),
        Value::String(s) => Value::String(redact_text(key, s)),
        other => other,
    }
}

fn redact_text(key: Option<&str>, s: String) -> String {
    let lower_key = key.unwrap_or("").to_ascii_lowercase();
    let keep = key.is_some_and(|k| KEEP.contains(&k));
    let looks_like_time = s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-';
    let looks_like_number = s.trim().parse::<f64>().is_ok();
    let secret_key = [
        "key", "token", "secret", "email", "name", "login", "id", "user", "owner", "invoice",
    ]
    .iter()
    .any(|w| lower_key.contains(w));
    if s.is_empty() || looks_like_number || looks_like_time || (keep && !s.contains('@')) {
        return s;
    }
    if secret_key || s.contains('@') || s.len() > 24 || s.starts_with("sk") || s.starts_with("xai-")
    {
        return "REDACTED".into();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_ids_and_keeps_shape() {
        let v: Value = serde_json::from_str(
            r#"{"teamId":"11111111-2222","email":"a@b.c","currency":"USD","total_balance":"12.34",
                "createTime":"2026-12-02T10:00:00Z","name":"Elsa","tier":"starter","n":5}"#,
        )
        .unwrap();
        let r = redact(None, v);
        assert_eq!(r["teamId"], "REDACTED");
        assert_eq!(r["email"], "REDACTED");
        assert_eq!(r["name"], "REDACTED");
        assert_eq!(r["currency"], "USD");
        assert_eq!(r["total_balance"], "12.34");
        assert_eq!(r["createTime"], "2026-12-02T10:00:00Z");
        assert_eq!(r["tier"], "starter");
        assert_eq!(r["n"], 5);
    }

    #[test]
    fn provider_messages_are_masked() {
        let body = r#"{"code":16,"message":"Incorrect API key provided: xai-AbCdEf0123456789xyz. Get a management key."}"#;
        assert_eq!(
            provider_message(body).unwrap(),
            "Incorrect API key provided: [key] Get a management key."
        );
    }

    #[test]
    fn status_from_file_name() {
        let dir = std::env::temp_dir().join("usaige-check-test.401.json");
        std::fs::write(&dir, "{}").unwrap();
        assert_eq!(read(dir.to_str().unwrap()).unwrap().0, 401);
        let _ = std::fs::remove_file(dir);
    }
}
