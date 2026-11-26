use std::{sync::OnceLock, time::Duration};

const ENDPOINT: &str = "http://127.0.0.1:55478/v1/vessels";
const MAX_BODY: usize = 4 * 1024 * 1024;

#[tauri::command]
pub(crate) async fn maritime_preview_enabled() -> bool {
    std::env::var("ORCA_MARITIME_PREVIEW").as_deref() == Ok("1")
        && super::auth_status().await.ok().flatten().is_some()
}

#[tauri::command]
pub(crate) async fn maritime_preview_snapshot() -> Result<serde_json::Value, String> {
    if !maritime_preview_enabled().await {
        return Err("Private maritime preview is disabled".into());
    }
    static CLIENT: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(4))
                .build()
        })
        .as_ref()
        .map_err(|_| "Maritime preview unavailable")?;
    let mut response = client
        .get(ENDPOINT)
        .send()
        .await
        .map_err(|_| "Maritime preview unavailable")?;
    if !response.status().is_success() {
        return Err("Maritime snapshot unavailable".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "Maritime preview unavailable")? {
        if chunk.len() > MAX_BODY - body.len() {
            return Err("Maritime snapshot too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "Invalid maritime snapshot".into())
}
