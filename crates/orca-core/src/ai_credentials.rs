use serde::{Deserialize, Serialize};

use crate::auth::{read_keyring_secret, CREDENTIAL_SERVICE};

const ACCOUNT: &str = "ai-provider";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProviderCredentials {
    base_url: String,
    api_key: String,
}

fn validate(content: &str) -> Result<ProviderCredentials, String> {
    // Windows Credential Manager stores a bounded UTF-16 credential blob.
    if content.encode_utf16().count() > 1200 {
        return Err("AI provider credentials are too long for desktop storage".into());
    }
    let credentials: ProviderCredentials =
        serde_json::from_str(content).map_err(|_| "Invalid AI provider credentials".to_string())?;
    let url = reqwest::Url::parse(&credentials.base_url)
        .map_err(|_| "Invalid AI provider URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Invalid AI provider URL".into());
    }
    Ok(credentials)
}

/// Persists validated AI provider credentials in the OS keyring, separate from Google login.
pub fn save_ai_provider_credentials(content: String) -> Result<(), String> {
    let credentials = validate(&content)?;
    let entry = keyring::Entry::new(CREDENTIAL_SERVICE, ACCOUNT)
        .map_err(|_| "Desktop credential storage is unavailable".to_string())?;
    if credentials.api_key.is_empty() {
        return match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Could not clear AI provider credentials".into()),
        };
    }
    entry
        .set_password(&content)
        .map_err(|_| "Could not save AI provider credentials".to_string())
}

/// Loads AI provider credentials from the OS keyring, degrading to `Ok(None)` when unavailable.
pub fn load_ai_provider_credentials() -> Result<Option<String>, String> {
    let Some(content) = read_keyring_secret(CREDENTIAL_SERVICE, ACCOUNT)
        .map_err(|_| "Could not load AI provider credentials".to_string())?
    else {
        return Ok(None);
    };
    validate(&content)?;
    Ok(Some(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_credentials_without_echoing_secrets() {
        for base in ["https://example.com/v1", "http://192.0.2.10:20128/v1"] {
            let raw = serde_json::json!({"baseUrl": base, "apiKey": "test-secret"}).to_string();
            assert_eq!(validate(&raw).unwrap().base_url, base);
        }
        for base in [
            "file:///secret",
            "https://user:test-secret@example.com",
            "https://example.com?key=test-secret",
        ] {
            let raw = serde_json::json!({"baseUrl": base, "apiKey": "test-secret"}).to_string();
            let error = validate(&raw).err().unwrap();
            assert!(!error.contains("test-secret"));
        }
        assert!(validate("{}").is_err());
        assert!(validate(&"x".repeat(1201)).is_err());
    }

    #[test]
    fn load_ai_provider_credentials_degrades_gracefully_without_keyring() {
        let res = load_ai_provider_credentials();
        assert!(
            res.is_ok(),
            "unavailable keyring should degrade to Ok(None), got {res:?}"
        );
    }
}
