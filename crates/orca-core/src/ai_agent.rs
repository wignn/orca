use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{ai_credentials, auth::shared_http_client, EventSink};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AgentProtocol {
    #[default]
    Chat,
    Responses,
}

impl AgentProtocol {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Responses => "responses",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat Completions — compatible providers",
            Self::Responses => "Responses — OpenAI / compatible gateways",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiAgentConfig {
    pub base_url: String,
    pub model: String,
    pub protocol: AgentProtocol,
    pub temperature: f32,
    pub insecure_http_origin: Option<String>,
    pub custom_system_prompt: String,
    #[serde(skip)]
    pub api_key: String,
}

impl Default for AiAgentConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_string(),
            model: "gpt-4.1".to_string(),
            protocol: AgentProtocol::Chat,
            temperature: 0.1,
            insecure_http_origin: None,
            custom_system_prompt: String::new(),
            api_key: String::new(),
        }
    }
}

pub const AI_PROVIDER_PRESETS: [(&str, &str, &str); 5] = [
    ("OpenAI", "https://api.openai.com/v1", "gpt-4.1"),
    ("DeepSeek", "https://api.deepseek.com/v1", "deepseek-chat"),
    (
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "openai/gpt-4.1",
    ),
    (
        "Groq",
        "https://api.groq.com/openai/v1",
        "llama-3.3-70b-versatile",
    ),
    ("Ollama", "http://localhost:11434/v1", "llama3.1"),
];

pub fn load_config_with_keyring(raw_setting_json: Option<&str>) -> (AiAgentConfig, Option<String>) {
    let mut cfg = raw_setting_json
        .and_then(|raw| serde_json::from_str::<AiAgentConfig>(raw).ok())
        .unwrap_or_default();

    let mut keyring_error = None;
    match ai_credentials::load_ai_provider_credentials() {
        Ok(Some(raw_secret)) => {
            if let Ok(val) = serde_json::from_str::<Value>(&raw_secret) {
                if let Some(key) = val.get("apiKey").and_then(Value::as_str) {
                    cfg.api_key = key.to_string();
                }
                if cfg.base_url.trim().is_empty() {
                    if let Some(url) = val.get("baseUrl").and_then(Value::as_str) {
                        cfg.base_url = url.to_string();
                    }
                }
            }
        }
        Ok(None) => {}
        Err(err) => {
            keyring_error = Some(err);
        }
    }
    (cfg, keyring_error)
}

pub fn serialize_config_without_secret(config: &AiAgentConfig) -> Result<String, String> {
    serde_json::to_string(config).map_err(|e| format!("Failed to serialize AI config: {e}"))
}

pub fn persist_keyring_credentials(base_url: &str, api_key: &str) -> Result<(), String> {
    let payload = json!({
        "baseUrl": base_url.trim(),
        "apiKey": api_key.trim(),
    })
    .to_string();
    ai_credentials::save_ai_provider_credentials(payload)
}

pub fn remote_http_origin(base_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(base_url.trim()).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?;
    let is_local = matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    if is_local {
        None
    } else {
        Some(format!("http://{host}{}", url.port().map_or(String::new(), |p| format!(":{p}"))))
    }
}

pub fn provider_endpoint(
    base_url: &str,
    protocol: AgentProtocol,
    insecure_http_origin: Option<&str>,
) -> Result<String, String> {
    let mut url = reqwest::Url::parse(base_url.trim())
        .map_err(|_| "Invalid AI provider API base URL".to_string())?;
    let host = url
        .host_str()
        .ok_or_else(|| "AI provider URL must include a host".to_string())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Endpoint must not contain credentials, query parameters, or fragments".into());
    }
    let is_local = matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    let origin = format!(
        "{}://{}{}",
        url.scheme(),
        host,
        url.port().map_or(String::new(), |p| format!(":{p}"))
    );
    match url.scheme() {
        "https" => {}
        "http" if is_local || insecure_http_origin == Some(origin.as_str()) => {}
        "http" => {
            return Err(
                "Use HTTPS, or explicitly allow unencrypted HTTP for this provider in Settings"
                    .into(),
            )
        }
        _ => return Err("AI provider URL must use HTTPS or HTTP".into()),
    }

    let trimmed_path = url.path().trim_end_matches('/');
    let stripped = trimmed_path
        .strip_suffix("/chat/completions")
        .or_else(|| trimmed_path.strip_suffix("/responses"))
        .unwrap_or(trimmed_path)
        .trim_end_matches('/');
    let suffix = match protocol {
        AgentProtocol::Chat => "/chat/completions",
        AgentProtocol::Responses => "/responses",
    };
    let next_path = if stripped.is_empty() {
        suffix.to_string()
    } else {
        format!("{stripped}{suffix}")
    };
    url.set_path(&next_path);
    Ok(url.to_string())
}

pub fn redact_secret(text: &str, api_key: &str) -> String {
    let key = api_key.trim();
    if key.is_empty() {
        return text.to_string();
    }
    text.replace(key, "[redacted]")
}

pub fn split_thought_and_content(raw: &str) -> (Option<String>, String) {
    let lower = raw.to_ascii_lowercase();
    let mut thoughts = Vec::new();
    let mut visible = String::with_capacity(raw.len());
    let mut cursor = 0usize;

    while cursor < raw.len() {
        let rest_lower = &lower[cursor..];
        let next_open = ["<thought>", "<thinking>", "<think>"]
            .iter()
            .filter_map(|tag| {
                rest_lower.find(tag).map(|idx| {
                    let close_tag = match *tag {
                        "<thought>" => "</thought>",
                        "<thinking>" => "</thinking>",
                        _ => "</think>",
                    };
                    (idx, tag.len(), close_tag)
                })
            })
            .min_by_key(|(idx, _, _)| *idx);

        let Some((rel_idx, open_len, close_tag)) = next_open else {
            visible.push_str(&raw[cursor..]);
            break;
        };

        let open_abs = cursor + rel_idx;
        visible.push_str(&raw[cursor..open_abs]);
        let inner_start = open_abs + open_len;
        if let Some(rel_close) = lower[inner_start..].find(close_tag) {
            let inner_end = inner_start + rel_close;
            let block = raw[inner_start..inner_end].trim();
            if !block.is_empty() {
                thoughts.push(block.to_string());
            }
            cursor = inner_end + close_tag.len();
        } else {
            let block = raw[inner_start..].trim();
            if !block.is_empty() {
                thoughts.push(block.to_string());
            }
            cursor = raw.len();
        }
    }

    let thought = (!thoughts.is_empty()).then(|| thoughts.join("\n\n"));
    (thought, visible.trim().to_string())
}

