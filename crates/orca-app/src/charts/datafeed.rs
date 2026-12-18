//! `egui_charts::data::Datafeed` adapter backed by [`orca_core::pia::PiaService`].

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use egui_charts::data::{
    Datafeed, FeedCapabilities, FeedError, FeedStatus, HistoryPage, HistoryRequest, Reply, Sink,
    Subscription, SubscriptionId,
};
use egui_charts::model::{
    Bar, DataStatus, FeedService, Instrument, Level1Quote, OrderBook, OrderBookLevel, OrderSide,
    SymbolType, Tick, Timeframe, TimezoneId,
};
use orca_core::market_ipc::{candle_rows, MarketTick};
use orca_core::pia::{PiaService, RealtimeEvent};
use serde_json::Value;

use super::{json_value_timestamp, parse_candle_row, THREE_MIN_SECS, TWO_HOUR_SECS};

const MAX_PIA_CANDLE_LIMIT: usize = 1000;

struct ActiveSub {
    symbol: String,
    sink: Sink,
}

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Asynchronous [`egui_charts::data::Datafeed`] bridging [`PiaService`] historical
/// candles and live WebSocket ticks/orderbooks into `egui-charts`.
pub struct OrcaDatafeed {
    rt: tokio::runtime::Handle,
    pia: Arc<PiaService>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    subs: Arc<Mutex<HashMap<SubscriptionId, ActiveSub>>>,
    #[allow(dead_code)] // Owns Arc kept alive for Weak reference in PIA realtime listener.
    depth_seq: Arc<AtomicU64>,
}

impl OrcaDatafeed {
    /// Creates a new [`OrcaDatafeed`] using `rt` for background requests, `pia` for REST/WS
    /// data, and `repaint` to wake the UI when async data arrives.
    pub fn new(
        rt: tokio::runtime::Handle,
        pia: Arc<PiaService>,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let subs: Arc<Mutex<HashMap<SubscriptionId, ActiveSub>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let depth_seq = Arc::new(AtomicU64::new(0));
        let weak_subs = Arc::downgrade(&subs);
        let weak_seq = Arc::downgrade(&depth_seq);
        let listener_repaint = Arc::clone(&repaint);

        // Register a single shared listener so symbol/timeframe switches never leak callbacks.
        pia.add_listener(Arc::new(move |event| {
            if let Some(active_subs) = weak_subs.upgrade() {
                let fallback_seq = AtomicU64::new(0);
                let seq_ref = weak_seq.upgrade();
                let seq = seq_ref.as_deref().unwrap_or(&fallback_seq);
                dispatch_realtime_event(&active_subs, seq, &*listener_repaint, event);
            }
        }));

        Self {
            rt,
            pia,
            repaint,
            subs,
            depth_seq,
        }
    }

    /// Parses a REST or WebSocket Level-2 order book snapshot and pushes it onto all active
    /// chart subscriptions matching `symbol`.
    #[cfg(test)]
    pub fn push_orderbook_payload(&self, symbol: &str, payload: &Value) {
        let Some(mut book) = parse_orderbook_payload(payload) else {
            return;
        };
        let clean = symbol.trim().to_ascii_uppercase();
        if book.symbol.is_empty() {
            book.symbol = clean;
        }
        let target_sym = if !symbol.trim().is_empty() {
            symbol.trim()
        } else {
            book.symbol.as_str()
        };
        if target_sym.is_empty() {
            return;
        }
        if push_book_to_subs(&self.subs, &self.depth_seq, target_sym, &book) {
            (self.repaint)();
        }
    }

    fn fetch_history_with<F, Fut>(
        &self,
        request: HistoryRequest,
        reply: Reply<HistoryPage>,
        fetcher: F,
    ) where
        F: FnOnce(String, String, u32, Option<i64>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, String>> + Send + 'static,
    {
        let symbol = request.symbol.trim().to_string();
        if symbol.is_empty() {
            reply.send(Err(FeedError::SymbolNotFound(request.symbol)));
            return;
        }
        if request.conversion.is_some() {
            reply.send(Err(FeedError::NotSupported));
            return;
        }
        let Some(tf_str) = timeframe_to_pia(request.timeframe) else {
            reply.send(Err(FeedError::NotSupported));
            return;
        };
        if request.count == 0 {
            reply.send(Ok(HistoryPage::new(Vec::new(), true)));
            return;
        }

        let limit = request.count.clamp(1, MAX_PIA_CANDLE_LIMIT) as u32;
        let before_cursor = request.before.map(|dt| dt.timestamp());
        let repaint = Arc::clone(&self.repaint);

        self.rt.spawn(async move {
            let result = match fetcher(symbol, tf_str, limit, before_cursor).await {
                Ok(payload) => history_page_from_pia_payload(&payload, &request, limit),
                Err(err) => Err(map_pia_error(&err)),
            };
            reply.send(result);
            repaint();
        });
    }
}

/// Returns the standard timeframes supported by [`OrcaDatafeed`].
pub fn supported_timeframes() -> Vec<Timeframe> {
    vec![
        Timeframe::Min1,
        Timeframe::Custom(THREE_MIN_SECS),
        Timeframe::Min5,
        Timeframe::Min15,
        Timeframe::Min30,
        Timeframe::Hour1,
        Timeframe::Custom(TWO_HOUR_SECS),
        Timeframe::Hour4,
        Timeframe::Day1,
        Timeframe::Week1,
        Timeframe::Month1,
    ]
}

/// Maps an [`egui_charts::model::Timeframe`] to the resolution string expected by PIA REST APIs.
pub fn timeframe_to_pia(tf: Timeframe) -> Option<String> {
    if tf.is_trade_based() {
        return None;
    }
    match tf {
        Timeframe::Min1 => Some("1".to_string()),
        Timeframe::Min5 => Some("5".to_string()),
        Timeframe::Min15 => Some("15".to_string()),
        Timeframe::Min30 => Some("30".to_string()),
        Timeframe::Hour1 => Some("60".to_string()),
        Timeframe::Hour4 => Some("240".to_string()),
        Timeframe::Day1 => Some("1D".to_string()),
        Timeframe::Week1 => Some("1W".to_string()),
        Timeframe::Month1 => Some("1M".to_string()),
        Timeframe::Custom(secs) if secs.get().is_multiple_of(60) => {
            Some((secs.get() / 60).to_string())
        }
        other => Some(other.as_str().into_owned()),
    }
}

/// Parses PIA candle payload (`items`/`candles`/`data`/array) into sorted, deduplicated [`Bar`]s,
/// ignoring rows with missing or non-finite values.
pub fn parse_pia_bars(payload: &Value) -> Vec<Bar> {
    let Some(rows) = candle_rows(payload) else {
        return Vec::new();
    };
    let mut bars: Vec<Bar> = rows.iter().filter_map(parse_candle_row).collect();
    bars.sort_by_key(|bar| bar.time);
    bars.dedup_by(|later, earlier| {
        if later.time == earlier.time {
            std::mem::swap(later, earlier);
            true
        } else {
            false
        }
    });
    bars
}

fn history_page_from_pia_payload(
    payload: &Value,
    request: &HistoryRequest,
    requested_limit: u32,
) -> Result<HistoryPage, FeedError> {
    if let Some(err_val) = payload.get("error").filter(|v| !v.is_null()) {
        let msg = err_val
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| err_val.to_string());
        return Err(FeedError::Other(msg));
    }

