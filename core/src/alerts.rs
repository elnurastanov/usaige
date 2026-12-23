//! Usage alerts at 80 % and 95 % (SPEC §3.5). Pure logic: the apps keep the marks between runs, decide whether
//! alerts are switched on, and show the system notification.
//!
//! - Every meter with a percent counts: plan limits, and spend against a budget or key limit. Spend without a
//!   budget has no percent and never alerts.
//! - Each level fires once per reset window. Jumping from 70 % to 96 % sends only the 95 % alert.
//! - A new window re-arms both levels: `resets_at` moved past the old one (by more than 10 minutes, so a
//!   provider's jittery reset time doesn't count), or the old reset time has passed. A meter without a reset time
//!   re-arms once it drops below 75 %.
//! - The apps should call [`check_alerts`] after every refresh even while alerts are off, and only skip showing
//!   them, so turning alerts on later doesn't fire for an old crossing.

use crate::model::{MeterUnit, UsageMeter, UsageSnapshot};

/// What has fired for one meter in its current window.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AlertMark {
    /// `<account key>/<meter id>` (the first account's key is the provider id, see [`crate::accounts`]).
    pub key: String,
    /// 0, 80 or 95.
    pub level: u8,
    /// The meter's `resets_at` when the mark was last updated.
    pub window_end: Option<i64>,
}

/// A notification to show.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UsageAlert {
    /// The account key the alert is for.
    pub account: String,
    pub meter_id: String,
    /// 80 or 95.
    pub level: u8,
    /// "Claude · Session (5h) at 80%", "Claude API at 95% of budget".
    pub title: String,
    /// "Resets in 1h 12m.", "$95.10 of $100.00 this month. Resets in 6d 2h."
    pub body: String,
    /// 95 % alerts play the system sound when the user allows it; 80 % alerts are always silent.
    pub sound: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AlertCheck {
    pub alerts: Vec<UsageAlert>,
    /// All marks to keep: `marks` from the call with this account's entries updated.
    pub marks: Vec<AlertMark>,
}

/// Compares a fresh snapshot with what already fired. `account`: the account's key; `name`: what the user sees
/// ("Claude", "Claude Work").
#[uniffi::export]
pub fn check_alerts(
    account: String,
    name: String,
    snapshot: UsageSnapshot,
    marks: Vec<AlertMark>,
    sound_at_95: bool,
    now: i64,
) -> AlertCheck {
    let mut marks = marks;
    let mut alerts = Vec::new();
    for meter in &snapshot.meters {
        let Some(percent) = meter.used_percent else {
            continue;
        };
        let key = format!("{account}/{}", meter.id);
        let index = match marks.iter().position(|m| m.key == key) {
            Some(i) => i,
            None => {
                marks.push(AlertMark {
                    key: key.clone(),
                    level: 0,
                    window_end: meter.resets_at,
                });
                marks.len() - 1
            }
        };
        let mark = &mut marks[index];
        let new_window = match (mark.window_end, meter.resets_at) {
            (Some(old), Some(new)) => new > old + 600 || now >= old,
            (Some(old), None) => now >= old,
            (None, _) => percent < 75.0,
        };
        if new_window {
            mark.level = 0;
        }
        mark.window_end = meter.resets_at;

        let target = if percent >= 95.0 {
            95
        } else if percent >= 80.0 {
            80
        } else {
            0
        };
        if target > mark.level {
            mark.level = target;
            alerts.push(alert(&name, &account, meter, target, sound_at_95, now));
        }
    }
    AlertCheck { alerts, marks }
}

fn alert(
    name: &str,
    account: &str,
    meter: &UsageMeter,
    level: u8,
    sound_at_95: bool,
    now: i64,
) -> UsageAlert {
    let spend = meter.unit == MeterUnit::Cents && meter.limit.is_some();
    let title = if spend && meter.id == "month" {
        format!("{name} at {level}% of budget")
    } else {
        format!("{name} · {} at {level}%", meter.label)
    };
    let mut body = String::new();
    if let (true, Some(used), Some(limit)) = (spend, meter.used, meter.limit) {
        body.push_str(&format!("{} of {}", dollars(used), dollars(limit)));
        body.push_str(if meter.id == "month" || meter.id == "credits" {
            " this month. "
        } else {
            ". "
        });
    }
    if let Some(reset) = meter.resets_at {
        body.push_str(&format!("Resets in {}.", countdown(reset - now)));
    }
    UsageAlert {
        account: account.into(),
        meter_id: meter.id.clone(),
        level,
        title,
        body: body.trim().into(),
        sound: level >= 95 && sound_at_95,
    }
}

fn dollars(cents: f64) -> String {
    format!("${:.2}", cents / 100.0)
}

