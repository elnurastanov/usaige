//! Update check: is there a newer Usaige release on GitHub?
//!
//! The apps ask `GET https://api.github.com/repos/elnurastanov/usaige/releases/latest` (public, no sign-in, no
//! data about the user beyond the request itself) at launch and every hour while "Check for updates" is on, and when
//! the user clicks "Check now". GitHub allows 60 such requests an hour per internet address. Its "latest" skips drafts
//! and pre-releases. Usaige never downloads or installs anything: it shows the release page.

use serde_json::Value;

use crate::model::HttpRequest;
use crate::response;
use crate::CoreError;

const REPO: &str = "elnurastanov/usaige";

/// An hour, less a minute: the apps look every 5 minutes, and a tick that comes a moment early shouldn't cost 5 more.
const CHECK_INTERVAL: i64 = 59 * 60;

/// A newer release.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateInfo {
    /// "1.0.1" (without the "v").
    pub version: String,
    /// The release page on GitHub.
    pub url: String,
}

#[uniffi::export]
pub fn update_check_request() -> HttpRequest {
    HttpRequest::get(format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    ))
    .header("X-GitHub-Api-Version", "2022-11-28")
}

/// Whether the hourly check should ask GitHub now. `last_answer` is when GitHub last answered since the app started,
/// with a release or an error (unix seconds); a request that never reached GitHub doesn't count, so it is tried again
/// at the next look. An answer from the future means the clock was set back: ask.
#[uniffi::export]
pub fn update_check_due(now: i64, last_answer: Option<i64>) -> bool {
    last_answer.is_none_or(|last| last > now || now - last >= CHECK_INTERVAL)
}

/// What the "Check for updates" row says when a check failed.
#[uniffi::export]
pub fn update_check_problem(status: u16) -> String {
    if status == 0 {
        "Can't reach GitHub".into()
    } else {
        "GitHub can't answer".into()
    }
}

/// `Some` when the latest release is newer than `current_version` ("0.4.0").
#[uniffi::export]
pub fn update_parse_latest(
    status: u16,
    body: String,
    current_version: String,
) -> Result<Option<UpdateInfo>, CoreError> {
    if status == 404 {
        return Ok(None); // no release yet
    }
    let root = response::json(status, &body, "GitHub", "GitHub refused the update check.")?;
    if root.get("draft").and_then(Value::as_bool) == Some(true)
        || root.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return Ok(None);
    }
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| CoreError::parse("GitHub's release has no version."))?;
    let (Some(latest), Some(current)) = (parse_version(tag), parse_version(&current_version))
    else {
        return Err(CoreError::parse(format!(
            "Can't read the version \"{tag}\"."
        )));
    };
    if latest <= current {
        return Ok(None);
    }
    let page = format!("https://github.com/{REPO}/releases/");
    let url = root
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with(&page))
        .map(str::to_string)
        .unwrap_or_else(|| format!("{page}latest"));
    Ok(Some(UpdateInfo {
        version: format!("{}.{}.{}", latest.0, latest.1, latest.2),
        url,
    }))
}

/// "v1.2.3" / "1.2" → (1, 2, 3) / (1, 2, 0). Anything after a `-` or `+` (pre-release, build) is ignored.
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latest(tag: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/elnurastanov/usaige/releases/tag/{tag}","draft":false,"prerelease":false}}"#
        )
    }

    #[test]
    fn request() {
        let r = update_check_request();
        assert_eq!(
            r.url,
            "https://api.github.com/repos/elnurastanov/usaige/releases/latest"
        );
        assert!(r.body.is_none());
    }

    #[test]
    fn hourly() {
        let now = 1_800_000_000;
        assert!(update_check_due(now, None));
        assert!(!update_check_due(now, Some(now)));
        assert!(!update_check_due(now, Some(now - 55 * 60)));
        assert!(update_check_due(now, Some(now - 60 * 60)));
        assert!(update_check_due(now, Some(now - 60 * 60 + 2)));
        assert!(update_check_due(now, Some(now + 60)));
    }

    #[test]
    fn problems() {
        assert_eq!(update_check_problem(0), "Can't reach GitHub");
        assert_eq!(update_check_problem(403), "GitHub can't answer");
        let limited = r#"{"message":"API rate limit exceeded"}"#;
        assert!(update_parse_latest(403, limited.into(), "1.0.0".into()).is_err());
    }

    #[test]
    fn newer_only() {
        let u = update_parse_latest(200, latest("v1.0.0"), "0.4.0".into())
            .unwrap()
            .unwrap();
        assert_eq!(u.version, "1.0.0");
        assert_eq!(
            u.url,
            "https://github.com/elnurastanov/usaige/releases/tag/v1.0.0"
        );
        assert_eq!(
            update_parse_latest(200, latest("v0.4.0"), "0.4.0".into()).unwrap(),
            None
        );
        assert_eq!(
            update_parse_latest(200, latest("v0.3.9"), "0.4.0".into()).unwrap(),
            None
        );
        assert!(update_parse_latest(200, latest("v0.10.0"), "0.9.3".into())
            .unwrap()
            .is_some());
    }

    #[test]
    fn odd_answers() {
        assert_eq!(
            update_parse_latest(404, "{}".into(), "0.4.0".into()),
            Ok(None)
        );
        let pre = r#"{"tag_name":"v2.0.0","prerelease":true}"#;
        assert_eq!(
            update_parse_latest(200, pre.into(), "0.4.0".into()),
            Ok(None)
        );
        let elsewhere = r#"{"tag_name":"v2.0.0","html_url":"https://evil.example/x"}"#;
        assert_eq!(
            update_parse_latest(200, elsewhere.into(), "0.4.0".into())
                .unwrap()
                .unwrap()
                .url,
            "https://github.com/elnurastanov/usaige/releases/latest"
        );
        assert!(
            update_parse_latest(200, r#"{"tag_name":"nightly"}"#.into(), "0.4.0".into()).is_err()
        );
        assert_eq!(parse_version("v1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3.4"), None);
    }
}