    if !payload.is_object() && !payload.is_array() {
        return Err(FeedError::InvalidData(
            "expected candle payload object or array".to_string(),
        ));
    }
    if payload.is_object() {
        for key in ["items", "candles", "data"] {
            if let Some(field) = payload.get(key) {
                if !field.is_null() && !field.is_array() {
                    return Err(FeedError::InvalidData(format!(
                        "expected `{key}` to be a candle array"
                    )));
                }
            }
        }
    }

    let raw_len = candle_rows(payload).map_or(0, <[Value]>::len);
    let mut bars = parse_pia_bars(payload);

    if let Some(before) = request.before {
        bars.retain(|bar| request.clock.bar_open(bar.time) < before);
    }
    if let Some(since) = request.since {
        bars.retain(|bar| request.clock.bar_open(bar.time) >= since);
    }
    if bars.len() > request.count {
        let drop_count = bars.len() - request.count;
        bars.drain(..drop_count);
    }

    let has_more = payload.get("has_more").and_then(Value::as_bool);
    let next_before = payload.get("next_before").and_then(json_value_timestamp);

    if bars.is_empty() {
        if has_more == Some(true) {
            if let (Some(next_dt), Some(req_before)) = (next_before, request.before) {
                if next_dt < req_before && request.since.is_none_or(|since| next_dt >= since) {
                    return Ok(HistoryPage::new(Vec::new(), false).with_continue_before(next_dt));
                }
            }
        }
        return Ok(HistoryPage::new(Vec::new(), true));
    }

    let end_of_history = match has_more {
        Some(more) => !more,
        None => raw_len < requested_limit as usize,
    };

    Ok(HistoryPage::new(bars, end_of_history))
}

fn map_pia_error(err: &str) -> FeedError {
    let lower = err.to_ascii_lowercase();
    if lower.contains("429") || lower.contains("rate limit") {
        FeedError::RateLimited { retry_after: None }
    } else if lower.contains("not found") || lower.contains("unknown symbol") {
        FeedError::SymbolNotFound(err.to_string())
    } else if lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("dns")
        || lower.contains("hyper")
        || lower.contains("error sending request")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
        || lower.contains("bad gateway")
        || lower.contains("service unavailable")
        || lower.contains("gateway timeout")
    {
        FeedError::Network(err.to_string())
    } else {
        FeedError::Other(err.to_string())
    }
}

fn is_known_fx_code(code: &str) -> bool {
    matches!(
        code,
        "USD" | "EUR" | "GBP" | "JPY" | "CHF" | "CAD" | "AUD" | "NZD" | "SEK" | "NOK" | "SGD"
    )
}

