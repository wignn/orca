use std::sync::OnceLock;
use std::time::Duration;

const MAX_BODY: usize = 2 * 1024 * 1024;

fn resolve_auth() -> Option<(String, String)> {
    if std::env::var("ORCA_FOOTPRINT_PREVIEW").as_deref() == Ok("0") {
        return None;
    }
    let (token, base_url, _) = crate::auth::resolve_credentials();
    if token.trim().is_empty() {
        return None;
    }
    Some((token, base_url.trim_end_matches('/').to_string()))
}

pub async fn footprint_preview_enabled() -> bool {
    resolve_auth().is_some()
}

pub async fn footprint_preview_snapshot(
    symbol: Option<String>,
    resolution: String,
) -> Result<serde_json::Value, String> {
    let (token, base_url) = resolve_auth().ok_or("Sign in to ORCA Enterprise first")?;
    if !matches!(resolution.as_str(), "1m" | "5m" | "15m") {
        return Err("Unsupported Footprint resolution".into());
    }
    let symbol = symbol.as_deref().unwrap_or("BTCUSDT_SPOT");
    if !matches!(symbol, "BTCUSDT_SPOT" | "ETHUSDT_SPOT" | "SOLUSDT_SPOT") {
        return Err("Unsupported Footprint symbol".into());
    }

    static CLIENT: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            crate::tls::initialize();
            reqwest::Client::builder()
                .use_rustls_tls()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .build()
        })
        .as_ref()
        .map_err(|_| "Footprint feed unavailable")?;
    let mut response = client
        .get(format!("{base_url}/api/v1/footprint/{symbol}"))
        .query(&[("resolution", resolution)])
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| "Footprint feed unavailable")?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED
        || response.status() == reqwest::StatusCode::FORBIDDEN
    {
        return Err("Account authentication required for Footprint".into());
    }
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("Rate limit reached for Footprint".into());
    }
    if !response.status().is_success() {
        return Err("Footprint snapshot unavailable".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Footprint feed unavailable")?
    {
        if chunk.len() > MAX_BODY - body.len() {
            return Err("Footprint snapshot too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "Invalid Footprint snapshot".into())
}
