//! Demo mode: every provider "connected" with plausible numbers, so the apps can be tried (and screenshotted)
//! without any account. Apps start it with `--demo` (or `USAIGE_DEMO=1`); nothing is fetched and no key is read.
//!
//! Wherever a provider has a fixture, the demo runs it through the real parser, so the demo shows exactly what a
//! real answer of that shape would show. Times are moved so resets lie in the future.

use crate::model::UsageSnapshot;
use crate::spend::{spend_snapshot_at, DailyCost};
use crate::timeutil::{day_start, month_start, now_unix};

/// Snapshots for every provider, in Usaige's card order.
#[uniffi::export]
pub fn demo_snapshots() -> Vec<UsageSnapshot> {
    demo_at(now_unix())
}

/// The demo's second account of a provider (Claude Work, OpenAI API Client): the same meters with other numbers.
#[uniffi::export]
pub fn demo_second_account(provider: String) -> Option<UsageSnapshot> {
    let mut s = demo_snapshots()
        .into_iter()
        .find(|s| s.provider == provider)?;
    if provider == "anthropic" {
        s.plan = Some("Pro".into());
        s.account = Some("you@work.example".into());
    }
    for m in &mut s.meters {
        // Spend: four times as much. Plan limits: the other end of the scale, 82 % → 18 %.
        m.used = m.used.map(|u| u * 4.0);
        m.used_percent = match (m.used, m.limit) {
            (Some(used), Some(limit)) if limit > 0.0 => Some(used / limit * 100.0),
            _ => m.used_percent.map(|p| (100.0 - p).abs()),
        };
    }
    Some(s)
}

