use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::Manager;
use tokio::sync::{mpsc, Notify};
mod market_worker;
mod treasury;
mod tls;
mod kronos;
mod market_ipc;
mod footprint;
mod maritime;
mod flights;
mod private_analytics;
mod sentiment;
mod us_liquidity;
mod ai_credentials;
mod chart_history;
mod news_reader;
mod discord_rpc;

#[tauri::command]
async fn market_python_request(
    state: tauri::State<'_, market_worker::MarketWorker>,
    treasury: tauri::State<'_, treasury::TreasuryFeed>,
    method: String,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    // Compatibility for an already-open webview; never dispatch TradingView to Python.
    if method == "treasury_us10y" {
        return serde_json::to_value(treasury.get().await?).map_err(|e| e.to_string());
    }
    state.request(&method, params).await
}

#[tauri::command]
async fn get_macro_snapshot(
    state: tauri::State<'_, market_worker::MarketWorker>,
    country: Option<String>,
) -> Result<serde_json::Value, String> {
    state
        .request(
            "macro_indicators",
            serde_json::json!({ "country": country }),
        )
        .await
}

const DEFAULT_BASE_URL: &str = "https://api-engine.wign.dev";
const DEFAULT_WS_URL: &str = "wss://api-engine.wign.dev/api/v1/ws";
const CREDENTIAL_SERVICE: &str = "dev.wign.orca.enterprise";

#[derive(Serialize, Deserialize, Clone, Debug)]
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthProfile {
    name: Option<String>,
    email: Option<String>,
    avatar_url: Option<String>,
}

static CREDENTIAL_CACHE: LazyLock<Mutex<Option<(String, String, String)>>> =
    LazyLock::new(|| Mutex::new(None));
static PIA_CLIENT_CACHE: LazyLock<Mutex<Option<(String, String, String, Arc<pia_sdk::PiaClient>)>>> =
    LazyLock::new(|| Mutex::new(None));
static PIA_OVERRIDE_CLIENT_CACHE: LazyLock<Mutex<Option<(String, String, Arc<pia_sdk::PiaClient>)>>> =
    LazyLock::new(|| Mutex::new(None));
static SHARED_HTTP_CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
});

pub(crate) fn invalidate_cached_credentials() {
    if let Ok(mut guard) = CREDENTIAL_CACHE.lock() {
        *guard = None;
    }
    if let Ok(mut guard) = PIA_CLIENT_CACHE.lock() {
        *guard = None;
    }
    if let Ok(mut guard) = PIA_OVERRIDE_CLIENT_CACHE.lock() {
        *guard = None;
    }
}

pub(crate) fn shared_http_client() -> Result<&'static reqwest::Client, String> {
    SHARED_HTTP_CLIENT.as_ref().map_err(Clone::clone)
}

fn resolve_credentials() -> (String, String, String) {
    if let Ok(guard) = CREDENTIAL_CACHE.lock() {
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
    }

    if let Ok(entry) = keyring::Entry::new(CREDENTIAL_SERVICE, "credentials") {
        if let Ok(content) = entry.get_password() {
            if let Ok(parsed) = serde_json::from_str::<StoredCredentials>(&content) {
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
                let resolved = (token, base, ws);
                if !resolved.0.is_empty() {
                    if let Ok(mut guard) = CREDENTIAL_CACHE.lock() {
                        *guard = Some(resolved.clone());
                    }
                }
                return resolved;
            }
        }
    }

    (
        String::new(),
        DEFAULT_BASE_URL.to_string(),
        DEFAULT_WS_URL.to_string(),
    )
}

pub(crate) fn get_pia_client() -> Result<Arc<pia_sdk::PiaClient>, String> {
    let (token, base_url, ws_url) = resolve_credentials();
    if token.is_empty() {
        return Err("Sign in to ORCA Enterprise first".into());
    }
    if let Ok(guard) = PIA_CLIENT_CACHE.lock() {
        if let Some((cached_token, cached_base, cached_ws, client)) = guard.as_ref() {
            if cached_token == &token && cached_base == &base_url && cached_ws == &ws_url {
                return Ok(client.clone());
            }
        }
    }
    let client = Arc::new(
        pia_sdk::PiaClient::builder()
            .api_key(token.clone())
            .base_url(base_url.clone())
            .ws_url(ws_url.clone())
            .build()
            .map_err(|e| e.to_string())?,
    );
    if let Ok(mut guard) = PIA_CLIENT_CACHE.lock() {
        *guard = Some((token, base_url, ws_url, client.clone()));
    }
    Ok(client)
}

pub(crate) fn get_pia_client_with_overrides(
    api_key: Option<String>,
    base_url: Option<String>,
) -> Result<Arc<pia_sdk::PiaClient>, String> {
    let clean_key = api_key.and_then(|s| {
        let t = s.trim().to_string();
        (!t.is_empty()).then_some(t)
    });
    let clean_url = base_url.and_then(|s| {
        let t = s.trim().to_string();
        (!t.is_empty()).then_some(t)
    });
    if clean_key.is_none() && clean_url.is_none() {
        return get_pia_client();
    }

    let (default_token, default_base, default_ws) = resolve_credentials();
    let effective_key = clean_key.unwrap_or(default_token);
    let effective_url = clean_url.unwrap_or(default_base);

    if let Ok(guard) = PIA_CLIENT_CACHE.lock() {
        if let Some((cached_token, cached_base, _, client)) = guard.as_ref() {
            if cached_token == &effective_key && cached_base == &effective_url {
                return Ok(client.clone());
            }
        }
    }
    if let Ok(guard) = PIA_OVERRIDE_CLIENT_CACHE.lock() {
        if let Some((cached_key, cached_url, client)) = guard.as_ref() {
            if cached_key == &effective_key && cached_url == &effective_url {
                return Ok(client.clone());
            }
        }
    }

    let mut builder = pia_sdk::PiaClient::builder()
        .base_url(effective_url.clone())
        .ws_url(default_ws);
    if !effective_key.is_empty() {
        builder = builder.api_key(effective_key.clone());
    }
    let client = Arc::new(builder.build().map_err(|e| e.to_string())?);
    if let Ok(mut guard) = PIA_OVERRIDE_CLIENT_CACHE.lock() {
        *guard = Some((effective_key, effective_url, client.clone()));
    }
    Ok(client)
}

#[tauri::command]
async fn auth_status() -> Result<Option<AuthProfile>, String> {
    if let Ok(entry) = keyring::Entry::new(CREDENTIAL_SERVICE, "credentials") {
        if let Ok(content) = entry.get_password() {
            if !content.trim().is_empty() {
                if let Ok(parsed) = serde_json::from_str::<StoredCredentials>(&content) {
                    if parsed.desktop_credential.as_deref().is_some_and(|token| !token.is_empty()) {
                        return Ok(Some(AuthProfile {
                            name: parsed.name,
                            email: parsed.email,
                            avatar_url: parsed.avatar_url,
                        }));
                    }
                }
            }
        }
    }
    Ok(None)
}