/// Resolves ORCA instrument metadata (symbol type, exchange, quote currency, tick size,
/// decimals, and supported services) for `symbol`.
pub fn resolve_orca_instrument(symbol: &str) -> Result<Instrument, FeedError> {
    let clean = symbol.trim().to_ascii_uppercase();
    if clean.is_empty() {
        return Err(FeedError::SymbolNotFound(symbol.to_string()));
    }

    let canonical = orca_core::chart_history::canonical(&clean);
    let (symbol_type, exchange, currency, tick_size, pip_size, price_decimals) = if canonical
        .ends_with("USDT_PERP")
        || canonical.ends_with("USDT_SPOT")
        || canonical.ends_with("USDT")
        || canonical.ends_with(".PERP")
        || canonical.starts_with("BTC")
        || canonical.starts_with("ETH")
        || canonical.starts_with("SOL")
    {
        let exch = if canonical.ends_with("_PERP") || canonical.ends_with(".PERP") {
            "PIA PERP"
        } else if canonical.ends_with("_SPOT") {
            "PIA SPOT"
        } else {
            "PIA"
        };
        let quote = if canonical.contains("USDT") {
            "USDT"
        } else {
            "USD"
        };
        let (tick, decimals) = if canonical.starts_with("BTC") {
            (0.1, 2)
        } else {
            (0.01, 2)
        };
        (SymbolType::Crypto, exch, quote, tick, None, decimals)
    } else if canonical.starts_with("XAU") || canonical.starts_with("XAG") {
        let (tick, decimals) = if canonical.starts_with("XAG") {
            (0.001, 3)
        } else {
            (0.01, 2)
        };
        (SymbolType::Commodity, "PIA", "USD", tick, None, decimals)
    } else if matches!(
        canonical.as_str(),
        "XTIUSD" | "XBRUSD" | "NAT.GAS" | "USOIL" | "UKOIL"
    ) {
        (SymbolType::Commodity, "PIA", "USD", 0.01, None, 2)
    } else if canonical == "US10Y" || canonical.contains("TREASURY") || canonical.contains("BOND") {
        (SymbolType::Bond, "PIA", "USD", 0.001, None, 3)
    } else if canonical.starts_with("FH_") || canonical == "DXY" {
        (SymbolType::Index, "PIA", "USD", 0.01, None, 2)
    } else if canonical.len() == 6
        && is_known_fx_code(&canonical[..3])
        && is_known_fx_code(&canonical[3..6])
    {
        let quote = &canonical[3..6];
        if quote == "JPY" {
            (SymbolType::Forex, "PIA", quote, 0.001, Some(0.01), 3)
        } else {
            (SymbolType::Forex, "PIA", quote, 0.00001, Some(0.0001), 5)
        }
    } else {
        (SymbolType::Stock, "PIA", "USD", 0.01, None, 2)
    };

    let mut instrument = Instrument::new(clean)
        .with_symbol_type(symbol_type)
        .with_exchange(exchange)
        .with_currency(currency)
        .with_tick_size(tick_size)
        .with_price_decimals(price_decimals)
        .with_time_zone(TimezoneId::utc())
        .with_data_status(DataStatus::Realtime)
        .with_supported_timeframes(supported_timeframes())
        .with_services([
            FeedService::LiveTrades,
            FeedService::TradeSides,
            FeedService::BestBidAsk,
            FeedService::Depth,
        ]);

    if let Some(pip) = pip_size {
        instrument = instrument.with_pip_size(pip);
    }

    Ok(instrument)
}

fn resolve_instrument(symbol: &str) -> Result<Instrument, FeedError> {
    resolve_orca_instrument(symbol)
}

fn json_f64_any(val: &Value) -> Option<f64> {
    val.as_f64()
        .or_else(|| val.as_str()?.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn parse_orderbook_side(raw: Option<&Vec<Value>>, descending: bool) -> Vec<OrderBookLevel> {
    const MAX_LEVELS: usize = 500;
    let Some(items) = raw else {
        return Vec::new();
    };
    let mut levels: Vec<OrderBookLevel> = items
        .iter()
        .filter_map(|item| {
            if let Some(arr) = item.as_array() {
                let price = json_f64_any(arr.first()?)?;
                let size = json_f64_any(arr.get(1)?)?;
                let order_cnt = arr
                    .get(2)
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok());
                Some(OrderBookLevel {
                    price,
                    size,
                    order_cnt,
                })
            } else {
                let price = json_f64_any(item.get("price").or_else(|| item.get("p"))?)?;
                let size_val = item
                    .get("size")
                    .or_else(|| item.get("qty"))
                    .or_else(|| item.get("quantity"))
                    .or_else(|| item.get("amount"))
                    .or_else(|| item.get("q"))?;
                let size = json_f64_any(size_val)?;
                let order_cnt = item
                    .get("order_cnt")
                    .or_else(|| item.get("count"))
                    .or_else(|| item.get("orders"))
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok());
                Some(OrderBookLevel {
                    price,
                    size,
                    order_cnt,
                })
            }
        })
        .collect();

    if descending {
        levels.sort_by(|a, b| b.price.total_cmp(&a.price));
    } else {
        levels.sort_by(|a, b| a.price.total_cmp(&b.price));
    }

    let mut merged: Vec<OrderBookLevel> = Vec::with_capacity(levels.len().min(MAX_LEVELS));
    for lvl in levels {
        if let Some(prev) = merged.last_mut() {
            if (prev.price - lvl.price).abs() <= f64::EPSILON * lvl.price.max(1.0) {
                let combined = prev.size + lvl.size;
                if combined.is_finite() {
                    prev.size = combined;
                }
                if let Some(cnt) = lvl.order_cnt {
                    prev.order_cnt = Some(prev.order_cnt.unwrap_or(0).saturating_add(cnt));
                }
                continue;
            }
        }
        if merged.len() >= MAX_LEVELS {
            break;
        }
        merged.push(lvl);
    }
    merged
}

