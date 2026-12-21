//! DeepSeek: the prepaid balance of the user's own API key, from `GET https://api.deepseek.com/user/balance`.
//!
//! Any DeepSeek API key works (Bearer). The answer lists one balance per currency (`CNY` or `USD`) as decimal
//! strings; Usaige shows the USD one as a "Balance" meter (money left, no percent). An account that only has a CNY
//! balance gets a clear error instead of a mixed-up amount. `is_available: false` (balance too low for API calls)
//! shows as a "Top up" plan hint.
//!
//! Built from DeepSeek's API docs; not yet checked against a live answer.

use serde_json::Value;

use crate::model::{HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::{self, num};
use crate::timeutil::now_unix;
use crate::CoreError;

const NAME: &str = "DeepSeek";
const SIGNED_OUT: &str =
    "DeepSeek didn't accept Usaige's key. It may have been deleted. Click Connect to add a new one.";

#[uniffi::export]
pub fn deepseek_balance_request(api_key: String) -> HttpRequest {
    HttpRequest::get("https://api.deepseek.com/user/balance").bearer(&api_key)
}

#[uniffi::export]
pub fn deepseek_parse_balance(status: u16, body: String) -> Result<UsageSnapshot, CoreError> {
    parse_at(status, &body, now_unix())
}

fn parse_at(status: u16, body: &str, now: i64) -> Result<UsageSnapshot, CoreError> {
    let root = response::json(status, body, NAME, SIGNED_OUT)?;
    let infos = root
        .get("balance_infos")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::parse("DeepSeek's balance has an unexpected shape."))?;
    let usd = infos.iter().find(|i| {
        i.get("currency")
            .and_then(Value::as_str)
            .is_some_and(|c| c.eq_ignore_ascii_case("USD"))
    });
    let Some(usd) = usd else {
        if infos.is_empty() {
            return Err(CoreError::parse("DeepSeek's answer has no balance in it."));
        }
        return Err(CoreError::parse(
            "DeepSeek reports this balance in yuan (CNY); Usaige shows US dollars only.",
        ));
    };
    let total = num(usd.get("total_balance"))
        .ok_or_else(|| CoreError::parse("DeepSeek's balance has no total in it."))?;
    let mut meters = vec![balance_meter("balance", "Balance", total * 100.0)];
    if let Some(granted) = num(usd.get("granted_balance")).filter(|g| *g > 0.0) {
        meters.push(balance_meter("granted", "Granted credit", granted * 100.0));
    }
    let available = root.get("is_available").and_then(Value::as_bool) != Some(false);
    Ok(UsageSnapshot {
        provider: "deepseek".into(),
        plan: Some(
            if available {
                "API key"
            } else {
                "Top up needed"
            }
            .into(),
        ),
        account: None,
        meters,
        fetched_at: now,
    })
}

/// Money left, in cents.
pub(crate) fn balance_meter(id: &str, label: &str, cents: f64) -> UsageMeter {
    UsageMeter {
        id: id.into(),
        label: label.into(),
        used_percent: None,
        used: Some(cents.max(0.0)),
        limit: None,
        unit: MeterUnit::Balance,
        resets_at: None,
        window_seconds: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/deepseek_balance.json");
    const NOW: i64 = 1_797_187_200;

    #[test]
    fn request() {
        let r = deepseek_balance_request("sk-test".into());
        assert_eq!(r.url, "https://api.deepseek.com/user/balance");
        assert!(r
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Bearer sk-test"));
    }

    #[test]
    fn parses_documented_shape() {
        let s = parse_at(200, FIXTURE, NOW).unwrap();
        assert_eq!(s.provider, "deepseek");
        assert_eq!(s.plan.as_deref(), Some("API key"));
        assert_eq!(s.meters.len(), 2);
        assert!((s.meters[0].used.unwrap() - 1234.0).abs() < 1e-6);
        assert_eq!(s.meters[0].unit, MeterUnit::Balance);
        assert_eq!(s.meters[0].used_percent, None);
        assert!((s.meters[1].used.unwrap() - 200.0).abs() < 1e-6);
    }

    #[test]
    fn picks_usd_and_flags_empty_balance() {
        let json = r#"{"is_available":false,"balance_infos":[
            {"currency":"CNY","total_balance":"110.00","granted_balance":"0","topped_up_balance":"110.00"},
            {"currency":"USD","total_balance":"0.00","granted_balance":"0.00","topped_up_balance":"0.00"}]}"#;
        let s = parse_at(200, json, NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Top up needed"));
        assert_eq!(s.meters.len(), 1);
        assert_eq!(s.meters[0].used, Some(0.0));
    }

    /// A real answer for a new account without credit (December 2026).
    #[test]
    fn parses_a_live_empty_account() {
        let live = include_str!("../tests/fixtures/deepseek_balance_empty_live.json");
        let s = parse_at(200, live, NOW).unwrap();
        assert_eq!(s.plan.as_deref(), Some("Top up needed"));
        assert_eq!(s.meters.len(), 1); // no granted credit
        assert_eq!(s.meters[0].used, Some(0.0));
        assert_eq!(s.meters[0].unit, MeterUnit::Balance);
    }

    #[test]
    fn errors() {
        let cny = r#"{"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"110.00"}]}"#;
        assert!(matches!(
            parse_at(200, cny, NOW),
            Err(CoreError::Parse { .. })
        ));
        assert!(matches!(
            parse_at(200, "{}", NOW),
            Err(CoreError::Parse { .. })
        ));
        assert!(matches!(
            parse_at(401, "{}", NOW),
            Err(CoreError::SignInRequired { .. })
        ));
    }
}