#[tauri::command]
fn load_credentials() -> Result<Option<String>, String> {
    if let Ok(entry) = keyring::Entry::new(CREDENTIAL_SERVICE, "credentials") {
        if let Ok(content) = entry.get_password() {
            if !content.trim().is_empty() {
                return Ok(Some(content));
            }
        }
    }
    if let Ok(entry) = keyring::Entry::new("dev.wign.pia", "credentials") {
        if let Ok(content) = entry.get_password() {
            if !content.trim().is_empty() {
                return Ok(Some(content));
            }
        }
    }
    Ok(None)
}

#[tauri::command]
fn load_db(app: tauri::AppHandle) -> Result<tauri::ipc::Response, String> {
    let mut dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    dir.push("pia-terminal.db");
    let bytes = if dir.exists() {
        std::fs::read(dir).map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    Ok(tauri::ipc::Response::new(bytes))
}

fn extract_db_bytes(body: &tauri::ipc::InvokeBody) -> Result<Cow<'_, [u8]>, String> {
    match body {
        tauri::ipc::InvokeBody::Raw(bytes) => Ok(Cow::Borrowed(bytes.as_slice())),
        tauri::ipc::InvokeBody::Json(val) => {
            let arr = val
                .get("data")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "Expected raw bytes or data array".to_string())?;
            let mut bytes = Vec::with_capacity(arr.len());
            for item in arr {
                let b = item
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| "Invalid byte value in database payload".to_string())?;
                bytes.push(b);
            }
            Ok(Cow::Owned(bytes))
        }
    }
}

#[tauri::command]
fn save_db(app: tauri::AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let data = extract_db_bytes(request.body())?;
    if data.len() < 16 || !data.starts_with(b"SQLite format 3\0") {
        return Err("Refusing to persist invalid SQLite database bytes".to_string());
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db_path = dir.join("pia-terminal.db");
    let tmp_path = dir.join("pia-terminal.db.tmp");
    std::fs::write(&tmp_path, data.as_ref()).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if db_path.exists() {
        let backup_path = dir.join("pia-terminal.db.previous");
        if backup_path.exists() {
            let _ = std::fs::remove_file(&backup_path);
        }
        let _ = std::fs::rename(&db_path, &backup_path);
    }
    std::fs::rename(&tmp_path, &db_path).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn save_credentials(content: String) -> Result<(), String> {
    if !content.trim().is_empty() { return Err("Credentials can only be set through Google login".into()); }
    let entry = keyring::Entry::new(CREDENTIAL_SERVICE, "credentials")
        .map_err(|e| e.to_string())?;
    let trimmed = content.trim();
    if trimmed.is_empty() {
        let result = match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        };
        if result.is_ok() {
            invalidate_cached_credentials();
        }
        result
    } else { unreachable!() }
}

#[tauri::command]
async fn google_login() -> Result<String, String> {
    let nonce = format!("{:032x}{:032x}", uuid::Uuid::new_v4().as_u128(), uuid::Uuid::new_v4().as_u128());
    let http = shared_http_client()?;
    let start = http.post(format!("{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-url"))
        .json(&serde_json::json!({"nonce": nonce})).send().await.map_err(|e| e.to_string())?;
    if !start.status().is_success() { return Err(format!("Google login unavailable ({})", start.status())); }
    let start: serde_json::Value = start.json().await.map_err(|e| e.to_string())?;
    let state = start["state"].as_str().ok_or("Missing OAuth state")?.to_owned();
    let auth_url = url::Url::parse(start["url"].as_str().ok_or("Missing Google authorization URL")?).map_err(|e| e.to_string())?;
    if auth_url.scheme() != "https" || auth_url.host_str() != Some("accounts.google.com")
        || auth_url.path() != "/o/oauth2/v2/auth"
        || auth_url.query_pairs().find(|(key, _)| key == "state").map(|(_, value)| value.into_owned()).as_deref() != Some(&state)
        || auth_url.query_pairs().find(|(key, _)| key == "redirect_uri").map(|(_, value)| value.into_owned()).as_deref() != Some(&format!("{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-callback")) {
        return Err("Unexpected Google authorization URL".into());
    }
    let redirect_uri = "http://127.0.0.1:43827/oauth/callback";
    let listener = TcpListener::bind("127.0.0.1:43827").map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let mut browser_url = auth_url;
    let query: Vec<(String, String)> = browser_url.query_pairs()
        .filter(|(key, _)| key != "redirect_uri")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut pairs = browser_url.query_pairs_mut();
        pairs.clear();
        pairs.extend_pairs(query.iter().map(|(key, value)| (key.as_str(), value.as_str())));
        pairs.append_pair("redirect_uri", redirect_uri);
    }
    tauri_plugin_opener::open_url(browser_url.as_str(), None::<&str>).map_err(|e| e.to_string())?;
    let expected = state.clone();
    let code = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            if Instant::now() >= deadline { return Err("Google sign-in timed out".into()); }
            match listener.accept() {
                Ok((mut stream, address)) => {
                    if !address.ip().is_loopback() { continue; }
                    stream.set_read_timeout(Some(Duration::from_secs(3))).map_err(|e| e.to_string())?;
                    let mut buffer = [0u8; 8192];
                    let count = stream.read(&mut buffer).map_err(|e| e.to_string())?;
                    let request = String::from_utf8_lossy(&buffer[..count]);
                    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
                    if parts.next() != Some("GET") { continue; }
                    let target = parts.next().unwrap_or("");
                    if !request.lines().any(|line| line.eq_ignore_ascii_case("Host: 127.0.0.1:43827")) { continue; }
                    let callback = url::Url::parse(&format!("http://127.0.0.1:43827{target}")).map_err(|e| e.to_string())?;
                    if callback.path() != "/oauth/callback" { continue; }
                    let params: Vec<_> = callback.query_pairs().into_owned().collect();
                    if params.iter().filter(|(key, _)| key == "state").count() != 1
                        || params.iter().filter(|(key, _)| key == "code").count() != 1
                        || params.iter().any(|(key, _)| key == "error")
                        || params.iter().find(|(key, _)| key == "state").map(|(_, value)| value.as_str()) != Some(&expected) { continue; }
                    let code = params.iter().find(|(key, _)| key == "code").map(|(_, value)| value.clone()).unwrap_or_default();
                    if code.is_empty() { continue; }
                    let html = "<html><body>ORCA Enterprise sign-in complete. You can close this tab.</body></html>";
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", html.len(), html);
                    return Ok(code);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => return Err(e.to_string()),
            }
        }
    }).await.map_err(|e| e.to_string())??;
    let finish = http.post(format!("{DEFAULT_BASE_URL}/api/v1/auth/oauth/google/desktop-callback"))
        .json(&serde_json::json!({"code": code, "state": state, "nonce": nonce, "redirect_uri": redirect_uri}))
        .send().await.map_err(|e| e.to_string())?;
    if !finish.status().is_success() { return Err(format!("Google login failed ({})", finish.status())); }
    let response: serde_json::Value = finish.json().await.map_err(|e| e.to_string())?;
    let token = response["session_token"].as_str().or_else(|| response["desktop_credential"].as_str()).filter(|s| !s.is_empty()).ok_or("No desktop credential returned")?;
    let credentials = StoredCredentials { api_key: None, desktop_credential: Some(token.to_owned()), base_url: Some(DEFAULT_BASE_URL.into()), ws_url: Some(DEFAULT_WS_URL.into()), name: response["user"]["name"].as_str().map(str::to_owned), email: response["user"]["email"].as_str().map(str::to_owned), plan: response["user"]["plan"].as_str().map(str::to_owned), avatar_url: response["user"]["avatar_url"].as_str().map(str::to_owned) };
    keyring::Entry::new(CREDENTIAL_SERVICE, "credentials")
        .map_err(|e| e.to_string())?
        .set_password(&serde_json::to_string(&credentials).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    invalidate_cached_credentials();
    Ok(credentials.email.unwrap_or_else(|| "Signed in".into()))
}