fn countdown(seconds: i64) -> String {
    if seconds <= 0 {
        return "a moment".into();
    }
    let (d, h, m) = (
        seconds / 86_400,
        (seconds % 86_400) / 3600,
        (seconds % 3600) / 60,
    );
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{}m", m.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    fn snap(provider: &str, meters: Vec<UsageMeter>) -> UsageSnapshot {
        UsageSnapshot {
            provider: provider.into(),
            plan: None,
            account: None,
            meters,
            fetched_at: NOW,
        }
    }

    fn pct(id: &str, label: &str, p: f64, resets_at: Option<i64>) -> UsageMeter {
        UsageMeter {
            id: id.into(),
            label: label.into(),
            used_percent: Some(p),
            used: None,
            limit: None,
            unit: MeterUnit::Percent,
            resets_at,
            window_seconds: Some(5 * 3600),
        }
    }

    fn run(s: UsageSnapshot, marks: Vec<AlertMark>, now: i64) -> AlertCheck {
        check_alerts(s.provider.clone(), "Claude".into(), s, marks, true, now)
    }

    #[test]
    fn fires_once_per_level_and_window() {
        let reset = NOW + 3600;
        let c = run(
            snap(
                "anthropic",
                vec![pct("session", "Session (5h)", 82.0, Some(reset))],
            ),
            vec![],
            NOW,
        );
        assert_eq!(c.alerts.len(), 1);
        assert_eq!(c.alerts[0].title, "Claude · Session (5h) at 80%");
        assert_eq!(c.alerts[0].body, "Resets in 1h 0m.");
        assert!(!c.alerts[0].sound);

        // Same window, still 80-something: nothing. Reset time jitters by a second: same window.
        let c = run(
            snap(
                "anthropic",
                vec![pct("session", "Session (5h)", 85.0, Some(reset + 1))],
            ),
            c.marks,
            NOW + 60,
        );
        assert!(c.alerts.is_empty());

        // 95: one more, with sound.
        let c = run(
            snap(
                "anthropic",
                vec![pct("session", "Session (5h)", 95.0, Some(reset))],
            ),
            c.marks,
            NOW + 120,
        );
        assert_eq!(c.alerts.len(), 1);
        assert_eq!(c.alerts[0].level, 95);
        assert!(c.alerts[0].sound);

        // New window (reset passed): re-armed.
        let next = reset + 5 * 3600;
        let c = run(
            snap(
                "anthropic",
                vec![pct("session", "Session (5h)", 10.0, Some(next))],
            ),
            c.marks,
            reset + 10,
        );
        assert!(c.alerts.is_empty());
        let c = run(
            snap(
                "anthropic",
                vec![pct("session", "Session (5h)", 81.0, Some(next))],
            ),
            c.marks,
            reset + 20,
        );
        assert_eq!(c.alerts.len(), 1);
    }

    #[test]
    fn jump_sends_only_95_and_marks_of_others_stay() {
        let other = AlertMark {
            key: "cursor/plan".into(),
            level: 80,
            window_end: Some(NOW + 999),
        };
        let c = run(
            snap(
                "anthropic",
                vec![pct("weekly", "Weekly", 96.0, Some(NOW + 9000))],
            ),
            vec![other.clone()],
            NOW,
        );
        assert_eq!(c.alerts.iter().map(|a| a.level).collect::<Vec<_>>(), [95]);
        assert!(c.marks.contains(&other));
        assert_eq!(c.marks.len(), 2);
    }

    #[test]
    fn spend_needs_a_budget() {
        let mut m = crate::spend::month_meter("month", "This month", 9_600.0, None, NOW);
        let c = check_alerts(
            "claude_api".into(),
            "Claude API".into(),
            snap("claude_api", vec![m.clone()]),
            vec![],
            true,
            NOW,
        );
        assert!(c.alerts.is_empty());
        m = crate::spend::month_meter("month", "This month", 9_510.0, Some(10_000.0), NOW);
        let c = check_alerts(
            "claude_api".into(),
            "Claude API".into(),
            snap("claude_api", vec![m]),
            vec![],
            false,
            NOW,
        );
        assert_eq!(c.alerts[0].title, "Claude API at 95% of budget");
        assert!(c.alerts[0]
            .body
            .starts_with("$95.10 of $100.00 this month. Resets in"));
        assert!(!c.alerts[0].sound, "sound switched off");
    }

    #[test]
    fn no_reset_time_rearms_below_75() {
        let m = |p| pct("extra", "Extra usage", p, None);
        let c = run(snap("anthropic", vec![m(90.0)]), vec![], NOW);
        assert_eq!(c.alerts.len(), 1);
        let c = run(snap("anthropic", vec![m(70.0)]), c.marks, NOW);
        let c = run(snap("anthropic", vec![m(81.0)]), c.marks, NOW);
        assert_eq!(c.alerts.len(), 1);
    }

    #[test]
    fn accounts_of_one_provider_alert_separately() {
        let s = || {
            snap(
                "anthropic",
                vec![pct("weekly", "Weekly", 96.0, Some(NOW + 3600))],
            )
        };
        let first = run(s(), vec![], NOW);
        let second = check_alerts(
            "anthropic-3f9a1c2b".into(),
            "Claude Work".into(),
            s(),
            first.marks,
            true,
            NOW,
        );
        assert_eq!(second.alerts[0].title, "Claude Work · Weekly at 95%");
        assert_eq!(second.alerts[0].account, "anthropic-3f9a1c2b");
        let keys: Vec<&str> = second.marks.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["anthropic/weekly", "anthropic-3f9a1c2b/weekly"]);
    }
}
