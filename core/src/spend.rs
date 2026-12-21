//! Spend meters for pay-as-you-go accounts (Claude API, OpenAI API, OpenRouter, Copilot AI credits).
//!
//! A spend meter is an amount (US cents), a period (the UTC calendar month, which is when the providers' reports
//! and allowances roll over) and an optional budget. Without a budget it has no percent, so it draws no ring
//! fill and never alerts; with one, `used_percent` = spent ÷ budget.
//!
//! Cost reports arrive as daily buckets ([`DailyCost`]); [`spend_snapshot`] adds up the ones in this month.

use crate::model::{MeterUnit, UsageMeter, UsageSnapshot};
use crate::timeutil::{day_start, month_start, next_month_start, now_unix};

/// What one day cost, from a provider's cost report.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DailyCost {
    /// Start of the bucket, unix seconds (midnight UTC).
    pub day_start: i64,
    /// US cents.
    pub cents: f64,
}

/// One page of a cost report.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CostPage {
    pub days: Vec<DailyCost>,
    /// Pass back to the request for the next page; `None` when this was the last one.
    pub next_page: Option<String>,
}

/// Spend this month (and today) as meters. `budget_cents` is the user's own monthly budget, kept by the app.
#[uniffi::export]
pub fn spend_snapshot(
    provider: String,
    plan: Option<String>,
    days: Vec<DailyCost>,
    budget_cents: Option<f64>,
) -> UsageSnapshot {
    spend_snapshot_at(provider, plan, &days, budget_cents, now_unix())
}

pub(crate) fn spend_snapshot_at(
    provider: String,
    plan: Option<String>,
    days: &[DailyCost],
    budget_cents: Option<f64>,
    now: i64,
) -> UsageSnapshot {
    let (start, end, today) = (month_start(now), next_month_start(now), day_start(now));
    let month: f64 = days
        .iter()
        .filter(|d| d.day_start >= start && d.day_start < end)
        .map(|d| d.cents)
        .sum::<f64>()
        + 0.0; // an empty sum is -0.0, which would show as "-$0.00"
    let today_cents: f64 = days
        .iter()
        .filter(|d| day_start(d.day_start) == today)
        .map(|d| d.cents)
        .sum::<f64>()
        + 0.0;
    UsageSnapshot {
        provider,
        plan,
        account: None,
        meters: vec![
            month_meter("month", "This month", month, budget_cents, now),
            UsageMeter {
                id: "today".into(),
                label: "Today".into(),
                used_percent: None,
                used: Some(today_cents),
                limit: None,
                unit: MeterUnit::Cents,
                resets_at: Some(today + 86_400),
                window_seconds: Some(86_400),
            },
        ],
        fetched_at: now,
    }
}

/// A meter for money spent this UTC month, against an optional budget.
pub(crate) fn month_meter(
    id: &str,
    label: &str,
    cents: f64,
    budget_cents: Option<f64>,
    now: i64,
) -> UsageMeter {
    let (start, end) = (month_start(now), next_month_start(now));
    let budget = budget_cents.filter(|b| *b > 0.0);
    UsageMeter {
        id: id.into(),
        label: label.into(),
        used_percent: budget.map(|b| cents / b * 100.0),
        used: Some(cents),
        limit: budget,
        unit: MeterUnit::Cents,
        resets_at: Some(end),
        window_seconds: Some(end - start),
    }
}

/// Adds a bucket's amount to the day it starts on (buckets of one day can come back on several pages).
pub(crate) fn add_day(days: &mut Vec<DailyCost>, day: i64, cents: f64) {
    let day = day_start(day);
    match days.iter_mut().find(|d| d.day_start == day) {
        Some(d) => d.cents += cents,
        None => days.push(DailyCost {
            day_start: day,
            cents,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_797_187_200; // 2026-12-13T18:40:00Z
    const DEC_1: i64 = 1_796_083_200;

    fn days() -> Vec<DailyCost> {
        vec![
            DailyCost {
                day_start: DEC_1 - 86_400,
                cents: 999.0,
            }, // November: not counted
            DailyCost {
                day_start: DEC_1,
                cents: 1000.0,
            },
            DailyCost {
                day_start: NOW - 18 * 3600 - 2400,
                cents: 218.0,
            }, // today
        ]
    }

    #[test]
    fn adds_up_this_month_and_today() {
        let s = spend_snapshot_at("claude_api".into(), None, &days(), Some(10_000.0), NOW);
        let month = &s.meters[0];
        assert_eq!(month.used, Some(1218.0));
        assert_eq!(month.limit, Some(10_000.0));
        assert!((month.used_percent.unwrap() - 12.18).abs() < 1e-9);
        assert_eq!(month.resets_at, Some(DEC_1 + 31 * 86_400));
        assert_eq!(month.window_seconds, Some(31 * 86_400));
        assert_eq!(s.meters[1].used, Some(218.0));
    }

    #[test]
    fn no_budget_means_no_percent() {
        let s = spend_snapshot_at("openai_api".into(), None, &days(), None, NOW);
        assert_eq!(s.meters[0].used_percent, None);
        assert_eq!(s.meters[0].limit, None);
        let s = spend_snapshot_at("openai_api".into(), None, &days(), Some(0.0), NOW);
        assert_eq!(s.meters[0].used_percent, None);
    }

    #[test]
    fn empty_month_is_plain_zero() {
        let s = spend_snapshot_at("openai_api".into(), None, &[], None, NOW);
        assert!(s.meters[0].used.unwrap().is_sign_positive());
        assert!(s.meters[1].used.unwrap().is_sign_positive());
    }

    #[test]
    fn days_merge() {
        let mut d = Vec::new();
        add_day(&mut d, DEC_1, 1.5);
        add_day(&mut d, DEC_1 + 10, 2.0);
        assert_eq!(
            d,
            vec![DailyCost {
                day_start: DEC_1,
                cents: 3.5
            }]
        );
    }
}
