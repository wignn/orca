use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://api-engine.wign.dev";
pub const DEFAULT_WS_URL: &str = "wss://api-engine.wign.dev/api/v1/ws";
pub const CREDENTIAL_SERVICE: &str = "dev.wign.orca.enterprise";

const LEGACY_CREDENTIAL_SERVICE: &str = "dev.wign.pia";
const CREDENTIAL_ACCOUNT: &str = "credentials";
const OAUTH_LOOPBACK_ADDR: &str = "127.0.0.1:43827";
const OAUTH_REDIRECT_URI: &str = "http://127.0.0.1:43827/oauth/callback";
const OAUTH_HOST_HEADER: &str = "Host: 127.0.0.1:43827";
const OAUTH_DEADLINE: Duration = Duration::from_secs(180);

/// Credentials payload persisted in the OS keyring.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredCredentials {
    pub api_key: Option<String>,
    pub desktop_credential: Option<String>,
    pub base_url: Option<String>,
    pub ws_url: Option<String>,
    pub name: Option<String>,
    pub email: Option<String>,
    pub plan: Option<String>,
    pub avatar_url: Option<String>,
}

/// Public user profile derived from stored authentication credentials.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AuthProfile {
    pub name: Option<String>,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
}

static CREDENTIAL_CACHE: LazyLock<Mutex<Option<(String, String, String)>>> =
    LazyLock::new(|| Mutex::new(None));
static CREDENTIALS_EPOCH: AtomicU64 = AtomicU64::new(0);
static SHARED_HTTP_CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    crate::tls::initialize();
    reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
});

/// Returns a monotonic counter incremented whenever cached credentials are invalidated.
pub fn credentials_epoch() -> u64 {
    CREDENTIALS_EPOCH.load(Ordering::Acquire)
}

/// Clears the in-memory credential cache and bumps `credentials_epoch()`.
pub fn invalidate_cached_credentials() {
    if let Ok(mut guard) = CREDENTIAL_CACHE.lock() {
        *guard = None;
    }
    CREDENTIALS_EPOCH.fetch_add(1, Ordering::Release);
}

#[cfg(test)]
pub(crate) fn credentials_epoch_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    match TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Returns a process-wide shared `reqwest::Client` configured with rustls.
pub fn shared_http_client() -> Result<&'static reqwest::Client, String> {
    SHARED_HTTP_CLIENT.as_ref().map_err(Clone::clone)
}

/// Resolves `(token, base_url, ws_url)` from cache or the OS keyring, falling back to defaults.
pub fn resolve_credentials() -> (String, String, String) {
    if let Ok(guard) = CREDENTIAL_CACHE.lock() {
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
    }

    if let Ok(Some(content)) = read_keyring_secret(CREDENTIAL_SERVICE, CREDENTIAL_ACCOUNT) {
        if let Some(resolved) = parse_stored_credentials(&content) {
            if !resolved.0.is_empty() {
                if let Ok(mut guard) = CREDENTIAL_CACHE.lock() {
                    *guard = Some(resolved.clone());
                }
            }
            return resolved;
        }
    }

    (
        String::new(),
        DEFAULT_BASE_URL.to_string(),
        DEFAULT_WS_URL.to_string(),
    )
}

/// Returns the signed-in user's profile if a non-empty `desktop_credential` exists in the keyring.
pub fn auth_status() -> Option<AuthProfile> {
    let content = read_keyring_secret(CREDENTIAL_SERVICE, CREDENTIAL_ACCOUNT)
        .ok()
        .flatten()?;
    let parsed = serde_json::from_str::<StoredCredentials>(&content).ok()?;
    if parsed
        .desktop_credential
        .as_deref()
        .is_some_and(|token| !token.is_empty())
    {
        return Some(AuthProfile {
            name: parsed.name,
            email: parsed.email,
            avatar_url: parsed.avatar_url,
        });
    }
    None
}

