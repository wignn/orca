use serde_json::{json, Value};
use std::time::Duration;

const ALTERNATIVE_ME_URL: &str = "https://api.alternative.me/fng/?limit=1";
#[cfg(test)]
const HTML_ERROR: &str = "Market source returned HTML instead of index data.";
#[cfg(test)]
const FORMAT_ERROR: &str = "Market source returned invalid index data.";
const SOURCE_ERROR: &str = "Market data source unavailable.";

#[cfg(test)]
fn check_market_response(
    status: reqwest::StatusCode,
    content_type: Option<&str>,
) -> Result<(), &'static str> {
    if !status.is_success() {
        return Err("FearGreedChart HTTP 403 / access denied.");
    }
    if content_type.is_some_and(|mime| mime.to_lowercase().contains("text/html")) {
        return Err(HTML_ERROR);
    }
    Ok(())
}

#[cfg(test)]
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

fn pretty_component_name(raw: &str) -> String {
    raw.trim()
        .split(|c: char| c == '_' || c == '-' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut s = first.to_uppercase().to_string();
                    s.push_str(&chars.as_str().to_lowercase());
                    s
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_timestamp_secs(val: &Value) -> Option<i64> {
    if let Some(n) = val
        .as_i64()
        .or_else(|| val.as_f64().filter(|f| f.is_finite()).map(|f| f as i64))
    {
        return (n > 0).then_some(if n >= 100_000_000_000 { n / 1000 } else { n });
    }
    let s = val.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        return (n > 0).then_some(if n >= 100_000_000_000 { n / 1000 } else { n });
    }
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp())
        .filter(|ts| *ts > 0)
}

fn parse_pia_fear_greed(data: &Value) -> Option<Value> {
    if data.get("error").is_some_and(|v| !v.is_null()) {
        return None;
    }
    let score = data
        .get("score")
        .and_then(|v| v.as_f64())
        .filter(|s| s.is_finite() && (0.0..=100.0).contains(s))?;
    let ts = data
        .get("updated_at")
        .or_else(|| data.get("date"))
        .or_else(|| data.get("ts"))
        .and_then(parse_timestamp_secs);

    let mut components: Vec<Value> = Vec::new();
    if let Some(arr) = data.get("components").and_then(|c| c.as_array()) {
        for item in arr {
            let Some(name) = item
                .get("name")
                .and_then(|n| n.as_str())
                .map(pretty_component_name)
            else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let Some(val) = item
                .get("score")
                .or_else(|| item.get("val"))
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
            else {
                continue;
            };
            let desc = item
                .get("description")
                .or_else(|| item.get("desc"))
                .and_then(|d| d.as_str())
                .map(str::trim)
                .filter(|d| !d.is_empty());
            if let Some(desc) = desc {
                components.push(json!({ "name": name, "val": val, "desc": desc }));
            } else {
                components.push(json!({ "name": name, "val": val }));
            }
        }
    } else if let Some(obj) = data.get("components").and_then(|c| c.as_object()) {
        for (k, v) in obj {
            let name = pretty_component_name(k);
            if name.is_empty() {
                continue;
            }
            if let Some(val) = v
                .as_f64()
                .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
            {
                components.push(json!({ "name": name, "val": val }));
            }
        }
    }

    Some(json!({
        "score": score,
        "ts": ts,
        "components": components
    }))
}

fn parse_alternative_me(data: &Value) -> Option<Value> {
    let item = data.get("data")?.as_array()?.first()?;
    let score = item
        .get("value")
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str()?.trim().parse::<f64>().ok())
        })
        .filter(|s| s.is_finite() && (0.0..=100.0).contains(s))?;
    let ts = item.get("timestamp").and_then(parse_timestamp_secs)?;
    let classification = item
        .get("value_classification")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Market Sentiment");

    Some(json!({
        "score": score,
        "ts": ts,
        "components": [
            {
                "name": "Crypto Sentiment",
                "val": score,
                "desc": format!("Alternative.me — {classification}")
            }
        ]
    }))
}

