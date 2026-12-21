/// What a meter counts. Percent meters only have `used_percent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MeterUnit {
    Percent,
    /// US cents (`used` / `limit` are cents). Every provider Usaige reads reports money in US dollars; a spend
    /// meter's currency is therefore always USD (parsers refuse other currencies instead of mixing them).
    Cents,
    /// Whole units counted against a limit (requests, credits, characters).
    Requests,
    /// US cents left on a prepaid balance (DeepSeek, xAI). `used` holds what is left; there is no limit and no
    /// percent, so a balance draws no ring fill and never alerts.
    Balance,
}

/// One limit of a provider, e.g. "Session (5h)" or "Included usage".
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UsageMeter {
    /// Stable id within the provider, e.g. `session`, `weekly`, `plan`.
    pub id: String,
    /// Short label for the UI.
    pub label: String,
    /// 0–100 (can go above 100 when a limit is exceeded). `None` when there is no limit (spend only).
    pub used_percent: Option<f64>,
    pub used: Option<f64>,
    pub limit: Option<f64>,
    pub unit: MeterUnit,
    /// When the window resets, unix seconds.
    pub resets_at: Option<i64>,
    /// Length of the window that ends at `resets_at`, in seconds (5 h, 7 days, the billing cycle). Lets apps show
    /// how much of the window is left. `None` when unknown.
    pub window_seconds: Option<i64>,
}

/// Normalized usage of one provider account at one moment.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UsageSnapshot {
    /// `anthropic`, `cursor`, …
    pub provider: String,
    /// Plan name as shown to the user, e.g. "Pro", "Max", "Enterprise".
    pub plan: Option<String>,
    /// Account hint (email or name) when the provider reports it.
    pub account: Option<String>,
    pub meters: Vec<UsageMeter>,
    /// Unix seconds.
    pub fetched_at: i64,
}

/// One HTTP header.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

/// A request for the platform app to send as-is (https only, no cookies, no cache, no redirects).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HttpRequest {
    /// `GET` or `POST`.
    pub method: String,
    pub url: String,
    pub headers: Vec<HttpHeader>,
    pub body: Option<String>,
}

impl HttpRequest {
    pub(crate) fn get(url: impl Into<String>) -> Self {
        HttpRequest {
            method: "GET".into(),
            url: url.into(),
            headers: vec![accept_json()],
            body: None,
        }
    }

    pub(crate) fn post_json(url: impl Into<String>, body: serde_json::Value) -> Self {
        HttpRequest {
            method: "POST".into(),
            url: url.into(),
            headers: vec![accept_json(), header("Content-Type", "application/json")],
            body: Some(body.to_string()),
        }
    }

    pub(crate) fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push(header(name, value));
        self
    }

    pub(crate) fn bearer(self, token: &str) -> Self {
        self.header("Authorization", format!("Bearer {token}"))
    }
}

fn header(name: &str, value: impl Into<String>) -> HttpHeader {
    HttpHeader {
        name: name.into(),
        value: value.into(),
    }
}

fn accept_json() -> HttpHeader {
    header("Accept", "application/json")
}

/// Percent-encodes a query value (RFC 3986 unreserved characters stay as they are).
pub(crate) fn query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Plan names like `pro`, `max`, `free_trial` → `Pro`, `Max`, `Free trial`.
pub(crate) fn pretty_plan(raw: &str) -> String {
    let words: Vec<String> = raw
        .split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    let mut out = words.join(" ");
    if let Some(first) = out.get(0..1) {
        out.replace_range(0..1, &first.to_uppercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_are_prettified() {
        assert_eq!(pretty_plan("pro"), "Pro");
        assert_eq!(pretty_plan("free_trial"), "Free trial");
        assert_eq!(pretty_plan("ENTERPRISE"), "Enterprise");
    }

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(query_value("page_MjAy=+/&x"), "page_MjAy%3D%2B%2F%26x");
        assert_eq!(
            query_value("2026-12-01T00:00:00Z"),
            "2026-12-01T00%3A00%3A00Z"
        );
    }
}