/// Parses a PIA REST or WebSocket Level-2 orderbook payload (`bids`/`asks` tuples or objects,
/// including `data`/`orderbook` wrappers) into a sorted [`egui_charts::model::OrderBook`].
pub fn parse_orderbook_payload(payload: &Value) -> Option<OrderBook> {
    if !payload.is_object() {
        return None;
    }
    if payload.get("synthetic").and_then(Value::as_bool) == Some(true) {
        return None;
    }

    let root = payload
        .get("orderbook")
        .or_else(|| payload.get("data"))
        .filter(|v| v.is_object() && v.get("bids").is_some() && v.get("asks").is_some())
        .unwrap_or(payload);

    let bids = parse_orderbook_side(root.get("bids").and_then(Value::as_array), true);
    let asks = parse_orderbook_side(root.get("asks").and_then(Value::as_array), false);
    if bids.is_empty() || asks.is_empty() {
        return None;
    }

    let symbol = root
        .get("symbol")
        .or_else(|| root.get("s"))
        .or_else(|| payload.get("symbol"))
        .or_else(|| payload.get("s"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();

    let ts = ["ts", "timestamp", "t", "time"]
        .iter()
        .find_map(|key| root.get(*key).or_else(|| payload.get(*key)))
        .and_then(json_value_timestamp)
        .unwrap_or_else(Utc::now);

    Some(OrderBook {
        ts,
        symbol,
        bids,
        asks,
    })
}

fn push_book_to_subs(
    subs: &Mutex<HashMap<SubscriptionId, ActiveSub>>,
    depth_seq: &AtomicU64,
    target_symbol: &str,
    book: &OrderBook,
) -> bool {
    let targets: Vec<(String, Sink)> = {
        let mut guard = lock_or_recover(subs);
        guard.retain(|_, sub| sub.sink.is_active());
        guard
            .values()
            .filter(|sub| same_symbol(&sub.symbol, target_symbol))
            .map(|sub| (sub.symbol.clone(), sub.sink.clone()))
            .collect()
    };
    if targets.is_empty() {
        return false;
    }
    let seq = depth_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let l1 = book.to_level1();
    for (sub_sym, sink) in targets {
        let mut routed = book.clone();
        routed.symbol = sub_sym.clone();
        sink.push_depth_snapshot(seq, routed);
        if let Some(mut quote) = l1.clone() {
            quote.symbol = sub_sym;
            sink.push_quote(quote);
        }
    }
    true
}

fn normalized_symbol_key(symbol: &str) -> String {
    let canonical = orca_core::chart_history::canonical(symbol);
    canonical
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '-' | '_'))
        .collect()
}

fn same_symbol(a: &str, b: &str) -> bool {
    let clean_a = a.trim();
    let clean_b = b.trim();
    if clean_a.is_empty() || clean_b.is_empty() {
        return false;
    }
    clean_a.eq_ignore_ascii_case(clean_b)
        || normalized_symbol_key(clean_a) == normalized_symbol_key(clean_b)
}

fn market_tick_to_chart_tick(tick: &MarketTick) -> Option<Tick> {
    if !tick.p.is_finite() || tick.p <= 0.0 || tick.t <= 0 {
        return None;
    }
    let tick_ms = if tick.t < 100_000_000_000 {
        tick.t.saturating_mul(1000)
    } else {
        tick.t
    };
    let ts = DateTime::from_timestamp_millis(tick_ms)?;
    let size = if tick.live == Some(false) {
        0.0
    } else if tick.v.is_finite() && tick.v >= 0.0 {
        tick.v
    } else {
        0.0
    };
    let side = match tick.d {
        1 => Some(OrderSide::Buy),
        -1 => Some(OrderSide::Sell),
        _ => None,
    };

    let mut chart_tick = Tick::new(ts, tick.p, size, side);
    if let (Some(bid), Some(ask)) = (tick.bid, tick.ask) {
        if bid.is_finite() && ask.is_finite() && bid > 0.0 && ask > 0.0 {
            chart_tick = chart_tick.with_bid_ask(bid, ask);
        }
    }
    Some(chart_tick)
}

fn push_market_tick_to_sink(sub_sym: &str, sink: &Sink, tick: &MarketTick) -> bool {
    let Some(chart_tick) = market_tick_to_chart_tick(tick) else {
        return false;
    };
    sink.push_tick(chart_tick.clone());
    if let Some((bid, ask)) = tick
        .bid
        .zip(tick.ask)
        .filter(|(b, a)| b.is_finite() && a.is_finite() && *b > 0.0 && *a > 0.0)
    {
        sink.push_quote(Level1Quote {
            ts: chart_tick.ts,
            symbol: sub_sym.to_string(),
            bid,
            bid_size: 0.0,
            ask,
            ask_size: 0.0,
        });
    }
    true
}

fn dispatch_realtime_event(
    subs: &Mutex<HashMap<SubscriptionId, ActiveSub>>,
    depth_seq: &AtomicU64,
    repaint: &(dyn Fn() + Send + Sync),
    event: &RealtimeEvent,
) {
    match event {
        RealtimeEvent::Connected | RealtimeEvent::Disconnected(_) => {
            let status = if matches!(event, RealtimeEvent::Connected) {
                FeedStatus::Live
            } else {
                FeedStatus::Disconnected
            };
            let sinks: Vec<Sink> = {
                let mut guard = lock_or_recover(subs);
                guard.retain(|_, sub| sub.sink.is_active());
                guard.values().map(|sub| sub.sink.clone()).collect()
            };
            if sinks.is_empty() {
                return;
            }
            for sink in sinks {
                sink.set_status(status);
            }
            repaint();
        }
        RealtimeEvent::TickBatch {
            ticks,
            active_ticks,
            ..
        } => {
            if ticks.is_empty() && active_ticks.is_empty() {
                return;
            }
            let targets: Vec<(String, Sink)> = {
                let mut guard = lock_or_recover(subs);
                guard.retain(|_, sub| sub.sink.is_active());
                guard
                    .values()
                    .map(|sub| (sub.symbol.clone(), sub.sink.clone()))
                    .collect()
            };
            if targets.is_empty() {
                return;
            }

            let mut pushed = false;
            let mut fed_by_active = vec![false; targets.len()];
            for raw in active_ticks {
                let Some(tick) = orca_core::market_ipc::market_tick_from_json(raw, true) else {
                    continue;
                };
                for (idx, (sub_sym, sink)) in targets.iter().enumerate() {
                    if same_symbol(sub_sym, &tick.s) && push_market_tick_to_sink(sub_sym, sink, &tick)
                    {
                        fed_by_active[idx] = true;
                        pushed = true;
                    }
                }
            }

            for tick in ticks {
                for (idx, (sub_sym, sink)) in targets.iter().enumerate() {
                    if !fed_by_active[idx]
                        && same_symbol(sub_sym, &tick.s)
                        && push_market_tick_to_sink(sub_sym, sink, tick)
                    {
                        pushed = true;
                    }
                }
            }

            if pushed {
                repaint();
            }
        }
        RealtimeEvent::Orderbook(payload) => {
            if let Some(book) = parse_orderbook_payload(payload) {
                if !book.symbol.is_empty()
                    && push_book_to_subs(subs, depth_seq, &book.symbol, &book)
                {
                    repaint();
                }
            }
        }
        RealtimeEvent::Status(_) => {}
    }
}

