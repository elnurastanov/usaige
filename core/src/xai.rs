//! xAI (Grok API): this month's spend against the team's spending limit, and the prepaid credit balance, from
//! xAI's Management API (`https://management-api.x.ai`).
//!
//! The user pastes a **management key** (created in the xAI console under Settings → Management keys, scoped to a
//! team, with billing read access). It is not a normal API key. Usaige keeps it in the OS secret store and calls
//! three read-only endpoints, Bearer auth:
//! 1. `GET /auth/management-keys/validation` → `scopeId` (the team id; older answers: `teamId`).
//! 2. `GET /v1/billing/teams/{team}/postpaid/invoice/preview` → `coreInvoice.amountBeforeVat` (this cycle's spend)
//!    and `effectiveSpendingLimit`. Amounts are strings in **US cents**.
//! 3. `GET /v1/billing/teams/{team}/prepaid/balance` → `total.val` (cents). xAI writes credits as negative
//!    amounts, so Usaige shows the absolute value. Optional: a failure here only drops the balance meter.
//!
//! Built from xAI's docs; not yet checked against a live answer (the sign of the balance and which invoice amount
//! counts against the limit are the parts to confirm).

use serde_json::Value;

use crate::deepseek::balance_meter;
use crate::model::{HttpRequest, MeterUnit, UsageMeter, UsageSnapshot};
use crate::response::{self, is_safe_id, num};
use crate::timeutil::{month_start, next_month_start, now_unix};
use crate::CoreError;

const API: &str = "https://management-api.x.ai";
const NAME: &str = "xAI";
const SIGNED_OUT: &str =
    "xAI didn't accept Usaige's management key. It may have been deleted. Click Connect to add a new one.";

/// Step 1: which team the management key belongs to.
#[uniffi::export]
pub fn xai_validation_request(management_key: String) -> HttpRequest {
    HttpRequest::get(format!("{API}/auth/management-keys/validation")).bearer(&management_key)
}

