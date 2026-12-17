//! OpenAI API (pay-as-you-go): this month's spend from the Costs endpoint of OpenAI's Administration API.
//!
//! The user pastes an **Admin key** (`sk-admin-…`, created by an organization owner). Usaige keeps it in the OS
//! secret store and calls only the read-only costs report:
//! `GET https://api.openai.com/v1/organization/costs?start_time=<month start>&bucket_width=1d&limit=31`.
//! `amount.value` is in dollars (the documented example pairs `0.06` with `"usd"`). The budget is the user's own.

use serde_json::Value;

use crate::model::{query_value, HttpRequest};
use crate::response::{self, num};
use crate::spend::{add_day, CostPage};
use crate::timeutil::{json_timestamp, month_start, now_unix};
use crate::CoreError;

const API: &str = "https://api.openai.com/v1/organization/costs";
const NAME: &str = "OpenAI API";
const SIGNED_OUT: &str =
    "OpenAI didn't accept Usaige's Admin key. It may have been deleted. Click Connect to add a new one.";

/// One page of this month's costs. `page`: the previous page's `next_page`.
#[uniffi::export]
pub fn openai_api_cost_request(admin_key: String, page: Option<String>) -> HttpRequest {
    cost_request_at(&admin_key, page.as_deref(), now_unix())
}

fn cost_request_at(admin_key: &str, page: Option<&str>, now: i64) -> HttpRequest {
    let mut url = format!(
        "{API}?start_time={}&bucket_width=1d&limit=31",
        month_start(now)
    );
    if let Some(page) = page {
        url.push_str(&format!("&page={}", query_value(page)));
    }
    HttpRequest::get(url).bearer(admin_key)
}

#[uniffi::export]
pub fn openai_api_parse_cost(status: u16, body: String) -> Result<CostPage, CoreError> {
    if status == 403 {
        return Err(CoreError::SignInRequired {
            message: "This key can't read costs. Usaige needs an Admin key (sk-admin-…), not a project key.".into(),
        });
    }
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    let buckets = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::parse("OpenAI API costs have an unexpected shape."))?;
    let mut days = Vec::new();
    for bucket in buckets {
        let Some(day) = json_timestamp(bucket.get("start_time")) else {
            continue;
        };
        let mut cents = 0.0;
        for result in bucket
            .get("results")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let amount = result.get("amount");
            if let Some(currency) = amount
                .and_then(|a| a.get("currency"))
                .and_then(Value::as_str)
            {
                if !currency.eq_ignore_ascii_case("usd") {
                    return Err(CoreError::parse(format!(
                        "OpenAI reports costs in {currency}; Usaige shows US dollars only."
                    )));
                }
            }
            cents += num(amount.and_then(|a| a.get("value"))).unwrap_or(0.0) * 100.0;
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

    const FIXTURE: &str = include_str!("../tests/fixtures/openai_api_costs.json");

    #[test]
    fn request() {
        let r = cost_request_at("sk-admin-x", None, 1_797_187_200);
        assert_eq!(
            r.url,
            "https://api.openai.com/v1/organization/costs?start_time=1796083200&bucket_width=1d&limit=31"
        );
        assert!(r
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Bearer sk-admin-x"));
    }

    #[test]
    fn parses_documented_example() {
        let page = openai_api_parse_cost(200, FIXTURE.into()).unwrap();
        assert_eq!(page.days.len(), 1);
        assert_eq!(page.days[0].day_start, 1_796_256_000);
        assert!((page.days[0].cents - 6.0).abs() < 1e-9);
        assert_eq!(page.next_page, None);
        // Exponent notation is a valid JSON number too.
        let tiny = r#"{"data":[{"start_time":1796256000,"results":[{"amount":{"value":6e-05,"currency":"usd"}}]}],"has_more":true,"next_page":"p2"}"#;
        let page = openai_api_parse_cost(200, tiny.into()).unwrap();
        assert!((page.days[0].cents - 0.006).abs() < 1e-12);
        assert_eq!(page.next_page.as_deref(), Some("p2"));
    }

    #[test]
    fn errors() {
        assert!(matches!(
            openai_api_parse_cost(401, "{}".into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            openai_api_parse_cost(200, "{}".into()),
            Err(CoreError::Parse { .. })
        ));
    }
}