impl Datafeed for OrcaDatafeed {
    fn capabilities(&self, reply: Reply<FeedCapabilities>) {
        let caps = FeedCapabilities::new()
            .with_timeframes(supported_timeframes())
            .with_symbol_types([
                SymbolType::Crypto,
                SymbolType::Forex,
                SymbolType::Commodity,
                SymbolType::Index,
                SymbolType::Stock,
                SymbolType::Futures,
                SymbolType::Bond,
                SymbolType::Cfd,
            ])
            .with_services([
                FeedService::LiveTrades,
                FeedService::TradeSides,
                FeedService::BestBidAsk,
                FeedService::Depth,
            ]);
        reply.send(Ok(caps));
    }

    fn resolve(&self, symbol: &str, reply: Reply<Instrument>) {
        reply.send(resolve_instrument(symbol));
    }

    fn history(&self, request: HistoryRequest, reply: Reply<HistoryPage>) {
        let pia = Arc::clone(&self.pia);
        self.fetch_history_with(
            request,
            reply,
            move |symbol, tf, limit, before| async move {
                pia.get_candles_with_fallback(&symbol, &tf, Some(limit), before)
                    .await
            },
        );
    }

    fn subscribe(&self, subscription: Subscription) {
        let latest = self.pia.latest_status();
        let connected = latest.get("connected").and_then(Value::as_bool) == Some(true);
        let initial_status = if connected {
            FeedStatus::Live
        } else if self.pia.is_realtime_running() {
            FeedStatus::Connecting
        } else {
            FeedStatus::Disconnected
        };
        subscription.sink.set_status(initial_status);

        let symbol = subscription.symbol.trim().to_string();
        {
            let mut guard = lock_or_recover(&self.subs);
            guard.retain(|_, sub| sub.sink.is_active());
            guard.insert(
                subscription.id,
                ActiveSub {
                    symbol: symbol.clone(),
                    sink: subscription.sink,
                },
            );
        }

        if !symbol.is_empty() && self.pia.is_realtime_running() {
            let pia = Arc::clone(&self.pia);
            let canonical = orca_core::chart_history::canonical(&symbol);
            self.rt.spawn(async move {
                let _ = pia
                    .subscribe_symbols(vec![canonical], None, Some(true))
                    .await;
            });
        }
    }

    fn unsubscribe(&self, id: SubscriptionId) {
        let mut guard = lock_or_recover(&self.subs);
        guard.remove(&id);
        guard.retain(|_, sub| sub.sink.is_active());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeDelta, Utc};
    use egui_charts::data::{FeedError, ReplyReader, SinkReader};
    use egui_charts::model::{BarClock, DataStatus, FeedService, SymbolType, Timeframe};
    use serde_json::json;
    use std::num::NonZeroU64;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn datafeed_capabilities_and_resolve_return_expected_instrument_metadata() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let pia = Arc::new(PiaService::default());
        let feed = OrcaDatafeed::new(rt.handle().clone(), pia, Arc::new(|| {}));

        let (cap_reader, cap_reply) = ReplyReader::new();
        feed.capabilities(cap_reply);
        let caps = cap_reader
            .take()
            .expect("capabilities reply sent")
            .expect("capabilities ok");
        let timeframes = caps.timeframes.as_ref().expect("timeframes reported");
        assert!(timeframes.contains(&Timeframe::Min1));
        assert!(timeframes.contains(&Timeframe::Min5));
        assert!(timeframes.contains(&Timeframe::Hour1));
        assert!(timeframes.contains(&Timeframe::Day1));
        assert!(caps
            .symbol_types
            .as_ref()
            .is_some_and(|t| t.contains(&SymbolType::Crypto) && t.contains(&SymbolType::Forex)));
        assert!(caps.offers(FeedService::LiveTrades));

        let (btc_reader, btc_reply) = ReplyReader::new();
        feed.resolve("BTCUSDT_PERP", btc_reply);
        let btc = btc_reader
            .take()
            .expect("btc resolve sent")
            .expect("btc resolve ok");
        assert_eq!(btc.symbol, "BTCUSDT_PERP");
        assert_eq!(btc.symbol_type, Some(SymbolType::Crypto));
        assert_eq!(btc.currency.as_deref(), Some("USDT"));
        assert_eq!(btc.data_status, Some(DataStatus::Realtime));
        assert!(btc.tick_size.is_some_and(|t| t > 0.0 && t.is_finite()));

        let (fx_reader, fx_reply) = ReplyReader::new();
        feed.resolve("EURUSD", fx_reply);
        let eurusd = fx_reader
            .take()
            .expect("fx resolve sent")
            .expect("fx resolve ok");
        assert_eq!(eurusd.symbol_type, Some(SymbolType::Forex));
        assert_eq!(eurusd.tick_size, Some(0.00001));
        assert_eq!(eurusd.pip_size, Some(0.0001));
        assert_eq!(eurusd.price_decimals, Some(5));

