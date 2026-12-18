use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

const MAX_ACTIVE_STREAM_TICKS: usize = 256;

/// Callback invoked whenever [`TickHub`] receives new coalesced tick data.
pub type RepaintCallback = Arc<dyn Fn() + Send + Sync>;

/// Normalized market tick payload shared across realtime streams and UI views.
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

/// Bounded per-symbol coalescing tick buffer with an immediate UI repaint hook.
pub struct TickHub {
    latest: Mutex<HashMap<String, MarketTick>>,
    active_stream: Mutex<VecDeque<MarketTick>>,
    repaint: RepaintCallback,
}

impl Default for TickHub {
    fn default() -> Self {
        Self::new(Arc::new(|| {}))
    }
}

impl TickHub {
    /// Creates a new [`TickHub`] that invokes `repaint` whenever ticks are pushed.
    pub fn new(repaint: RepaintCallback) -> Self {
        Self {
            latest: Mutex::new(HashMap::new()),
            active_stream: Mutex::new(VecDeque::with_capacity(MAX_ACTIVE_STREAM_TICKS)),
            repaint,
        }
    }

    fn lock_latest(&self) -> MutexGuard<'_, HashMap<String, MarketTick>> {
        match self.latest.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn lock_active(&self) -> MutexGuard<'_, VecDeque<MarketTick>> {
        match self.active_stream.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// Inserts or replaces the latest tick for its symbol and wakes the UI.
    pub fn push(&self, tick: MarketTick) {
        {
            let mut guard = self.lock_latest();
            guard.insert(tick.s.clone(), tick);
        }
        (self.repaint)();
    }

    /// Inserts or replaces a batch of ticks and wakes the UI once if non-empty.
    pub fn push_batch(&self, ticks: impl IntoIterator<Item = MarketTick>) {
        self.push_batch_with_active(ticks, std::iter::empty());
    }

    /// Inserts coalesced per-symbol ticks plus FIFO active-symbol ticks, waking the UI once.
    pub fn push_batch_with_active(
        &self,
        ticks: impl IntoIterator<Item = MarketTick>,
        active_ticks: impl IntoIterator<Item = MarketTick>,
    ) {
        let mut pushed = false;
        {
            let mut guard = self.lock_latest();
            for tick in ticks {
                guard.insert(tick.s.clone(), tick);
                pushed = true;
            }
        }
        {
            let mut active = self.lock_active();
            for tick in active_ticks {
                if active.len() >= MAX_ACTIVE_STREAM_TICKS {
                    active.pop_front();
                }
                active.push_back(tick);
                pushed = true;
            }
        }
        if pushed {
            (self.repaint)();
        }
    }

    /// Inserts snapshot ticks only for symbols without a newer pending tick.
    pub fn push_snapshot(&self, ticks: impl IntoIterator<Item = MarketTick>) {
        let mut pushed = false;
        {
            let mut guard = self.lock_latest();
            for tick in ticks {
                if let Entry::Vacant(slot) = guard.entry(tick.s.clone()) {
                    slot.insert(tick);
                    pushed = true;
                }
            }
        }
        if pushed {
            (self.repaint)();
        }
    }

    /// Drains all coalesced latest ticks currently held in the hub.
    pub fn drain(&self) -> Vec<MarketTick> {
        let mut guard = self.lock_latest();
        guard.drain().map(|(_, tick)| tick).collect()
    }

    /// Drains active-symbol burst ticks in FIFO arrival order.
    pub fn drain_active(&self) -> Vec<MarketTick> {
        let mut guard = self.lock_active();
        guard.drain(..).collect()
    }

    /// Returns the number of distinct symbols currently buffered.
    pub fn len(&self) -> usize {
        self.lock_latest().len()
    }