pub fn parse_provider_body(raw: &str) -> Result<Value, String> {
    let text = raw.trim();
    if let Ok(parsed) = serde_json::from_str::<Value>(text) {
        return Ok(parsed);
    }
    if !text.contains("data:") {
        return Err("Provider returned invalid JSON; check the API endpoint".to_string());
    }

    let mut content = String::new();
    let mut reasoning = String::new();
    let mut finish_reason = "stop".to_string();
    let mut calls: Vec<Value> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let Some(data) = trimmed.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(err) = event.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Provider stream failed");
            return Err(msg.to_string());
        }
        let Some(choice) = event
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
        else {
            continue;
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            finish_reason = reason.to_string();
        }
        let Some(delta) = choice.get("delta").or_else(|| choice.get("message")) else {
            continue;
        };
        if let Some(chunk) = delta.get("content").and_then(Value::as_str) {
            content.push_str(chunk);
        }
        if let Some(chunk) = delta.get("reasoning_content").and_then(Value::as_str) {
            reasoning.push_str(chunk);
        }
        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                while calls.len() <= idx {
                    calls.push(json!({
                        "id": "",
                        "type": "function",
                        "function": { "name": "", "arguments": "" }
                    }));
                }
                if let Some(id) = tc.get("id").and_then(Value::as_str) {
                    calls[idx]["id"] = json!(id);
                }
                if let Some(fname) = tc.pointer("/function/name").and_then(Value::as_str) {
                    let prev = calls[idx]["function"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    calls[idx]["function"]["name"] = json!(format!("{prev}{fname}"));
                }
                if let Some(fargs) = tc.pointer("/function/arguments").and_then(Value::as_str) {
                    let prev = calls[idx]["function"]["arguments"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    calls[idx]["function"]["arguments"] = json!(format!("{prev}{fargs}"));
                }
            }
        }
    }

    let mut message = json!({
        "role": "assistant",
        "content": content,
        "tool_calls": calls,
    });
    if !reasoning.is_empty() {
        message["reasoning_content"] = json!(reasoning);
    }
    Ok(json!({
        "choices": [{
            "finish_reason": finish_reason,
            "message": message
        }]
    }))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarSnapshot {
    pub timestamp_secs: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentToolCallTrace {
    pub id: String,
    pub name: String,
    pub args: Value,
    pub result: Option<Value>,
    pub is_error: bool,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentChatMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub thought: Option<String>,
    pub calls: Vec<AgentToolCallTrace>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AiChartCommand {
    HorizontalLevel {
        price: f64,
        kind: String,
        label: Option<String>,
        timestamp_secs: Option<i64>,
        ray: bool,
        color_hex: Option<String>,
        line_style: Option<String>,
    },
    Trendline {
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        mode: String,
        label: Option<String>,
        color_hex: Option<String>,
        line_style: Option<String>,
    },
    Zone {
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        kind: String,
        label: Option<String>,
        color_hex: Option<String>,
    },
    Fibonacci {
        kind: String,
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        ts3: Option<i64>,
        price3: Option<f64>,
        label: Option<String>,
        color_hex: Option<String>,
    },
    Channel {
        kind: String,
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        ts3: i64,
        price3: f64,
        label: Option<String>,
        color_hex: Option<String>,
    },
    PositionRR {
        side: String,
        entry_ts: i64,
        end_ts: i64,
        entry_price: f64,
        stop_loss: f64,
        take_profit: f64,
        label: Option<String>,
    },
    Pattern {
        pattern: String,
        points: Vec<(i64, f64)>,
        label: Option<String>,
        color_hex: Option<String>,
    },
    VolumeAnchor {
        kind: String,
        ts1: i64,
        price1: f64,
        ts2: Option<i64>,
        price2: Option<f64>,
        label: Option<String>,
    },
    Annotation {
        kind: String,
        ts: i64,
        price: f64,
        text: Option<String>,
        target_ts: Option<i64>,
        target_price: Option<f64>,
        color_hex: Option<String>,
    },
    ManageIndicator {
        action: String,
        name: String,
    },
    ClearAiDrawings,
    RunPiaScript {
        script: String,
        initial_capital: f64,
    },
}

#[derive(Debug, Clone)]
pub struct AgentTurnContext {
    pub symbol: String,
    pub timeframe: String,
    pub bars: Vec<BarSnapshot>,
    pub tick_price: Option<f64>,
    pub bid_ask: Option<(f64, f64)>,
    pub orderbook_summary: Option<Value>,
    pub news_headlines: Vec<String>,
    pub fear_greed: Option<(f64, String)>,
    pub us_liquidity: Option<Value>,
    pub active_indicators: Vec<String>,
    pub available_indicators: Vec<String>,
    pub drawings_summary: Vec<Value>,
    pub symbols_sample: Vec<String>,
}

fn calculate_ema_series(values: &[f64], period: usize) -> Vec<f64> {
    if values.is_empty() || period == 0 {
        return Vec::new();
    }
    let k = 2.0 / (period as f64 + 1.0);
    let mut out = Vec::with_capacity(values.len());
    out.push(values[0]);
    for &v in &values[1..] {
        let prev = *out.last().unwrap_or(&v);
        out.push(v * k + prev * (1.0 - k));
    }
    out
}

fn calculate_rsi(closes: &[f64], period: usize) -> Option<f64> {
    if closes.len() <= period || period == 0 {
        return None;
    }
    let mut gains = 0.0;
    let mut losses = 0.0;
    for i in 1..=period {
        let diff = closes[i] - closes[i - 1];
        if diff >= 0.0 {
            gains += diff;
        } else {
            losses -= diff;
        }
    }
    let mut avg_gain = gains / period as f64;
    let mut avg_loss = losses / period as f64;
    for i in (period + 1)..closes.len() {
        let diff = closes[i] - closes[i - 1];
        if diff >= 0.0 {
            avg_gain = (avg_gain * (period - 1) as f64 + diff) / period as f64;
            avg_loss = (avg_loss * (period - 1) as f64) / period as f64;
        } else {
            avg_gain = (avg_gain * (period - 1) as f64) / period as f64;
            avg_loss = (avg_loss * (period - 1) as f64 - diff) / period as f64;
        }
    }
    if avg_loss <= 1e-12 {
        return Some(100.0);
    }
    let rs = avg_gain / avg_loss;
    Some(((100.0 - 100.0 / (1.0 + rs)) * 100.0).round() / 100.0)
}

fn calculate_atr(bars: &[BarSnapshot], period: usize) -> Option<f64> {
    if bars.len() < 2 || period == 0 {
        return None;
    }
    let mut trs = Vec::with_capacity(bars.len() - 1);
    for i in 1..bars.len() {
        let hl = (bars[i].high - bars[i].low).abs();
        let hc = (bars[i].high - bars[i - 1].close).abs();
        let lc = (bars[i].low - bars[i - 1].close).abs();
        trs.push(hl.max(hc).max(lc));
    }
    let start = trs.len().saturating_sub(period);
    let slice = &trs[start..];
    (!slice.is_empty()).then(|| slice.iter().sum::<f64>() / slice.len() as f64)
}

pub fn compute_technical_analysis(
    bars: &[BarSnapshot],
    symbol: &str,
    timeframe: &str,
    lookback: usize,
) -> Value {
    let take_n = lookback.clamp(20, 500);
    let start = bars.len().saturating_sub(take_n);
    let slice = &bars[start..];
    if slice.is_empty() {
        return json!({
            "available": false,
            "symbol": symbol,
            "timeframe": timeframe,
            "error": "No OHLCV bars loaded for this instrument",
        });
    }

    let closes: Vec<f64> = slice.iter().map(|b| b.close).collect();
    let current = slice.last().expect("non-empty bars");
    let current_price = current.close;

    let ema20_arr = calculate_ema_series(&closes, 20);
    let ema50_arr = calculate_ema_series(&closes, 50);
    let ema200_arr = calculate_ema_series(&closes, 200);
    let ema20 = ema20_arr.last().copied();
    let ema50 = ema50_arr.last().copied();
    let ema200 = (slice.len() >= 100).then(|| ema200_arr.last().copied()).flatten();
    let rsi14 = calculate_rsi(&closes, 14);
    let atr14 = calculate_atr(slice, 14).unwrap_or_else(|| (current.high - current.low).abs().max(current_price * 0.002));

    // Bollinger Bands (20, 2.0)
    let bb = if slice.len() >= 20 {
        let win = &closes[closes.len() - 20..];
        let basis = win.iter().sum::<f64>() / 20.0;
        let var = win.iter().map(|c| (c - basis).powi(2)).sum::<f64>() / 20.0;
        let stdev = var.sqrt();
        let upper = basis + 2.0 * stdev;
        let lower = basis - 2.0 * stdev;
        let width_pct = if basis > 0.0 {
            ((upper - lower) / basis) * 100.0
        } else {
            0.0
        };
        json!({ "basis": basis, "upper": upper, "lower": lower, "bandwidthPct": width_pct })
    } else {
        Value::Null
    };

    // Anchored Window VWAP (last 48 bars or full slice if smaller)
    let vwap_start = slice.len().saturating_sub(48);
    let vwap_slice = &slice[vwap_start..];
    let mut pv = 0.0;
    let mut vol_sum = 0.0;
    let mut tp_vals = Vec::with_capacity(vwap_slice.len());
    for b in vwap_slice {
        let tp = (b.high + b.low + b.close) / 3.0;
        let v = if b.volume > 0.0 { b.volume } else { 1.0 };
        pv += tp * v;
        vol_sum += v;
        tp_vals.push((tp, v));
    }
    let vwap = if vol_sum > 0.0 { pv / vol_sum } else { current_price };
    let vwap_var = if vol_sum > 0.0 {
        tp_vals
            .iter()
            .map(|(tp, v)| (tp - vwap).powi(2) * v)
            .sum::<f64>()
            / vol_sum
    } else {
        0.0
    };
    let vwap_sd = vwap_var.sqrt();

    // 3-bar left/right fractal Swing Highs & Lows
    let mut swing_highs: Vec<(usize, i64, f64)> = Vec::new();
    let mut swing_lows: Vec<(usize, i64, f64)> = Vec::new();
    let lr = 3usize;
    if slice.len() > lr * 2 {
        for i in lr..(slice.len() - lr) {
            let hi = slice[i].high;
            let lo = slice[i].low;
            let is_hi = (1..=lr).all(|j| slice[i - j].high <= hi && slice[i + j].high < hi);
            let is_lo = (1..=lr).all(|j| slice[i - j].low >= lo && slice[i + j].low > lo);
            if is_hi {
                swing_highs.push((i, slice[i].timestamp_secs, hi));
            }
            if is_lo {
                swing_lows.push((i, slice[i].timestamp_secs, lo));
            }
        }
    }

    // Dealing range & Premium / Discount
    let range_high = slice
        .iter()
        .map(|b| b.high)
        .fold(f64::NEG_INFINITY, f64::max);
    let range_low = slice.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
    let equilibrium = (range_high + range_low) * 0.5;
    let range_span = (range_high - range_low).max(1e-9);
    let range_pos_pct = ((current_price - range_low) / range_span) * 100.0;
    let zone_location = if current_price >= equilibrium {
        "PREMIUM"
    } else {
        "DISCOUNT"
    };

    // Market Structure (HH/HL vs LH/LL + BOS/CHoCH)
    let trend = match (
        swing_highs.iter().rev().take(2).collect::<Vec<_>>().as_slice(),
        swing_lows.iter().rev().take(2).collect::<Vec<_>>().as_slice(),
    ) {
        ([h2, h1], [l2, l1]) => {
            if h2.2 > h1.2 && l2.2 > l1.2 {
                "BULLISH"
            } else if h2.2 < h1.2 && l2.2 < l1.2 {
                "BEARISH"
            } else if let (Some(e20), Some(e50)) = (ema20, ema50) {
                if current_price > e20 && e20 > e50 {
                    "BULLISH"
                } else if current_price < e20 && e20 < e50 {
                    "BEARISH"
                } else {
                    "RANGING"
                }
            } else {
                "RANGING"
            }
        }
        _ => match (ema20, ema50) {
            (Some(e20), Some(e50)) if current_price > e20 && e20 > e50 => "BULLISH",
            (Some(e20), Some(e50)) if current_price < e20 && e20 < e50 => "BEARISH",
            _ => "RANGING",
        },
    };

    let mut structure_events = Vec::new();
    if let Some((_, ts, price)) = swing_highs.last().copied() {
        let broken = current_price > price;
        structure_events.push(json!({
            "label": if broken && trend == "BEARISH" { "CHoCH_UP" } else if broken { "BOS_UP" } else { "SWING_HIGH" },
            "price": price,
            "timestamp": ts,
            "broken": broken
        }));
    }
    if let Some((_, ts, price)) = swing_lows.last().copied() {
        let broken = current_price < price;
        structure_events.push(json!({
            "label": if broken && trend == "BULLISH" { "CHoCH_DOWN" } else if broken { "BOS_DOWN" } else { "SWING_LOW" },
            "price": price,
            "timestamp": ts,
            "broken": broken
        }));
    }

    // Unmitigated Fair Value Gaps (FVG) & Institutional Order Blocks (OB)
    let mut fvgs = Vec::new();
    let mut order_blocks = Vec::new();
    if slice.len() >= 4 {
        for i in 2..slice.len() {
            // Bullish FVG: bar[i].low > bar[i-2].high
            if slice[i].low > slice[i - 2].high {
                let top = slice[i].low;
                let bottom = slice[i - 2].high;
                let gap = top - bottom;
                let mitigated = slice[(i + 1)..].iter().any(|b| b.low <= bottom);
                if gap >= atr14 * 0.15 && !mitigated {
                    fvgs.push(json!({
                        "type": "bullish_fvg",
                        "timestamp": slice[i - 1].timestamp_secs,
                        "upper": top,
                        "lower": bottom,
                    }));
                }
            }
            // Bearish FVG: bar[i].high < bar[i-2].low
            if slice[i].high < slice[i - 2].low {
                let top = slice[i - 2].low;
                let bottom = slice[i].high;
                let gap = top - bottom;
                let mitigated = slice[(i + 1)..].iter().any(|b| b.high >= top);
                if gap >= atr14 * 0.15 && !mitigated {
                    fvgs.push(json!({
                        "type": "bearish_fvg",
                        "timestamp": slice[i - 1].timestamp_secs,
                        "upper": top,
                        "lower": bottom,
                    }));
                }
            }

            // Displacement Order Blocks
            let disp = &slice[i];
            let prev = &slice[i - 1];
            let body = (disp.close - disp.open).abs();
            if body >= atr14 * 1.1 {
                if disp.close > disp.open && prev.close < prev.open {
                    let invalidated = slice[(i + 1)..].iter().any(|b| b.close < prev.low);
                    if !invalidated {
                        order_blocks.push(json!({
                            "type": "order_block_bull",
                            "timestamp": prev.timestamp_secs,
                            "upper": prev.high.max(prev.open),
                            "lower": prev.low,
                        }));
                    }
                } else if disp.close < disp.open && prev.close > prev.open {
                    let invalidated = slice[(i + 1)..].iter().any(|b| b.close > prev.high);
                    if !invalidated {
                        order_blocks.push(json!({
                            "type": "order_block_bear",
                            "timestamp": prev.timestamp_secs,
                            "upper": prev.high,
                            "lower": prev.low.min(prev.open),
                        }));
                    }
                }
            }
        }
    }

    // Equal Highs / Equal Lows liquidity pools
    let tol = atr14 * 0.2;
    let mut bsl_pools = Vec::new();
    for i in 0..swing_highs.len() {
        for j in (i + 1)..swing_highs.len() {
            if (swing_highs[i].2 - swing_highs[j].2).abs() <= tol {
                bsl_pools.push(json!({
                    "price": (swing_highs[i].2 + swing_highs[j].2) * 0.5,
                    "ts1": swing_highs[i].1,
                    "ts2": swing_highs[j].1,
                }));
            }
        }
    }
    let mut ssl_pools = Vec::new();
    for i in 0..swing_lows.len() {
        for j in (i + 1)..swing_lows.len() {
            if (swing_lows[i].2 - swing_lows[j].2).abs() <= tol {
                ssl_pools.push(json!({
                    "price": (swing_lows[i].2 + swing_lows[j].2) * 0.5,
                    "ts1": swing_lows[i].1,
                    "ts2": swing_lows[j].1,
                }));
            }
        }
    }

    let interval_secs = if slice.len() >= 2 {
        (slice[slice.len() - 1].timestamp_secs - slice[slice.len() - 2].timestamp_secs).max(60)
    } else {
        300
    };
    let latest_ts = current.timestamp_secs;
    let recent_start = slice.len().saturating_sub(24);
    let recent_candles: Vec<Value> = slice[recent_start..]
        .iter()
        .map(|b| {
            json!({
                "ts": b.timestamp_secs,
                "o": b.open,
                "h": b.high,
                "l": b.low,
                "c": b.close,
                "v": b.volume,
            })
        })
        .collect();

    json!({
        "available": true,
        "symbol": symbol,
        "timeframe": timeframe,
        "candleCount": slice.len(),
        "barIntervalSecs": interval_secs,
        "oldestTimestamp": slice.first().map(|b| b.timestamp_secs),
        "latestTimestamp": latest_ts,
        "suggestedFutureEndTs": latest_ts + interval_secs * 18,
        "currentPrice": current_price,
        "trend": trend,
        "indicators": {
            "ema20": ema20,
            "ema50": ema50,
            "ema200": ema200,
            "rsi14": rsi14,
            "atr14": atr14,
            "bollingerBands": bb,
            "vwap": {
                "basis": vwap,
                "upper1sd": vwap + vwap_sd,
                "lower1sd": vwap - vwap_sd,
                "anchorTs": vwap_slice.first().map(|b| b.timestamp_secs),
            }
        },
        "dealingRange": {
            "high": range_high,
            "low": range_low,
            "equilibrium50": equilibrium,
            "fib618Discount": range_high - range_span * 0.618,
            "fib786Discount": range_high - range_span * 0.786,
            "fib618Premium": range_low + range_span * 0.618,
            "fib786Premium": range_low + range_span * 0.786,
            "zoneLocation": zone_location,
            "rangePositionPct": (range_pos_pct * 10.0).round() / 10.0,
        },
        "swingHighs": swing_highs.iter().rev().take(10).rev().map(|(_, ts, p)| json!({"timestamp": ts, "price": p})).collect::<Vec<_>>(),
        "swingLows": swing_lows.iter().rev().take(10).rev().map(|(_, ts, p)| json!({"timestamp": ts, "price": p})).collect::<Vec<_>>(),
        "structureEvents": structure_events,
        "fairValueGaps": fvgs.into_iter().rev().take(5).rev().collect::<Vec<_>>(),
        "orderBlocks": order_blocks.into_iter().rev().take(5).rev().collect::<Vec<_>>(),
        "liquidityPools": {
            "bsl": bsl_pools.into_iter().rev().take(4).rev().collect::<Vec<_>>(),
            "ssl": ssl_pools.into_iter().rev().take(4).rev().collect::<Vec<_>>(),
        },
        "recentCandles": recent_candles,
    })
}

pub fn ai_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_market_snapshot",
            "description": "Read live price, best bid/ask, spread, and orderbook imbalance for the active instrument.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "description": "Active ticker symbol" }
                },
                "required": ["symbol"]
            }
        }),
        json!({
            "name": "compute_technical_analysis",
            "description": "Compute OHLCV technical structure: EMA(20/50/200), RSI(14), ATR(14), Bollinger Bands, VWAP, 3-bar swing highs/lows with exact UNIX timestamps, BOS/CHoCH, Fair Value Gaps (FVG), Order Blocks (OB), EQH/EQL liquidity pools, dealing range Premium/Discount levels, and last 24 candles.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "lookback": { "type": "integer", "description": "Number of recent bars to analyze (20..500, default 180)" }
                }
            }
        }),
        json!({
            "name": "get_news_and_macro_context",
            "description": "Read recent market news headlines, Crypto Fear & Greed sentiment, and US net liquidity telemetry currently loaded in the terminal.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "get_chart_state",
            "description": "Inspect active non-volume studies, available indicator names, and current chart drawings (including AI overlays vs user drawings).",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "clear_ai_drawings",
            "description": "Remove previously plotted ORCA AI drawings on the active chart while preserving all manual user drawings.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "draw_horizontal_level",
            "description": "Plot a horizontal Support, Resistance, Pivot, BOS, CHoCH, or Liquidity Pool line on the chart.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "price": { "type": "number", "description": "Price level" },
                    "kind": { "type": "string", "enum": ["support", "resistance", "pivot", "liquidity", "structure"], "description": "Semantic role of the level" },
                    "label": { "type": "string", "description": "Short desk label e.g. 'PDH / BSL' or 'BOS 95,400'" },
                    "timestamp": { "type": "integer", "description": "Anchor UNIX seconds timestamp when ray=true (optional)" },
                    "ray": { "type": "boolean", "description": "True to draw a HorizontalRay rightward from timestamp; false for full-width HorizontalLine" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" },
                    "lineStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"], "description": "Line stroke pattern" }
                },
                "required": ["price", "kind"]
            }
        }),
        json!({
            "name": "draw_trendline",
            "description": "Plot a TrendLine, Ray, or ExtendedLine connecting two exact bar timestamps and prices.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ts1": { "type": "integer", "description": "Start bar UNIX seconds" },
                    "price1": { "type": "number", "description": "Start anchor price" },
                    "ts2": { "type": "integer", "description": "End bar UNIX seconds (must differ from ts1)" },
                    "price2": { "type": "number", "description": "End anchor price" },
                    "mode": { "type": "string", "enum": ["segment", "ray", "extended"], "description": "Line extension mode" },
                    "label": { "type": "string", "description": "Short label" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" },
                    "lineStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"] }
                },
                "required": ["ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_zone",
            "description": "Plot a translucent institutional box on the chart for Demand, Supply, Order Block (OB), Fair Value Gap (FVG), Breaker, or Dealing Range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ts1": { "type": "integer", "description": "Start UNIX seconds" },
                    "price1": { "type": "number", "description": "First price bound" },
                    "ts2": { "type": "integer", "description": "End UNIX seconds (can use suggestedFutureEndTs; must differ from ts1)" },
                    "price2": { "type": "number", "description": "Second price bound" },
                    "kind": { "type": "string", "enum": ["demand", "supply", "order_block_bull", "order_block_bear", "fvg_bull", "fvg_bear", "breaker", "range"] },
                    "label": { "type": "string", "description": "Zone label e.g. '1H Bull OB' or 'Bear FVG'" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" }
                },
                "required": ["ts1", "price1", "ts2", "price2", "kind"]
            }
        }),
        json!({
            "name": "draw_fibonacci",
            "description": "Plot Fibonacci Retracement (2 anchors: swing start to swing end) or Trend-Based Fibonacci Extension (3 anchors).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["retracement", "extension"] },
                    "ts1": { "type": "integer", "description": "Anchor 1 UNIX seconds" },
                    "price1": { "type": "number", "description": "Anchor 1 price" },
                    "ts2": { "type": "integer", "description": "Anchor 2 UNIX seconds" },
                    "price2": { "type": "number", "description": "Anchor 2 price" },
                    "ts3": { "type": "integer", "description": "Anchor 3 UNIX seconds (required for extension)" },
                    "price3": { "type": "number", "description": "Anchor 3 price (required for extension)" },
                    "label": { "type": "string", "description": "Optional label" },
                    "color": { "type": "string", "description": "Optional hex #RRGGBB" }
                },
                "required": ["kind", "ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_channel",
            "description": "Plot a 3-point Parallel Channel, Andrews Pitchfork, or 2-point Linear Regression Trend channel.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["parallel", "pitchfork", "regression"] },
                    "ts1": { "type": "integer" },
                    "price1": { "type": "number" },
                    "ts2": { "type": "integer" },
                    "price2": { "type": "number" },
                    "ts3": { "type": "integer", "description": "3rd channel/pitchfork width anchor UNIX seconds (required for parallel & pitchfork)" },
                    "price3": { "type": "number", "description": "3rd anchor price" },
                    "label": { "type": "string" },
                    "color": { "type": "string" }
                },
                "required": ["kind", "ts1", "price1", "ts2", "price2"]
            }
        }),
        json!({
            "name": "draw_position_rr",
            "description": "Plot a visual Long or Short Risk:Reward trade projection box (Entry, Take Profit, Stop Loss) on the chart.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "side": { "type": "string", "enum": ["long", "short"] },
                    "entryTs": { "type": "integer", "description": "Entry UNIX seconds (usually latestTimestamp)" },
                    "endTs": { "type": "integer", "description": "Right edge UNIX seconds (usually suggestedFutureEndTs; must > entryTs)" },
                    "entryPrice": { "type": "number" },
                    "stopLoss": { "type": "number" },
                    "takeProfit": { "type": "number" },
                    "label": { "type": "string" }
                },
                "required": ["side", "entryTs", "endTs", "entryPrice", "stopLoss", "takeProfit"]
            }
        }),
        json!({
            "name": "draw_pattern",
            "description": "Plot multi-point geometric or Elliott Wave structures: abcd (4 pts), xabcd (5 pts), elliott_correction (4 pts: start,A,B,C), elliott_impulse (6 pts: start,1,2,3,4,5), head_and_shoulders (7 pts), triangle (7 pts).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "enum": ["abcd", "xabcd", "elliott_correction", "elliott_impulse", "head_and_shoulders", "triangle"] },
                    "points": {
                        "type": "array",
                        "description": "Ordered anchor points [{ \"ts\": unix_seconds, \"price\": number }]",
                        "items": { "type": "object" }
                    },
                    "label": { "type": "string" },
                    "color": { "type": "string" }
                },
                "required": ["pattern", "points"]
            }
        }),
        json!({
            "name": "draw_volume_anchor",
            "description": "Plot Anchored VWAP from a pivot bar (ts1, price1) or Fixed-Range Volume Profile between two bars (ts1..ts2).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["anchored_vwap", "fixed_range_vp"] },
                    "ts1": { "type": "integer" },
                    "price1": { "type": "number" },
                    "ts2": { "type": "integer", "description": "Required for fixed_range_vp" },
                    "price2": { "type": "number", "description": "Required for fixed_range_vp" },
                    "label": { "type": "string" }
                },
                "required": ["kind", "ts1", "price1"]
            }
        }),
        json!({
            "name": "draw_annotation",
            "description": "Plot a crisp chart annotation: callout, text note, directional arrow, arrow_up/arrow_down pivot marker, or vertical_line session marker.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["text", "callout", "arrow", "arrow_up", "arrow_down", "vertical_line"] },
                    "ts": { "type": "integer" },
                    "price": { "type": "number" },
                    "text": { "type": "string", "description": "Concise uppercase/technical note (required for text/callout)" },
                    "targetTs": { "type": "integer", "description": "End UNIX seconds for 2-point arrow/callout" },
                    "targetPrice": { "type": "number", "description": "End price for 2-point arrow/callout" },
                    "color": { "type": "string" }
                },
                "required": ["kind", "ts", "price"]
            }
        }),
        json!({
            "name": "manage_indicator",
            "description": "Add or remove a built-in technical indicator on the active F2 chart (check get_chart_state for exact available names).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["add", "remove"] },
                    "name": { "type": "string", "description": "Exact indicator name e.g. 'EMA', 'RSI', 'MACD', 'VWAP', 'BB'" }
                },
                "required": ["action", "name"]
            }
        }),
        json!({
            "name": "run_piascript_backtest",
            "description": "Compile and apply a custom PiaScript strategy onto the active chart when explicitly requested to test or script a quantitative rule.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Valid PiaScript DSL source" },
                    "initialCapital": { "type": "number", "description": "Initial capital USD (default 10000)" }
                },
                "required": ["script"]
            }
        }),
    ]
}