        let (jpy_reader, jpy_reply) = ReplyReader::new();
        feed.resolve("USDJPY", jpy_reply);
        let usdjpy = jpy_reader
            .take()
            .expect("jpy resolve sent")
            .expect("jpy resolve ok");
        assert_eq!(usdjpy.symbol_type, Some(SymbolType::Forex));
        assert_eq!(usdjpy.tick_size, Some(0.001));
        assert_eq!(usdjpy.price_decimals, Some(3));

        let (gold_reader, gold_reply) = ReplyReader::new();
        feed.resolve("XAUUSD", gold_reply);
        let xau = gold_reader
            .take()
            .expect("gold resolve sent")
            .expect("gold resolve ok");
        assert_eq!(xau.symbol_type, Some(SymbolType::Commodity));
        assert_eq!(xau.currency.as_deref(), Some("USD"));

        let (empty_reader, empty_reply) = ReplyReader::new();
        feed.resolve("   ", empty_reply);
        assert!(matches!(
            empty_reader.take(),
            Some(Err(FeedError::SymbolNotFound(_)))
        ));
    }

    #[test]
    fn datafeed_history_converts_pia_rows_and_handles_empty_or_malformed_safely() {
        let payload = json!({
            "items": [
                {"time": 1_700_000_400, "open": 102.0, "high": 103.0, "low": 101.0, "close": 102.5, "volume": 10.0},
                {"time": 1_700_000_100_000_i64, "open": "100.0", "high": "101.0", "low": "99.0", "close": "100.5", "tick_count": "5.0"},
                {"time": 1_700_000_700, "open": 102.5, "high": 103.0, "low": 102.0, "close": "NaN"},
                {"time": 1_700_001_000, "open": 0.0, "high": 104.0, "low": 102.0, "close": 103.0}
            ]
        });
        let bars = parse_pia_bars(&payload);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].time.timestamp(), 1_700_000_100);
        assert_eq!(bars[0].volume, 5.0);
        assert_eq!(bars[1].time.timestamp(), 1_700_000_400);

        assert!(parse_pia_bars(&json!({})).is_empty());
        assert!(parse_pia_bars(&json!({"items": []})).is_empty());
        assert!(parse_pia_bars(&json!("malformed")).is_empty());

        let before_dt = DateTime::from_timestamp(1_700_000_400, 0).expect("valid timestamp");
        let mut bounded_req = HistoryRequest::new("BTCUSDT_PERP", Timeframe::Min5, 100);
        bounded_req.before = Some(before_dt);
        let bounded_page =
            history_page_from_pia_payload(&payload, &bounded_req, 100).expect("bounded history ok");
        assert_eq!(bounded_page.bars.len(), 1);
        assert_eq!(bounded_page.bars[0].time.timestamp(), 1_700_000_100);
        assert!(bounded_page.end_of_history);

        let continue_payload = json!({
            "items": [],
            "has_more": true,
            "next_before": 1_699_999_000
        });
        let continue_page = history_page_from_pia_payload(&continue_payload, &bounded_req, 100)
            .expect("continue page ok");
        assert!(continue_page.bars.is_empty());
        assert!(!continue_page.end_of_history);
        assert_eq!(
            continue_page.continue_before,
            DateTime::from_timestamp(1_699_999_000, 0)
        );

        let mut since_bounded_req = bounded_req.clone();
        since_bounded_req.since = DateTime::from_timestamp(1_699_999_500, 0);
        let clamped_page =
            history_page_from_pia_payload(&continue_payload, &since_bounded_req, 100)
                .expect("clamped continue page ok");
        assert!(clamped_page.bars.is_empty());
        assert!(clamped_page.end_of_history);
        assert_eq!(clamped_page.continue_before, None);

        for transient_err in [
            "HTTP 502 Bad Gateway",
            "upstream 503 Service Unavailable",
            "504 Gateway Timeout",
        ] {
            assert!(matches!(
                map_pia_error(transient_err),
                FeedError::Network(_)
            ));
        }

        let malformed_arr = history_page_from_pia_payload(
            &json!({"items": "not-an-array"}),
            &HistoryRequest::new("BTCUSDT_PERP", Timeframe::Min5, 100),
            100,
        );
        assert!(matches!(malformed_arr, Err(FeedError::InvalidData(_))));

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("build runtime");
        let repaints = Arc::new(AtomicUsize::new(0));
        let pia = Arc::new(PiaService::default());
        let feed = OrcaDatafeed::new(
            rt.handle().clone(),
            pia,
            Arc::new({
                let repaints = Arc::clone(&repaints);
                move || {
                    repaints.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );

        let (reader, reply) = ReplyReader::new();
        feed.history(HistoryRequest::new("", Timeframe::Min5, 100), reply);
        assert!(matches!(
            reader.take(),
            Some(Err(FeedError::SymbolNotFound(_)))
        ));

        let (conv_reader, conv_reply) = ReplyReader::new();
        let mut conv_req = HistoryRequest::new("BTCUSDT_PERP", Timeframe::Min5, 100);
        conv_req.conversion = Some("EUR".to_string());
        feed.history(conv_req, conv_reply);
        assert!(matches!(
            conv_reader.take(),
            Some(Err(FeedError::NotSupported))
        ));

        let (tick_tf_reader, tick_tf_reply) = ReplyReader::new();
        feed.history(
            HistoryRequest::new(
                "BTCUSDT_PERP",
                Timeframe::Ticks(NonZeroU64::new(10).expect("non-zero")),
                100,
            ),
            tick_tf_reply,
        );
        assert!(matches!(
            tick_tf_reader.take(),
            Some(Err(FeedError::NotSupported))
        ));

        let (async_reader, async_reply) = ReplyReader::new();
        feed.fetch_history_with(
            HistoryRequest::new("BTCUSDT_PERP", Timeframe::Min5, 2),
            async_reply,
            |_sym, tf, limit, before| async move {
                assert_eq!(tf, "5");
                assert_eq!(limit, 2);
                assert_eq!(before, None);
                Ok(json!({
                    "candles": [
                        {"time": 1_700_000_000, "open": 100.0, "high": 102.0, "low": 99.0, "close": 101.0, "volume": 3.0},
                        {"time": 1_700_000_300, "open": 101.0, "high": 103.0, "low": 100.0, "close": 102.0, "volume": 4.0}
                    ],
                    "has_more": true
                }))
            },
        );
        let page = wait_for_reply(&async_reader)
            .expect("async reply")
            .expect("async page ok");
        assert_eq!(page.bars.len(), 2);
        assert!(!page.end_of_history);
        assert!(repaints.load(Ordering::SeqCst) >= 1);

        let (err_reader, err_reply) = ReplyReader::new();
        feed.fetch_history_with(
            HistoryRequest::new("BTCUSDT_PERP", Timeframe::Min5, 10),
            err_reply,
            |_, _, _, _| async move { Err("connection timed out".to_string()) },
        );
        assert!(matches!(
            wait_for_reply(&err_reader),
            Some(Err(FeedError::Network(_)))
        ));
    }

    #[test]
    fn datafeed_subscribe_pushes_live_ticks_and_unsubscribe_cleans_up_without_leaking() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let repaints = Arc::new(AtomicUsize::new(0));
        let pia = Arc::new(PiaService::default());
        let feed = OrcaDatafeed::new(
            rt.handle().clone(),
            pia,
            Arc::new({
                let repaints = Arc::clone(&repaints);
                move || {
                    repaints.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );

        let (reader_a, sink_a) =
            SinkReader::new("BTCUSDT_PERP", BarClock::new(Timeframe::Min5), None);
        let sub_a = Subscription::new("BTCUSDT_PERP", Timeframe::Min5, sink_a);
        let sub_a_id = sub_a.id;
        feed.subscribe(sub_a);

        let (reader_b, sink_b) =
            SinkReader::new("ETHUSDT_PERP", BarClock::new(Timeframe::Min5), None);
        let sub_b = Subscription::new("ETHUSDT_PERP", Timeframe::Min5, sink_b);
        let sub_b_id = sub_b.id;
        feed.subscribe(sub_b);

        assert_eq!(lock_or_recover(&feed.subs).len(), 2);

        let base = BarClock::new(Timeframe::Min5).bar_open(Utc::now() - TimeDelta::minutes(5))
            + TimeDelta::seconds(10);
        let ts_ms = base.timestamp_millis();
        dispatch_realtime_event(
            &feed.subs,
            &feed.depth_seq,
            &*feed.repaint,
            &RealtimeEvent::TickBatch {
                ticks: vec![
                    MarketTick {
                        s: "BTCUSDT_PERP".to_string(),
                        p: 95_100.0,
                        t: ts_ms,
                        v: 1.5,
                        d: 1,
                        live: Some(true),
                        ..Default::default()
                    },
                    MarketTick {
                        s: "BTCUSDT_PERP".to_string(),
                        p: 95_250.0,
                        t: ts_ms + 100,
                        v: 0.5,
                        d: 1,
                        live: Some(true),
                        ..Default::default()
                    },
                ],
                active_ticks: Vec::new(),
                other_events: Vec::new(),
            },
        );

        let updates_a = reader_a.take();
        assert_eq!(updates_a.bars.len(), 1);
        assert_eq!(updates_a.bars[0].open, 95_100.0);
        assert_eq!(updates_a.bars[0].close, 95_250.0);
        assert_eq!(updates_a.bars[0].volume, 2.0);
        assert!(reader_b.take().bars.is_empty());

        feed.unsubscribe(sub_a_id);
        assert_eq!(lock_or_recover(&feed.subs).len(), 1);

        dispatch_realtime_event(
            &feed.subs,
            &feed.depth_seq,
            &*feed.repaint,
            &RealtimeEvent::TickBatch {
                ticks: vec![MarketTick {
                    s: "BTCUSDT_PERP".to_string(),
                    p: 96_000.0,
                    t: ts_ms + 200,
                    v: 1.0,
                    d: 1,
                    live: Some(true),
                    ..Default::default()
                }],
                active_ticks: Vec::new(),
                other_events: Vec::new(),
            },
        );
        assert!(reader_a.take().bars.is_empty());

        feed.unsubscribe(sub_b_id);
        assert!(lock_or_recover(&feed.subs).is_empty());
        assert!(repaints.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn datafeed_pushes_parsed_orderbook_snapshots_to_matching_subscriptions() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let repaints = Arc::new(AtomicUsize::new(0));
        let pia = Arc::new(PiaService::default());
        let feed = OrcaDatafeed::new(
            rt.handle().clone(),
            pia,
            Arc::new({
                let repaints = Arc::clone(&repaints);
                move || {
                    repaints.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );

        let (reader_btc, sink_btc) =
            SinkReader::new("BTCUSDT_PERP", BarClock::new(Timeframe::Min5), Some(0.1));
        feed.subscribe(Subscription::new("BTCUSDT_PERP", Timeframe::Min5, sink_btc));
        let (reader_eth, sink_eth) =
            SinkReader::new("ETHUSDT_PERP", BarClock::new(Timeframe::Min5), Some(0.01));
        feed.subscribe(Subscription::new("ETHUSDT_PERP", Timeframe::Min5, sink_eth));

        // 1. Tuple payload with out-of-order levels + non-finite level filtered out.
        let rest_payload = json!({
            "ts": 1_700_000_500_i64,
            "bids": [[94_990.0, 1.2], [95_000.0, 2.5], [95_000.0, 0.5], ["NaN", 1.0]],
            "asks": [[95_020.0, 3.0], [95_010.0, 1.5]]
        });
        feed.push_orderbook_payload("BTCUSDT_PERP", &rest_payload);

        let upd = reader_btc.take();
        let book = upd
            .book
            .expect("BTC subscription should receive depth book");
        assert_eq!(book.symbol, "BTCUSDT_PERP");
        assert_eq!(book.bids.len(), 2);
        assert_eq!(book.bids[0].price, 95_000.0);
        assert!((book.bids[0].size - 3.0).abs() < 1e-9);
        assert_eq!(book.bids[1].price, 94_990.0);
        assert_eq!(book.asks.len(), 2);
        assert_eq!(book.asks[0].price, 95_010.0);
        let l1 = upd.quote.expect("L1 quote derived from best bid/ask");
        assert_eq!(l1.bid, 95_000.0);
        assert_eq!(l1.ask, 95_010.0);
        assert!(reader_eth.take().book.is_none());

        // 2. Object-style realtime payload wrapped in `data`.
        let ws_payload = json!({
            "data": {
                "symbol": "ETHUSDT_PERP",
                "bids": [{"price": "3340.5", "size": "4.0"}],
                "asks": [{"price": "3341.0", "qty": "2.5"}]
            }
        });
        dispatch_realtime_event(
            &feed.subs,
            &feed.depth_seq,
            &*feed.repaint,
            &RealtimeEvent::Orderbook(ws_payload),
        );
        let eth_upd = reader_eth.take();
        let eth_book = eth_upd
            .book
            .expect("ETH subscription should receive WS depth");
        assert_eq!(eth_book.bids[0].price, 3340.5);
        assert_eq!(eth_book.asks[0].price, 3341.0);
        assert!(repaints.load(Ordering::SeqCst) >= 2);
    }

    #[test]
    fn datafeed_prefers_active_ticks_stream_without_dropping_intermediate_prices() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let repaints = Arc::new(AtomicUsize::new(0));
        let pia = Arc::new(PiaService::default());
        let feed = OrcaDatafeed::new(
            rt.handle().clone(),
            pia,
            Arc::new({
                let repaints = Arc::clone(&repaints);
                move || {
                    repaints.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );

        let (reader_btc, sink_btc) =
            SinkReader::new("BTCUSDT_PERP", BarClock::new(Timeframe::Min5), None);
        feed.subscribe(Subscription::new("BTCUSDT_PERP", Timeframe::Min5, sink_btc));
        let (reader_eth, sink_eth) =
            SinkReader::new("ETHUSDT_PERP", BarClock::new(Timeframe::Min5), None);
        feed.subscribe(Subscription::new("ETHUSDT_PERP", Timeframe::Min5, sink_eth));

        let base = BarClock::new(Timeframe::Min5).bar_open(Utc::now() - TimeDelta::minutes(5))
            + TimeDelta::seconds(15);
        let ts_ms = base.timestamp_millis();

        dispatch_realtime_event(
            &feed.subs,
            &feed.depth_seq,
            &*feed.repaint,
            &RealtimeEvent::TickBatch {
                ticks: vec![
                    MarketTick {
                        s: "BTCUSDT_PERP".to_string(),
                        p: 95_300.0,
                        t: ts_ms + 200,
                        v: 0.5,
                        d: 1,
                        live: Some(true),
                        ..Default::default()
                    },
                    MarketTick {
                        s: "ETHUSDT_PERP".to_string(),
                        p: 3_400.0,
                        t: ts_ms + 250,
                        v: 2.0,
                        d: 1,
                        live: Some(true),
                        ..Default::default()
                    },
                ],
                active_ticks: vec![
                    json!({"symbol": "BTCUSDT_PERP", "price": 95_100.0, "timestamp_ms": ts_ms, "quantity": 1.0}),
                    json!({"symbol": "BTCUSDT_PERP", "price": 95_400.0, "timestamp_ms": ts_ms + 100, "quantity": 0.25}),
                    json!({"symbol": "BTCUSDT_PERP", "price": 95_300.0, "timestamp_ms": ts_ms + 200, "quantity": 0.5}),
                ],
                other_events: Vec::new(),
            },
        );

        let btc_upd = reader_btc.take();
        assert_eq!(btc_upd.bars.len(), 1);
        // Active burst captured low=95100, high=95400, close=95300 and exact summed volume=1.75 (no double-apply from ticks).
        assert_eq!(btc_upd.bars[0].open, 95_100.0);
        assert_eq!(btc_upd.bars[0].high, 95_400.0);
        assert_eq!(btc_upd.bars[0].close, 95_300.0);
        assert!((btc_upd.bars[0].volume - 1.75).abs() < 1e-9);

        let eth_upd = reader_eth.take();
        assert_eq!(eth_upd.bars.len(), 1);
        assert_eq!(eth_upd.bars[0].close, 3_400.0);
        assert!((eth_upd.bars[0].volume - 2.0).abs() < 1e-9);
    }

    fn wait_for_reply<T: Send + 'static>(reader: &ReplyReader<T>) -> Option<Result<T, FeedError>> {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if let Some(res) = reader.take() {
                return Some(res);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        reader.take()
    }
}
