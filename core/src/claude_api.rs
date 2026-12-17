//! Claude API (pay-as-you-go): this month's spend from Anthropic's Admin API cost report.
//!
//! The user pastes an **Admin key** (`sk-ant-admin…`, created in Claude Console by an organization admin). Usaige
//! keeps it in the OS secret store and calls only the read-only cost report:
//! `GET https://api.anthropic.com/v1/organizations/cost_report?starting_at=<month start>&bucket_width=1d&limit=31`.
//! Amounts are decimal strings in cents ("123.45" USD = $1.23). The budget is the user's own, kept by the app.
//!
//! Anthropic marks this endpoint legacy (the newer analytics endpoint is Enterprise-only); a changed shape becomes
//! a `Parse` error.

use serde_json::Value;

use crate::model::{query_value, HttpRequest};
use crate::response::{self, num};
use crate::spend::{add_day, CostPage};
use crate::timeutil::{format_rfc3339, json_timestamp, month_start, now_unix};
use crate::CoreError;

const API: &str = "https://api.anthropic.com/v1/organizations/cost_report";
const NAME: &str = "Claude API";
const SIGNED_OUT: &str = "Anthropic didn't accept Usaige's Admin key. It may have been deleted. Click Connect to add a new one.";

/// One page of this month's cost report. `page`: the previous page's `next_page`.
#[uniffi::export]
pub fn claude_api_cost_request(admin_key: String, page: Option<String>) -> HttpRequest {
    cost_request_at(&admin_key, page.as_deref(), now_unix())
}

fn cost_request_at(admin_key: &str, page: Option<&str>, now: i64) -> HttpRequest {
    let mut url = format!(
        "{API}?starting_at={}&bucket_width=1d&limit=31",
        query_value(&format_rfc3339(month_start(now)))
    );
    if let Some(page) = page {
        url.push_str(&format!("&page={}", query_value(page)));
    }
    HttpRequest::get(url)
        .header("x-api-key", admin_key)
        .header("anthropic-version", "2023-06-01")
}

#[uniffi::export]
pub fn claude_api_parse_cost(status: u16, body: String) -> Result<CostPage, CoreError> {
    if status == 403 {
        return Err(CoreError::SignInRequired {
            message: "This key can't read costs. Usaige needs an Admin key (sk-ant-admin…), not a normal API key."
                .into(),
        });
    }
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    let buckets = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::parse("Claude API cost report has an unexpected shape."))?;
    let mut days = Vec::new();
    for bucket in buckets {
        let Some(day) = json_timestamp(bucket.get("starting_at")) else {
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
                        "Claude API reports costs in {currency}; Usaige shows US dollars only."
                    )));
                }
            }
            // Cents, as a decimal string.
            cents += num(result.get("amount")).unwrap_or(0.0);
        }
        add_day(&mut days, day, cents);
    }
    let more = root.get("has_more").and_then(Value::as_bool) == Some(true);
    Ok(CostPage {
        days,
        next_page: root
            .get("next_page")
            .and_then(Value::as_str)
            .filter(|p| more && !p.is_empty())
            .map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/claude_api_cost_report.json");

    #[test]
    fn request() {
        let r = cost_request_at("sk-ant-admin01-x", Some("page_Mj=="), 1_797_187_200);
        assert_eq!(r.method, "GET");
        assert_eq!(
            r.url,
            "https://api.anthropic.com/v1/organizations/cost_report?starting_at=2026-12-01T00%3A00%3A00Z&bucket_width=1d&limit=31&page=page_Mj%3D%3D"
        );
        assert!(r
            .headers
            .iter()
            .any(|h| h.name == "x-api-key" && h.value == "sk-ant-admin01-x"));
        assert!(r.body.is_none());
    }

    #[test]
    fn parses_documented_example() {
        let page = claude_api_parse_cost(200, FIXTURE.into()).unwrap();
        assert_eq!(page.days.len(), 1);
        assert_eq!(page.days[0].day_start, 1_754_006_400); // 2025-08-01
        assert!((page.days[0].cents - 123.78912).abs() < 1e-9); // = $1.24
        assert_eq!(
            page.next_page.as_deref(),
            Some("page_MjAyNS0wNS0xNFQwMDowMDowMFo=")
        );
    }

    #[test]
    fn errors() {
        assert!(matches!(
            claude_api_parse_cost(401, "{}".into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            claude_api_parse_cost(403, "{}".into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            claude_api_parse_cost(200, "{}".into()),
            Err(CoreError::Parse { .. })
        ));
        let eur = r#"{"data":[{"starting_at":"2025-08-01T00:00:00Z","results":[{"amount":"1","currency":"EUR"}]}]}"#;
        assert!(matches!(
            claude_api_parse_cost(200, eur.into()),
            Err(CoreError::Parse { .. })
        ));
        let last = r#"{"data":[],"has_more":false,"next_page":"x"}"#;
        assert_eq!(
            claude_api_parse_cost(200, last.into()).unwrap().next_page,
            None
        );
    }
}