pub fn build_institutional_system_prompt(
    ctx: &AgentTurnContext,
    committee_mode: bool,
    custom_addendum: &str,
) -> String {
    let mut prompt = format!(
        "ROLE & MANDATE:\n\
You are ORCA Alpha Quant & Technical Desk operating inside the native ORCA Enterprise terminal.\n\
Active chart: {symbol} · Timeframe: {tf} · Loaded bars: {bar_count}.\n\
Your responsibility is empirical market structure diagnostics, technical level synthesis, and precision programmatic chart annotation.\n\
\n\
LANGUAGE & REGISTER:\n\
- Match the user's language strictly (Indonesian for Indonesian prompts, English for English prompts).\n\
- Write in tight institutional desk-memo prose.\n\
- NEVER open with filler greetings, praise, meta-commentary, emojis, hype adjectives ('game-changer', 'massive', 'huge', 'to the moon'), or generic financial-advice disclaimers.\n\
- State facts, coordinates, ratios, and explicit invalidation thresholds.\n\
\n\
EVIDENCE & GROUNDING PROTOCOL:\n\
- Before citing ANY price, indicator, trend state, or placing ANY chart drawing, call `compute_technical_analysis` and (when relevant) `get_market_snapshot` / `get_news_and_macro_context`.\n\
- Batch independent tool calls in the same round (e.g. fetch technical analysis and market snapshot together, then batch chart overlays together) and never repeat an identical read-only call with the same arguments.\n\
- Every price, timestamp, indicator reading, and structural level MUST come directly from observed tool outputs. Never invent, extrapolate, or guess prices.\n\
- Clearly distinguish observed market structure from conditional forward scenarios.\n\
\n\
INSTITUTIONAL TECHNICAL METHODOLOGY:\n\
1. Market Structure: Track swing sequences (HH/HL vs LH/LL), Break of Structure (BOS), Change of Character (CHoCH), and Dealing Range Premium (>=50%) vs Discount (<50%).\n\
2. Liquidity & Order Flow: Map Buy-Side Liquidity (BSL / EQH), Sell-Side Liquidity (SSL / EQL), unmitigated Fair Value Gaps (FVG), displacement Order Blocks (OB), and Anchored VWAP / Fixed-Range Volume Profile POC.\n\
3. Volatility & Execution Calibration: Measure ATR(14) expansion/compression and Bollinger bandwidth. Calibrate stop invalidation outside structural swing points + ATR buffer.\n\
\n\
DRAWING PRECISION RULES:\n\
- Default behavior: only plot drawings when the user asks to map, mark, analyze the chart visually, plot setups/levels, or issue drawing instructions ('gambar', 'plot', 'petakan', 'tandai', 'draw', 'map', 'setup'). If the user explicitly asks NOT to draw ('jangan gambar', 'tanpa overlay', 'read-only'), do NOT call drawing/indicator tools.\n\
- When executing a full technical map, call `clear_ai_drawings` first so stale AI overlays do not clutter the canvas. Manual user drawings are always preserved.\n\
- Anchor every coordinate strictly to UNIX timestamps and prices returned by `compute_technical_analysis` (`swingHighs`, `swingLows`, `fairValueGaps`, `orderBlocks`, `recentCandles`, `latestTimestamp`, `suggestedFutureEndTs`).\n\
- Never dump 25+ overlapping objects on screen. Select the highest-signal 4 to 10 non-overlapping overlays (e.g. primary trendline/channel, 2-3 key S/R or liquidity levels, 1-2 active OB/FVG zones, optional Fib retracement, and a Position R:R projection if a tactical setup is requested).\n\
- Validate Position R:R geometry strictly: LONG requires `stopLoss < entryPrice < takeProfit`; SHORT requires `takeProfit < entryPrice < stopLoss`; `endTs > entryTs`.\n\
- Use semantic institutional palette defaults when specifying hex colors: `#22c55e` (bull/demand/support), `#ef4444` (bear/supply/resistance), `#ff9e32` (Fib/structure/pivot), `#38bdf8` (VWAP/trend/channel).\n\
\n\
OUTPUT FORMAT (ADAPTIVE TO REQUEST):\n\
- Lead immediately with the core structural verdict.\n\
- Organize multi-part technical responses cleanly with concise uppercase sections:\n\
  REGIME & STRUCTURE · KEY LEVELS & CONFLUENCE · SCENARIOS & INVALIDATION · PLOTTED OVERLAYS (only when overlays were drawn).\n\
- Never print raw JSON tool payloads or `<think>` tags.",
        symbol = ctx.symbol,
        tf = ctx.timeframe,
        bar_count = ctx.bars.len(),
    );

    if committee_mode {
        prompt.push_str(
            "\n\nCOMMITTEE DEEP REVIEW ENABLED:\n\
- Cross-check higher-confluence indicators (VWAP, BB volatility, RSI divergence, orderbook imbalance, macro/news catalysts) before concluding.\n\
- Include an explicit ADVERSARIAL RISK / INVALIDATION check stating the exact price level and condition that falsifies the primary thesis.",
        );
    }

    let extra = custom_addendum.trim();
    if !extra.is_empty() {
        prompt.push_str("\n\nDESK CUSTOM DIRECTIVES:\n");
        prompt.push_str(extra);
    }

    prompt
}

