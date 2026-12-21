//! Higgsfield API: this month's estimated spend, from `GET https://api.higgsfield.ai/models/usage`.
//!
//! Only the developer API (cloud.higgsfield.ai keys) has a usage endpoint; credits of the consumer plans have no
//! official API, so Usaige can't show them. The user pastes the key as `KEY_ID:KEY_SECRET`, sent as
//! `Authorization: Key <id>:<secret>`. Usaige asks for daily buckets from the start of the UTC month until now
//! (the endpoint allows 31 days at most) and adds up `cost` (US dollars, a decimal string). Higgsfield has no
//! balance or limit endpoint, so the card is spend only, with the user's own optional budget like Claude API.
//! Higgsfield says these numbers are estimates that may lag; they aren't a bill.
//!
//! Built from Higgsfield's docs; not yet checked against a live answer.

use serde_json::Value;

use crate::model::{query_value, HttpRequest};
use crate::response::{self, num};
use crate::spend::{add_day, CostPage};
use crate::timeutil::{format_rfc3339, json_timestamp, month_start, now_unix};
use crate::CoreError;

const API: &str = "https://api.higgsfield.ai/models/usage";
const NAME: &str = "Higgsfield";
const SIGNED_OUT: &str =
    "Higgsfield didn't accept Usaige's key. It may have been deleted. Click Connect to add a new one.";
const PAGE_SIZE: u32 = 100;

/// True when a pasted key has the `KEY_ID:KEY_SECRET` shape Higgsfield needs.
#[uniffi::export]
pub fn higgsfield_key_is_valid(key: String) -> bool {
    match key.trim().split_once(':') {
        Some((id, secret)) => {
            !id.is_empty()
                && !secret.is_empty()
                && !secret.contains(':')
                && !key.contains(char::is_whitespace)
        }
        None => false,
    }
}

/// One page of this month's usage. `page`: the previous page's `next_page` (`None` for the first).
#[uniffi::export]
pub fn higgsfield_usage_request(key: String, page: Option<String>) -> HttpRequest {
    usage_request_at(key.trim(), page.as_deref(), now_unix())
}

fn usage_request_at(key: &str, page: Option<&str>, now: i64) -> HttpRequest {
    let page = page
        .and_then(|p| p.parse::<u32>().ok())
        .filter(|p| *p >= 1)
        .unwrap_or(1);
    let url = format!(
        "{API}?start={}&end={}&timeframe=day&page={page}&limit={PAGE_SIZE}",
        query_value(&format_rfc3339(month_start(now))),
        query_value(&format_rfc3339(now)),
    );
    HttpRequest::get(url).header("Authorization", format!("Key {key}"))
}

#[uniffi::export]
pub fn higgsfield_parse_usage(status: u16, body: String) -> Result<CostPage, CoreError> {
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    let buckets = root
        .get("time_series")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::parse("Higgsfield's usage has an unexpected shape."))?;
    let mut days = Vec::new();
    for bucket in buckets {
        let Some(day) = json_timestamp(bucket.get("bucket")) else {
            continue;
        };
        let mut cents = 0.0;
        for result in bucket
            .get("results")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(currency) = result.get("currency").and_then(Value::as_str) {
                if !currency.eq_ignore_ascii_case("USD") {
                    return Err(CoreError::parse(format!(
                        "Higgsfield reports costs in {currency}; Usaige shows US dollars only."
                    )));
                }
            }
            cents += num(result.get("cost")).unwrap_or(0.0) * 100.0;
        }
        add_day(&mut days, day, cents);
    }
    let page = num(root.get("page")).unwrap_or(1.0).max(1.0) as u64;
    let limit = num(root.get("limit"))
        .unwrap_or(f64::from(PAGE_SIZE))
        .max(1.0) as u64;
    let total = num(root.get("total")).unwrap_or(0.0).max(0.0) as u64;
    let more = page * limit < total && !buckets.is_empty();
    Ok(CostPage {
        days,
        next_page: more.then(|| (page + 1).to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/higgsfield_usage.json");
    const NOW: i64 = 1_797_187_200; // 2026-12-13T18:40:00Z

    #[test]
    fn keys() {
        assert!(higgsfield_key_is_valid("abc:def".into()));
        assert!(!higgsfield_key_is_valid("abcdef".into()));
        assert!(!higgsfield_key_is_valid(":def".into()));
        assert!(!higgsfield_key_is_valid("a:b:c".into()));
    }

    #[test]
    fn request() {
        let r = usage_request_at("id:secret", Some("2"), NOW);
        assert_eq!(
            r.url,
            "https://api.higgsfield.ai/models/usage?start=2026-12-01T00%3A00%3A00Z&end=2026-12-13T18%3A40%3A00Z&timeframe=day&page=2&limit=100"
        );
        assert!(r
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Key id:secret"));
    }

    #[test]
    fn parses_documented_shape() {
        let page = higgsfield_parse_usage(200, FIXTURE.into()).unwrap();
        assert_eq!(page.days.len(), 2);
        assert!((page.days[0].cents - 1128.0).abs() < 1e-6);
        assert!((page.days[1].cents - 194.0).abs() < 1e-6);
        assert_eq!(page.next_page, None);
        let s = crate::spend::spend_snapshot_at("higgsfield".into(), None, &page.days, None, NOW);
        assert!((s.meters[0].used.unwrap() - 1322.0).abs() < 1e-6);
        assert!((s.meters[1].used.unwrap() - 194.0).abs() < 1e-6);
    }

    /// A real answer for a new key without usage (December 2026).
    #[test]
    fn parses_a_live_empty_month() {
        let live = include_str!("../tests/fixtures/higgsfield_usage_empty_live.json");
        let page = higgsfield_parse_usage(200, live.into()).unwrap();
        assert!(page.days.is_empty());
        assert_eq!(page.next_page, None);
        let s = crate::spend::spend_snapshot_at("higgsfield".into(), None, &page.days, None, NOW);
        assert_eq!(s.meters[0].used, Some(0.0));
        assert!(s.meters[0].used.unwrap().is_sign_positive());
    }

    #[test]
    fn pages_and_errors() {
        let more = r#"{"time_series":[{"bucket":"2026-12-01T00:00:00Z","results":[]}],"total":150,"page":1,"limit":100}"#;
        assert_eq!(
            higgsfield_parse_usage(200, more.into())
                .unwrap()
                .next_page
                .as_deref(),
            Some("2")
        );
        let eur = r#"{"time_series":[{"bucket":"2026-12-01T00:00:00Z","results":[{"cost":"1","currency":"EUR"}]}]}"#;
        assert!(matches!(
            higgsfield_parse_usage(200, eur.into()),
            Err(CoreError::Parse { .. })
        ));
        assert!(matches!(
            higgsfield_parse_usage(401, "{}".into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            higgsfield_parse_usage(200, "{}".into()),
            Err(CoreError::Parse { .. })
        ));
    }
}