pub async fn fetch_feargreed_via_service(action: &str) -> Result<Value, String> {
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/feargreed-service.cjs");
    let node_path = std::env::var_os("ORCA_NODE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("node"));
    let mut cmd = tokio::process::Command::new(node_path);
    cmd.arg(&script).arg(action);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Node runner failed: {e}"))?;
    if output.status.success() {
        let val: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
        Ok(val)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

pub async fn get_market_fear_greed() -> Result<Value, String> {
    let mut pia_fallback: Option<Value> = None;

    if let Ok(client) = crate::pia::get_pia_client() {
        if let Ok(val) = client
            .request::<Value>(
                reqwest::Method::GET,
                "/api/v1/fear-greed/components",
                None,
                None,
            )
            .await
        {
            if let Some(parsed) = parse_pia_fear_greed(&val) {
                let has_components = parsed
                    .get("components")
                    .and_then(|c| c.as_array())
                    .is_some_and(|arr| !arr.is_empty());
                let is_placeholder =
                    parsed.get("score").and_then(|s| s.as_f64()) == Some(50.0) && !has_components;
                if !is_placeholder {
                    return Ok(parsed);
                }
                pia_fallback = Some(parsed);
            }
        }

        if let Ok(val) = client.get_fear_greed().await {
            if let Some(parsed) = parse_pia_fear_greed(&val) {
                let has_components = parsed
                    .get("components")
                    .and_then(|c| c.as_array())
                    .is_some_and(|arr| !arr.is_empty());
                let is_placeholder =
                    parsed.get("score").and_then(|s| s.as_f64()) == Some(50.0) && !has_components;
                if !is_placeholder {
                    return Ok(parsed);
                }
                if pia_fallback.is_none() {
                    pia_fallback = Some(parsed);
                }
            }
        }
    }

    if let Ok(client) = crate::auth::shared_http_client() {
        if let Ok(response) = client
            .get(ALTERNATIVE_ME_URL)
            .header(reqwest::header::ACCEPT, "application/json")
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            if response.status().is_success() {
                if let Ok(json_val) = response.json::<Value>().await {
                    if let Some(parsed) = parse_alternative_me(&json_val) {
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    if let Some(fallback) = pia_fallback {
        return Ok(fallback);
    }

    Err(SOURCE_ERROR.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn forbidden_response_explains_provider_access_without_parsing_the_body() {
        let error = check_market_response(reqwest::StatusCode::FORBIDDEN, Some("application/json"))
            .unwrap_err();
        assert!(error.contains("HTTP 403"));
        assert!(error.contains("FearGreedChart"));
    }

    #[test]
    fn successful_html_is_not_index_data() {
        assert_eq!(
            check_market_response(reqwest::StatusCode::OK, Some("Text/HTML; charset=utf-8")),
            Err(HTML_ERROR)
        );
        assert!(
            check_market_response(reqwest::StatusCode::OK, Some("application/json")).is_ok()
        );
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

    #[test]
    fn parses_pia_components_and_latest_formats_and_rejects_errors() {
        let components_payload = json!({
            "scope": "global",
            "score": 62.5,
            "label": "greed",
            "updated_at": "2026-12-06T01:00:00Z",
            "components": [
                { "name": "momentum", "score": 71.0, "description": "Short-term momentum" },
                { "name": "safe_haven", "score": 48.0, "description": "Treasury spread" },
                { "name": "news_risk", "score": null, "description": "Missing component" }
            ]
        });
        let parsed = parse_pia_fear_greed(&components_payload).expect("valid pia components");
        assert_eq!(parsed["score"], 62.5);
        assert!(parsed["ts"].as_i64().unwrap() > 1_700_000_000);
        let items = parsed["components"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["name"], "Momentum");
        assert_eq!(items[0]["val"], 71.0);
        assert_eq!(items[0]["desc"], "Short-term momentum");
        assert_eq!(items[1]["name"], "Safe Haven");

        let latest_payload = json!({
            "score": 44.0,
            "date": "2026-12-06T00:00:00Z",
            "components": { "momentum": 52.0, "volatility": 36.0 }
        });
        let latest = parse_pia_fear_greed(&latest_payload).expect("valid pia latest");
        assert_eq!(latest["score"], 44.0);
        assert_eq!(latest["components"].as_array().unwrap().len(), 2);

        let err_payload = json!({ "error": "internal server error" });
        assert!(parse_pia_fear_greed(&err_payload).is_none());
    }

    #[test]
    fn parses_alternative_me_payload_and_rejects_invalid_scores() {
        let valid = json!({
            "name": "Fear and Greed Index",
            "data": [{
                "value": "12",
                "value_classification": "Extreme Fear",
                "timestamp": "1796515200"
            }]
        });
        let parsed = parse_alternative_me(&valid).expect("valid alternative.me payload");
        assert_eq!(parsed["score"], 12.0);
        assert_eq!(parsed["ts"], 1796515200);
        assert_eq!(parsed["components"][0]["name"], "Crypto Sentiment");
        assert_eq!(parsed["components"][0]["val"], 12.0);
        assert_eq!(
            parsed["components"][0]["desc"],
            "Alternative.me — Extreme Fear"
        );

        let invalid = json!({
            "data": [{
                "value": "150",
                "value_classification": "Invalid",
                "timestamp": "1796515200"
            }]
        });
        assert!(parse_alternative_me(&invalid).is_none());
    }
}