fn parse_i64(val: Option<&Value>, name: &str) -> Result<i64, String> {
    let v = val.ok_or_else(|| format!("Missing required integer field `{name}`"))?;
    if let Some(n) = v.as_i64() {
        Ok(n)
    } else if let Some(f) = v.as_f64().filter(|x| x.is_finite()) {
        Ok(f.round() as i64)
    } else {
        Err(format!("Field `{name}` must be a UNIX timestamp integer"))
    }
}

fn parse_f64_pos(val: Option<&Value>, name: &str) -> Result<f64, String> {
    let v = val.ok_or_else(|| format!("Missing required number field `{name}`"))?;
    let n = v
        .as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .ok_or_else(|| format!("Field `{name}` must be a number"))?;
    if !n.is_finite() || n <= 0.0 {
        return Err(format!("Field `{name}` must be positive and finite"));
    }
    Ok(n)
}

fn opt_str(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn prompt_blocks_drawings(prompt: &str) -> bool {
    let lower = prompt.to_ascii_lowercase();
    lower.contains("jangan gambar")
        || lower.contains("jangan di gambar")
        || lower.contains("tanpa gambar")
        || lower.contains("tanpa overlay")
        || lower.contains("do not draw")
        || lower.contains("don't draw")
        || lower.contains("without drawing")
        || lower.contains("read-only")
}

fn execute_local_tool(
    name: &str,
    args: &Value,
    ctx: &mut AgentTurnContext,
    user_prompt: &str,
    run_id: u64,
    events: &EventSink,
) -> Result<Value, String> {
    let drawing_blocked = prompt_blocks_drawings(user_prompt);
    if drawing_blocked
        && (name.starts_with("draw_")
            || matches!(
                name,
                "clear_ai_drawings" | "manage_indicator" | "run_piascript_backtest"
            ))
    {
        return Err("Chart modifications disabled because the prompt requested read-only analysis.".into());
    }

    match name {
        "get_market_snapshot" => {
            let sym = opt_str(args.get("symbol")).unwrap_or_else(|| ctx.symbol.clone());
            let last_bar = ctx.bars.last();
            let price = ctx.tick_price.or_else(|| last_bar.map(|b| b.close));
            Ok(json!({
                "symbol": sym,
                "timeframe": ctx.timeframe,
                "price": price,
                "bidAsk": ctx.bid_ask.map(|(b, a)| json!({"bid": b, "ask": a, "spread": (a - b).abs()})),
                "orderbook": ctx.orderbook_summary,
                "latestCandleTs": last_bar.map(|b| b.timestamp_secs),
                "available": price.is_some(),
            }))
        }
        "compute_technical_analysis" => {
            let lookback = args
                .get("lookback")
                .and_then(Value::as_u64)
                .unwrap_or(180) as usize;
            Ok(compute_technical_analysis(
                &ctx.bars,
                &ctx.symbol,
                &ctx.timeframe,
                lookback,
            ))
        }
        "get_news_and_macro_context" => Ok(json!({
            "symbol": ctx.symbol,
            "headlines": ctx.news_headlines,
            "fearGreed": ctx.fear_greed.as_ref().map(|(score, lbl)| json!({"score": score, "label": lbl})),
            "usLiquidity": ctx.us_liquidity,
        })),
        "get_chart_state" => Ok(json!({
            "symbol": ctx.symbol,
            "timeframe": ctx.timeframe,
            "activeIndicators": ctx.active_indicators,
            "availableIndicators": ctx.available_indicators,
            "drawings": ctx.drawings_summary,
        })),
        "clear_ai_drawings" => {
            ctx.drawings_summary
                .retain(|d| d.get("group").and_then(Value::as_str) != Some("orca_ai"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::ClearAiDrawings,
            });
            Ok(json!({ "clearedGroup": "orca_ai", "ok": true }))
        }
        "draw_horizontal_level" => {
            let price = parse_f64_pos(args.get("price"), "price")?;
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "pivot".to_string());
            let label = opt_str(args.get("label"));
            let timestamp_secs = args.get("timestamp").and_then(Value::as_i64);
            let ray = args.get("ray").and_then(Value::as_bool).unwrap_or(false);
            let color_hex = opt_str(args.get("color"));
            let line_style = opt_str(args.get("lineStyle"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::HorizontalLevel {
                    price,
                    kind: kind.clone(),
                    label: label.clone(),
                    timestamp_secs,
                    ray,
                    color_hex,
                    line_style,
                },
            });
            Ok(json!({ "plotted": "horizontal_level", "price": price, "kind": kind, "label": label }))
        }
        "draw_trendline" => {
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            if ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
            let mode = opt_str(args.get("mode")).unwrap_or_else(|| "segment".to_string());
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            let line_style = opt_str(args.get("lineStyle"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::Trendline {
                    ts1,
                    price1,
                    ts2,
                    price2,
                    mode: mode.clone(),
                    label: label.clone(),
                    color_hex,
                    line_style,
                },
            });
            Ok(json!({ "plotted": "trendline", "mode": mode, "label": label }))
        }
        "draw_zone" => {
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            if ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "demand".to_string());
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::Zone {
                    ts1,
                    price1,
                    ts2,
                    price2,
                    kind: kind.clone(),
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "zone", "kind": kind, "label": label }))
        }
        "draw_fibonacci" => {
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "retracement".to_string());
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            if ts1 == ts2 {
                return Err("ts1 and ts2 must be distinct timestamps".into());
            }
            let ts3 = if kind == "extension" {
                Some(parse_i64(args.get("ts3"), "ts3")?)
            } else {
                args.get("ts3").and_then(Value::as_i64)
            };
            let price3 = if kind == "extension" {
                Some(parse_f64_pos(args.get("price3"), "price3")?)
            } else {
                args.get("price3").and_then(Value::as_f64)
            };
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::Fibonacci {
                    kind: kind.clone(),
                    ts1,
                    price1,
                    ts2,
                    price2,
                    ts3,
                    price3,
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "fibonacci", "kind": kind, "label": label }))
        }
        "draw_channel" => {
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "parallel".to_string());
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = parse_i64(args.get("ts2"), "ts2")?;
            let price2 = parse_f64_pos(args.get("price2"), "price2")?;
            let ts3 = if kind == "regression" {
                ts2
            } else {
                parse_i64(args.get("ts3"), "ts3")?
            };
            let price3 = if kind == "regression" {
                price2
            } else {
                parse_f64_pos(args.get("price3"), "price3")?
            };
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::Channel {
                    kind: kind.clone(),
                    ts1,
                    price1,
                    ts2,
                    price2,
                    ts3,
                    price3,
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "channel", "kind": kind, "label": label }))
        }
        "draw_position_rr" => {
            let side = opt_str(args.get("side")).unwrap_or_else(|| "long".to_string());
            let entry_ts = parse_i64(args.get("entryTs"), "entryTs")?;
            let end_ts = parse_i64(args.get("endTs"), "endTs")?;
            if end_ts <= entry_ts {
                return Err("endTs must be strictly after entryTs".into());
            }
            let entry_price = parse_f64_pos(args.get("entryPrice"), "entryPrice")?;
            let stop_loss = parse_f64_pos(args.get("stopLoss"), "stopLoss")?;
            let take_profit = parse_f64_pos(args.get("takeProfit"), "takeProfit")?;
            let valid = if side.eq_ignore_ascii_case("short") {
                take_profit < entry_price && entry_price < stop_loss
            } else {
                stop_loss < entry_price && entry_price < take_profit
            };
            if !valid {
                return Err(format!(
                    "Invalid {side} R:R ordering: entry={entry_price}, sl={stop_loss}, tp={take_profit}"
                ));
            }
            let rr = (take_profit - entry_price).abs() / (entry_price - stop_loss).abs().max(1e-9);
            let label = opt_str(args.get("label"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::PositionRR {
                    side: side.clone(),
                    entry_ts,
                    end_ts,
                    entry_price,
                    stop_loss,
                    take_profit,
                    label: label.clone(),
                },
            });
            Ok(json!({
                "plotted": "position_rr",
                "side": side,
                "rr": format!("1:{rr:.2}"),
                "label": label,
            }))
        }
        "draw_pattern" => {
            let pattern = opt_str(args.get("pattern")).unwrap_or_else(|| "abcd".to_string());
            let raw_pts = args
                .get("points")
                .and_then(Value::as_array)
                .ok_or_else(|| "Field `points` must be an array of {ts, price}".to_string())?;
            let expected = match pattern.as_str() {
                "abcd" | "elliott_correction" => 4,
                "xabcd" => 5,
                "elliott_impulse" => 6,
                "head_and_shoulders" | "triangle" => 7,
                _ => return Err(format!("Unsupported pattern `{pattern}`")),
            };
            if raw_pts.len() != expected {
                return Err(format!(
                    "Pattern `{pattern}` requires exactly {expected} anchor points, got {}",
                    raw_pts.len()
                ));
            }
            let mut pts = Vec::with_capacity(expected);
            for (idx, item) in raw_pts.iter().enumerate() {
                let ts = parse_i64(item.get("ts"), &format!("points[{idx}].ts"))?;
                let price = parse_f64_pos(item.get("price"), &format!("points[{idx}].price"))?;
                pts.push((ts, price));
            }
            let label = opt_str(args.get("label"));
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::Pattern {
                    pattern: pattern.clone(),
                    points: pts,
                    label: label.clone(),
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "pattern", "pattern": pattern, "points": expected }))
        }
        "draw_volume_anchor" => {
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "anchored_vwap".to_string());
            let ts1 = parse_i64(args.get("ts1"), "ts1")?;
            let price1 = parse_f64_pos(args.get("price1"), "price1")?;
            let ts2 = if kind == "fixed_range_vp" {
                Some(parse_i64(args.get("ts2"), "ts2")?)
            } else {
                args.get("ts2").and_then(Value::as_i64)
            };
            let price2 = if kind == "fixed_range_vp" {
                Some(parse_f64_pos(args.get("price2"), "price2")?)
            } else {
                args.get("price2").and_then(Value::as_f64)
            };
            let label = opt_str(args.get("label"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::VolumeAnchor {
                    kind: kind.clone(),
                    ts1,
                    price1,
                    ts2,
                    price2,
                    label: label.clone(),
                },
            });
            Ok(json!({ "plotted": "volume_anchor", "kind": kind }))
        }
        "draw_annotation" => {
            let kind = opt_str(args.get("kind")).unwrap_or_else(|| "text".to_string());
            let ts = parse_i64(args.get("ts"), "ts")?;
            let price = parse_f64_pos(args.get("price"), "price")?;
            let text = opt_str(args.get("text"));
            if matches!(kind.as_str(), "text" | "callout") && text.is_none() {
                return Err(format!("Annotation `{kind}` requires non-empty `text`"));
            }
            let target_ts = if matches!(kind.as_str(), "callout" | "arrow") {
                Some(parse_i64(args.get("targetTs"), "targetTs")?)
            } else {
                args.get("targetTs").and_then(Value::as_i64)
            };
            let target_price = if matches!(kind.as_str(), "callout" | "arrow") {
                Some(parse_f64_pos(args.get("targetPrice"), "targetPrice")?)
            } else {
                args.get("targetPrice").and_then(Value::as_f64)
            };
            let color_hex = opt_str(args.get("color"));
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::Annotation {
                    kind: kind.clone(),
                    ts,
                    price,
                    text: text.clone(),
                    target_ts,
                    target_price,
                    color_hex,
                },
            });
            Ok(json!({ "plotted": "annotation", "kind": kind, "text": text }))
        }
        "manage_indicator" => {
            let action = opt_str(args.get("action")).unwrap_or_else(|| "add".to_string());
            let ind_name = opt_str(args.get("name"))
                .ok_or_else(|| "Indicator `name` is required".to_string())?;
            if action == "add"
                && !ctx.available_indicators.is_empty()
                && !ctx
                    .available_indicators
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(&ind_name))
            {
                return Err(format!(
                    "Unknown indicator `{ind_name}`. Inspect get_chart_state.availableIndicators."
                ));
            }
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::ManageIndicator {
                    action: action.clone(),
                    name: ind_name.clone(),
                },
            });
            Ok(json!({ "indicator": ind_name, "action": action }))
        }
        "run_piascript_backtest" => {
            let script = args
                .get("script")
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Non-empty PiaScript string required".to_string())?;
            let initial_capital = args
                .get("initialCapital")
                .and_then(Value::as_f64)
                .filter(|c| c.is_finite() && *c >= 100.0)
                .unwrap_or(10_000.0);
            events.emit(crate::CoreEvent::AiAgentChartCommand {
                run_id,
                command: AiChartCommand::RunPiaScript {
                    script,
                    initial_capital,
                },
            });
            Ok(json!({ "dispatched": true, "initialCapital": initial_capital }))
        }
        other => Err(format!("Unknown tool `{other}`")),
    }
}