/// Loads raw credentials JSON from `dev.wign.orca.enterprise`, falling back to legacy `dev.wign.pia`.
pub fn load_credentials() -> Result<Option<String>, String> {
    if let Some(content) = read_keyring_secret(CREDENTIAL_SERVICE, CREDENTIAL_ACCOUNT)? {
        return Ok(Some(content));
    }
    read_keyring_secret(LEGACY_CREDENTIAL_SERVICE, CREDENTIAL_ACCOUNT)
}

/// Deletes stored credentials from the OS keyring and invalidates in-memory caches.
pub fn clear_credentials() -> Result<(), String> {
    let entry =
        keyring::Entry::new(CREDENTIAL_SERVICE, CREDENTIAL_ACCOUNT).map_err(|e| e.to_string())?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {
            invalidate_cached_credentials();
            Ok(())
        }
        Err(error) => Err(error.to_string()),
    }
}

async fn wait_for_cancel(cancel: &AtomicBool) {
    while !cancel.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn run_cancellable<T, F>(cancel: &AtomicBool, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    if cancel.load(Ordering::SeqCst) {
        return Err("Google sign-in cancelled".into());
    }
    tokio::select! {
        biased;
        _ = wait_for_cancel(cancel) => Err("Google sign-in cancelled".into()),
        res = fut => res,
    }
}

/// Performs the desktop Google OAuth loopback flow and stores the resulting session credentials.
pub async fn google_login() -> Result<AuthProfile, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    google_login_with_cancel(&cancel).await
}

