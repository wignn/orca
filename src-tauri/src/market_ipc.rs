use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::ipc::{Channel, Response};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketTick {
    pub s: String, // symbol
    pub p: f64,    // price
    pub t: i64,    // timestamp in ms
    pub v: f64,    // tick volume / quantity
    pub d: i8,     // direction / side: 1 buy, -1 sell, 0 neutral
}

// Global thread-safe list of active tick subscribers
type TickChannelList = Arc<Mutex<Vec<Channel<MarketTick>>>>;
static TICK_CHANNELS: LazyLock<TickChannelList> =
    LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));

pub fn broadcast_tick(tick: MarketTick) {
    let mut channels = match TICK_CHANNELS.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    channels.retain(|ch| ch.send(tick.clone()).is_ok());
}

pub fn register_tick_channel(channel: Channel<MarketTick>) {
    let mut channels = match TICK_CHANNELS.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    channels.push(channel);
}

/// Binary packing for candles:
/// 6x f64 (48 bytes) per bar (little-endian): [timestamp_ms, open, high, low, close, volume]
pub fn pack_candles_binary(raw_candles: &[serde_json::Value]) -> Vec<u8> {
    fn number(item: &serde_json::Value, field: &str) -> Option<f64> {
        let value = item.get(field)?;
        value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .filter(|value| value.is_finite())
    }

    let mut bytes = Vec::with_capacity(raw_candles.len() * 48);
    for item in raw_candles {
        let (Some(ts), Some(open), Some(high), Some(low), Some(close)) = (
            number(item, "time").or_else(|| number(item, "timestamp")),
            number(item, "open"),
            number(item, "high"),
            number(item, "low"),
            number(item, "close"),
        ) else {
            continue;
        };
        if ts <= 0.0 || open <= 0.0 || high <= 0.0 || low <= 0.0 || close <= 0.0 {
            continue;
        }
        let ts = if ts < 1e11 { ts * 1000.0 } else { ts };
        let high = high.max(open).max(close);
        let low = low.min(open).min(close);
        let volume = number(item, "volume").unwrap_or(0.0);

        bytes.extend_from_slice(&ts.to_le_bytes());
        bytes.extend_from_slice(&open.to_le_bytes());
        bytes.extend_from_slice(&high.to_le_bytes());
        bytes.extend_from_slice(&low.to_le_bytes());
        bytes.extend_from_slice(&close.to_le_bytes());
        bytes.extend_from_slice(&volume.to_le_bytes());
    }
    bytes
}

#[tauri::command]
pub async fn pia_native_candles_binary(
    symbol: String,
    timeframe: String,
    limit: Option<u32>,
    api_key: Option<String>,
    base_url: Option<String>,
) -> Result<Response, String> {
    let mut builder = pia_sdk::PiaClient::builder();
    if let Some(key) = api_key {
        if !key.trim().is_empty() {
            builder = builder.api_key(key);
        }
    }
    if let Some(url) = base_url {
        if !url.trim().is_empty() {
            builder = builder.base_url(url);
        }
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let json_val = client
        .get_candles(&symbol, &timeframe, limit)
        .await
        .map_err(|e| e.to_string())?;

    let array_ref = candle_rows(&json_val)
        .ok_or_else(|| "Unexpected candles JSON structure from backend".to_string())?;

    let packed = pack_candles_binary(array_ref);
    Ok(Response::new(packed))
}

fn candle_rows(payload: &serde_json::Value) -> Option<&[serde_json::Value]> {
    payload.as_array().map(Vec::as_slice).or_else(|| {
        ["items", "candles", "data"]
            .into_iter()
            .find_map(|key| payload.get(key)?.as_array().map(Vec::as_slice))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn packs_history_items_with_millisecond_timestamps_and_skips_invalid_rows() {
        let payload = json!({"items": [
            {"time": 1700000000, "open": "10", "high": 12, "low": 9, "close": 11},
            {"timestamp": 1700000060000_i64, "open": 11, "high": 14, "low": 10, "close": 13},
            {"time": 1700000120, "open": null, "high": 14, "low": 10, "close": 13}
        ]});
        let bytes = pack_candles_binary(candle_rows(&payload).unwrap());
        assert_eq!(bytes.len(), 96);
        let read =
            |offset: usize| f64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        assert_eq!(read(0), 1700000000000.0);
        assert_eq!(read(8), 10.0);
        assert_eq!(read(48), 1700000060000.0);
    }
}

#[tauri::command]
pub fn subscribe_market_ticks(channel: Channel<MarketTick>) -> Result<(), String> {
    register_tick_channel(channel);
    Ok(())
}