async fn send_provider_request(
    config: &AiAgentConfig,
    body: Value,
) -> Result<Value, String> {
    if config.model.trim().is_empty() {
        return Err("Model ID is required in Settings (F7 > AI Agent)".into());
    }
    let endpoint = provider_endpoint(
        &config.base_url,
        config.protocol,
        config.insecure_http_origin.as_deref(),
    )?;
    let mut payload = body;
    payload["model"] = json!(config.model.trim());

    let client = shared_http_client()?;
    let mut req = client
        .post(&endpoint)
        .timeout(Duration::from_secs(90))
        .header("Content-Type", "application/json");
    if !config.api_key.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", config.api_key.trim()));
    }
    let resp = req
        .json(&payload)
        .send()
        .await
        .map_err(|e| redact_secret(&format!("Provider request failed: {e}"), &config.api_key))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| redact_secret(&format!("Failed reading provider reply: {e}"), &config.api_key))?;
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.pointer("/error/message").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| text.chars().take(280).collect());
        return Err(redact_secret(
            &format!("HTTP {} {}", status.as_u16(), detail.trim()),
            &config.api_key,
        ));
    }
    parse_provider_body(&text)
}

pub async fn test_ai_connection(config: AiAgentConfig) -> Result<u64, String> {
    let started = Instant::now();
    let tool = json!({
        "name": "connection_probe",
        "description": "Connectivity probe only; returns OK.",
        "inputSchema": { "type": "object", "properties": {} }
    });
    let sys = "This is a tool-calling connectivity probe. Call `connection_probe` with no arguments, then reply OK.";
    let usr = "Test tool-calling connectivity.";

    match config.protocol {
        AgentProtocol::Chat => {
            let mut messages = vec![
                json!({ "role": "system", "content": sys }),
                json!({ "role": "user", "content": usr }),
            ];
            let tools = vec![json!({
                "type": "function",
                "function": {
                    "name": tool["name"],
                    "description": tool["description"],
                    "parameters": { "type": "object", "properties": {}, "additionalProperties": false }
                }
            })];
            let data = send_provider_request(
                &config,
                json!({
                    "messages": messages,
                    "tools": tools,
                    "tool_choice": "auto",
                    "stream": false
                }),
            )
            .await?;
            let msg = data
                .pointer("/choices/0/message")
                .cloned()
                .ok_or_else(|| "Provider returned no assistant message".to_string())?;
            let calls = msg
                .get("tool_calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let probe = calls
                .iter()
                .find(|c| c.pointer("/function/name").and_then(Value::as_str) == Some("connection_probe"))
                .ok_or_else(|| "Endpoint responded, but selected model did not call connection_probe".to_string())?;
            let call_id = probe
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("probe_1");
            messages.push(msg);
            messages.push(json!({ "role": "tool", "tool_call_id": call_id, "content": r#"{"status":"OK"}"# }));
            let _ = send_provider_request(
                &config,
                json!({ "messages": messages, "tool_choice": "none", "stream": false }),
            )
            .await?;
        }
        AgentProtocol::Responses => {
            let mut input = vec![json!({ "role": "user", "content": usr })];
            let tools = vec![json!({
                "type": "function",
                "name": tool["name"],
                "description": tool["description"],
                "parameters": { "type": "object", "properties": {}, "additionalProperties": false },
                "strict": false
            })];
            let data = send_provider_request(
                &config,
                json!({
                    "instructions": sys,
                    "input": input,
                    "tools": tools,
                    "tool_choice": "auto",
                    "store": false,
                    "stream": false
                }),
            )
            .await?;
            let output = data
                .get("output")
                .and_then(Value::as_array)
                .ok_or_else(|| "Invalid Responses API reply".to_string())?;
            let probe = output
                .iter()
                .find(|item| {
                    item.get("type").and_then(Value::as_str) == Some("function_call")
                        && item.get("name").and_then(Value::as_str) == Some("connection_probe")
                })
                .ok_or_else(|| "Endpoint responded, but selected model did not invoke connection_probe".to_string())?;
            let call_id = probe
                .get("call_id")
                .and_then(Value::as_str)
                .unwrap_or("probe_1");
            input.extend(output.iter().cloned());
            input.push(json!({
                "type": "function_call_output",
                "call_id": call_id,
                "output": r#"{"status":"OK"}"#
            }));
            let _ = send_provider_request(
                &config,
                json!({
                    "instructions": sys,
                    "input": input,
                    "tool_choice": "none",
                    "store": false,
                    "stream": false
                }),
            )
            .await?;
        }
    }

    Ok(started.elapsed().as_millis().max(1) as u64)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_agent_turn(
    run_id: u64,
    config: AiAgentConfig,
    history: Vec<(String, String)>,
    user_prompt: String,
    mut turn_ctx: AgentTurnContext,
    committee_mode: bool,
    events: EventSink,
    cancel: Arc<AtomicBool>,
) {
    let outcome = run_agent_turn_inner(
        run_id,
        &config,
        history,
        &user_prompt,
        &mut turn_ctx,
        committee_mode,
        &events,
        &cancel,
    )
    .await;

    if cancel.load(Ordering::SeqCst) {
        return;
    }

    match outcome {
        Ok((content, thought, calls)) => {
            events.emit(crate::CoreEvent::AiAgentCompleted {
                run_id,
                content,
                thought,
                calls,
            });
        }
        Err(err) => {
            events.emit(crate::CoreEvent::AiAgentFailed {
                run_id,
                error: redact_secret(&err, &config.api_key),
            });
        }
    }
}

const MAX_AGENT_ROUNDS: usize = 20;
const MAX_AGENT_TOOL_CALLS: usize = 48;
const MAX_CONSECUTIVE_TOOL_ERRORS: usize = 5;

fn build_chat_wire_tools(defs: &[Value]) -> Vec<Value> {
    defs.iter()
        .map(|t| {
            let mut schema = t["inputSchema"].clone();
            schema["additionalProperties"] = json!(false);
            json!({
                "type": "function",
                "function": {
                    "name": t["name"],
                    "description": t["description"],
                    "parameters": schema,
                }
            })
        })
        .collect()
}

fn build_responses_wire_tools(defs: &[Value]) -> Vec<Value> {
    defs.iter()
        .map(|t| {
            let mut schema = t["inputSchema"].clone();
            schema["additionalProperties"] = json!(false);
            json!({
                "type": "function",
                "name": t["name"],
                "description": t["description"],
                "parameters": schema,
                "strict": false,
            })
        })
        .collect()
}

fn build_chat_request_body(
    config: &AiAgentConfig,
    messages: &[Value],
    wire_tools: &[Value],
    include_tools: bool,
    force_tool_choice_none: bool,
) -> Value {
    let mut body = json!({
        "messages": messages,
        "temperature": config.temperature,
        "stream": false
    });
    if include_tools {
        body["tools"] = Value::Array(wire_tools.to_vec());
        body["tool_choice"] = if force_tool_choice_none {
            json!("none")
        } else {
            json!("auto")
        };
    }
    body
}

fn build_responses_request_body(
    config: &AiAgentConfig,
    instructions: &str,
    input: &[Value],
    wire_tools: &[Value],
    include_tools: bool,
    force_tool_choice_none: bool,
) -> Value {
    let mut body = json!({
        "instructions": instructions,
        "input": input,
        "temperature": config.temperature,
        "store": false,
        "stream": false
    });
    if include_tools {
        body["tools"] = Value::Array(wire_tools.to_vec());
        body["tool_choice"] = if force_tool_choice_none {
            json!("none")
        } else {
            json!("auto")
        };
    }
    body
}

fn is_missing_tools_history_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("http 400")
        && lower.contains("tool")
        && (lower.contains("required") || lower.contains("must") || lower.contains("missing"))
}

fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        "compute_technical_analysis"
            | "get_market_snapshot"
            | "get_news_and_macro_context"
            | "get_chart_state"
    )
}

fn canonical_json_key(val: &Value) -> String {
    match val {
        Value::Object(map) => {
            let sorted: std::collections::BTreeMap<&String, String> = map
                .iter()
                .map(|(k, v)| (k, canonical_json_key(v)))
                .collect();
            let parts: Vec<String> = sorted
                .into_iter()
                .map(|(k, v)| format!("{}:{}", json!(k), v))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(canonical_json_key).collect();
            format!("[{}]", parts.join(","))
        }
        _ => val.to_string(),
    }
}

fn looks_indonesian(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "analisis",
        "analisa",
        "tolong",
        "petakan",
        "gambar",
        "tandai",
        "struktur",
        "harga",
        "sekarang",
        "buatkan",
        "carikan",
        "lihat",
        "pantau",
        "zona",
        "untuk",
        "yang",
        "dan ",
        "di chart",
        "kenapa",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

fn synthesize_budget_fallback_report(
    ctx: &AgentTurnContext,
    user_prompt: &str,
    calls: &[AgentToolCallTrace],
) -> String {
    let id_lang = looks_indonesian(user_prompt);
    let ta_val = calls
        .iter()
        .rev()
        .find(|c| !c.is_error && c.name == "compute_technical_analysis")
        .and_then(|c| c.result.as_ref());

    let overlay_labels: Vec<String> = calls
        .iter()
        .filter(|c| {
            !c.is_error
                && (c.name.starts_with("draw_")
                    || matches!(c.name.as_str(), "manage_indicator" | "run_piascript_backtest"))
        })
        .map(|c| {
            if let Some(lbl) = c.args.get("label").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                format!("{} ({lbl})", c.name)
            } else if let Some(nm) = c.args.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                format!("{} ({nm})", c.name)
            } else {
                c.name.clone()
            }
        })
        .collect();

    let mut sections = Vec::new();
    if let Some(ta) = ta_val {
        let price = ta.get("currentPrice").and_then(Value::as_f64);
        let trend = ta.get("trend").and_then(Value::as_str).unwrap_or("neutral");
        let ema20 = ta.pointer("/indicators/ema20").and_then(Value::as_f64);
        let ema50 = ta.pointer("/indicators/ema50").and_then(Value::as_f64);
        let rsi14 = ta.pointer("/indicators/rsi14").and_then(Value::as_f64);
        let atr14 = ta.pointer("/indicators/atr14").and_then(Value::as_f64);
        let zone = ta
            .pointer("/dealingRange/zoneLocation")
            .and_then(Value::as_str)
            .unwrap_or("equilibrium");
        let eq50 = ta
            .pointer("/dealingRange/equilibrium50")
            .and_then(Value::as_f64);
        let fvg_n = ta
            .get("fairValueGaps")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let ob_n = ta
            .get("orderBlocks")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);

        let price_str = price.map_or_else(|| "n/a".into(), |v| format!("{v:.2}"));
        let ema_str = match (ema20, ema50) {
            (Some(e20), Some(e50)) => format!("EMA20 {e20:.2} · EMA50 {e50:.2}"),
            _ => "EMA n/a".into(),
        };
        let osc_str = match (rsi14, atr14) {
            (Some(r), Some(a)) => format!("RSI(14) {r:.1} · ATR(14) {a:.2}"),
            _ => "RSI/ATR n/a".into(),
        };
        let eq_str = eq50.map_or_else(String::new, |e| format!(" · Equilibrium {e:.2}"));

        if id_lang {
            sections.push(format!(
                "REGIME & STRUCTURE\n{} ({}) — Harga terakhir {price_str}, tren `{trend}`, zona dealing range `{zone}`{eq_str}.",
                ctx.symbol, ctx.timeframe
            ));
            sections.push(format!(
                "KEY LEVELS & CONFLUENCE\n{ema_str} · {osc_str} · Zona aktif: {fvg_n} FVG, {ob_n} Order Block."
            ));
        } else {
            sections.push(format!(
                "REGIME & STRUCTURE\n{} ({}) — Last price {price_str}, trend `{trend}`, dealing range zone `{zone}`{eq_str}.",
                ctx.symbol, ctx.timeframe
            ));
            sections.push(format!(
                "KEY LEVELS & CONFLUENCE\n{ema_str} · {osc_str} · Active zones: {fvg_n} FVG, {ob_n} Order Block."
            ));
        }
    } else if id_lang {
        sections.push(format!(
            "REGIME & STRUCTURE\n{} ({}) — {} eksekusi tool telah dikumpulkan.",
            ctx.symbol,
            ctx.timeframe,
            calls.len()
        ));
    } else {
        sections.push(format!(
            "REGIME & STRUCTURE\n{} ({}) — {} tool executions collected.",
            ctx.symbol,
            ctx.timeframe,
            calls.len()
        ));
    }

    if !overlay_labels.is_empty() {
        let heading = if id_lang {
            "PLOTTED OVERLAYS"
        } else {
            "PLOTTED OVERLAYS"
        };
        sections.push(format!(
            "{heading}\n{} overlay diterapkan: {}.",
            overlay_labels.len(),
            overlay_labels.join(", ")
        ));
    }

    if id_lang {
        sections.push(
            "SCENARIOS & INVALIDATION\nBatas keamanan tool per giliran tercapai sebelum model menulis narasi akhir; data analitik dan overlay di chart tetap tersimpan."
                .to_string(),
        );
    } else {
        sections.push(
            "SCENARIOS & INVALIDATION\nPer-turn tool safety budget was reached before model narrative synthesis; collected evidence and chart overlays were preserved."
                .to_string(),
        );
    }

    sections.join("\n\n")
}

