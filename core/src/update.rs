//! Update check: is there a newer Usaige release on GitHub?
//!
//! The apps ask `GET https://api.github.com/repos/elnurastanov/usaige/releases/latest` (public, no sign-in, no
//! data about the user beyond the request itself) at launch and every hour while "Check for updates" is on, and when
//! the user clicks "Check now". GitHub allows 60 such requests an hour per internet address. Its "latest" skips drafts
//! and pre-releases.
//!
//! Nothing is downloaded until the user clicks "Update now". Then the app gets the installer for its system and the
//! release's signatures (`Usaige.minisig`), and `update_verify` decides whether it may be installed: one of the keys in
//! `update-keys.txt` must have signed exactly this file as this version. A copy that can't update itself, and
//! a release without signatures, open the release page instead.

use std::io::Read;

use minisign_verify::{PublicKey, Signature};
use serde_json::Value;

use crate::model::HttpRequest;
use crate::response;
use crate::CoreError;

const REPO: &str = "elnurastanov/usaige";

/// One file with the signatures of all installers of a release, one after the other (scripts/sign-release.sh).
const SIGNATURES: &str = "Usaige.minisig";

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

/// How this copy of Usaige was installed, so which file of a release updates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum UpdatePackage {
    MacDmg,
    WindowsExe,
    LinuxDeb,
    LinuxRpm,
    LinuxAppImage,
}

impl UpdatePackage {
    fn file_name(self) -> &'static str {
        match self {
            UpdatePackage::MacDmg => "Usaige.dmg",
            UpdatePackage::WindowsExe => "Usaige.exe",
            UpdatePackage::LinuxDeb => "Usaige.deb",
            UpdatePackage::LinuxRpm => "Usaige.rpm",
            UpdatePackage::LinuxAppImage => "Usaige.AppImage",
        }
    }
}

/// What to download for an update. Both addresses redirect to GitHub's file host.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateDownload {
    pub version: String,
    /// "Usaige.dmg"
    pub file_name: String,
    pub url: String,
    pub signature_url: String,
    /// Stop when the file is larger than this.
    pub max_bytes: u64,
}

/// The files to download for `version`. `None` when this build has no key to check them with, or the version isn't one.
#[uniffi::export]
pub fn update_download(version: String, package: UpdatePackage) -> Option<UpdateDownload> {
    built_in_keys().next()?;
    update_files(
        &format!("https://github.com/{REPO}/releases/download"),
        &version,
        package,
    )
}

/// `update_download` from another folder of releases, for trying it out.
pub fn update_files(
    releases: &str,
    version: &str,
    package: UpdatePackage,
) -> Option<UpdateDownload> {
    let (major, minor, patch) = parse_version(version)?;
    let version = format!("{major}.{minor}.{patch}");
    let file_name = package.file_name();
    let release = format!("{releases}/v{version}");
    Some(UpdateDownload {
        url: format!("{release}/{file_name}"),
        signature_url: format!("{release}/{SIGNATURES}"),
        file_name: file_name.into(),
        version,
        max_bytes: 400 * 1024 * 1024,
    })
}

/// Whether the downloaded file may be installed: signed by one of Usaige's keys, as this file of this version.
/// `signature` is the text of `Usaige.minisig`.
#[uniffi::export]
pub fn update_verify(
    file: Vec<u8>,
    signature: String,
    download: UpdateDownload,
) -> Result<(), CoreError> {
    update_verify_reader(&file[..], &signature, &download, built_in_keys())
}

