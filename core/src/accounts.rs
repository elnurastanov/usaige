//! Several accounts of one provider (SPEC §3.7). Pure rules shared by the apps, which keep the list of accounts.
//!
//! - The first account of a provider keeps the provider id as its key (`anthropic`), so settings from before
//!   accounts existed carry over. Added ones get `<provider>-<random hex>` (`anthropic-3f9a1c2b`), never reused.
//! - A second Claude or Codex account is the CLI's own sign-in in a folder of its own, named by an environment
//!   variable ([`cli_account_env`]). Usaige never reads what the CLI keeps in there.

use serde_json::Value;

/// One environment variable for a CLI run.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// The longest account name kept, in characters.
const MAX_NAME: usize = 40;

/// The key of a new account. `random`: a fresh random number from the platform.
#[uniffi::export]
pub fn new_account_key(provider: String, random: u32) -> String {
    format!("{provider}-{random:08x}")
}

/// The provider id of an account key: `anthropic-3f9a1c2b` → `anthropic`.
#[uniffi::export]
pub fn account_provider(key: String) -> String {
    key.split('-').next().unwrap_or_default().to_string()
}

/// Whether Usaige can read more than one account of this provider. Not Gemini: Antigravity CLI documents no
/// separate sign-in folder.
#[uniffi::export]
pub fn provider_allows_accounts(provider: String) -> bool {
    provider != "gemini"
}

/// The name as it is kept: trimmed, one line, at most 40 characters.
#[uniffi::export]
pub fn clean_account_name(name: String) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(MAX_NAME).collect();
    short.trim_end().to_string()
}

/// Why `name` can't be used, or `None`. `others`: the names of the provider's other accounts. Upper and lower case
/// count as the same.
#[uniffi::export]
pub fn account_name_problem(
    name: String,
    others: Vec<String>,
    provider_name: String,
) -> Option<String> {
    let wanted = clean_account_name(name).to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let same = others
        .into_iter()
        .find(|o| clean_account_name(o.clone()).to_lowercase() == wanted)?;
    Some(format!(
        "You already have {} account named {same}.",
        with_article(provider_name)
    ))
}

/// "a Claude", "an OpenAI API", "an xAI".
#[uniffi::export]
pub fn with_article(provider_name: String) -> String {
    let vowel = provider_name.starts_with(['A', 'E', 'I', 'O', 'U', 'x']);
    format!("{} {provider_name}", if vowel { "an" } else { "a" })
}

/// What points a provider's CLI at the sign-in folder of an added account. Empty for providers without a CLI.
#[uniffi::export]
pub fn cli_account_env(provider: String, folder: String) -> Vec<EnvVar> {
    let name = match provider.as_str() {
        "anthropic" => "CLAUDE_CONFIG_DIR",
        "codex" => "CODEX_HOME",
        _ => return Vec::new(),
    };
    vec![EnvVar {
        name: name.into(),
        value: folder,
    }]
}

/// Who Claude Code is signed in as, from `claude auth status --json`: the email and the organization, because one
/// email can belong to a personal plan and a team. Compared only on this computer, never stored or shown.
#[uniffi::export]
pub fn claude_code_identity(stdout: String) -> Option<String> {
    let status: Value = serde_json::from_str(stdout.trim()).ok()?;
    let text = |key: &str| status.get(key).and_then(Value::as_str).unwrap_or("");
    let email = text("email");
    (!email.is_empty()).then(|| format!("{}|{}", email.to_lowercase(), text("orgId")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let key = new_account_key("openai_api".into(), 0x3f);
        assert_eq!(key, "openai_api-0000003f");
        assert_eq!(account_provider(key), "openai_api");
        assert_eq!(account_provider("anthropic".into()), "anthropic");
        assert!(provider_allows_accounts("anthropic".into()));
        assert!(!provider_allows_accounts("gemini".into()));
    }

    #[test]
    fn names_are_unique_per_provider() {
        let problem = |name: &str| {
            account_name_problem(
                name.into(),
                vec!["Personal".into(), "Side project".into()],
                "Claude".into(),
            )
        };
        assert_eq!(problem("Work"), None);
        assert_eq!(problem("  "), None);
        assert_eq!(
            problem(" personal ").as_deref(),
            Some("You already have a Claude account named Personal.")
        );
        assert!(problem("SIDE   project").is_some());
        assert_eq!(with_article("OpenAI API".into()), "an OpenAI API");
        assert_eq!(with_article("xAI".into()), "an xAI");
        assert_eq!(clean_account_name(" a \n b ".into()), "a b");
        assert_eq!(clean_account_name("é".repeat(60)).chars().count(), 40);
    }

    #[test]
    fn folders() {
        let env = cli_account_env("anthropic".into(), "/x".into());
        assert_eq!(env[0].name, "CLAUDE_CONFIG_DIR");
        assert_eq!(env[0].value, "/x");
        assert_eq!(
            cli_account_env("codex".into(), "/x".into())[0].name,
            "CODEX_HOME"
        );
        assert!(cli_account_env("cursor".into(), "/x".into()).is_empty());
    }

    #[test]
    fn claude_identity_tells_organizations_apart() {
        let id = |org: &str| {
            claude_code_identity(format!(
                r#"{{"loggedIn":true,"email":"Me@example.com","orgId":"{org}"}}"#
            ))
        };
        assert_eq!(id("a").as_deref(), Some("me@example.com|a"));
        assert_ne!(id("a"), id("b"));
        assert_eq!(claude_code_identity(r#"{"loggedIn":false}"#.into()), None);
        assert_eq!(claude_code_identity("not json".into()), None);
    }
}
