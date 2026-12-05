use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tokio::sync::mpsc;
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

fn resolve_credentials() -> (String, String, String) {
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
                return (token, base, ws);
            }
        }
    }

    (
        String::new(),
        DEFAULT_BASE_URL.to_string(),
        DEFAULT_WS_URL.to_string(),
    )
}

fn get_pia_client() -> Result<pia_sdk::PiaClient, String> {
    let (token, base_url, ws_url) = resolve_credentials();
    if token.is_empty() { return Err("Sign in to ORCA Enterprise first".into()); }
    pia_sdk::PiaClient::builder()
        .api_key(token)
        .base_url(base_url)
        .ws_url(ws_url)
        .build()
        .map_err(|e| e.to_string())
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
fn load_db(app: tauri::AppHandle) -> Result<Vec<u8>, String> {
    let mut dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    dir.push("pia-terminal.db");
    if dir.exists() {
        std::fs::read(dir).map_err(|e| e.to_string())
    } else {
        Ok(Vec::new())
    }
}

#[tauri::command]
fn save_db(app: tauri::AppHandle, data: Vec<u8>) -> Result<(), String> {
    if data.len() < 16 || !data.starts_with(b"SQLite format 3\0") {
        return Err("Refusing to persist invalid SQLite database bytes".to_string());
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db_path = dir.join("pia-terminal.db");
    let tmp_path = dir.join("pia-terminal.db.tmp");
    std::fs::write(&tmp_path, data).map_err(|e| e.to_string())?;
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
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    } else { unreachable!() }
}

#[tauri::command]
async fn google_login() -> Result<String, String> {
    let nonce = format!("{:032x}{:032x}", uuid::Uuid::new_v4().as_u128(), uuid::Uuid::new_v4().as_u128());
    let http = reqwest::Client::new();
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
async fn pia_get_news() -> Result<serde_json::Value, String> {
    let client = get_pia_client()?;
    client.get_news().await.map_err(|e| e.to_string())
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

static REALTIME_RUNNING: AtomicBool = AtomicBool::new(false);
static REALTIME_STATUS: std::sync::LazyLock<std::sync::Mutex<serde_json::Value>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(serde_json::json!({
        "connected": false, "status": "CONNECTING"
    })));

fn emit_realtime_status(app: &tauri::AppHandle, status: serde_json::Value) {
    if let Ok(mut latest) = REALTIME_STATUS.lock() {
        *latest = status;
        let _ = app.emit("pia-realtime-status", &*latest);
    }
}

type SymbolSender = Arc<tokio::sync::Mutex<Option<mpsc::UnboundedSender<Vec<String>>>>>;
static SUB_SENDER: std::sync::LazyLock<SymbolSender> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Mutex::new(None)));

