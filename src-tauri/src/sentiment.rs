use serde_json::{json, Value};
use std::{sync::OnceLock, time::Duration};

const URL: &str = "https://feargreedchart.com/api/?action=all";
const MAX_BODY: usize = 256 * 1024;
const HTML_ERROR: &str = "Market source returned HTML instead of index data.";
const FORMAT_ERROR: &str = "Market source returned invalid index data.";
const SOURCE_ERROR: &str = "Market data source unavailable.";

#[cfg(test)]
fn check_market_response(status: reqwest::StatusCode, content_type: Option<&str>) -> Result<(), &'static str> {
    if !status.is_success() {
        return Err("FearGreedChart HTTP 403 / access denied.");
    }
    if content_type.is_some_and(|mime| mime.to_lowercase().contains("text/html")) {
        return Err(HTML_ERROR);
    }
    Ok(())
}

fn parse_market(body: &[u8]) -> Result<Value, &'static str> {
    let trimmed = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
    if trimmed.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'<') {
        return Err(HTML_ERROR);
    }
    let data: Value = serde_json::from_slice(trimmed).map_err(|_| FORMAT_ERROR)?;
    let score = data["score"]["score"]
        .as_f64()
        .filter(|score| score.is_finite() && (0.0..=100.0).contains(score))
        .ok_or(FORMAT_ERROR)?;
    Ok(json!({ "score": score, "ts": data["ts"], "components": data["score"]["components"] }))
}

pub(crate) async fn fetch_feargreed_via_service(action: &str) -> Result<Value, String> {
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../scripts/feargreed-service.cjs");
    let node_path = std::env::var_os("ORCA_NODE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("node"));
    let mut cmd = tokio::process::Command::new(node_path);
    cmd.arg(&script).arg(action);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let output = cmd.output().await.map_err(|e| format!("Node runner failed: {e}"))?;
    if output.status.success() {
        let val: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
        Ok(val)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

#[tauri::command]
pub(crate) async fn get_market_fear_greed() -> Result<Value, String> {
    if let Ok(val) = fetch_feargreed_via_service("all").await {
        if let Some(score) = val.get("score").and_then(|s| s.get("score")).and_then(|v| v.as_f64()) {
            if (0.0..=100.0).contains(&score) {
                return Ok(json!({
                    "score": score,
                    "ts": val["ts"],
                    "components": val["score"]["components"]
                }));
            }
        }
    }

    static CLIENT: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(12))
                .build()
        })
        .as_ref()
        .map_err(|_| SOURCE_ERROR)?;
    let mut response = client
        .get(URL)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| SOURCE_ERROR)?;
    if !response.status().is_success() {
        return Err(SOURCE_ERROR.into());
    }
    if response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|header| header.to_str().ok())
        .is_some_and(|header| {
            header
                .split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"))
        })
    {
        return Err(HTML_ERROR.into());
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY as u64)
    {
        return Err(FORMAT_ERROR.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| SOURCE_ERROR)? {
        if chunk.len() > MAX_BODY - body.len() {
            return Err(FORMAT_ERROR.into());
        }
        body.extend_from_slice(&chunk);
    }
    parse_market(&body).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn forbidden_response_explains_provider_access_without_parsing_the_body() {
        let error = check_market_response(reqwest::StatusCode::FORBIDDEN, Some("application/json")).unwrap_err();
        assert!(error.contains("HTTP 403"));
        assert!(error.contains("FearGreedChart"));
    }

    #[test]
    fn successful_html_is_not_index_data() {
        assert_eq!(check_market_response(reqwest::StatusCode::OK, Some("Text/HTML; charset=utf-8")), Err(HTML_ERROR));
        assert!(check_market_response(reqwest::StatusCode::OK, Some("application/json")).is_ok());
    }

    #[test]
    fn an_html_response_is_a_source_format_error_even_when_http_succeeds() {
        assert_eq!(
            parse_market(b"\n<!DOCTYPE html><title>One moment, please...</title>"),
            Err("Market source returned HTML instead of index data.")
        );
    }

    #[test]
    fn valid_market_data_keeps_only_the_widget_contract() {
        let body = br#"{"ts":1764806400,"score":{"score":64.2,"components":[{"name":"Momentum","val":75}]},"extra":"drop"}"#;
        assert_eq!(
            parse_market(body).unwrap(),
            json!({"score":64.2,"ts":1764806400,"components":[{"name":"Momentum","val":75}]})
        );
    }

    #[test]
    fn malformed_or_out_of_range_score_is_not_a_valid_index() {
        assert!(parse_market(br#"{"score":{"score":103}}"#).is_err());
        assert!(parse_market(br#"{"score":{"score":"35"}}"#).is_err());
        assert!(parse_market(b"garbage").is_err());
    }
}