/// The team id from step 1's answer.
#[uniffi::export]
pub fn xai_parse_team(status: u16, body: String) -> Result<String, CoreError> {
    let root = response::json(status, &body, NAME, SIGNED_OUT)?;
    let scope = root.get("scope").and_then(Value::as_str);
    if scope == Some("SCOPE_ORGANIZATION") {
        return Err(CoreError::SignInRequired {
            message:
                "This is an organization management key. Usaige needs a key scoped to one team."
                    .into(),
        });
    }
    let team = root
        .get("scopeId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .or_else(|| root.get("teamId").and_then(Value::as_str))
        .ok_or_else(|| CoreError::parse("xAI's key check has no team in it."))?;
    if !is_safe_id(team) {
        return Err(CoreError::parse(
            "xAI's key check has an unexpected team id.",
        ));
    }
    Ok(team.to_string())
}

/// Step 2: this billing cycle's invoice so far, with the spending limit.
#[uniffi::export]
pub fn xai_invoice_request(management_key: String, team_id: String) -> HttpRequest {
    HttpRequest::get(format!(
        "{API}/v1/billing/teams/{}/postpaid/invoice/preview",
        safe(&team_id)
    ))
    .bearer(&management_key)
}

/// Step 3: prepaid credits left.
#[uniffi::export]
pub fn xai_balance_request(management_key: String, team_id: String) -> HttpRequest {
    HttpRequest::get(format!(
        "{API}/v1/billing/teams/{}/prepaid/balance",
        safe(&team_id)
    ))
    .bearer(&management_key)
}

/// Turns the answers of steps 2 and 3 into a snapshot. `balance_status` 0 or a failed balance answer only drops
/// the balance meter.
#[uniffi::export]
pub fn xai_parse_usage(
    invoice_status: u16,
    invoice_body: String,
    balance_status: u16,
    balance_body: String,
) -> Result<UsageSnapshot, CoreError> {
    parse_at(
        invoice_status,
        &invoice_body,
        balance_status,
        &balance_body,
        now_unix(),
    )
}

fn parse_at(
    invoice_status: u16,
    invoice_body: &str,
    balance_status: u16,
    balance_body: &str,
    now: i64,
) -> Result<UsageSnapshot, CoreError> {
    if invoice_status == 403 {
        return Err(CoreError::SignInRequired {
            message: "This management key can't read billing. Give it billing read access in the xAI console."
                .into(),
        });
    }
    let root = response::json(invoice_status, invoice_body, NAME, SIGNED_OUT)?;
    let invoice = root
        .get("coreInvoice")
        .filter(|i| i.is_object())
        .ok_or_else(|| CoreError::parse("xAI's invoice preview has an unexpected shape."))?;
    let spent = num(invoice.get("amountBeforeVat"))
        .or_else(|| cents_val(invoice.get("totalWithCorr")))
        .ok_or_else(|| CoreError::parse("xAI's invoice preview has no amount in it."))?
        .max(0.0);
    let limit = num(root.get("effectiveSpendingLimit")).filter(|l| *l > 0.0);
    let (start, end) = (month_start(now), next_month_start(now));
    let mut meters = vec![UsageMeter {
        id: "month".into(),
        label: "This month".into(),
        used_percent: limit.map(|l| spent / l * 100.0),
        used: Some(spent),
        limit,
        unit: MeterUnit::Cents,
        resets_at: Some(end),
        window_seconds: Some(end - start),
    }];

    if let Ok(balance) = response::json(balance_status, balance_body, NAME, SIGNED_OUT) {
        if let Some(total) = cents_val(balance.get("total")) {
            meters.push(balance_meter("balance", "Prepaid credits", total.abs()));
        }
    }

    Ok(UsageSnapshot {
        provider: "xai".into(),
        plan: Some("API".into()),
        account: None,
        meters,
        fetched_at: now,
    })
}

/// `{ "val": "1234" }` → 1234.0 (cents).
fn cents_val(value: Option<&Value>) -> Option<f64> {
    num(value?.get("val"))
}

/// Team ids come from xAI's own answer and are checked in [`xai_parse_team`]; anything else is dropped here too.
fn safe(id: &str) -> &str {
    if is_safe_id(id) {
        id
    } else {
        "invalid"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_797_187_200; // 2026-12-13T18:40:00Z
    const TEAM: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn requests() {
        let r = xai_validation_request("xai-mgmt".into());
        assert_eq!(
            r.url,
            "https://management-api.x.ai/auth/management-keys/validation"
        );
        assert!(r.headers.iter().any(|h| h.value == "Bearer xai-mgmt"));
        assert_eq!(
            xai_invoice_request("k".into(), TEAM.into()).url,
            format!("https://management-api.x.ai/v1/billing/teams/{TEAM}/postpaid/invoice/preview")
        );
        assert_eq!(
            xai_balance_request("k".into(), "../../x".into()).url,
            "https://management-api.x.ai/v1/billing/teams/invalid/prepaid/balance"
        );
    }

    #[test]
    fn finds_the_team() {
        let body = include_str!("../tests/fixtures/xai_key_validation.json");
        assert_eq!(xai_parse_team(200, body.into()).unwrap(), TEAM);
        let old = r#"{"teamId":"abc-123"}"#;
        assert_eq!(xai_parse_team(200, old.into()).unwrap(), "abc-123");
        let org = r#"{"scope":"SCOPE_ORGANIZATION","scopeId":"org-1"}"#;
        assert!(matches!(
            xai_parse_team(200, org.into()),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            xai_parse_team(200, r#"{"scopeId":"a/b"}"#.into()),
            Err(CoreError::Parse { .. })
        ));
    }

    #[test]
    fn parses_documented_shape() {
        let invoice = include_str!("../tests/fixtures/xai_invoice_preview.json");
        let balance = include_str!("../tests/fixtures/xai_prepaid_balance.json");
        let s = parse_at(200, invoice, 200, balance, NOW).unwrap();
        assert_eq!(s.provider, "xai");
        let month = &s.meters[0];
        assert_eq!(month.used, Some(4250.0));
        assert_eq!(month.limit, Some(20_000.0));
        assert!((month.used_percent.unwrap() - 21.25).abs() < 1e-9);
        assert_eq!(month.resets_at, Some(1_798_761_600)); // 2027-01-01
        assert_eq!(s.meters[1].unit, MeterUnit::Balance);
        assert_eq!(s.meters[1].used, Some(1000.0));
    }

    /// Real answers for a new team without spend or credits (December 2026; ids replaced).
    #[test]
    fn parses_live_answers() {
        let validation = include_str!("../tests/fixtures/xai_key_validation_live.json");
        assert_eq!(xai_parse_team(200, validation.into()).unwrap(), TEAM);
        let invoice = include_str!("../tests/fixtures/xai_invoice_preview_live.json");
        let balance = include_str!("../tests/fixtures/xai_prepaid_balance_live.json");
        let s = parse_at(200, invoice, 200, balance, NOW).unwrap();
        assert_eq!(s.meters.len(), 2);
        assert_eq!(s.meters[0].used, Some(0.0));
        assert_eq!(s.meters[0].limit, None); // a spending limit of "0" is no limit
        assert_eq!(s.meters[0].used_percent, None);
        assert_eq!(s.meters[1].unit, MeterUnit::Balance);
        assert_eq!(s.meters[1].used, Some(0.0));
    }

    #[test]
    fn balance_is_optional_and_errors_map() {
        let invoice = r#"{"coreInvoice":{"amountBeforeVat":"10"},"effectiveSpendingLimit":"0"}"#;
        let s = parse_at(200, invoice, 0, "", NOW).unwrap();
        assert_eq!(s.meters.len(), 1);
        assert_eq!(s.meters[0].used_percent, None);
        assert!(matches!(
            parse_at(403, "", 0, "", NOW),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            parse_at(200, "{}", 0, "", NOW),
            Err(CoreError::Parse { .. })
        ));
    }
}