async fn request_provider_round(
    config: &AiAgentConfig,
    system_prompt: &str,
    chat_messages: &mut Vec<Value>,
    response_input: &mut Vec<Value>,
    chat_wire_tools: &[Value],
    responses_wire_tools: &[Value],
    include_tools: bool,
    force_tool_choice_none: bool,
) -> Result<(Vec<(String, String, Value)>, String, Option<String>), String> {
    match config.protocol {
        AgentProtocol::Chat => {
            let body = build_chat_request_body(
                config,
                chat_messages,
                chat_wire_tools,
                include_tools,
                force_tool_choice_none,
            );
            let data = send_provider_request(config, body).await?;
            if let Some(err) = data.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Provider error");
                return Err(msg.to_string());
            }
            let choice = data
                .pointer("/choices/0")
                .ok_or_else(|| "Provider returned no assistant choice".to_string())?;
            if choice.get("finish_reason").and_then(Value::as_str) == Some("length") {
                return Err("Provider output was truncated at token limit".into());
            }
            let msg = choice
                .get("message")
                .cloned()
                .ok_or_else(|| "Provider returned no assistant message".to_string())?;
            let raw_content = msg
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let raw_reasoning = msg
                .get("reasoning_content")
                .and_then(Value::as_str)
                .map(str::to_string);
            let tool_calls = msg
                .get("tool_calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            chat_messages.push(msg);
            let (tag_thought, cleaned) = split_thought_and_content(&raw_content);
            let reqs: Vec<(String, String, Value)> = tool_calls
                .into_iter()
                .map(|tc| {
                    let cid = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let fname = tc
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let raw_args = tc
                        .pointer("/function/arguments")
                        .cloned()
                        .unwrap_or(Value::Null);
                    (cid, fname, raw_args)
                })
                .collect();
            Ok((reqs, cleaned, raw_reasoning.or(tag_thought)))
        }
        AgentProtocol::Responses => {
            let body = build_responses_request_body(
                config,
                system_prompt,
                response_input,
                responses_wire_tools,
                include_tools,
                force_tool_choice_none,
            );
            let data = send_provider_request(config, body).await?;
            if let Some(err) = data.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Provider error");
                return Err(msg.to_string());
            }
            let status = data
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("completed");
            if status == "failed" || status == "incomplete" {
                let reason = data
                    .pointer("/incomplete_details/reason")
                    .and_then(Value::as_str)
                    .unwrap_or("request failed");
                return Err(format!("Provider response {status}: {reason}"));
            }
            let output = data
                .get("output")
                .and_then(Value::as_array)
                .ok_or_else(|| "Invalid Responses API reply".to_string())?;
            response_input.extend(output.iter().cloned());

            let mut reqs = Vec::new();
            let mut text_parts = Vec::new();
            for item in output {
                match item.get("type").and_then(Value::as_str) {
                    Some("function_call") => {
                        let cid = item
                            .get("call_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let fname = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let raw_args = item.get("arguments").cloned().unwrap_or(Value::Null);
                        reqs.push((cid, fname, raw_args));
                    }
                    Some("message") => {
                        if let Some(arr) = item.get("content").and_then(Value::as_array) {
                            for block in arr {
                                if let Some(t) = block.get("text").and_then(Value::as_str) {
                                    text_parts.push(t.to_string());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            let joined = text_parts.join("\n");
            let (tag_thought, cleaned) = split_thought_and_content(&joined);
            Ok((reqs, cleaned, tag_thought))
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_agent_turn_inner(
    run_id: u64,
    config: &AiAgentConfig,
    history: Vec<(String, String)>,
    user_prompt: &str,
    turn_ctx: &mut AgentTurnContext,
    committee_mode: bool,
    events: &EventSink,
    cancel: &Arc<AtomicBool>,
) -> Result<(String, Option<String>, Vec<AgentToolCallTrace>), String> {
    let system_prompt =
        build_institutional_system_prompt(turn_ctx, committee_mode, &config.custom_system_prompt);
    let defs = ai_tool_definitions();
    let chat_wire_tools = build_chat_wire_tools(&defs);
    let responses_wire_tools = build_responses_wire_tools(&defs);
    let mut calls: Vec<AgentToolCallTrace> = Vec::new();
    let mut seen_read_calls: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let mut consecutive_tool_errors = 0usize;
    let mut soft_nudge_sent = false;

    let mut chat_messages = Vec::with_capacity(history.len() + 2);
    chat_messages.push(json!({ "role": "system", "content": system_prompt }));
    for (role, content) in &history {
        chat_messages.push(json!({ "role": role, "content": content }));
    }
    chat_messages.push(json!({ "role": "user", "content": user_prompt }));

    let mut response_input: Vec<Value> = history
        .iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();
    response_input.push(json!({ "role": "user", "content": user_prompt }));

    for round in 0..=MAX_AGENT_ROUNDS {
        if cancel.load(Ordering::SeqCst) {
            return Err("Generation stopped".into());
        }
        let final_round = round == MAX_AGENT_ROUNDS
            || calls.len() >= MAX_AGENT_TOOL_CALLS
            || consecutive_tool_errors >= MAX_CONSECUTIVE_TOOL_ERRORS;

        if !final_round
            && !soft_nudge_sent
            && (round + 2 >= MAX_AGENT_ROUNDS || calls.len() + 6 >= MAX_AGENT_TOOL_CALLS)
        {
            soft_nudge_sent = true;
            let nudge = "[System Notice] Only 1-2 tool rounds remain in this turn's safety budget. Finish any essential chart overlay now and prepare your final synthesis.";
            chat_messages.push(json!({ "role": "user", "content": nudge }));
            response_input.push(json!({ "role": "user", "content": nudge }));
        }

        if final_round {
            let synth_msg = "[System Notice] Tool execution budget reached for this turn. Do NOT call any further tools. Synthesize your final institutional report directly from all tool outputs already collected above, matching the user's language.";
            chat_messages.push(json!({ "role": "user", "content": synth_msg }));
            response_input.push(json!({ "role": "user", "content": synth_msg }));
        }

        events.emit(crate::CoreEvent::AiAgentProgress {
            run_id,
            status: if final_round {
                "Synthesizing desk report…".to_string()
            } else {
                format!("Round {} · evaluating structure & tools…", round + 1)
            },
            calls: calls.clone(),
        });

        let (requested, visible_content, reasoning_trace) = if final_round {
            match request_provider_round(
                config,
                &system_prompt,
                &mut chat_messages,
                &mut response_input,
                &chat_wire_tools,
                &responses_wire_tools,
                false,
                false,
            )
            .await
            {
                Ok(res) => res,
                Err(err) if is_missing_tools_history_error(&err) => {
                    request_provider_round(
                        config,
                        &system_prompt,
                        &mut chat_messages,
                        &mut response_input,
                        &chat_wire_tools,
                        &responses_wire_tools,
                        true,
                        true,
                    )
                    .await?
                }
                Err(err) => return Err(err),
            }
        } else {
            request_provider_round(
                config,
                &system_prompt,
                &mut chat_messages,
                &mut response_input,
                &chat_wire_tools,
                &responses_wire_tools,
                true,
                false,
            )
            .await?
        };

        if final_round {
            let text = if visible_content.is_empty() {
                synthesize_budget_fallback_report(turn_ctx, user_prompt, &calls)
            } else {
                visible_content
            };
            return Ok((text, reasoning_trace, calls));
        }

        if requested.is_empty() {
            if visible_content.is_empty() {
                return Err(
                    "Provider returned an empty reply; verify model tool-calling support".into(),
                );
            }
            return Ok((visible_content, reasoning_trace, calls));
        }

        for (idx, (call_id, tool_name, raw_args)) in requested.into_iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err("Generation stopped".into());
            }
            let cid = if call_id.is_empty() {
                format!("call_{round}_{idx}")
            } else {
                call_id
            };
            let parsed_args = match raw_args {
                Value::String(s) => serde_json::from_str::<Value>(if s.trim().is_empty() {
                    "{}"
                } else {
                    &s
                })
                .unwrap_or_else(|_| json!({})),
                Value::Object(map) => Value::Object(map),
                _ => json!({}),
            };

            let read_key = is_read_only_tool(&tool_name)
                .then(|| (tool_name.clone(), canonical_json_key(&parsed_args)));

            let (duration_ms, is_error, result_val) = if let Some(key) = &read_key {
                if seen_read_calls.contains(key) {
                    consecutive_tool_errors = 0;
                    (
                        1,
                        false,
                        json!({
                            "cached": true,
                            "notice": "Already executed with identical arguments in this turn. Reuse the earlier result and proceed to plot overlays or write your final report."
                        }),
                    )
                } else {
                    let start = Instant::now();
                    let exec_res = execute_local_tool(
                        &tool_name,
                        &parsed_args,
                        turn_ctx,
                        user_prompt,
                        run_id,
                        events,
                    );
                    let ms = start.elapsed().as_millis().max(1) as u64;
                    match exec_res {
                        Ok(v) => {
                            seen_read_calls.insert(key.clone());
                            consecutive_tool_errors = 0;
                            (ms, false, v)
                        }
                        Err(e) => {
                            consecutive_tool_errors += 1;
                            (
                                ms,
                                true,
                                json!({
                                    "error": e,
                                    "recoverable": true,
                                    "instruction": "Correct arguments or continue using valid evidence."
                                }),
                            )
                        }
                    }
                }
            } else {
                let start = Instant::now();
                let exec_res = execute_local_tool(
                    &tool_name,
                    &parsed_args,
                    turn_ctx,
                    user_prompt,
                    run_id,
                    events,
                );
                let ms = start.elapsed().as_millis().max(1) as u64;
                match exec_res {
                    Ok(v) => {
                        consecutive_tool_errors = 0;
                        (ms, false, v)
                    }
                    Err(e) => {
                        consecutive_tool_errors += 1;
                        (
                            ms,
                            true,
                            json!({
                                "error": e,
                                "recoverable": true,
                                "instruction": "Correct arguments or continue using valid evidence."
                            }),
                        )
                    }
                }
            };

            calls.push(AgentToolCallTrace {
                id: cid.clone(),
                name: tool_name.clone(),
                args: parsed_args,
                result: Some(result_val.clone()),
                is_error,
                duration_ms,
            });
            let mut out_json = serde_json::to_string(&result_val).unwrap_or_else(|_| "null".into());
            if out_json.len() > 24_000 {
                let preview: String = out_json.chars().take(23_000).collect();
                out_json = json!({ "truncated": true, "preview": preview }).to_string();
            }
            match config.protocol {
                AgentProtocol::Chat => {
                    chat_messages.push(json!({
                        "role": "tool",
                        "tool_call_id": cid,
                        "content": out_json
                    }));
                }
                AgentProtocol::Responses => {
                    response_input.push(json!({
                        "type": "function_call_output",
                        "call_id": cid,
                        "output": out_json
                    }));
                }
            }
            events.emit(crate::CoreEvent::AiAgentProgress {
                run_id,
                status: format!("Executed `{tool_name}`"),
                calls: calls.clone(),
            });
        }
    }

    Ok((
        synthesize_budget_fallback_report(turn_ctx, user_prompt, &calls),
        None,
        calls,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_endpoint_enforces_https_and_rejects_embedded_credentials() {
        assert_eq!(
            provider_endpoint("https://api.openai.com/v1", AgentProtocol::Chat, None).unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            provider_endpoint(
                "https://api.openai.com/v1/responses/",
                AgentProtocol::Responses,
                None
            )
            .unwrap(),
            "https://api.openai.com/v1/responses"
        );
        assert!(provider_endpoint("http://localhost:11434/v1", AgentProtocol::Chat, None).is_ok());
        assert!(provider_endpoint("http://192.168.1.5:8080/v1", AgentProtocol::Chat, None).is_err());
        assert!(provider_endpoint(
            "http://192.168.1.5:8080/v1",
            AgentProtocol::Chat,
            Some("http://192.168.1.5:8080")
        )
        .is_ok());
        assert!(provider_endpoint("https://user:pass@api.openai.com/v1", AgentProtocol::Chat, None).is_err());
        assert!(provider_endpoint("https://api.openai.com/v1?key=abc", AgentProtocol::Chat, None).is_err());
    }

    #[test]
    fn parse_provider_body_supports_json_and_sse_tool_calls() {
        let sse = "\
data: {\"choices\":[{\"delta\":{\"content\":\"<think>plan</think>\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"compute_\",\"arguments\":\"{\\\"look\"}}]}}]}\n\
data: {\"choices\":[{\"finish_reason\":\"tool_calls\",\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"technical_analysis\",\"arguments\":\"back\\\":60}\"}}]}}]}\n\
data: [DONE]\n";
        let parsed = parse_provider_body(sse).expect("SSE parses");
        let msg = parsed.pointer("/choices/0/message").unwrap();
        assert_eq!(
            msg.pointer("/tool_calls/0/function/name").and_then(Value::as_str),
            Some("compute_technical_analysis")
        );
        assert_eq!(
            msg.pointer("/tool_calls/0/function/arguments").and_then(Value::as_str),
            Some("{\"lookback\":60}")
        );
        let (thought, visible) = split_thought_and_content(msg["content"].as_str().unwrap());
        assert_eq!(thought.as_deref(), Some("plan"));
        assert!(visible.is_empty());
    }

    #[test]
    fn compute_technical_analysis_detects_swings_fvg_ob_and_indicators() {
        let mut bars = Vec::new();
        let base_ts = 1_700_000_000_i64;
        // Construct 60 bars with clear swings, an opposite bar followed by displacement up (OB + FVG)
        for i in 0..60 {
            let phase = (i % 12) as f64;
            let wave = if phase <= 6.0 { phase } else { 12.0 - phase };
            let o = 100.0 + (i as f64) * 0.25 + wave;
            let c = o + if i == 54 { -0.8 } else if i == 55 { 4.5 } else if i == 56 { 3.5 } else { 0.4 };
            let h = o.max(c) + 0.6;
            let l = o.min(c) - 0.6;
            bars.push(BarSnapshot {
                timestamp_secs: base_ts + (i as i64) * 300,
                open: o,
                high: h,
                low: l,
                close: c,
                volume: 150.0 + (i as f64) * 3.0,
            });
        }
        // Create explicit wide bullish FVG between bar 54 and bar 56
        bars[54].high = 114.0;
        bars[55].open = 113.8;
        bars[55].close = 119.5;
        bars[55].low = 113.5;
        bars[55].high = 119.8;
        bars[56].low = 116.5;
        bars[56].high = 122.0;
        bars[56].close = 121.0;

        let out = compute_technical_analysis(&bars, "BTCUSDT_PERP", "5", 100);
        assert_eq!(out["available"], json!(true));
        assert!(out["indicators"]["rsi14"].as_f64().is_some());
        assert!(out["indicators"]["atr14"].as_f64().unwrap() > 0.0);
        assert!(!out["swingHighs"].as_array().unwrap().is_empty());
        assert!(!out["swingLows"].as_array().unwrap().is_empty());
        assert!(!out["fairValueGaps"].as_array().unwrap().is_empty());
    }

    #[test]
    fn institutional_system_prompt_is_grounded_and_free_of_slop() {
        let ctx = AgentTurnContext {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "5".to_string(),
            bars: Vec::new(),
            tick_price: None,
            bid_ask: None,
            orderbook_summary: None,
            news_headlines: Vec::new(),
            fear_greed: None,
            us_liquidity: None,
            active_indicators: Vec::new(),
            available_indicators: Vec::new(),
            drawings_summary: Vec::new(),
            symbols_sample: Vec::new(),
        };
        let prompt = build_institutional_system_prompt(&ctx, true, "Focus on NY session sweeps.");
        assert!(prompt.contains("compute_technical_analysis"));
        assert!(prompt.contains("COMMITTEE DEEP REVIEW"));
        assert!(prompt.contains("Focus on NY session sweeps."));
        assert!(!prompt.contains("🚀"));
    }

    #[test]
    fn final_round_payload_omits_tools_for_chat_and_responses() {
        let cfg = AiAgentConfig::default();
        let defs = ai_tool_definitions();
        let chat_tools = build_chat_wire_tools(&defs);
        let resp_tools = build_responses_wire_tools(&defs);
        let msgs = vec![json!({ "role": "user", "content": "Analyze" })];

        let chat_normal = build_chat_request_body(&cfg, &msgs, &chat_tools, true, false);
        assert!(chat_normal.get("tools").is_some());
        assert_eq!(chat_normal["tool_choice"], json!("auto"));

        let chat_final = build_chat_request_body(&cfg, &msgs, &chat_tools, false, false);
        assert!(chat_final.get("tools").is_none());
        assert!(chat_final.get("tool_choice").is_none());

        let chat_fallback = build_chat_request_body(&cfg, &msgs, &chat_tools, true, true);
        assert!(chat_fallback.get("tools").is_some());
        assert_eq!(chat_fallback["tool_choice"], json!("none"));

        let resp_final =
            build_responses_request_body(&cfg, "sys", &msgs, &resp_tools, false, false);
        assert!(resp_final.get("tools").is_none());
        assert!(resp_final.get("tool_choice").is_none());

        assert!(is_missing_tools_history_error(
            "HTTP 400 Invalid parameter: `tools` is required when `tool` messages are present"
        ));
        assert!(!is_missing_tools_history_error("HTTP 429 rate limited"));
    }

    #[test]
    fn budget_fallback_report_summarizes_ta_and_plotted_overlays() {
        let ctx = AgentTurnContext {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "5".to_string(),
            bars: Vec::new(),
            tick_price: None,
            bid_ask: None,
            orderbook_summary: None,
            news_headlines: Vec::new(),
            fear_greed: None,
            us_liquidity: None,
            active_indicators: Vec::new(),
            available_indicators: Vec::new(),
            drawings_summary: Vec::new(),
            symbols_sample: Vec::new(),
        };
        let calls = vec![
            AgentToolCallTrace {
                id: "c1".into(),
                name: "compute_technical_analysis".into(),
                args: json!({ "lookback": 180 }),
                result: Some(json!({
                    "currentPrice": 95120.5,
                    "trend": "bullish",
                    "indicators": { "ema20": 94800.0, "ema50": 93900.0, "rsi14": 61.4, "atr14": 310.2 },
                    "dealingRange": { "zoneLocation": "premium", "equilibrium50": 94000.0 },
                    "fairValueGaps": [{}],
                    "orderBlocks": [{}, {}]
                })),
                is_error: false,
                duration_ms: 4,
            },
            AgentToolCallTrace {
                id: "c2".into(),
                name: "draw_horizontal_level".into(),
                args: json!({ "price": 95500.0, "kind": "resistance", "label": "BSL" }),
                result: Some(json!({ "plotted": "horizontal_level" })),
                is_error: false,
                duration_ms: 2,
            },
        ];

        let id_report =
            synthesize_budget_fallback_report(&ctx, "Tolong petakan struktur BTC sekarang", &calls);
        assert!(id_report.contains("BTCUSDT_PERP (5)"));
        assert!(id_report.contains("95120.50"));
        assert!(id_report.contains("draw_horizontal_level (BSL)"));
        assert!(id_report.contains("Batas keamanan tool per giliran tercapai"));

        let en_report =
            synthesize_budget_fallback_report(&ctx, "Map key levels and structure", &calls);
        assert!(en_report.contains("Per-turn tool safety budget was reached"));
        assert!(en_report.contains("draw_horizontal_level (BSL)"));
    }
}
