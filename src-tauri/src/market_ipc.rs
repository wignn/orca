use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::ipc::{Channel, Response};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MarketTick {
    pub s: String, // symbol
    pub p: f64,    // price
    pub t: i64,    // timestamp in ms
    pub v: f64,    // tick volume / quantity
    pub d: i8,     // direction / side: 1 buy, -1 sell, 0 neutral
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bid: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vol24: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chg24: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hi24: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lo24: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vbasis: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
}

fn json_f64(value: &serde_json::Value, key: &str) -> Option<f64> {
    let field = value.get(key)?;
    field
        .as_f64()
        .or_else(|| field.as_str()?.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

fn json_string(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Converts a live tick or snapshot item payload into an enriched native `MarketTick`.
pub fn market_tick_from_json(value: &serde_json::Value, is_live: bool) -> Option<MarketTick> {
    let symbol = value
        .get("symbol")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())?;
    let price = json_f64(value, "price")
        .or_else(|| json_f64(value, "last"))
        .filter(|p| *p > 0.0)?;
    let raw_ts = value
        .get("trade_time_ms")
        .or_else(|| value.get("timestamp_ms"))
        .or_else(|| value.get("timestamp"))
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))
                .or_else(|| v.as_str()?.trim().parse::<i64>().ok())
        })
        .map(|ts| if ts > 0 && ts < 100_000_000_000 { ts * 1000 } else { ts })
        .filter(|ts| *ts > 0)
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64
        });

    let volume = json_f64(value, "quantity")
        .or_else(|| json_f64(value, "volume"))
        .unwrap_or(0.0);
    let direction = match value.get("is_buyer_maker").and_then(|v| v.as_bool()) {
        Some(true) => -1,
        Some(false) => 1,
        None => 0,
    };

    Some(MarketTick {
        s: symbol,
        p: price,
        t: raw_ts,
        v: volume,
        d: direction,
        bid: json_f64(value, "bid"),
        ask: json_f64(value, "ask"),
        vol24: json_f64(value, "volume_24h"),
        chg24: json_f64(value, "change_24h_pct").or_else(|| json_f64(value, "change_24h")),
        hi24: json_f64(value, "high_24h"),
        lo24: json_f64(value, "low_24h"),
        src: json_string(value, "provider_source"),
        vbasis: json_string(value, "volume_basis"),
        recv: json_string(value, "received_at"),
        live: Some(is_live),
    })
}

// Global thread-safe list of active tick subscribers
type TickChannelList = Arc<Mutex<Vec<Channel<MarketTick>>>>;
static TICK_CHANNELS: LazyLock<TickChannelList> =
    LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));

#[allow(dead_code)]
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
    let client = crate::get_pia_client_with_overrides(api_key, base_url)?;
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

    #[test]
    fn converts_json_tick_and_snapshot_with_full_metadata() {
        let tick = market_tick_from_json(
            &json!({
                "symbol": " btcusdt_perp ",
                "price": "95000.5",
                "trade_time_ms": 1700000000123_i64,
                "quantity": 0.25,
                "is_buyer_maker": true,
                "bid": 95000.0,
                "ask": 95001.0,
                "volume_24h": 123456.7,
                "change_24h_pct": 2.45,
                "high_24h": 96000.0,
                "low_24h": 92000.0,
                "provider_source": "ctrader_fix",
                "volume_basis": "trade",
                "received_at": "2026-01-01T00:00:00Z"
            }),
            true,
        )
        .expect("valid tick");

        assert_eq!(tick.s, "BTCUSDT_PERP");
        assert_eq!(tick.p, 95000.5);
        assert_eq!(tick.t, 1700000000123);
        assert_eq!(tick.v, 0.25);
        assert_eq!(tick.d, -1);
        assert_eq!(tick.bid, Some(95000.0));
        assert_eq!(tick.ask, Some(95001.0));
        assert_eq!(tick.vol24, Some(123456.7));
        assert_eq!(tick.chg24, Some(2.45));
        assert_eq!(tick.hi24, Some(96000.0));
        assert_eq!(tick.lo24, Some(92000.0));
        assert_eq!(tick.src.as_deref(), Some("ctrader_fix"));
        assert_eq!(tick.vbasis.as_deref(), Some("trade"));
        assert_eq!(tick.recv.as_deref(), Some("2026-01-01T00:00:00Z"));
        assert_eq!(tick.live, Some(true));

        let invalid = market_tick_from_json(&json!({"symbol": "ETHUSD", "price": 0}), false);
        assert!(invalid.is_none());
    }
}

#[tauri::command]
pub fn subscribe_market_ticks(channel: Channel<MarketTick>) -> Result<(), String> {
    register_tick_channel(channel);
    Ok(())
}