/// Performs the desktop Google OAuth loopback flow and aborts promptly when `cancel` is signalled.
pub async fn google_login_with_cancel(cancel: &Arc<AtomicBool>) -> Result<AuthProfile, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Google sign-in cancelled".into());
    }

    let nonce = format!(
        "{:032x}{:032x}",
        uuid::Uuid::new_v4().as_u128(),
        uuid::Uuid::new_v4().as_u128()
    );
    let http = shared_http_client()?;
    let start = run_cancellable(cancel, async {
        http.post(format!("{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-url"))
            .json(&serde_json::json!({ "nonce": nonce }))
            .send()
            .await
            .map_err(|e| e.to_string())
    })
    .await?;
    if !start.status().is_success() {
        return Err(format!("Google login unavailable ({})", start.status()));
    }

    let start: serde_json::Value = run_cancellable(cancel, async {
        start.json().await.map_err(|e| e.to_string())
    })
    .await?;
    let state = start["state"]
        .as_str()
        .ok_or("Missing OAuth state")?
        .to_owned();
    let raw_auth_url = start["url"]
        .as_str()
        .ok_or("Missing Google authorization URL")?;
    let mut browser_url = validate_google_auth_url(raw_auth_url, &state)?;

    let listener = TcpListener::bind(OAUTH_LOOPBACK_ADDR).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let query: Vec<(String, String)> = browser_url
        .query_pairs()
        .filter(|(key, _)| key != "redirect_uri")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut pairs = browser_url.query_pairs_mut();
        pairs.clear();
        pairs.extend_pairs(query.iter().map(|(key, value)| (key.as_str(), value.as_str())));
        pairs.append_pair("redirect_uri", OAUTH_REDIRECT_URI);
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("Google sign-in cancelled".into());
    }
    open::that(browser_url.as_str()).map_err(|e| e.to_string())?;

    let expected_state = state.clone();
    let cancel_flag = Arc::clone(cancel);
    let code = tokio::task::spawn_blocking(move || {
        wait_for_oauth_callback(listener, &expected_state, &cancel_flag)
    })
    .await
    .map_err(|e| e.to_string())??;

    let finish = run_cancellable(cancel, async {
        http.post(format!(
            "{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-callback"
        ))
        .json(&serde_json::json!({
            "code": code,
            "state": state,
            "nonce": nonce,
            "redirect_uri": OAUTH_REDIRECT_URI,
        }))
        .send()
        .await
        .map_err(|e| e.to_string())
    })
    .await?;
    if !finish.status().is_success() {
        return Err(format!("Google login failed ({})", finish.status()));
    }

    let response: serde_json::Value = run_cancellable(cancel, async {
        finish.json().await.map_err(|e| e.to_string())
    })
    .await?;
    let token = response["session_token"]
        .as_str()
        .or_else(|| response["desktop_credential"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or("No desktop credential returned")?;

    let credentials = StoredCredentials {
        api_key: None,
        desktop_credential: Some(token.to_owned()),
        base_url: Some(DEFAULT_BASE_URL.into()),
        ws_url: Some(DEFAULT_WS_URL.into()),
        name: response["user"]["name"].as_str().map(str::to_owned),
        email: response["user"]["email"].as_str().map(str::to_owned),
        plan: response["user"]["plan"].as_str().map(str::to_owned),
        avatar_url: response["user"]["avatar_url"].as_str().map(str::to_owned),
    };

    if cancel.load(Ordering::SeqCst) {
        return Err("Google sign-in cancelled".into());
    }
    let serialized = serde_json::to_string(&credentials).map_err(|e| e.to_string())?;
    keyring::Entry::new(CREDENTIAL_SERVICE, CREDENTIAL_ACCOUNT)
        .map_err(|e| e.to_string())?
        .set_password(&serialized)
        .map_err(|e| e.to_string())?;
    invalidate_cached_credentials();

    Ok(AuthProfile {
        name: credentials.name,
        email: credentials.email,
        avatar_url: credentials.avatar_url,
    })
}

pub(crate) fn wait_for_oauth_callback(
    listener: TcpListener,
    expected_state: &str,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let deadline = Instant::now() + OAUTH_DEADLINE;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Google sign-in cancelled".into());
        }
        if Instant::now() >= deadline {
            return Err("Google sign-in timed out".into());
        }
        match listener.accept() {
            Ok((mut stream, address)) => {
                if !address.ip().is_loopback() {
                    continue;
                }
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .map_err(|e| e.to_string())?;
                let mut buffer = [0u8; 8192];
                let count = stream.read(&mut buffer).map_err(|e| e.to_string())?;
                let request = String::from_utf8_lossy(&buffer[..count]);
                let Some(code) = parse_oauth_callback_request(&request, expected_state)? else {
                    continue;
                };
                let html = "<html><body>ORCA Enterprise sign-in complete. You can close this tab.</body></html>";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                return Ok(code);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub(crate) fn parse_oauth_callback_request(
    request: &str,
    expected_state: &str,
) -> Result<Option<String>, String> {
    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
    if parts.next() != Some("GET") {
        return Ok(None);
    }
    let target = parts.next().unwrap_or("");
    if !request
        .lines()
        .any(|line| line.eq_ignore_ascii_case(OAUTH_HOST_HEADER))
    {
        return Ok(None);
    }
    let callback =
        url::Url::parse(&format!("http://{OAUTH_LOOPBACK_ADDR}{target}")).map_err(|e| e.to_string())?;
    if callback.path() != "/oauth/callback" {
        return Ok(None);
    }
    let params: Vec<_> = callback.query_pairs().into_owned().collect();
    if params.iter().filter(|(key, _)| key == "state").count() != 1
        || params.iter().filter(|(key, _)| key == "code").count() != 1
        || params.iter().any(|(key, _)| key == "error")
        || params
            .iter()
            .find(|(key, _)| key == "state")
            .map(|(_, value)| value.as_str())
            != Some(expected_state)
    {
        return Ok(None);
    }
    let code = params
        .iter()
        .find(|(key, _)| key == "code")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    if code.is_empty() {
        return Ok(None);
    }
    Ok(Some(code))
}

pub(crate) fn parse_stored_credentials(content: &str) -> Option<(String, String, String)> {
    let parsed = serde_json::from_str::<StoredCredentials>(content).ok()?;
    let token = parsed
        .desktop_credential
        .filter(|s| !s.trim().is_empty())
        .or(parsed.api_key.filter(|s| !s.trim().is_empty()))
        .unwrap_or_default();
    let base = parsed
        .base_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let ws = parsed
        .ws_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_WS_URL.to_string());
    Some((token, base, ws))
}

pub(crate) fn validate_google_auth_url(
    raw_url: &str,
    expected_state: &str,
) -> Result<url::Url, String> {
    let auth_url = url::Url::parse(raw_url).map_err(|e| e.to_string())?;
    let expected_callback = format!("{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-callback");
    let state_param = auth_url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .map(|(_, value)| value.into_owned());
    let redirect_param = auth_url
        .query_pairs()
        .find(|(key, _)| key == "redirect_uri")
        .map(|(_, value)| value.into_owned());

    if expected_state.is_empty()
        || auth_url.scheme() != "https"
        || auth_url.host_str() != Some("accounts.google.com")
        || auth_url.path() != "/o/oauth2/v2/auth"
        || state_param.as_deref() != Some(expected_state)
        || redirect_param.as_deref() != Some(expected_callback.as_str())
    {
        return Err("Unexpected Google authorization URL".into());
    }
    Ok(auth_url)
}

pub(crate) fn read_keyring_secret(service: &str, account: &str) -> Result<Option<String>, String> {
    let Some(entry) = map_keyring_entry_result(keyring::Entry::new(service, account))? else {
        return Ok(None);
    };
    map_keyring_read_result(entry.get_password())
}

pub(crate) fn map_keyring_entry_result(
    res: keyring::Result<keyring::Entry>,
) -> Result<Option<keyring::Entry>, String> {
    match res {
        Ok(entry) => Ok(Some(entry)),
        Err(keyring::Error::NoEntry)
        | Err(keyring::Error::NoStorageAccess(_))
        | Err(keyring::Error::PlatformFailure(_)) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

pub(crate) fn map_keyring_read_result(
    res: keyring::Result<String>,
) -> Result<Option<String>, String> {
    match res {
        Ok(content) if !content.trim().is_empty() => Ok(Some(content)),
        Ok(_)
        | Err(keyring::Error::NoEntry)
        | Err(keyring::Error::NoStorageAccess(_))
        | Err(keyring::Error::PlatformFailure(_)) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn parse_stored_credentials_prefers_desktop_credential_over_api_key() {
        let json = serde_json::json!({
            "apiKey": "legacy-api-key",
            "desktopCredential": "desktop-session-token",
            "name": "Ada",
            "email": "ada@example.com"
        })
        .to_string();

        let (token, base_url, ws_url) =
            parse_stored_credentials(&json).expect("valid JSON should parse");
        assert_eq!(token, "desktop-session-token");
        assert_eq!(base_url, "https://api-engine.wign.dev");
        assert_eq!(ws_url, "wss://api-engine.wign.dev/api/v1/ws");

        let fallback_json = serde_json::json!({
            "apiKey": "fallback-api-key",
            "desktopCredential": "   ",
            "baseUrl": "https://custom.example.com",
            "wsUrl": "wss://custom.example.com/ws"
        })
        .to_string();

        let (token, base_url, ws_url) =
            parse_stored_credentials(&fallback_json).expect("fallback JSON should parse");
        assert_eq!(token, "fallback-api-key");
        assert_eq!(base_url, "https://custom.example.com");
        assert_eq!(ws_url, "wss://custom.example.com/ws");
    }

    #[test]
    fn validate_google_auth_url_rejects_wrong_host_or_state() {
        let expected_state = "state-abc-123";
        let expected_callback =
            format!("{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-callback");

        let valid_url = format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=cid&state={expected_state}&redirect_uri={}",
            url::form_urlencoded::byte_serialize(expected_callback.as_bytes()).collect::<String>()
        );
        assert!(validate_google_auth_url(&valid_url, expected_state).is_ok());

        let wrong_scheme = valid_url.replacen("https://", "http://", 1);
        assert!(validate_google_auth_url(&wrong_scheme, expected_state).is_err());

        let wrong_host = valid_url.replacen("accounts.google.com", "evil.example.com", 1);
        assert!(validate_google_auth_url(&wrong_host, expected_state).is_err());

        let wrong_path = valid_url.replacen("/o/oauth2/v2/auth", "/o/oauth2/v2/token", 1);
        assert!(validate_google_auth_url(&wrong_path, expected_state).is_err());

        assert!(validate_google_auth_url(&valid_url, "different-state").is_err());
        assert!(validate_google_auth_url(&valid_url, "").is_err());

        let wrong_redirect = format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=cid&state={expected_state}&redirect_uri=https%3A%2F%2Fevil.example.com%2Fcb"
        );
        assert!(validate_google_auth_url(&wrong_redirect, expected_state).is_err());
    }

    #[test]
    fn keyring_backend_failure_degrades_to_none() {
        let no_access = keyring::Error::NoStorageAccess(Box::new(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "secret service locked",
        )));
        assert_eq!(map_keyring_read_result(Err(no_access)), Ok(None));

        let platform_err = keyring::Error::PlatformFailure(Box::new(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "dbus unavailable",
        )));
        assert_eq!(map_keyring_read_result(Err(platform_err)), Ok(None));

        let entry_no_access = keyring::Error::NoStorageAccess(Box::new(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "secret service locked",
        )));
        assert!(matches!(
            map_keyring_entry_result(Err(entry_no_access)),
            Ok(None)
        ));

        assert_eq!(map_keyring_read_result(Err(keyring::Error::NoEntry)), Ok(None));
        assert_eq!(map_keyring_read_result(Ok("   ".to_string())), Ok(None));
        assert_eq!(
            map_keyring_read_result(Ok("secret-payload".to_string())),
            Ok(Some("secret-payload".to_string()))
        );
    }

    #[test]
    fn shared_http_client_initializes_tls_and_returns_client() {
        assert!(shared_http_client().is_ok());
    }

    #[test]
    fn invalidate_cached_credentials_bumps_epoch() {
        let _lock = credentials_epoch_test_lock();
        let before = credentials_epoch();
        invalidate_cached_credentials();
        let after = credentials_epoch();
        assert_eq!(after, before + 1);
    }

    #[test]
    fn wait_for_oauth_callback_cancels_promptly_when_flag_is_set() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback port");
        listener
            .set_nonblocking(true)
            .expect("listener must be nonblocking");
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            cancel_bg.store(true, Ordering::SeqCst);
        });

        let started = Instant::now();
        let result = wait_for_oauth_callback(listener, "state-cancel-test", &cancel);
        let elapsed = started.elapsed();
        let _ = handle.join();

        let err = result.expect_err("cancelled OAuth wait should return Err");
        assert!(err.contains("cancelled"), "unexpected error: {err}");
        assert!(
            elapsed < Duration::from_millis(500),
            "OAuth wait took {elapsed:?}, expected < 500ms"
        );
    }

    #[tokio::test]
    async fn google_login_with_cancel_aborts_immediately_when_cancelled() {
        let cancel = Arc::new(AtomicBool::new(true));
        let started = Instant::now();
        let err = google_login_with_cancel(&cancel)
            .await
            .expect_err("pre-cancelled google_login_with_cancel should return Err");
        assert!(err.contains("cancelled"), "unexpected error: {err}");
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn parse_oauth_callback_request_validates_method_host_path_and_state() {
        let valid_req = "GET /oauth/callback?state=s123&code=c456 HTTP/1.1\r\nHost: 127.0.0.1:43827\r\n\r\n";
        assert_eq!(
            parse_oauth_callback_request(valid_req, "s123"),
            Ok(Some("c456".to_string()))
        );

        let wrong_state = "GET /oauth/callback?state=other&code=c456 HTTP/1.1\r\nHost: 127.0.0.1:43827\r\n\r\n";
        assert_eq!(parse_oauth_callback_request(wrong_state, "s123"), Ok(None));

        let with_error = "GET /oauth/callback?state=s123&code=c456&error=access_denied HTTP/1.1\r\nHost: 127.0.0.1:43827\r\n\r\n";
        assert_eq!(parse_oauth_callback_request(with_error, "s123"), Ok(None));

        let wrong_host = "GET /oauth/callback?state=s123&code=c456 HTTP/1.1\r\nHost: evil.example.com\r\n\r\n";
        assert_eq!(parse_oauth_callback_request(wrong_host, "s123"), Ok(None));
    }
}