    /// Returns `true` when no ticks are currently buffered.
    pub fn is_empty(&self) -> bool {
        self.lock_latest().is_empty()
    }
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

/// Converts a live tick or snapshot item payload into an enriched [`MarketTick`].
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
        .map(|ts| {
            if ts > 0 && ts < 100_000_000_000 {
                ts * 1000
            } else {
                ts
            }
        })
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

/// Binary packing for candles:
/// 6x `f64` (48 bytes) per bar (little-endian): `[timestamp_ms, open, high, low, close, volume]`.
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

/// Extracts a candle array slice from either a bare array or `{items|candles|data}`.
pub fn candle_rows(payload: &serde_json::Value) -> Option<&[serde_json::Value]> {
    payload.as_array().map(Vec::as_slice).or_else(|| {
        ["items", "candles", "data"]
            .into_iter()
            .find_map(|key| payload.get(key)?.as_array().map(Vec::as_slice))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn tick_hub_coalesces_burst_per_symbol_with_bounded_memory() {
        let repaints = Arc::new(AtomicUsize::new(0));
        let repaints_hook = Arc::clone(&repaints);
        let hub = TickHub::new(Arc::new(move || {
            repaints_hook.fetch_add(1, Ordering::SeqCst);
        }));

        for i in 0..5_000_usize {
            hub.push(MarketTick {
                s: "BTCUSDT".into(),
                p: 90_000.0 + i as f64,
                t: 1_700_000_000_000 + i as i64,
                v: 0.5,
                d: 1,
                live: Some(true),
                ..Default::default()
            });
            assert!(hub.len() <= 2, "map length exceeded unique symbol count");

            hub.push(MarketTick {
                s: "XAUUSD".into(),
                p: 2_600.0 + i as f64 * 0.1,
                t: 1_700_000_000_000 + i as i64,
                v: 1.0,
                d: -1,
                live: Some(true),
                ..Default::default()
            });
            assert!(hub.len() <= 2, "map length exceeded unique symbol count");
        }

        assert_eq!(hub.len(), 2);
        assert_eq!(repaints.load(Ordering::SeqCst), 10_000);

        let drained = hub.drain();
        assert_eq!(drained.len(), 2);
        assert!(hub.is_empty());

        let by_symbol: HashMap<String, f64> = drained.into_iter().map(|t| (t.s, t.p)).collect();
        assert_eq!(by_symbol.get("BTCUSDT"), Some(&(90_000.0 + 4_999.0)));
        assert_eq!(by_symbol.get("XAUUSD"), Some(&(2_600.0 + 4_999.0 * 0.1)));
    }

    #[test]
    fn pack_candles_binary_matches_f64_little_endian_layout() {
        let payload = json!({"items": [
            {"time": 1700000000, "open": "10", "high": 12, "low": 9, "close": 11, "volume": 42.5},
            {"timestamp": 1700000060000_i64, "open": 11, "high": 14, "low": 10, "close": 13},
            {"time": 1700000120, "open": null, "high": 14, "low": 10, "close": 13},
            {"time": 1700000180, "open": 0, "high": 14, "low": 10, "close": 13}
        ]});
        let rows = candle_rows(&payload).expect("candle rows should extract");
        let bytes = pack_candles_binary(rows);
        assert_eq!(bytes.len(), 96);

        let read =
            |offset: usize| f64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        assert_eq!(read(0), 1_700_000_000_000.0);
        assert_eq!(read(8), 10.0);
        assert_eq!(read(16), 12.0);
        assert_eq!(read(24), 9.0);
        assert_eq!(read(32), 11.0);
        assert_eq!(read(40), 42.5);

        assert_eq!(read(48), 1_700_000_060_000.0);
        assert_eq!(read(56), 11.0);
        assert_eq!(read(64), 14.0);
        assert_eq!(read(72), 10.0);
        assert_eq!(read(80), 13.0);
        assert_eq!(read(88), 0.0);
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

    #[test]
    fn push_snapshot_preserves_newer_live_ticks() {
        let repaints = Arc::new(AtomicUsize::new(0));
        let hook = Arc::clone(&repaints);
        let hub = TickHub::new(Arc::new(move || {
            hook.fetch_add(1, Ordering::SeqCst);
        }));

        hub.push(MarketTick {
            s: "BTCUSDT".into(),
            p: 99_999.0,
            live: Some(true),
            ..Default::default()
        });
        hub.push_snapshot([
            MarketTick {
                s: "BTCUSDT".into(),
                p: 90_000.0,
                live: Some(false),
                ..Default::default()
            },
            MarketTick {
                s: "ETHUSDT".into(),
                p: 3_500.0,
                live: Some(false),
                ..Default::default()
            },
        ]);

        assert_eq!(repaints.load(Ordering::SeqCst), 2);
        let by_sym: HashMap<String, f64> = hub.drain().into_iter().map(|t| (t.s, t.p)).collect();
        assert_eq!(by_sym.get("BTCUSDT"), Some(&99_999.0));
        assert_eq!(by_sym.get("ETHUSDT"), Some(&3_500.0));
    }

    #[test]
    fn tick_hub_preserves_active_symbol_burst_in_fifo_order_with_cap() {
        let repaints = Arc::new(AtomicUsize::new(0));
        let hook = Arc::clone(&repaints);
        let hub = TickHub::new(Arc::new(move || {
            hook.fetch_add(1, Ordering::SeqCst);
        }));

        let total = MAX_ACTIVE_STREAM_TICKS + 24;
        let burst: Vec<MarketTick> = (0..total)
            .map(|i| MarketTick {
                s: "BTCUSDT_PERP".into(),
                p: 90_000.0 + i as f64,
                t: 1_700_000_000_000 + i as i64,
                v: 0.25,
                d: 1,
                live: Some(true),
                ..Default::default()
            })
            .collect();
        let latest_only = vec![burst.last().cloned().unwrap()];

        hub.push_batch_with_active(latest_only, burst);
        assert_eq!(repaints.load(Ordering::SeqCst), 1);

        let drained_active = hub.drain_active();
        assert_eq!(drained_active.len(), MAX_ACTIVE_STREAM_TICKS);
        assert_eq!(drained_active[0].p, 90_024.0);
        assert_eq!(drained_active.last().unwrap().p, 90_000.0 + (total - 1) as f64);
        assert!(hub.drain_active().is_empty());

        let drained_latest = hub.drain();
        assert_eq!(drained_latest.len(), 1);
        assert_eq!(drained_latest[0].p, 90_000.0 + (total - 1) as f64);
    }
}