/// The keys in `update-keys.txt`.
pub fn built_in_keys() -> impl Iterator<Item = &'static str> {
    include_str!("../update-keys.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// `update_verify` for a file that is too large to hold in memory.
pub fn update_verify_reader<'a>(
    mut file: impl Read,
    signature: &str,
    download: &UpdateDownload,
    keys: impl Iterator<Item = &'a str>,
) -> Result<(), CoreError> {
    let refused = |why: String| CoreError::parse(format!("The update can't be trusted: {why}"));
    let wanted = update_signature_comment(download);
    let signature = signature_with_comment(signature, &wanted)
        .ok_or_else(|| refused(format!("nothing is signed as \"{wanted}\"")))?;
    let signature = Signature::decode(&signature).map_err(|e| refused(e.to_string()))?;
    // The signature names its key, so at most one of them fits.
    let mut problem = "it isn't signed with Usaige's key".to_string();
    for key in keys {
        let key = PublicKey::from_base64(key).map_err(|e| refused(e.to_string()))?;
        let mut check = match key.verify_stream(&signature) {
            Ok(check) => check,
            Err(e) => {
                problem = e.to_string();
                continue;
            }
        };
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => check.update(&buffer[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(refused(e.to_string())),
            }
        }
        check.finalize().map_err(|e| refused(e.to_string()))?;
        // Signed too, so an older release can't be passed off as this one, nor one file as another.
        let comment = signature.trusted_comment();
        return if comment == wanted {
            Ok(())
        } else {
            Err(refused(format!("it is signed as \"{comment}\"")))
        };
    }
    Err(refused(problem))
}

/// The signature with this comment, out of a file with several. Each has four lines: a comment, the signature, the
/// signed ("trusted") comment and its signature. This only finds it: whether it is right is checked afterwards.
fn signature_with_comment(signatures: &str, comment: &str) -> Option<String> {
    let lines: Vec<&str> = signatures.lines().collect();
    lines
        .chunks(4)
        .find(|lines| {
            lines.len() == 4 && lines[2].strip_prefix("trusted comment: ") == Some(comment)
        })
        .map(|lines| lines.join("\n"))
}