#[tauri::command]
async fn pia_start_realtime(
    app: tauri::AppHandle,
    initial_symbols: Vec<String>,
) -> Result<(), String> {
    if REALTIME_RUNNING.swap(true, Ordering::SeqCst) {
        // A reloaded webview missed earlier events. Replay actual transport state,
        // not a guessed connected=true based on a running background task.
        if let Ok(latest) = REALTIME_STATUS.lock() {
            let _ = app.emit("pia-realtime-status", &*latest);
        }
        if let Some(sender) = SUB_SENDER.lock().await.as_ref() {
            let _ = sender.send(initial_symbols);
        }
        return Ok(());
    }

    let (sub_tx, mut sub_rx) = mpsc::unbounded_channel::<Vec<String>>();
    {
        let mut guard = SUB_SENDER.lock().await;
        *guard = Some(sub_tx);
    }

    tokio::spawn(async move {
        let mut subscribed_symbols = if initial_symbols.is_empty() {
            vec!["BTCUSDT_PERP".to_string(), "ETHUSDT_PERP".to_string(), "SOLUSDT_PERP".to_string(),
                "XAUUSD".to_string(), "FH_NAS100".to_string(), "EURUSD".to_string()]
        } else {
            initial_symbols
        };
        let mut active_symbol = subscribed_symbols.first().cloned();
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

            // Retain symbol changes made while disconnected and restore the selected book.
            while let Ok(syms) = sub_rx.try_recv() {
                if let Some(first) = syms.first() { active_symbol = Some(first.clone()); }
                for sym in syms {
                    if !subscribed_symbols.contains(&sym) { subscribed_symbols.push(sym); }
                }
            }
            let sym_refs: Vec<&str> = subscribed_symbols.iter().map(String::as_str).collect();
            let _ = stream.subscribe(&sym_refs).await;
            if let Some(active) = active_symbol.as_ref().filter(|s| s.ends_with("USDT") || s.ends_with("USDT_SPOT") || s.ends_with("USDT_PERP")) {
                let channel = format!("orderbook:{active}");
                let _ = stream.subscribe(&[channel.as_str()]).await;
            }

            loop {
                tokio::select! {
                    new_symbols = sub_rx.recv() => {
                        if let Some(syms) = new_symbols {
                            if let Some(first) = syms.first() { active_symbol = Some(first.clone()); }
                            for sym in &syms {
                                if !subscribed_symbols.contains(sym) { subscribed_symbols.push(sym.clone()); }
                            }
                            let refs: Vec<&str> = syms.iter().map(|s| s.as_str()).collect();
                            let _ = stream.subscribe(&refs).await;
                            if let Some(active) = syms.first().filter(|s| s.ends_with("USDT") || s.ends_with("USDT_SPOT") || s.ends_with("USDT_PERP")) {
                                let channel = format!("orderbook:{active}");
                                let _ = stream.subscribe(&[channel.as_str()]).await;
                            }
                        }
                    }
                    event = stream.next_event() => {
                        match event {
                            Ok(Some(msg)) => {
                                // Direct emit to Tauri frontend
                                let _ = app.emit("pia-realtime-event", &msg);
                                if let Some(tick) = msg.get("data").and_then(|data| data.get("tick").or_else(|| Some(data))) {
                                    if let (Some(symbol), Some(price)) = (
                                        tick.get("symbol").and_then(|value| value.as_str()),
                                        tick.get("price").and_then(|value| value.as_f64()),
                                    ) {
                                        market_ipc::broadcast_tick(market_ipc::MarketTick {
                                            s: symbol.to_string(),
                                            p: price,
                                            t: tick.get("timestamp").and_then(|value| value.as_i64()).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64),
                                            v: tick.get("volume").and_then(|value| value.as_f64()).unwrap_or(0.0),
                                            d: 0,
                                        });
                                    }
                                }
                            }
                            Ok(None) => {
                                // Stream closed
                                emit_realtime_status(&app, serde_json::json!({
                                    "connected": false, "status": "DISCONNECTED"
                                }));
                                break;
                            }
                            Err(e) => {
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

            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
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

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;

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
async fn pia_subscribe_symbols(symbols: Vec<String>) -> Result<(), String> {
    if let Some(sender) = SUB_SENDER.lock().await.as_ref() {
        let _ = sender.send(symbols);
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
    app_handle.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tls::initialize();
    tauri::Builder::default()
        .manage(market_worker::MarketWorker::new())
        .manage(treasury::TreasuryFeed::new())
        .manage(std::sync::Arc::new(kronos::KronosRuntime::default()))
        .plugin(tauri_plugin_opener::init())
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
            pia_subscribe_symbols,
            load_credentials,
            ai_credentials::load_ai_provider_credentials,
            ai_credentials::save_ai_provider_credentials,
            load_db,
            save_db,
            native_http_request,
            kronos::kronos_initialize,
            kronos::kronos_forecast,
            kronos::kronos_status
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
                }
                window.state::<std::sync::Arc<kronos::KronosRuntime>>().shutdown();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
// Tauri embeds the application manifest, but not the lib unit-test harness.
// Keep the Common Controls v6 dependency strictly inside the test executable.
#[cfg(all(test, target_os = "windows", target_env = "msvc"))]
#[used]
#[link_section = ".drectve"]
static TEST_WINDOWS_MANIFEST: [u8; b" /MANIFESTDEPENDENCY:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\" ".len()] = *b" /MANIFESTDEPENDENCY:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\" ";
