use serde_json::Value;

use crate::CoreError;

/// Checks a provider's HTTP response and returns its JSON body.
///
/// `status` 0 means the request never got an answer. 401/403 means the session ended.
pub(crate) fn json(
    status: u16,
    body: &str,
    provider: &str,
    signed_out: &str,
) -> Result<Value, CoreError> {
    match status {
        0 => Err(CoreError::Network {
            message: format!("Can't reach {provider}. Check your connection."),
        }),
        200..=299 => serde_json::from_str(body)
            .map_err(|_| looks_like_login_or_challenge(body, provider, signed_out)),
        401 | 403 => Err(CoreError::SignInRequired {
            message: signed_out.to_string(),
        }),
        429 => Err(CoreError::Http {
            status,
            message: format!("{provider} is rate limiting; Usaige will retry later."),
        }),
        500..=599 => Err(CoreError::Http {
            status,
            message: format!("{provider} is having problems right now. Usaige will try again."),
        }),
        _ => Err(CoreError::Http {
            status,
            message: error_text(body),
        }),
    }
}

/// The provider's own error message when the body is JSON (`message`, `error.message`, `error` or `detail`),
/// else the start of the body. HTML pages are left out.
fn error_text(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let text = [
            v.get("message"),
            v.get("error").and_then(|e| e.get("message")),
            v.get("error"),
            v.get("detail"),
            v.get("detail").and_then(|d| d.get("message")),
        ]
        .into_iter()
        .flatten()
        .find_map(Value::as_str);
        if let Some(text) = text {
            return short(text);
        }
    }
    let lower = body.trim_start().to_ascii_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        return "The provider answered with a web page instead of data.".into();
    }
    short(body)
}

/// A 200 with HTML instead of JSON is usually a login page or a bot check.
fn looks_like_login_or_challenge(body: &str, provider: &str, signed_out: &str) -> CoreError {
    let lower = body.to_ascii_lowercase();
    if lower.contains("<html") || lower.contains("<!doctype") {
        if lower.contains("login") || lower.contains("sign in") || lower.contains("challenge") {
            return CoreError::SignInRequired {
                message: signed_out.to_string(),
            };
        }
        return CoreError::parse(format!(
            "{provider} answered with a web page instead of data."
        ));
    }
    CoreError::parse(format!(
        "{provider} answered with something that isn't JSON."
    ))
}

fn short(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.chars().count() > 160 {
        format!("{}…", trimmed.chars().take(160).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

/// True for ids that are safe to put into a URL path or query unchanged (`[A-Za-z0-9_-]`, 1–128 chars).
/// Ids come from provider answers; this keeps a strange answer from steering requests elsewhere.
pub(crate) fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn num(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_statuses() {
        assert!(json(200, r#"{"a":1}"#, "X", "out").is_ok());
        assert!(matches!(
            json(401, "", "X", "out"),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            json(403, "", "X", "out"),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            json(0, "", "X", "out"),
            Err(CoreError::Network { .. })
        ));
        assert!(matches!(
            json(500, "boom", "X", "out"),
            Err(CoreError::Http { status: 500, .. })
        ));
        assert_eq!(
            json(400, r#"{"error":{"message":"Bad team id"}}"#, "X", "out"),
            Err(CoreError::Http {
                status: 400,
                message: "Bad team id".into()
            })
        );
        assert_eq!(
            json(404, r#"{"detail":{"message":"Not found"}}"#, "X", "out"),
            Err(CoreError::Http {
                status: 404,
                message: "Not found".into()
            })
        );
        assert_eq!(
            json(404, "<!DOCTYPE html><html>…</html>", "X", "out"),
            Err(CoreError::Http {
                status: 404,
                message: "The provider answered with a web page instead of data.".into()
            })
        );
        assert!(matches!(
            json(200, "<html>Please sign in</html>", "X", "out"),
            Err(CoreError::SignInRequired { .. })
        ));
        assert!(matches!(
            json(200, "nope", "X", "out"),
            Err(CoreError::Parse { .. })
        ));
    }
}