// ----------------------------------------------------------------
// Native Rust SDK Endpoints
// ----------------------------------------------------------------

#[tauri::command]
async fn pia_get_prices() -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    client.get_prices().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_candles(
    symbol: String,
    timeframe: String,
    limit: Option<u32>,
    before: Option<i64>,
) -> Result<serde_json::Value, String> {
    let symbol = chart_history::canonical(&symbol);
    let primary = match get_pia_client() {
      Err(error) => Err(error),
      Ok(client) => if let Some(cursor) = before {
        let clean = symbol.trim().to_uppercase();
        let limit_value = limit.unwrap_or(180).min(1000).to_string();
        let before_value = cursor.to_string();
        client.request(reqwest::Method::GET, &format!("/api/v1/market/history/{clean}"),
            Some(&[("resolution", timeframe.as_str()), ("limit", limit_value.as_str()), ("before", before_value.as_str())]), None)
            .await.map_err(|e| e.to_string())
    } else {
        client.get_candles(&symbol, &timeframe, limit).await.map_err(|e| e.to_string())
      },
    };
    chart_history::with_fallback(primary, symbol, timeframe, limit, before).await
}

#[tauri::command]
async fn pia_get_news(
    limit: Option<u32>,
    offset: Option<u32>,
    q: Option<String>,
    source: Option<String>,
    category: Option<String>,
) -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    let limit_value = limit.unwrap_or(100).clamp(1, 200).to_string();
    let offset_value = offset.unwrap_or(0).to_string();
    let mut owned: Vec<(&'static str, String)> = vec![("limit", limit_value)];
    if offset.unwrap_or(0) > 0 {
        owned.push(("offset", offset_value));
    }
    if let Some(search) = q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        owned.push(("q", search.to_string()));
    }
    if let Some(src) = source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        owned.push(("source", src.to_string()));
    }
    if let Some(cat) = category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        owned.push(("category", cat.to_string()));
    }
    let query: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    client
        .request(reqwest::Method::GET, "/api/v1/news", Some(&query), None)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_news_by_id(id: String) -> Result<serde_json::Value, String> {
    let clean = id.trim();
    if clean.is_empty()
        || clean.len() > 128
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("Invalid news article id".to_string());
    }
    let client = get_pia_client()?;
    client
        .request(
            reqwest::Method::GET,
            &format!("/api/v1/news/{clean}"),
            None,
            None,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_news_sources() -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    client
        .request(
            reqwest::Method::GET,
            "/api/v1/forex/sources/status",
            None,
            None,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_orderbook(symbol: String) -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    let clean = symbol.trim().to_uppercase();
    client
        .request(
            reqwest::Method::GET,
            &format!("/api/v1/market/orderbook/{}", clean),
            None,
            None,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_symbols(limit: Option<u32>, offset: Option<u32>) -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    let limit_value = limit.unwrap_or(500).min(500).to_string();
    let offset_value = offset.unwrap_or(0).to_string();
    client.request(reqwest::Method::GET, "/api/v1/market/symbols",
        Some(&[("limit", limit_value.as_str()), ("offset", offset_value.as_str())]), None)
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_fear_greed() -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    client.get_fear_greed().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_calendar() -> Result<serde_json::Value, String> {
    get_pia_client()?
        .request(reqwest::Method::GET, "/api/v1/economic/calendar", Some(&[("limit", "100")]), None)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pia_get_social_posts() -> Result<serde_json::Value, String> {
    get_pia_client()?
        .request(reqwest::Method::GET, "/api/v1/social/posts", Some(&[("platform", "twitter"), ("limit", "25")]), None)
        .await
        .map_err(|e| e.to_string())
}

// ----------------------------------------------------------------
// Background Native Rust Realtime Streamer
// Runs 24/7 in Tokio background thread, immune to Chromium window throttling
// ----------------------------------------------------------------

const MAX_REALTIME_FRAMES: usize = 32;
const MAX_REALTIME_SNAPSHOT_SYMBOLS: usize = 1500;
const MAX_ACTIVE_TICKS_PER_FRAME: usize = 80;
const MAX_ACTIVE_TICKS_POLL: usize = 120;
const MAX_OTHER_EVENTS_PER_BATCH: usize = 32;

static REALTIME_RUNNING: AtomicBool = AtomicBool::new(false);
static REALTIME_STATUS: std::sync::LazyLock<std::sync::Mutex<serde_json::Value>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(serde_json::json!({
        "connected": false, "status": "CONNECTING"
    })));

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RealtimeFrame {
    seq: u64,
    ticks: Vec<market_ipc::MarketTick>,
    active_ticks: Vec<serde_json::Value>,
    orderbook: Option<serde_json::Value>,
    other_events: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RealtimePollResponse {
    cursor: u64,
    status: serde_json::Value,
    ticks: Vec<market_ipc::MarketTick>,
    active_ticks: Vec<serde_json::Value>,
    orderbook: Option<serde_json::Value>,
    other_events: Vec<serde_json::Value>,
}

struct RealtimeBrokerState {
    seq: u64,
    status: serde_json::Value,
    frames: VecDeque<RealtimeFrame>,
    last_snapshot: HashMap<String, market_ipc::MarketTick>,
}

#[derive(Default)]
struct StagedRealtime {
    ticks: HashMap<String, market_ipc::MarketTick>,
    active_ticks: Vec<serde_json::Value>,
    orderbook: Option<serde_json::Value>,
    other_events: Vec<serde_json::Value>,
}

struct RealtimeBroker {
    state: Mutex<RealtimeBrokerState>,
    notify: Notify,
    staged: Mutex<StagedRealtime>,
    stage_notify: Notify,
}

impl RealtimeBroker {
    fn new() -> Self {
        Self {
            state: Mutex::new(RealtimeBrokerState {
                seq: 0,
                status: serde_json::json!({ "connected": false, "status": "CONNECTING" }),
                frames: VecDeque::with_capacity(MAX_REALTIME_FRAMES),
                last_snapshot: HashMap::new(),
            }),
            notify: Notify::new(),
            staged: Mutex::new(StagedRealtime::default()),
            stage_notify: Notify::new(),
        }
    }

    fn stage_tick(&self, tick: market_ipc::MarketTick, active_raw: Option<serde_json::Value>) {
        let flush_now = {
            let mut staged = match self.staged.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            staged.ticks.insert(tick.s.clone(), tick);
            if let Some(raw) = active_raw {
                if staged.active_ticks.len() < MAX_ACTIVE_TICKS_PER_FRAME {
                    staged.active_ticks.push(raw);
                }
            }
            staged.active_ticks.len() >= MAX_ACTIVE_TICKS_PER_FRAME
        };
        if flush_now {
            self.commit_staged();
        } else {
            self.stage_notify.notify_one();
        }
    }

    fn stage_snapshot_ticks(&self, ticks: Vec<market_ipc::MarketTick>) {
        {
            let mut staged = match self.staged.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            for tick in ticks {
                staged.ticks.entry(tick.s.clone()).or_insert(tick);
            }
        }
        self.commit_staged();
    }

    fn stage_orderbook(&self, book: serde_json::Value) {
        {
            let mut staged = match self.staged.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            staged.orderbook = Some(book);
        }
        self.stage_notify.notify_one();
    }

    fn stage_other(&self, msg: serde_json::Value) {
        let mut staged_any = false;
        {
            let mut staged = match self.staged.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if staged.other_events.len() < MAX_OTHER_EVENTS_PER_BATCH {
                staged.other_events.push(msg);
                staged_any = true;
            }
        }
        if staged_any {
            self.stage_notify.notify_one();
        }
    }

    fn commit_staged(&self) {
        let (ticks, active_ticks, orderbook, other_events) = {
            let mut staged = match self.staged.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if staged.ticks.is_empty()
                && staged.active_ticks.is_empty()
                && staged.orderbook.is_none()
                && staged.other_events.is_empty()
            {
                return;
            }
            let ticks: Vec<market_ipc::MarketTick> = staged.ticks.drain().map(|(_, v)| v).collect();
            let active_ticks = std::mem::take(&mut staged.active_ticks);
            let orderbook = staged.orderbook.take();
            let other_events = std::mem::take(&mut staged.other_events);
            (ticks, active_ticks, orderbook, other_events)
        };
        self.push_frame(ticks, active_ticks, orderbook, other_events);
    }

    fn set_status(&self, status: serde_json::Value) {
        {
            let mut state = match self.state.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            state.status = status;
            state.seq = state.seq.saturating_add(1);
        }
        self.notify.notify_waiters();
    }

    fn push_frame(
        &self,
        ticks: Vec<market_ipc::MarketTick>,
        active_ticks: Vec<serde_json::Value>,
        orderbook: Option<serde_json::Value>,
        other_events: Vec<serde_json::Value>,
    ) {
        if ticks.is_empty() && active_ticks.is_empty() && orderbook.is_none() && other_events.is_empty() {
            return;
        }
        {
            let mut state = match self.state.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            for tick in &ticks {
                if state.last_snapshot.contains_key(&tick.s)
                    || state.last_snapshot.len() < MAX_REALTIME_SNAPSHOT_SYMBOLS
                {
                    state.last_snapshot.insert(tick.s.clone(), tick.clone());
                }
            }
            state.seq = state.seq.saturating_add(1);
            let seq = state.seq;
            if state.frames.len() >= MAX_REALTIME_FRAMES {
                state.frames.pop_front();
            }
            state.frames.push_back(RealtimeFrame {
                seq,
                ticks,
                active_ticks,
                orderbook,
                other_events,
            });
        }
        self.notify.notify_waiters();
    }

    fn collect_since(&self, since: u64) -> Option<RealtimePollResponse> {
        let state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if state.seq <= since {
            return None;
        }

        let oldest_seq = state.frames.front().map(|f| f.seq);
        let lagged = since == 0 || oldest_seq.is_some_and(|first| since < first.saturating_sub(1));

        let mut merged_ticks: HashMap<String, market_ipc::MarketTick> = HashMap::new();
        if lagged {
            for (sym, tick) in &state.last_snapshot {
                merged_ticks.insert(sym.clone(), tick.clone());
            }
        }

        let mut active_ticks: Vec<serde_json::Value> = Vec::new();
        let mut orderbook: Option<serde_json::Value> = None;
        let mut other_events: Vec<serde_json::Value> = Vec::new();

        for frame in &state.frames {
            if frame.seq <= since {
                continue;
            }
            for tick in &frame.ticks {
                merged_ticks.insert(tick.s.clone(), tick.clone());
            }
            for raw in &frame.active_ticks {
                active_ticks.push(raw.clone());
            }
            if frame.orderbook.is_some() {
                orderbook = frame.orderbook.clone();
            }
            for ev in &frame.other_events {
                if other_events.len() < MAX_OTHER_EVENTS_PER_BATCH {
                    other_events.push(ev.clone());
                }
            }
        }

        if active_ticks.len() > MAX_ACTIVE_TICKS_POLL {
            let start = active_ticks.len() - MAX_ACTIVE_TICKS_POLL;
            active_ticks.drain(0..start);
        }

        Some(RealtimePollResponse {
            cursor: state.seq,
            status: state.status.clone(),
            ticks: merged_ticks.into_values().collect(),
            active_ticks,
            orderbook,
            other_events,
        })
    }

    fn collect_or_heartbeat(&self, since: u64) -> RealtimePollResponse {
        if let Some(resp) = self.collect_since(since) {
            return resp;
        }
        let state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        RealtimePollResponse {
            cursor: state.seq,
            status: state.status.clone(),
            ticks: Vec::new(),
            active_ticks: Vec::new(),
            orderbook: None,
            other_events: Vec::new(),
        }
    }
}

static REALTIME_BROKER: LazyLock<RealtimeBroker> = LazyLock::new(RealtimeBroker::new);

fn emit_realtime_status(_app: &tauri::AppHandle, status: serde_json::Value) {
    if let Ok(mut latest) = REALTIME_STATUS.lock() {
        *latest = status.clone();
    }
    REALTIME_BROKER.set_status(status);
}

#[derive(Debug, Clone)]
enum SubCommand {
    Subscribe {
        symbols: Vec<String>,
        scope: Option<String>,
        set_active: Option<bool>,
    },
    Unsubscribe {
        symbols: Vec<String>,
        scope: Option<String>,
    },
}

fn normalize_sub_symbol(symbol: &str) -> Option<String> {
    let clean = symbol.trim().to_ascii_uppercase();
    (!clean.is_empty()).then_some(clean)
}

fn same_norm_symbol(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let mut chars_a = a.chars().filter(|c| !matches!(c, '/' | '\\' | '-' | '_'));
    let mut chars_b = b.chars().filter(|c| !matches!(c, '/' | '\\' | '-' | '_'));
    loop {
        match (chars_a.next(), chars_b.next()) {
            (Some(ca), Some(cb)) if ca.eq_ignore_ascii_case(&cb) => continue,
            (None, None) => return true,
            _ => return false,
        }
    }
}

#[derive(Debug, Default)]
struct SubscriptionTracker {
    active_symbol: Option<String>,
    core_symbols: HashSet<String>,
    scoped_symbols: HashMap<String, HashSet<String>>,
    ref_counts: HashMap<String, usize>,
    wire_orderbooks: HashSet<String>,
}

impl SubscriptionTracker {
    fn new(initial_symbols: Vec<String>) -> Self {
        let mut tracker = Self::default();
        let clean: Vec<String> = initial_symbols
            .iter()
            .filter_map(|s| normalize_sub_symbol(s))
            .collect();
        if let Some(first) = clean.first() {
            tracker.active_symbol = Some(first.clone());
        }
        for sym in clean {
            tracker.core_symbols.insert(sym);
        }
        tracker
    }

    fn orderbook_channel_for(symbol: &str) -> Option<String> {
        if symbol.ends_with("USDT") || symbol.ends_with("USDT_SPOT") || symbol.ends_with("USDT_PERP") {
            Some(format!("orderbook:{symbol}"))
        } else {
            None
        }
    }

    fn desired_symbols(&self) -> HashSet<String> {
        let mut desired: HashSet<String> = self.core_symbols.iter().cloned().collect();
        if let Some(active) = &self.active_symbol {
            desired.insert(active.clone());
        }
        for group in self.scoped_symbols.values() {
            for sym in group {
                desired.insert(sym.clone());
            }
        }
        for (sym, count) in &self.ref_counts {
            if *count > 0 {
                desired.insert(sym.clone());
            }
        }
        desired
    }

    fn needs_reset_for(&self, _desired: &HashSet<String>) -> bool {
        self.wire_orderbooks.len() >= 3
    }

    fn is_heatmap_scope(scope: Option<&str>) -> bool {
        matches!(scope, Some("monitor_heatmap" | "alpha_heatmap"))
    }

    fn apply_subscribe(
        &mut self,
        symbols: Vec<String>,
        scope: Option<String>,
        set_active: Option<bool>,
    ) -> (Vec<String>, Option<String>, bool) {
        let clean: Vec<String> = symbols
            .iter()
            .filter_map(|s| normalize_sub_symbol(s))
            .collect();
        let make_active = set_active.unwrap_or_else(|| scope.is_none() && clean.len() == 1);
        let skip_symbol_sub = Self::is_heatmap_scope(scope.as_deref());

        if !skip_symbol_sub {
            if let Some(scope_name) = scope {
                if scope_name == "alpha_ref" {
                    let mut seen = HashSet::new();
                    for sym in &clean {
                        if seen.insert(sym.clone()) {
                            *self.ref_counts.entry(sym.clone()).or_insert(0) += 1;
                        }
                    }
                } else if clean.is_empty() {
                    self.scoped_symbols.remove(&scope_name);
                } else {
                    self.scoped_symbols.insert(scope_name, clean.iter().cloned().collect());
                }
                if set_active == Some(true) {
                    if let Some(first) = clean.first() {
                        self.active_symbol = Some(first.clone());
                    }
                }
            } else if make_active {
                if let Some(first) = clean.first() {
                    self.active_symbol = Some(first.clone());
                }
            } else {
                if self.active_symbol.is_none() {
                    if let Some(first) = clean.first() {
                        self.active_symbol = Some(first.clone());
                    }
                }
                for sym in &clean {
                    self.core_symbols.insert(sym.clone());
                }
            }
        }

        let desired = self.desired_symbols();
        // Wildcard `"market_data"` already streams every market tick without
        // hitting per-symbol plan limits (`tv_symbols_max`).
        let delta: Vec<String> = Vec::new();

        let new_ob = self
            .active_symbol
            .as_deref()
            .and_then(Self::orderbook_channel_for)
            .and_then(|channel| {
                if self.wire_orderbooks.insert(channel.clone()) {
                    Some(channel)
                } else {
                    None
                }
            });

        let needs_reset = self.needs_reset_for(&desired);
        (delta, new_ob, needs_reset)
    }

    fn apply_unsubscribe(&mut self, symbols: Vec<String>, scope: Option<String>) -> bool {
        let clean: Vec<String> = symbols
            .iter()
            .filter_map(|s| normalize_sub_symbol(s))
            .collect();
        match scope.as_deref() {
            Some("alpha_ref") => {
                let mut seen = HashSet::new();
                for sym in clean {
                    if !seen.insert(sym.clone()) {
                        continue;
                    }
                    if let Some(count) = self.ref_counts.get_mut(&sym) {
                        if *count <= 1 {
                            self.ref_counts.remove(&sym);
                        } else {
                            *count -= 1;
                        }
                    }
                }
            }
            Some(scope_name) => {
                if clean.is_empty() {
                    self.scoped_symbols.remove(scope_name);
                } else if let Some(group) = self.scoped_symbols.get_mut(scope_name) {
                    for sym in clean {
                        group.remove(&sym);
                    }
                    if group.is_empty() {
                        self.scoped_symbols.remove(scope_name);
                    }
                }
            }
            None => {
                for sym in clean {
                    self.core_symbols.remove(&sym);
                }
            }
        }
        let desired = self.desired_symbols();
        self.needs_reset_for(&desired)
    }

    fn apply_command(&mut self, cmd: SubCommand) -> (Vec<String>, Option<String>, bool) {
        match cmd {
            SubCommand::Subscribe { symbols, scope, set_active } => {
                self.apply_subscribe(symbols, scope, set_active)
            }
            SubCommand::Unsubscribe { symbols, scope } => {
                let needs_reset = self.apply_unsubscribe(symbols, scope);
                (Vec::new(), None, needs_reset)
            }
        }
    }

    fn reset_wire_state(&mut self) -> (Vec<String>, Option<String>) {
        self.wire_orderbooks.clear();
        let ob = self
            .active_symbol
            .as_deref()
            .and_then(Self::orderbook_channel_for);
        if let Some(ch) = &ob {
            self.wire_orderbooks.insert(ch.clone());
        }
        (vec!["market_data".to_string()], ob)
    }

    fn should_emit_orderbook(&self, symbol: &str) -> bool {
        let Some(clean) = normalize_sub_symbol(symbol) else {
            return false;
        };
        self.active_symbol
            .as_deref()
            .is_some_and(|active| same_norm_symbol(active, &clean))
    }

    fn is_active_symbol(&self, symbol: &str) -> bool {
        let Some(clean) = normalize_sub_symbol(symbol) else {
            return false;
        };
        self.active_symbol
            .as_deref()
            .is_some_and(|active| same_norm_symbol(active, &clean))
    }
}

type SymbolSender = Arc<tokio::sync::Mutex<Option<mpsc::UnboundedSender<SubCommand>>>>;
static SUB_SENDER: std::sync::LazyLock<SymbolSender> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Mutex::new(None)));

#[tauri::command]
async fn pia_poll_realtime_batch(since: u64) -> Result<RealtimePollResponse, String> {
    if let Some(resp) = REALTIME_BROKER.collect_since(since) {
        return Ok(resp);
    }
    let notified = REALTIME_BROKER.notify.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    if let Some(resp) = REALTIME_BROKER.collect_since(since) {
        return Ok(resp);
    }
    let _ = tokio::time::timeout(Duration::from_secs(15), notified).await;
    Ok(REALTIME_BROKER.collect_or_heartbeat(since))
}

#[tauri::command]
async fn pia_start_realtime(
    app: tauri::AppHandle,
    initial_symbols: Vec<String>,
) -> Result<(), String> {
    if REALTIME_RUNNING.swap(true, Ordering::SeqCst) {
        if let Ok(latest) = REALTIME_STATUS.lock() {
            REALTIME_BROKER.set_status(latest.clone());
        }
        if !initial_symbols.is_empty() {
            if let Some(sender) = SUB_SENDER.lock().await.as_ref() {
                let _ = sender.send(SubCommand::Subscribe {
                    symbols: initial_symbols,
                    scope: None,
                    set_active: Some(false),
                });
            }
        }
        return Ok(());
    }

    let (sub_tx, mut sub_rx) = mpsc::unbounded_channel::<SubCommand>();
    {
        let mut guard = SUB_SENDER.lock().await;
        *guard = Some(sub_tx);
    }

    tokio::spawn(async move {
        loop {
            REALTIME_BROKER.stage_notify.notified().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            REALTIME_BROKER.commit_staged();
        }
    });

    tokio::spawn(async move {
        let defaults = if initial_symbols.is_empty() {
            vec![
                "BTCUSDT_PERP".to_string(),
                "ETHUSDT_PERP".to_string(),
                "SOLUSDT_PERP".to_string(),
                "XAUUSD".to_string(),
                "FH_NAS100".to_string(),
                "EURUSD".to_string(),
            ]
        } else {
            initial_symbols
        };
        let mut tracker = SubscriptionTracker::new(defaults);
        loop {
            let client = match get_pia_client() {
                Ok(c) => c,
                Err(e) => {
                    emit_realtime_status(&app, serde_json::json!({
                        "connected": false,
                        "error": format!("Client init error: {}", e)
                    }));
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    continue;
                }
            };

            emit_realtime_status(&app, serde_json::json!({
                "connected": false,
                "status": "CONNECTING"
            }));

            let mut stream = match client.connect_realtime().await {
                Ok(s) => s,
                Err(e) => {
                    emit_realtime_status(&app, serde_json::json!({
                        "connected": false,
                        "error": format!("WebSocket connect error: {}", e)
                    }));
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    continue;
                }
            };

            emit_realtime_status(&app, serde_json::json!({
                "connected": true,
                "status": "AUTHENTICATED"
            }));

            // Retain symbol changes made while disconnected and subscribe only to active targets.
            while let Ok(cmd) = sub_rx.try_recv() {
                let _ = tracker.apply_command(cmd);
            }
            let (initial_wire, initial_ob) = tracker.reset_wire_state();
            if !initial_wire.is_empty() {
                let sym_refs: Vec<&str> = initial_wire.iter().map(String::as_str).collect();
                let _ = stream.subscribe(&sym_refs).await;
            }
            if let Some(channel) = initial_ob {
                let _ = stream.subscribe(&[channel.as_str()]).await;
            }

            let mut fast_reconnect = false;

            loop {
                tokio::select! {
                    maybe_cmd = sub_rx.recv() => {
                        if let Some(cmd) = maybe_cmd {
                            let (delta, new_ob, needs_reset) = tracker.apply_command(cmd);
                            if needs_reset {
                                REALTIME_BROKER.commit_staged();
                                // Bound upstream orderbook subscriptions by recycling cleanly with only active target.
                                let _ = stream.close().await;
                                fast_reconnect = true;
                                break;
                            }
                            if !delta.is_empty() {
                                let refs: Vec<&str> = delta.iter().map(String::as_str).collect();
                                let _ = stream.subscribe(&refs).await;
                            }
                            if let Some(channel) = new_ob {
                                let _ = stream.subscribe(&[channel.as_str()]).await;
                            }
                        }
                    }
                    event = stream.next_event() => {
                        match event {
                            Ok(Some(msg)) => {
                                if msg.get("error").is_some() {
                                    eprintln!("[pia-realtime] server error: {}", msg);
                                    continue;
                                }
                                let event_name = msg.get("event").and_then(|v| v.as_str());
                                if event_name == Some("connected") || (event_name.is_none() && msg.get("result").is_some()) {
                                    continue;
                                }
                                if event_name == Some("orderbook.snapshot") {
                                    let ob_sym = msg
                                        .get("data")
                                        .and_then(|d| d.get("book"))
                                        .and_then(|b| b.get("symbol"))
                                        .and_then(|s| s.as_str());
                                    if ob_sym.is_some_and(|s| tracker.should_emit_orderbook(s)) {
                                        if let Some(book) = msg.get("data").and_then(|d| d.get("book")) {
                                            REALTIME_BROKER.stage_orderbook(book.clone());
                                        }
                                    }
                                    continue;
                                }

                                if event_name == Some("market.snapshot") {
                                    let snapshot_ticks: Vec<market_ipc::MarketTick> = msg
                                        .get("data")
                                        .and_then(|d| d.get("items"))
                                        .and_then(|v| v.as_array())
                                        .map(|items| {
                                            items
                                                .iter()
                                                .filter_map(|item| market_ipc::market_tick_from_json(item, false))
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    if !snapshot_ticks.is_empty() {
                                        REALTIME_BROKER.stage_snapshot_ticks(snapshot_ticks);
                                    }
                                    continue;
                                }

                                let tick_val = msg.get("data").and_then(|data| {
                                    data.get("tick").or_else(|| {
                                        (data.get("symbol").is_some()
                                            && (data.get("price").is_some() || data.get("last").is_some()))
                                        .then_some(data)
                                    })
                                });
                                if let Some(tick) = tick_val {
                                    if let Some(native_tick) = market_ipc::market_tick_from_json(tick, true) {
                                        let active_raw = tracker
                                            .is_active_symbol(&native_tick.s)
                                            .then(|| tick.clone());
                                        // Never filter out non-active symbols: all watchlist & heatmap prices stay live.
                                        REALTIME_BROKER.stage_tick(native_tick, active_raw);
                                    }
                                    continue;
                                }

                                // Other events (e.g., realtime news or control events)
                                REALTIME_BROKER.stage_other(msg);
                            }
                            Ok(None) => {
                                REALTIME_BROKER.commit_staged();
                                emit_realtime_status(&app, serde_json::json!({
                                    "connected": false, "status": "DISCONNECTED"
                                }));
                                break;
                            }
                            Err(e) => {
                                REALTIME_BROKER.commit_staged();
                                emit_realtime_status(&app, serde_json::json!({
                                    "connected": false,
                                    "error": format!("Stream error: {}", e)
                                }));
                                break;
                            }
                        }
                    }
                }
            }

            let delay = if fast_reconnect {
                std::time::Duration::from_millis(200)
            } else {
                std::time::Duration::from_secs(2)
            };
            tokio::time::sleep(delay).await;
        }
    });

    Ok(())
}

#[derive(Deserialize, Debug)]
pub struct NativeHttpRequest {
    pub url: String,
    pub method: Option<String>,
    pub headers: Option<std::collections::HashMap<String, String>>,
    pub body: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct NativeHttpResponse {
    pub status: u16,
    pub headers: std::collections::HashMap<String, String>,
    pub body: String,
}

#[tauri::command]
async fn native_http_request(req: NativeHttpRequest) -> Result<NativeHttpResponse, String> {
    let method = match req.method.as_deref().unwrap_or("GET").to_uppercase().as_str() {
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "DELETE" => reqwest::Method::DELETE,
        "PATCH" => reqwest::Method::PATCH,
        "HEAD" => reqwest::Method::HEAD,
        _ => reqwest::Method::GET,
    };

    let client = shared_http_client()?.clone();

    let mut request_builder = client.request(method, &req.url);

    if let Some(headers) = req.headers {
        for (k, v) in headers {
            if let (Ok(name), Ok(val)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                reqwest::header::HeaderValue::from_str(&v),
            ) {
                request_builder = request_builder.header(name, val);
            }
        }
    }

    if let Some(body) = req.body {
        request_builder = request_builder.body(body);
    }

    let response = request_builder.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();

    let mut response_headers = std::collections::HashMap::new();
    for (k, v) in response.headers() {
        if let Ok(val) = v.to_str() {
            response_headers.insert(k.to_string(), val.to_string());
        }
    }

    let body = response.text().await.map_err(|e| e.to_string())?;

    Ok(NativeHttpResponse {
        status,
        headers: response_headers,
        body,
    })
}

#[tauri::command]
async fn pia_subscribe_symbols(
    symbols: Vec<String>,
    scope: Option<String>,
    active: Option<bool>,
) -> Result<(), String> {
    if let Some(sender) = SUB_SENDER.lock().await.as_ref() {
        let _ = sender.send(SubCommand::Subscribe {
            symbols,
            scope,
            set_active: active,
        });
    }
    Ok(())
}

#[tauri::command]
async fn pia_unsubscribe_symbols(
    symbols: Vec<String>,
    scope: Option<String>,
) -> Result<(), String> {
    if let Some(sender) = SUB_SENDER.lock().await.as_ref() {
        let _ = sender.send(SubCommand::Unsubscribe { symbols, scope });
    }
    Ok(())
}

static DETACHED_WINDOW_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[tauri::command]
async fn detach_chart_window(app: tauri::AppHandle, symbol: String, title: String) -> Result<(), String> {
    let clean = symbol.trim().to_uppercase();
    let id = DETACHED_WINDOW_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let label = format!("detached-chart-{id}");
    let url = format!("/?detached=chart&symbol={clean}&windowId={id}");
    let window_title = if title.is_empty() {
        format!("Orca Chart — {clean} (#{id})")
    } else {
        format!("{title} (#{id})")
    };

    let offset = ((id % 8) as f64) * 28.0;

    let window = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(url.into()))
        .title(&window_title)
        .inner_size(960.0, 620.0)
        .min_inner_size(480.0, 320.0)
        .position(100.0 + offset, 80.0 + offset)
        .decorations(true)
        .resizable(true)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
async fn close_all_detached_windows(app: tauri::AppHandle) -> Result<usize, String> {
    let mut count = 0;
    for (label, window) in app.webview_windows() {
        if label.starts_with("detached-chart-") {
            let _ = window.close();
            count += 1;
        }
    }
    Ok(count)
}

#[tauri::command]
fn app_exit(app_handle: tauri::AppHandle) {
    app_handle.state::<treasury::TreasuryFeed>().shutdown();
    if let Some(runtime) = app_handle.try_state::<std::sync::Arc<kronos::KronosRuntime>>() {
        runtime.shutdown();
    }
    if let Some(rpc) = app_handle.try_state::<discord_rpc::DiscordRpc>() {
        rpc.shutdown();
    }
    app_handle.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tls::initialize();
    tauri::Builder::default()
        .manage(market_worker::MarketWorker::new())
        .manage(treasury::TreasuryFeed::new())
        .manage(std::sync::Arc::new(kronos::KronosRuntime::default()))
        .manage(discord_rpc::DiscordRpc::new())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            app_exit,
            detach_chart_window,
            close_all_detached_windows,
            auth_status,
            save_credentials,
            google_login,
            market_python_request,
            treasury::get_treasury_us10y,
            get_macro_snapshot,
            private_analytics::private_analytics_enabled,
            private_analytics::private_research_enabled,
            private_analytics::private_analytics_run,
            pia_get_prices,
            pia_get_candles,
            chart_history::tradingview_chart_candles,
            market_ipc::pia_native_candles_binary,
            market_ipc::subscribe_market_ticks,
            pia_get_news,
            pia_get_news_by_id,
            pia_get_news_sources,
            news_reader::news_fetch_article,
            news_reader::news_detect_locale,
            news_reader::news_translate_text,
            pia_get_orderbook,
            footprint::footprint_preview_enabled,
            footprint::footprint_preview_snapshot,
            maritime::maritime_preview_enabled,
            maritime::maritime_preview_snapshot,
            flights::get_flights_snapshot,
            pia_get_symbols,
            pia_get_fear_greed,
            sentiment::get_market_fear_greed,
            us_liquidity::get_us_liquidity,
            pia_get_calendar,
            pia_get_social_posts,
            pia_start_realtime,
            pia_poll_realtime_batch,
            pia_subscribe_symbols,
            pia_unsubscribe_symbols,
            load_credentials,
            ai_credentials::load_ai_provider_credentials,
            ai_credentials::save_ai_provider_credentials,
            load_db,
            save_db,
            native_http_request,
            kronos::kronos_initialize,
            kronos::kronos_forecast,
            kronos::kronos_status,
            kronos::kronos_release_idle,
            discord_rpc::discord_rpc_update,
            discord_rpc::discord_rpc_status
        ])
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("Orca Enterprise");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if window.label() == "main" {
                    window.state::<treasury::TreasuryFeed>().shutdown();
                    window.state::<discord_rpc::DiscordRpc>().shutdown();
                }
                window.state::<std::sync::Arc<kronos::KronosRuntime>>().shutdown();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tracker_ignores_heatmap_symbol_bloat_while_preserving_orderbook_tracking() {
        let mut tracker = SubscriptionTracker::new(vec!["BTCUSDT_PERP".into(), "EURUSD".into()]);
        let (init, ob) = tracker.reset_wire_state();
        assert_eq!(init, vec!["market_data"]);
        assert_eq!(ob.as_deref(), Some("orderbook:BTCUSDT_PERP"));

        // Heatmap scopes rely on the wildcard stream and must not trigger wire subscribes or resets.
        let (delta, ob1, reset1) = tracker.apply_subscribe(
            vec!["AAPL".into(), "NVDA".into()],
            Some("monitor_heatmap".into()),
            Some(false),
        );
        assert!(delta.is_empty());
        assert!(ob1.is_none());
        assert!(!reset1);
        assert!(tracker.is_active_symbol("BTCUSDT_PERP"));

        // Regular symbol subscribes also rely on the wildcard stream (never bloating wire symbols).
        let (delta2, ob2, reset2) = tracker.apply_subscribe(
            vec!["ETHUSDT_PERP".into()],
            Some("monitor_watchlist".into()),
            Some(false),
        );
        assert!(delta2.is_empty());
        assert!(ob2.is_none());
        assert!(!reset2);
        assert!(tracker.is_active_symbol("BTCUSDT_PERP"));
    }

    #[test]
    fn broker_keeps_all_symbols_coalesces_batches_and_preserves_active_trades() {
        let broker = RealtimeBroker::new();
        broker.set_status(json!({ "connected": true, "status": "AUTHENTICATED" }));

        let make_tick = |s: &str, p: f64| market_ipc::MarketTick {
            s: s.to_string(),
            p,
            t: 1_700_000_000_000,
            v: 1.0,
            d: 1,
            live: Some(true),
            ..Default::default()
        };

        broker.push_frame(
            vec![make_tick("BTCUSDT_PERP", 95000.0), make_tick("ETHUSDT_SPOT", 3200.0)],
            vec![json!({"symbol": "BTCUSDT_PERP", "price": 94999.0}), json!({"symbol": "BTCUSDT_PERP", "price": 95000.0})],
            Some(json!({"symbol": "BTCUSDT_PERP"})),
            vec![],
        );
        broker.push_frame(
            vec![make_tick("BTCUSDT_PERP", 95010.0), make_tick("XAUUSD", 2750.5)],
            vec![json!({"symbol": "BTCUSDT_PERP", "price": 95010.0})],
            None,
            vec![],
        );

        let batch = broker.collect_since(1).expect("new frames after seq 1");
        assert_eq!(batch.cursor, 3);
        let by_sym: HashMap<String, f64> = batch.ticks.iter().map(|t| (t.s.clone(), t.p)).collect();
        assert_eq!(by_sym.get("BTCUSDT_PERP"), Some(&95010.0));
        assert_eq!(by_sym.get("ETHUSDT_SPOT"), Some(&3200.0));
        assert_eq!(by_sym.get("XAUUSD"), Some(&2750.5));
        assert_eq!(batch.active_ticks.len(), 3);
        assert_eq!(batch.orderbook.as_ref().and_then(|b| b["symbol"].as_str()), Some("BTCUSDT_PERP"));

        // Second independent consumer reading from seq 0 sees complete snapshot + buffered active trades.
        let boot = broker.collect_since(0).expect("initial poll");
        assert_eq!(boot.ticks.len(), 3);
        assert!(broker.collect_since(3).is_none());

        // Pushing past MAX_REALTIME_FRAMES keeps ring buffer bounded while retaining latest per-symbol snapshot.
        for idx in 0..40 {
            broker.push_frame(vec![make_tick("SOLUSDT_PERP", 150.0 + idx as f64)], vec![], None, vec![]);
        }
        let lagged = broker.collect_since(1).expect("lagged consumer catchup");
        let lagged_syms: HashMap<String, f64> = lagged.ticks.iter().map(|t| (t.s.clone(), t.p)).collect();
        assert_eq!(lagged_syms.get("ETHUSDT_SPOT"), Some(&3200.0));
        assert_eq!(lagged_syms.get("SOLUSDT_PERP"), Some(&189.0));
    }

    #[test]
    fn tracker_filters_stale_orderbook_and_triggers_reset_when_threshold_reached() {
        let mut tracker = SubscriptionTracker::new(vec!["BTCUSDT_PERP".into()]);
        let _ = tracker.reset_wire_state();

        let (_, ob_eth, reset_eth) = tracker.apply_subscribe(vec!["ETHUSDT_PERP".into()], None, Some(true));
        assert_eq!(ob_eth.as_deref(), Some("orderbook:ETHUSDT_PERP"));
        assert!(!reset_eth);

        let (_, ob_sol, reset_sol) = tracker.apply_subscribe(vec!["SOLUSDT_PERP".into()], None, Some(true));
        assert_eq!(ob_sol.as_deref(), Some("orderbook:SOLUSDT_PERP"));
        // 3rd distinct orderbook channel triggers a clean reset so plan limits are respected.
        assert!(reset_sol);

        assert!(tracker.should_emit_orderbook("SOLUSDT_PERP"));
        assert!(!tracker.should_emit_orderbook("BTCUSDT_PERP"));

        let (reset_syms, reset_ob) = tracker.reset_wire_state();
        assert_eq!(reset_syms, vec!["market_data"]);
        assert_eq!(reset_ob.as_deref(), Some("orderbook:SOLUSDT_PERP"));
    }

    #[test]
    fn tracker_honors_alpha_ref_counting() {
        let mut tracker = SubscriptionTracker::default();
        let (d1, _, _) = tracker.apply_subscribe(vec!["TSLA".into()], Some("alpha_ref".into()), Some(false));
        assert!(d1.is_empty());
        assert!(tracker.desired_symbols().contains("TSLA"));

        let (d2, _, _) = tracker.apply_subscribe(vec!["TSLA".into()], Some("alpha_ref".into()), Some(false));
        assert!(d2.is_empty());

        tracker.apply_unsubscribe(vec!["TSLA".into()], Some("alpha_ref".into()));
        assert!(tracker.desired_symbols().contains("TSLA"));

        tracker.apply_unsubscribe(vec!["TSLA".into()], Some("alpha_ref".into()));
        assert!(!tracker.desired_symbols().contains("TSLA"));
    }

    #[test]
    fn broker_stage_coalesces_ticks_and_snapshots_on_commit() {
        let broker = RealtimeBroker::new();
        let make_tick = |s: &str, p: f64, live: bool| market_ipc::MarketTick {
            s: s.to_string(),
            p,
            t: 1_700_000_000_000,
            v: 1.0,
            d: 1,
            live: Some(live),
            ..Default::default()
        };

        broker.stage_tick(make_tick("BTCUSDT_PERP", 95000.0, true), Some(json!({"symbol": "BTCUSDT_PERP", "price": 95000.0})));
        broker.stage_tick(make_tick("BTCUSDT_PERP", 95020.0, true), Some(json!({"symbol": "BTCUSDT_PERP", "price": 95020.0})));
        broker.stage_tick(make_tick("EURUSD", 1.085, true), None);
        broker.commit_staged();

        let batch = broker.collect_since(0).expect("staged frame committed");
        let by_sym: HashMap<String, f64> = batch.ticks.iter().map(|t| (t.s.clone(), t.p)).collect();
        assert_eq!(by_sym.get("BTCUSDT_PERP"), Some(&95020.0));
        assert_eq!(by_sym.get("EURUSD"), Some(&1.085));
        assert_eq!(batch.active_ticks.len(), 2);

        broker.stage_snapshot_ticks(vec![
            make_tick("ETHUSDT_SPOT", 3200.0, false),
            make_tick("XAUUSD", 2750.0, false),
        ]);
        let snap = broker.collect_since(batch.cursor).expect("snapshot auto-committed");
        let snap_syms: HashMap<String, f64> = snap.ticks.iter().map(|t| (t.s.clone(), t.p)).collect();
        assert_eq!(snap_syms.get("ETHUSDT_SPOT"), Some(&3200.0));
        assert_eq!(snap_syms.get("XAUUSD"), Some(&2750.0));
    }

    #[test]
    fn extract_db_bytes_accepts_raw_and_json_formats() {
        let raw = tauri::ipc::InvokeBody::Raw(b"SQLite format 3\0test".to_vec());
        let extracted = extract_db_bytes(&raw).unwrap();
        assert_eq!(extracted.as_ref(), b"SQLite format 3\0test");

        let json_body = tauri::ipc::InvokeBody::Json(json!({ "data": [83, 81, 76] }));
        let extracted_json = extract_db_bytes(&json_body).unwrap();
        assert_eq!(extracted_json.as_ref(), b"SQL");
    }
}

// Tauri embeds the application manifest, but not the lib unit-test harness.
// Keep the Common Controls v6 dependency strictly inside the test executable.
#[cfg(all(test, target_os = "windows", target_env = "msvc"))]
#[used]
#[link_section = ".drectve"]
static TEST_WINDOWS_MANIFEST: [u8; b" /MANIFESTDEPENDENCY:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\" ".len()] = *b" /MANIFESTDEPENDENCY:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\" ";