/// The comment the release workflow signs together with a file.
fn update_signature_comment(download: &UpdateDownload) -> String {
    format!("usaige {} {}", download.version, download.file_name)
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

    // A key pair made only for these tests: its private half was thrown away.
    const KEY: &str = "RWSi7lHtNMIi3vLfk8lfCixSYMb0lwW6lO1NpbA/IRal3/f+mYasc/eg";
    const OTHER_KEY: &str = "RWR0Qd82eUkQIYInRVFm9Qud/oTpI5Pg8aHl6klKpL8JlZILAzwlMTVH";
    const FILE: &[u8] = b"hello update";
    const SIGNATURE: &str = "untrusted comment: Usaige release
RUSi7lHtNMIi3u59AkK4rxBNNrnbO9KmW6KA9YodQDL2o2qabtuQTPV0YxFjH3fSBPLZs4iZ9ZZghQGfCMx306PCOgQrGgXG4gg=
trusted comment: usaige 1.3.0 Usaige.deb
iCh6fs2BjF3vRhlKlo1o9bT4i9/xttxzfz3Yo/egXc5JAudycvtRMYaFQManyQi/JYQWbP4r1pGvVRT4E6MtCg==
";

    fn verify(file: &[u8], signature: &str, version: &str, name: &str, keys: &[&str]) -> bool {
        let download = UpdateDownload {
            version: version.into(),
            file_name: name.into(),
            url: String::new(),
            signature_url: String::new(),
            max_bytes: 0,
        };
        update_verify_reader(file, signature, &download, keys.iter().copied()).is_ok()
    }

    #[test]
    fn signatures() {
        let ok = |keys: &[&str]| verify(FILE, SIGNATURE, "1.3.0", "Usaige.deb", keys);
        assert!(ok(&[KEY]));
        assert!(ok(&[OTHER_KEY, KEY]), "either key will do");
        assert!(!ok(&[OTHER_KEY]));
        assert!(!ok(&[]));
        // Another file, and a real signature for another version or another file.
        let one = |file, version, name| verify(file, SIGNATURE, version, name, &[KEY]);
        assert!(!one(b"hello updatE", "1.3.0", "Usaige.deb"));
        assert!(!one(b"", "1.3.0", "Usaige.deb"));
        assert!(!one(FILE, "1.4.0", "Usaige.deb"));
        assert!(!one(FILE, "1.3.0", "Usaige.rpm"));
        // The comment is signed too.
        let edited = SIGNATURE.replace("usaige 1.3.0", "usaige 1.4.0");
        assert!(!verify(FILE, &edited, "1.4.0", "Usaige.deb", &[KEY]));
        for bad in ["", "Not Found", "a\nb\nc\nd"] {
            assert!(!verify(FILE, bad, "1.3.0", "Usaige.deb", &[KEY]), "{bad}");
        }
    }

    // Made like `KEY`, with the signatures of two files.
    const SHARED_KEY: &str = "RWRwuKXILuckNg5Ilc71b+/8OEh+ePYlqP1dMAb/TGNaPpHWNCy6rI5r";
    const SHARED: &str = "untrusted comment: Usaige release
RURwuKXILuckNq+wwuXSZnn+/F6GZ04bEIgpF2xnuRqX1JBbEDAZ1iVmQsuWRrqpuN1gOqQOwc88VoFVk+2TdiEMrFqylayiGAs=
trusted comment: usaige 1.3.1 Usaige.deb
WZx9hXtUfze5hjzAWbx/kO2W8DhyOJ2f6OMriuZI4OQ0tvAlP+olvq/4iVcAbEwbKKEGQAigIAKCvAPH/Ak0Cw==
untrusted comment: Usaige release
RURwuKXILuckNis9EhdPyodmhlprMzDb0fjAJJ5Lloenxw+yiIdUmfaC6/pxndmwhmetS+08uQ4howesrJ/JyO3loYNmPmUmfAQ=
trusted comment: usaige 1.3.1 Usaige.rpm
Sw8x69/zM7anMYeluD6TK4BLa692MWGv0hgCK0eGI+DCQVKU1T2ULUkHkPArPgoI9zVd35oeGDKRdBnFLdDrDg==
";

    #[test]
    fn one_file_with_all_signatures() {
        let ok = |file, signatures: &str, version, name| {
            verify(file, signatures, version, name, &[SHARED_KEY])
        };
        assert!(ok(FILE, SHARED, "1.3.1", "Usaige.deb"));
        assert!(ok(b"hello rpm", SHARED, "1.3.1", "Usaige.rpm"));
        assert!(ok(
            FILE,
            &SHARED.replace('\n', "\r\n"),
            "1.3.1",
            "Usaige.deb"
        ));
        // One installer in place of another, an older version, and a file without a signature.
        assert!(!ok(b"hello rpm", SHARED, "1.3.1", "Usaige.deb"));
        assert!(!ok(FILE, SHARED, "1.3.1", "Usaige.rpm"));
        assert!(!ok(FILE, SHARED, "1.3.2", "Usaige.deb"));
        assert!(!ok(FILE, SHARED, "1.3.1", "Usaige.exe"));
        // The .rpm's signature with its comment changed to the .deb's, before the real one.
        let (deb, rpm) = SHARED.split_at(SHARED.len() / 2);
        let edited = rpm.replace("Usaige.rpm", "Usaige.deb") + deb;
        assert!(!ok(b"hello rpm", &edited, "1.3.1", "Usaige.deb"));
        assert!(!verify(FILE, SHARED, "1.3.1", "Usaige.deb", &[KEY]));
    }

    #[test]
    fn keys_in_the_app() {
        for key in built_in_keys() {
            assert!(PublicKey::from_base64(key).is_ok(), "{key}");
        }
    }

    #[test]
    fn downloads() {
        let download = |v: &str| update_download(v.into(), UpdatePackage::LinuxAppImage);
        // Without a key nothing can be checked, so nothing is downloaded.
        if built_in_keys().next().is_none() {
            assert_eq!(download("1.3.0"), None);
            return;
        }
        let d = download("v1.3.0").unwrap();
        assert_eq!(d.version, "1.3.0");
        assert_eq!(
            d.url,
            "https://github.com/elnurastanov/usaige/releases/download/v1.3.0/Usaige.AppImage"
        );
        assert_eq!(
            d.signature_url,
            "https://github.com/elnurastanov/usaige/releases/download/v1.3.0/Usaige.minisig"
        );
        assert_eq!(download("../../x"), None);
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