pub(crate) fn demo_at(now: i64) -> Vec<UsageSnapshot> {
    let iso = crate::timeutil::format_rfc3339;
    let mut out = Vec::new();

    // Claude (Claude Code's get_usage shape).
    let claude = format!(
        r#"{{"five_hour":{{"utilization":82,"resets_at":"{}"}},"seven_day":{{"utilization":46,"resets_at":"{}"}}}}"#,
        iso(now + 72 * 60),
        iso(now + 3 * 86_400 + 4 * 3600)
    );
    if let Ok(mut s) = crate::anthropic::parse_rate_limits(
        &serde_json::from_str(&claude).unwrap_or_default(),
        Some("max".into()),
    ) {
        s.account = Some("you@example.com".into());
        out.push(s);
    }

    // Cursor (GetCurrentPeriodUsage, cents).
    let start = month_start(now);
    let cursor = format!(
        r#"{{"billingCycleStart":"{}","billingCycleEnd":"{}","planUsage":{{"limit":40000,"remaining":26400,"totalPercentUsed":34,"autoPercentUsed":21,"apiPercentUsed":13}},"spendLimitUsage":{{"pooledLimit":200000,"pooledRemaining":68000,"limitType":"team"}}}}"#,
        (start - 5 * 86_400) * 1000,
        (start + 25 * 86_400) * 1000
    );
    if let Ok(mut s) = crate::cursor::cursor_parse_period_usage(200, cursor) {
        s.plan = Some("Team".into());
        out.push(s);
    }

    // Codex (app-server fixture: session 61 %, weekly 96 %).
    if let Ok(mut s) = crate::codex::codex_parse_usage(
        include_str!("../tests/fixtures/codex_app_server.jsonl").into(),
    ) {
        for m in &mut s.meters {
            m.resets_at = m.window_seconds.map(|w| now + w / 4);
        }
        out.push(s);
    }

    // Copilot (AI credit usage fixture, Pro allowance of $15 = 1,500 credits).
    if let Ok(s) = crate::copilot::copilot_parse_usage(
        200,
        include_str!("../tests/fixtures/copilot_ai_credit_usage.json").into(),
        Some(1500.0),
    ) {
        out.push(s);
    }

    // Gemini (real `agy usage --json` capture, free account; 23 % used here so the meter shows).
    if let Ok(mut s) = crate::antigravity::antigravity_parse_usage(
        0,
        include_str!("../tests/fixtures/antigravity_usage.json").into(),
    ) {
        s.plan = Some("Free".into());
        for m in &mut s.meters {
            m.used_percent = Some(23.0);
            m.resets_at = m.window_seconds.map(|w| now + w * 2 / 3);
        }
        out.push(s);
    }

    // ElevenLabs (subscription fixture: 1,000 of 10,000 credits; 38 % here, refill in 11 days).
    if let Ok(mut s) = crate::elevenlabs::elevenlabs_parse_subscription(
        200,
        include_str!("../tests/fixtures/elevenlabs_subscription.json").into(),
    ) {
        for m in &mut s.meters {
            m.used = Some(3_800.0);
            m.used_percent = Some(38.0);
            m.resets_at = Some(now + 11 * 86_400);
        }
        out.push(s);
    }

    // OpenRouter (GET /api/v1/key fixture: $12.40 of a $50 monthly key limit).
    if let Ok(s) = crate::openrouter::openrouter_parse_key(
        200,
        include_str!("../tests/fixtures/openrouter_key.json").into(),
    ) {
        out.push(s);
    }

    // Claude API and OpenAI API: the documented examples go through the parsers; the days are then spread over
    // this month so the totals read like a real month.
    let today = day_start(now);
    let days_so_far = ((today - start) / 86_400 + 1).max(1);
    let spread = |total: f64, today_cents: f64| -> Vec<DailyCost> {
        let rest = (total - today_cents) / (days_so_far - 1).max(1) as f64;
        (0..days_so_far)
            .map(|i| DailyCost {
                day_start: start + i * 86_400,
                cents: if start + i * 86_400 == today {
                    today_cents
                } else {
                    rest
                },
            })
            .collect()
    };
    let _ = crate::claude_api::claude_api_parse_cost(
        200,
        include_str!("../tests/fixtures/claude_api_cost_report.json").into(),
    );
    out.push(spend_snapshot_at(
        "claude_api".into(),
        Some("Admin key".into()),
        &spread(4218.0, 320.0),
        Some(10_000.0),
        now,
    ));
    let _ = crate::openai_api::openai_api_parse_cost(
        200,
        include_str!("../tests/fixtures/openai_api_costs.json").into(),
    );
    out.push(spend_snapshot_at(
        "openai_api".into(),
        Some("Admin key".into()),
        &spread(735.0, 41.0),
        None,
        now,
    ));

    // DeepSeek, xAI and Higgsfield: their documented shapes through the real parsers.
    if let Ok(s) = crate::deepseek::deepseek_parse_balance(
        200,
        include_str!("../tests/fixtures/deepseek_balance.json").into(),
    ) {
        out.push(s);
    }
    if let Ok(s) = crate::xai::xai_parse_usage(
        200,
        include_str!("../tests/fixtures/xai_invoice_preview.json").into(),
        200,
        include_str!("../tests/fixtures/xai_prepaid_balance.json").into(),
    ) {
        out.push(s);
    }
    out.push(spend_snapshot_at(
        "higgsfield".into(),
        Some("API".into()),
        &spread(1322.0, 194.0),
        None,
        now,
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_has_a_demo() {
        let now = 1_797_187_200;
        let all = demo_at(now);
        let ids: Vec<&str> = all.iter().map(|s| s.provider.as_str()).collect();
        assert_eq!(
            ids,
            [
                "anthropic",
                "cursor",
                "codex",
                "copilot",
                "gemini",
                "elevenlabs",
                "openrouter",
                "claude_api",
                "openai_api",
                "deepseek",
                "xai",
                "higgsfield"
            ]
        );
        for s in &all {
            assert!(!s.meters.is_empty(), "{}", s.provider);
            for m in &s.meters {
                if let Some(r) = m.resets_at {
                    assert!(r > now, "{} {} resets in the past", s.provider, m.id);
                }
            }
        }
        let claude_api = &all[7].meters[0];
        assert!((claude_api.used.unwrap() - 4218.0).abs() < 1e-6);
        assert!((claude_api.used_percent.unwrap() - 42.18).abs() < 1e-6);
    }

    #[test]
    fn second_account_has_the_same_meters() {
        let first = &demo_snapshots()[0];
        let second = demo_second_account("anthropic".into()).unwrap();
        assert_eq!(second.provider, "anthropic");
        assert_ne!(second.account, first.account);
        assert_eq!(second.meters[0].id, first.meters[0].id);
        assert_eq!(second.meters[0].used_percent, Some(18.0));
        assert!(demo_second_account("nope".into()).is_none());
    }
}
