use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Utc};
use orca_core::{chart_history::canonical, market_ipc::MarketTick, treasury::TreasuryQuote};
use serde_json::Value;

pub const MOVERS_MAX_AGE_MS: i64 = 5 * 60_000;
const MAX_SAFE_TIMESTAMP_MS: i64 = 8_640_000_000_000_000;

const PRIORITY_SYMBOLS: &[&str] = &[
    "BTCUSDT_PERP",
    "BTCUSDT_SPOT",
    "ETHUSDT_PERP",
    "ETHUSDT_SPOT",
    "SOLUSDT_PERP",
    "SOLUSDT_SPOT",
    "XAUUSD",
    "FH_NAS100",
    "EURUSD",
    "USDJPY",
    "GBPUSD",
    "BTCUSD",
    "BTCUSD.PERP",
    "ETHUSD",
];

#[derive(Debug, Clone, PartialEq)]
pub struct WatchlistRow {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub last: f64,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub pct_24h: Option<f64>,
    pub change_basis: Option<String>,
    pub high_24h: Option<f64>,
    pub low_24h: Option<f64>,
    pub volume_24h: Option<f64>,
    pub spark: Vec<f64>,
    pub source: Option<String>,
    pub received_at_ms: Option<i64>,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CrossAssetGroup {
    pub category: String,
    pub total: usize,
    pub rows: Vec<WatchlistRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarketMoverRow {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub last: f64,
    pub change_pct: f64,
    pub change_basis: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarketMoversSummary {
    pub category: String,
    pub loaded: usize,
    pub valid: usize,
    pub missing: usize,
    pub stale: usize,
    pub advancing: usize,
    pub declining: usize,
    pub unchanged: usize,
    pub advancing_pct: Option<f64>,
    pub gainers: Vec<MarketMoverRow>,
    pub losers: Vec<MarketMoverRow>,
    pub prices: Vec<WatchlistRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderBookLevelView {
    pub price: f64,
    pub size: f64,
    pub cumulative: f64,
    pub is_wall: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderBookView {
    pub symbol: String,
    pub bids: Vec<OrderBookLevelView>,
    pub asks: Vec<OrderBookLevelView>,
    pub best_bid: f64,
    pub best_ask: f64,
    pub spread: f64,
    pub spread_bps: Option<f64>,
    pub mid: f64,
    pub wall_threshold: f64,
    pub max_level_size: f64,
    pub max_cumulative: f64,
    pub venue: Option<String>,
    pub instrument_id: Option<String>,
    pub size_unit: Option<String>,
    pub depth_type: Option<String>,
    pub source_timestamp_ms: Option<i64>,
    pub received_at_ms: Option<i64>,
    pub is_live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeTapeSide {
    Buy,
    Sell,
    Quote,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TradeTapeEntry {
    pub symbol: String,
    pub side: TradeTapeSide,
    pub price: f64,
    pub size: f64,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewsWireItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub url: String,
    pub media_url: Option<String>,
    pub published_at: Option<i64>,
    pub impact: Option<String>,
    pub sentiment: Option<String>,
    pub summary: String,
    pub content: String,
    pub symbols: Vec<String>,
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialPostItem {
    pub id: String,
    pub platform: String,
    pub author_display_name: String,
    pub author_username: String,
    pub text: String,
    pub url: Option<String>,
    pub created_at: Option<i64>,
    pub created_at_raw: Option<String>,
    pub media_urls: Vec<String>,
    pub sentiment: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarImpact {
    High,
    Medium,
    Low,
    Unknown,
}

impl CalendarImpact {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "HIGH",
            Self::Medium => "MED",
            Self::Low => "LOW",
            Self::Unknown => "UNK",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarPhase {
    Upcoming,
    AwaitingActual,
    ActualReported,
    TimeUnverified,
}

impl CalendarPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Upcoming => "Upcoming",
            Self::AwaitingActual => "Awaiting actual",
            Self::ActualReported => "Actual reported",
            Self::TimeUnverified => "Time unverified",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MacroCalendarItem {
    pub id: Option<String>,
    pub title: String,
    pub country: Option<String>,
    pub currency: Option<String>,
    pub timestamp_ms: Option<i64>,
    pub time_label: String,
    pub actual: String,
    pub forecast: String,
    pub previous: String,
    pub impact: CalendarImpact,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsLiquidityView {
    pub source: String,
    pub as_of: String,
    pub score: Option<u8>,
    pub label: Option<String>,
    pub net: Option<f64>,
    pub trend: Option<f64>,
    pub fed: Option<f64>,
    pub tga: Option<f64>,
    pub rrp: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FearGreedComponent {
    pub name: String,
    pub val: f64,
    pub desc: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FearGreedView {
    pub score: f64,
    pub label: String,
    pub timestamp_ms: Option<i64>,
    pub components: Vec<FearGreedComponent>,
}

fn json_f64(value: &Value) -> Option<f64> {
    let n = match value {
        Value::Number(num) => num.as_f64()?,
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            trimmed.parse::<f64>().ok()?
        }
        _ => return None,
    };
    n.is_finite().then_some(n)
}

fn json_pos_f64(value: &Value) -> Option<f64> {
    json_f64(value).filter(|n| *n > 0.0)
}

fn json_nonneg_f64(value: &Value) -> Option<f64> {
    json_f64(value).filter(|n| *n >= 0.0)
}

fn json_str(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn json_first_f64(obj: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| obj.get(*k).and_then(json_f64))
}

fn json_first_pos_f64(obj: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(json_pos_f64))
}

fn json_first_nonneg_f64(obj: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(json_nonneg_f64))
}

fn json_first_str(obj: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| obj.get(*k).and_then(json_str))
}

fn json_timestamp_ms(value: &Value) -> Option<i64> {
    if let Some(n) = json_f64(value) {
        if n <= 0.0 {
            return None;
        }
        let ms = if n < 100_000_000_000.0 {
            n * 1000.0
        } else {
            n
        };
        if ms.is_finite() && ms > 0.0 && ms <= MAX_SAFE_TIMESTAMP_MS as f64 {
            return Some(ms as i64);
        }
        return None;
    }
    let raw = value.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        let ms = dt.timestamp_millis();
        return (ms > 0 && ms <= MAX_SAFE_TIMESTAMP_MS).then_some(ms);
    }
    None
}

fn json_timestamp_secs(value: &Value) -> Option<i64> {
    json_timestamp_ms(value).map(|ms| ms / 1000)
}

fn items_array(payload: &Value, keys: &[&str]) -> Option<Vec<Value>> {
    if let Some(arr) = payload.as_array() {
        return Some(arr.clone());
    }
    keys.iter()
        .find_map(|k| payload.get(*k)?.as_array().cloned())
}

/// Splits suffixes like `_PERP`, `_SPOT`, `.PERP`, `.SPOT` for watchlist badge rendering.
pub fn split_symbol_label(symbol: &str) -> (&str, Option<&'static str>) {
    for (suffix, badge) in [
        ("_PERP", "PERP"),
        (".PERP", "PERP"),
        ("_SPOT", "SPOT"),
        (".SPOT", "SPOT"),
    ] {
        if let Some(base) = symbol.strip_suffix(suffix) {
            if !base.is_empty() {
                return (base, Some(badge));
            }
        }
    }
    (symbol, None)
}

fn priority_rank(symbol: &str) -> usize {
    PRIORITY_SYMBOLS
        .iter()
        .position(|s| *s == symbol)
        .unwrap_or(usize::MAX)
}

pub fn decode_prices_rows(payload: &Value) -> Vec<WatchlistRow> {
    let Some(items) = items_array(payload, &["items", "data", "prices"]) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut rows = Vec::new();

    for item in items {
        let Some(raw_sym) = json_first_str(&item, &["symbol"]) else {
            continue;
        };
        let symbol = raw_sym.to_ascii_uppercase();
        if !seen.insert(symbol.clone()) {
            continue;
        }
        let Some(last) = json_first_pos_f64(&item, &["price", "last"]) else {
            continue;
        };
        let name = json_first_str(&item, &["name"]).unwrap_or_else(|| symbol.clone());
        let category = json_first_str(&item, &["category", "asset_type"])
            .unwrap_or_else(|| "Unclassified".to_string());

        let (pct_24h, change_basis) =
            if let Some(v) = json_first_f64(&item, &["change_24h_pct", "pct24h", "change_24h"]) {
                (Some(v), Some("Provider 24h".to_string()))
            } else if let Some(v) = json_first_f64(&item, &["change_pct"]) {
                (Some(v), Some("Provider period unspecified".to_string()))
            } else {
                (None, None)
            };

        let spark = item
            .get("spark")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(json_pos_f64).collect())
            .unwrap_or_default();

        let received_at_ms = item
            .get("received_at_ms")
            .or_else(|| item.get("receivedAtMs"))
            .and_then(json_timestamp_ms);

        let stale = item.get("stale").and_then(Value::as_bool).unwrap_or(false);

        rows.push(WatchlistRow {
            symbol,
            name,
            category,
            last,
            bid: json_first_pos_f64(&item, &["bid"]),
            ask: json_first_pos_f64(&item, &["ask"]),
            pct_24h,
            change_basis,
            high_24h: json_first_pos_f64(&item, &["high_24h", "high24h"]),
            low_24h: json_first_pos_f64(&item, &["low_24h", "low24h"]),
            volume_24h: json_first_nonneg_f64(
                &item,
                &["volume_24h", "turnover_24h", "turnover24h", "volume"],
            ),
            spark,
            source: json_first_str(&item, &["provider_source", "source"]),
            received_at_ms,
            stale,
        });
    }

    rows.sort_by(|a, b| {
        let pa = priority_rank(&a.symbol);
        let pb = priority_rank(&b.symbol);
        pa.cmp(&pb)
            .then_with(|| {
                let va = a.volume_24h.unwrap_or(0.0);
                let vb = b.volume_24h.unwrap_or(0.0);
                vb.total_cmp(&va)
            })
            .then_with(|| a.symbol.cmp(&b.symbol))
    });

    rows
}

pub fn row_from_tick(tick: &MarketTick) -> Option<WatchlistRow> {
    let symbol = tick.s.trim().to_ascii_uppercase();
    if symbol.is_empty() || !tick.p.is_finite() || tick.p <= 0.0 {
        return None;
    }
    Some(WatchlistRow {
        symbol: symbol.clone(),
        name: symbol,
        category: "Unclassified".to_string(),
        last: tick.p,
        bid: tick.bid.filter(|v| v.is_finite() && *v > 0.0),
        ask: tick.ask.filter(|v| v.is_finite() && *v > 0.0),
        pct_24h: tick.chg24.filter(|v| v.is_finite()),
        change_basis: tick
            .chg24
            .filter(|v| v.is_finite())
            .map(|_| "Provider 24h".to_string()),
        high_24h: tick.hi24.filter(|v| v.is_finite() && *v > 0.0),
        low_24h: tick.lo24.filter(|v| v.is_finite() && *v > 0.0),
        volume_24h: tick.vol24.filter(|v| v.is_finite() && *v >= 0.0),
        spark: Vec::new(),
        source: tick.src.clone(),
        received_at_ms: (tick.t > 0).then_some(tick.t),
        stale: false,
    })
}

pub fn apply_tick_to_row(row: &mut WatchlistRow, tick: &MarketTick) {
    if !tick.p.is_finite() || tick.p <= 0.0 {
        return;
    }
    row.last = tick.p;
    if let Some(bid) = tick.bid.filter(|v| v.is_finite() && *v > 0.0) {
        row.bid = Some(bid);
    }
    if let Some(ask) = tick.ask.filter(|v| v.is_finite() && *v > 0.0) {
        row.ask = Some(ask);
    }
    if let Some(chg) = tick.chg24.filter(|v| v.is_finite()) {
        row.pct_24h = Some(chg);
        if row.change_basis.is_none() {
            row.change_basis = Some("Provider 24h".to_string());
        }
    }
    if let Some(hi) = tick.hi24.filter(|v| v.is_finite() && *v > 0.0) {
        row.high_24h = Some(hi);
    }
    if let Some(lo) = tick.lo24.filter(|v| v.is_finite() && *v > 0.0) {
        row.low_24h = Some(lo);
    }
    if let Some(vol) = tick.vol24.filter(|v| v.is_finite() && *v >= 0.0) {
        row.volume_24h = Some(vol);
    }
    if tick.t > 0 {
        row.received_at_ms = Some(tick.t);
    }
    row.stale = false;
}

pub fn row_from_treasury(quote: &TreasuryQuote) -> Option<WatchlistRow> {
    if !quote.last.is_finite() || quote.last <= 0.0 {
        return None;
    }
    Some(WatchlistRow {
        symbol: quote.symbol.to_string(),
        name: "US 10-Yr Benchmark Yield".to_string(),
        category: "Bonds".to_string(),
        last: quote.last,
        bid: None,
        ask: None,
        pct_24h: quote.pct.filter(|v| v.is_finite()),
        change_basis: quote
            .pct
            .filter(|v| v.is_finite())
            .map(|_| "TradingView 24h".to_string()),
        high_24h: None,
        low_24h: None,
        volume_24h: None,
        spark: Vec::new(),
        source: Some(quote.source.to_string()),
        received_at_ms: DateTime::parse_from_rfc3339(&quote.received_at)
            .ok()
            .map(|dt| dt.timestamp_millis()),
        stale: quote.stale || quote.error.is_some(),
    })
}

pub fn loaded_market_categories(rows: &[WatchlistRow]) -> Vec<String> {
    let mut cats: Vec<String> = rows
        .iter()
        .map(|r| {
            let trimmed = r.category.trim();
            if trimmed.is_empty() {
                "Unclassified".to_string()
            } else {
                trimmed.to_string()
            }
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    cats.sort();
    cats
}

pub fn group_cross_assets(rows: &[WatchlistRow], per_group: usize) -> Vec<CrossAssetGroup> {
    let mut seen = HashSet::new();
    let mut groups: BTreeMap<String, Vec<WatchlistRow>> = BTreeMap::new();

    for row in rows {
        let sym = row.symbol.trim().to_ascii_uppercase();
        if sym.is_empty() || canonical(&sym) != sym {
            continue;
        }
        if !row.last.is_finite() || row.last <= 0.0 || !seen.insert(sym) {
            continue;
        }
        let category = {
            let trimmed = row.category.trim();
            if trimmed.is_empty() {
                "Unclassified".to_string()
            } else {
                trimmed.to_string()
            }
        };
        groups.entry(category).or_default().push(row.clone());
    }

    groups
        .into_iter()
        .map(|(category, mut items)| {
            let total = items.len();
            items.truncate(per_group);
            CrossAssetGroup {
                category,
                total,
                rows: items,
            }
        })
        .collect()
}

pub fn compute_market_movers(
    rows: &[WatchlistRow],
    category: Option<&str>,
    now_ms: i64,
) -> MarketMoversSummary {
    let cat_filter = category
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));

    let mut seen = HashSet::new();
    let mut loaded = Vec::new();
    for row in rows {
        let sym = row.symbol.trim().to_ascii_uppercase();
        if sym.is_empty() || !seen.insert(sym) {
            continue;
        }
        let row_cat = {
            let c = row.category.trim();
            if c.is_empty() {
                "Unclassified"
            } else {
                c
            }
        };
        if let Some(filter) = cat_filter {
            if !row_cat.eq_ignore_ascii_case(filter) {
                continue;
            }
        }
        loaded.push(row);
    }

    let mut summary = MarketMoversSummary {
        category: cat_filter.unwrap_or("All").to_string(),
        loaded: loaded.len(),
        ..Default::default()
    };

    let mut valid_rows = Vec::new();
    for row in loaded {
        if !row.last.is_finite() || row.last <= 0.0 {
            summary.missing += 1;
            continue;
        }
        summary.prices.push(row.clone());

        let Some(chg) = row.pct_24h.filter(|v| v.is_finite()) else {
            summary.missing += 1;
            continue;
        };

        let is_stale = row.stale
            || row.received_at_ms.is_some_and(|ts| {
                ts <= 0
                    || now_ms.saturating_sub(ts) > MOVERS_MAX_AGE_MS
                    || ts > now_ms.saturating_add(1_000)
            });
        if is_stale {
            summary.stale += 1;
            continue;
        }

        if chg > 0.0 {
            summary.advancing += 1;
        } else if chg < 0.0 {
            summary.declining += 1;
        } else {
            summary.unchanged += 1;
        }

        valid_rows.push(MarketMoverRow {
            symbol: row.symbol.clone(),
            name: row.name.clone(),
            category: row.category.clone(),
            last: row.last,
            change_pct: chg,
            change_basis: row
                .change_basis
                .clone()
                .unwrap_or_else(|| "Provider 24h".to_string()),
        });
    }

    summary.valid = valid_rows.len();
    summary.advancing_pct = if summary.valid > 0 {
        Some((summary.advancing as f64 / summary.valid as f64) * 100.0)
    } else {
        None
    };

    let mut gainers: Vec<MarketMoverRow> = valid_rows
        .iter()
        .filter(|r| r.change_pct > 0.0)
        .cloned()
        .collect();
    gainers.sort_by(|a, b| {
        b.change_pct
            .total_cmp(&a.change_pct)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    gainers.truncate(5);

    let mut losers: Vec<MarketMoverRow> = valid_rows
        .into_iter()
        .filter(|r| r.change_pct < 0.0)
        .collect();
    losers.sort_by(|a, b| {
        a.change_pct
            .total_cmp(&b.change_pct)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    losers.truncate(5);

    summary.gainers = gainers;
    summary.losers = losers;
    summary
}

fn finite_add(a: f64, b: f64) -> f64 {
    let sum = a + b;
    if sum.is_finite() {
        sum
    } else {
        f64::MAX
    }
}

fn parse_book_levels(raw_levels: &[Value], descending: bool) -> Vec<(f64, f64)> {
    let mut parsed: Vec<(f64, f64)> = raw_levels
        .iter()
        .filter_map(|lvl| {
            let (price_val, size_val) = if let Some(arr) = lvl.as_array() {
                (arr.first()?, arr.get(1)?)
            } else {
                let p = lvl.get("price")?;
                let s = lvl
                    .get("size")
                    .or_else(|| lvl.get("qty"))
                    .or_else(|| lvl.get("quantity"))
                    .or_else(|| lvl.get("amount"))?;
                (p, s)
            };
            let price = json_pos_f64(price_val)?;
            let size = json_pos_f64(size_val)?;
            Some((price, size))
        })
        .collect();

    if descending {
        parsed.sort_by(|a, b| b.0.total_cmp(&a.0));
    } else {
        parsed.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    // Coalesce identical price levels after sorting so cumulative depth stays clean.
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(parsed.len());
    for (price, size) in parsed {
        if let Some(last) = merged.last_mut() {
            if (last.0 - price).abs() <= f64::EPSILON * price.max(1.0) {
                last.1 = finite_add(last.1, size);
                continue;
            }
        }
        merged.push((price, size));
    }
    merged
}

pub fn decode_orderbook(payload: &Value) -> Result<OrderBookView, String> {
    if !payload.is_object() {
        return Err("Order book payload must be a JSON object".into());
    }
    if payload.get("synthetic").and_then(Value::as_bool) == Some(true) {
        return Err("Synthetic order book snapshot rejected".into());
    }

    let raw_bids = payload
        .get("bids")
        .and_then(Value::as_array)
        .ok_or_else(|| "Order book missing bids array".to_string())?;
    let raw_asks = payload
        .get("asks")
        .and_then(Value::as_array)
        .ok_or_else(|| "Order book missing asks array".to_string())?;

    let raw_bids_sorted = parse_book_levels(raw_bids, true);
    let raw_asks_sorted = parse_book_levels(raw_asks, false);

    let (Some(&(best_bid, _)), Some(&(best_ask, _))) =
        (raw_bids_sorted.first(), raw_asks_sorted.first())
    else {
        return Err("Order book has no valid bid/ask levels".into());
    };

    if best_bid >= best_ask {
        return Err("Inverted or crossed order book spread".into());
    }

    let spread = best_ask - best_bid;
    let mid = best_bid + spread * 0.5;
    if !spread.is_finite() || spread <= 0.0 || !mid.is_finite() || mid <= 0.0 {
        return Err("Order book spread or mid is not finite".into());
    }
    let spread_bps = Some((spread / best_bid) * 10_000.0).filter(|v| v.is_finite());

    let level_count = raw_bids_sorted.len() + raw_asks_sorted.len();
    let mean_size = if level_count > 0 {
        raw_bids_sorted
            .iter()
            .chain(raw_asks_sorted.iter())
            .map(|(_, s)| *s / level_count as f64)
            .fold(0.0_f64, finite_add)
    } else {
        0.0
    };
    let wall_threshold = {
        let w = mean_size * 2.5;
        if w.is_finite() {
            w.max(f64::MIN_POSITIVE)
        } else {
            f64::MAX
        }
    };

    let mut max_level_size = 0.0_f64;
    let mut bid_cum = 0.0_f64;
    let bids: Vec<OrderBookLevelView> = raw_bids_sorted
        .into_iter()
        .map(|(price, size)| {
            bid_cum = finite_add(bid_cum, size);
            max_level_size = max_level_size.max(size);
            OrderBookLevelView {
                price,
                size,
                cumulative: bid_cum,
                is_wall: size >= wall_threshold,
            }
        })
        .collect();

    let mut ask_cum = 0.0_f64;
    let asks: Vec<OrderBookLevelView> = raw_asks_sorted
        .into_iter()
        .map(|(price, size)| {
            ask_cum = finite_add(ask_cum, size);
            max_level_size = max_level_size.max(size);
            OrderBookLevelView {
                price,
                size,
                cumulative: ask_cum,
                is_wall: size >= wall_threshold,
            }
        })
        .collect();

    let max_cumulative = bid_cum.max(ask_cum);
    let symbol = json_first_str(payload, &["symbol"])
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();

    Ok(OrderBookView {
        symbol,
        bids,
        asks,
        best_bid,
        best_ask,
        spread,
        spread_bps,
        mid,
        wall_threshold,
        max_level_size,
        max_cumulative,
        venue: json_first_str(payload, &["venue"]),
        instrument_id: json_first_str(payload, &["instrument_id"]),
        size_unit: json_first_str(payload, &["size_unit"]),
        depth_type: json_first_str(payload, &["depth_type"]),
        source_timestamp_ms: payload
            .get("source_timestamp_ms")
            .and_then(json_timestamp_ms),
        received_at_ms: payload.get("received_at_ms").and_then(json_timestamp_ms),
        is_live: payload
            .get("is_live")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

impl TradeTapeEntry {
    pub fn from_tick(tick: &MarketTick) -> Option<Self> {
        let symbol = tick.s.trim().to_ascii_uppercase();
        if symbol.is_empty()
            || !tick.p.is_finite()
            || tick.p <= 0.0
            || !tick.v.is_finite()
            || tick.v < 0.0
        {
            return None;
        }
        let side = match tick.d {
            1 => TradeTapeSide::Buy,
            -1 => TradeTapeSide::Sell,
            _ => TradeTapeSide::Quote,
        };
        Some(Self {
            symbol,
            side,
            price: tick.p,
            size: tick.v,
            bid: tick.bid.filter(|v| v.is_finite() && *v > 0.0),
            ask: tick.ask.filter(|v| v.is_finite() && *v > 0.0),
            timestamp_ms: tick.t,
        })
    }
}

pub fn decode_html_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        if let Some(semi) = after_amp.find(';') {
            if semi <= 12 {
                let entity = &after_amp[..semi];
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push_str(&decoded);
                    rest = &after_amp[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
        let cp = u32::from_str_radix(hex, 16).ok()?;
        return (9..=0x10ffff)
            .contains(&cp)
            .then(|| char::from_u32(cp))
            .flatten()
            .map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let cp = dec.parse::<u32>().ok()?;
        return (9..=0x10ffff)
            .contains(&cp)
            .then(|| char::from_u32(cp))
            .flatten()
            .map(|c| c.to_string());
    }
    let named = match entity.to_ascii_lowercase().as_str() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        _ => return None,
    };
    Some(named.to_string())
}

fn extract_news_array(payload: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = items_array(payload, &["items", "articles", "news", "results", "data"]) {
        return Some(arr);
    }
    let data_obj = payload.get("data")?.as_object()?;
    ["items", "articles", "news", "results"]
        .iter()
        .find_map(|k| data_obj.get(*k)?.as_array().cloned())
}

pub fn has_news_items_array(payload: &Value) -> bool {
    extract_news_array(payload).is_some()
}

pub fn is_valid_x_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("https://x.com/")
        || lower.starts_with("https://www.x.com/")
        || lower.starts_with("https://twitter.com/")
        || lower.starts_with("https://www.twitter.com/")
}

fn is_x_platform(platform: &str) -> bool {
    let p = platform.trim();
    p.is_empty()
        || p.eq_ignore_ascii_case("x")
        || p.eq_ignore_ascii_case("twitter")
        || p.to_ascii_lowercase().contains("twitter")
}

fn normalize_https_image_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("//") {
        Some(format!("https://{rest}"))
    } else if trimmed
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn push_media_value(val: &Value, out: &mut Vec<String>, depth: u8) {
    if depth > 2 || out.len() >= 8 {
        return;
    }
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with('[') {
                if let Ok(parsed) = serde_json::from_str::<Vec<Value>>(trimmed) {
                    for entry in &parsed {
                        push_media_value(entry, out, depth + 1);
                    }
                    return;
                }
            }
            if let Some(url) = normalize_https_image_url(trimmed) {
                if !out.contains(&url) {
                    out.push(url);
                }
            }
        }
        Value::Array(arr) => {
            for entry in arr {
                push_media_value(entry, out, depth + 1);
                if out.len() >= 8 {
                    break;
                }
            }
        }
        Value::Object(map) => {
            for key in [
                "url",
                "media_url_https",
                "media_url",
                "image_url",
                "src",
                "preview_image_url",
            ] {
                if let Some(candidate) = map.get(key).and_then(json_str) {
                    if let Some(url) = normalize_https_image_url(&candidate) {
                        if !out.contains(&url) {
                            out.push(url);
                        }
                        break;
                    }
                }
            }
        }
        _ => {}
    }
}

fn extract_social_media_urls(item: &Value) -> Vec<String> {
    let mut urls = Vec::new();
    for key in [
        "media_urls",
        "mediaUrls",
        "media",
        "images",
        "attachments",
        "media_url",
        "image_url",
        "image",
    ] {
        if let Some(val) = item.get(key) {
            push_media_value(val, &mut urls, 0);
            if urls.len() >= 8 {
                break;
            }
        }
    }
    urls.truncate(8);
    urls
}

pub fn decode_social_posts(payload: &Value) -> Result<Vec<SocialPostItem>, String> {
    let root = payload
        .get("data")
        .filter(|v| v.is_object())
        .unwrap_or(payload);

    if let Some(err) = root
        .get("error")
        .or_else(|| payload.get("error"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Err(err.to_string());
    }

    let items = root
        .get("items")
        .or_else(|| root.get("posts"))
        .or_else(|| root.get("data"))
        .or_else(|| payload.get("items"))
        .and_then(Value::as_array)
        .or_else(|| payload.as_array())
        .ok_or_else(|| "Invalid social response".to_string())?;

    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        if !item.is_object() {
            continue;
        }
        let platform =
            json_first_str(item, &["platform", "source"]).unwrap_or_else(|| "x".to_string());
        if !is_x_platform(&platform) {
            continue;
        }

        let id = json_first_str(item, &["event_id", "post_id", "id"])
            .or_else(|| {
                item.get("event_id")
                    .or_else(|| item.get("post_id"))
                    .or_else(|| item.get("id"))
                    .and_then(|v| v.as_i64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| format!("social-{idx}"));

        let author_username = json_first_str(item, &["author_username", "author_handle", "handle"])
            .unwrap_or_default()
            .trim()
            .trim_start_matches('@')
            .to_string();
        let author_display_name = json_first_str(item, &["author_display_name", "author"])
            .unwrap_or_else(|| {
                if !author_username.is_empty() {
                    author_username.clone()
                } else {
                    "X user".to_string()
                }
            });

        let text = json_first_str(item, &["text", "content"])
            .map(|s| decode_html_entities(&s))
            .unwrap_or_default();
        let url = json_first_str(item, &["url", "permalink"]).filter(|u| is_valid_x_url(u));
        let created_at = item
            .get("created_at")
            .or_else(|| item.get("posted_at"))
            .or_else(|| item.get("timestamp"))
            .and_then(json_timestamp_secs);
        let created_at_raw = json_first_str(item, &["created_at", "posted_at"]);

        let media_urls = extract_social_media_urls(item);

        let sentiment = json_first_str(item, &["sentiment"]).map(|s| s.to_ascii_uppercase());

        out.push(SocialPostItem {
            id,
            platform,
            author_display_name,
            author_username,
            text,
            url,
            created_at,
            created_at_raw,
            media_urls,
            sentiment,
        });
    }

    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

pub fn social_post_matches_query(post: &SocialPostItem, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    post.text.to_ascii_lowercase().contains(&q)
        || post.author_display_name.to_ascii_lowercase().contains(&q)
        || post.author_username.to_ascii_lowercase().contains(&q)
}

pub fn decode_news_items(payload: &Value) -> Vec<NewsWireItem> {
    let Some(items) = extract_news_array(payload) else {
        return Vec::new();
    };
    let mut result = Vec::with_capacity(items.len());

    for (idx, item) in items.into_iter().enumerate() {
        if !item.is_object() {
            continue;
        }
        let id = json_first_str(&item, &["id", "article_id"])
            .or_else(|| {
                item.get("id")
                    .or_else(|| item.get("article_id"))
                    .and_then(|v| v.as_i64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| format!("news-{idx}"));

        let title = json_first_str(&item, &["title", "original_title"])
            .map(|s| decode_html_entities(&s))
            .unwrap_or_else(|| "Untitled news item".to_string());

        let source = json_first_str(&item, &["source_name", "source"])
            .unwrap_or_else(|| "Unknown source".to_string());
        let url = json_first_str(&item, &["url", "original_url"]).unwrap_or_default();
        let media_url = json_first_str(
            &item,
            &[
                "media_url",
                "image_url",
                "imageUrl",
                "image",
                "thumbnail",
                "urlToImage",
            ],
        )
        .map(|u| {
            if let Some(rest) = u.strip_prefix("//") {
                format!("https://{rest}")
            } else {
                u
            }
        });

        let published_at = item
            .get("published_at")
            .or_else(|| item.get("publishedAt"))
            .or_else(|| item.get("pub_date"))
            .or_else(|| item.get("date"))
            .and_then(json_timestamp_secs);

        let impact = json_first_str(&item, &["impact_level", "impact"])
            .map(|s| s.to_ascii_uppercase());
        let sentiment = json_first_str(&item, &["sentiment"]).map(|s| s.to_ascii_uppercase());

        let content = json_first_str(&item, &["content", "original_content"])
            .map(|s| decode_html_entities(&s))
            .unwrap_or_default();

        let summary = json_first_str(&item, &["summary"])
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| content.chars().take(260).collect());

        let symbols: Vec<String> = if let Some(arr) = item.get("symbols").and_then(Value::as_array) {
            arr.iter()
                .filter_map(json_str)
                .map(|s| s.to_ascii_uppercase())
                .collect()
        } else if let Some(pairs) = item.get("currency_pairs").and_then(Value::as_str) {
            pairs
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_uppercase)
                .collect()
        } else {
            Vec::new()
        };

        let category = json_first_str(&item, &["category"]);

        result.push(NewsWireItem {
            id,
            title,
            source,
            url,
            media_url,
            published_at,
            impact,
            sentiment,
            summary,
            content,
            symbols,
            category,
        });
    }

    result.sort_by_key(|a| std::cmp::Reverse(a.published_at));
    result
}

fn contains_word_ci(haystack_lower: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    let h_bytes = haystack_lower.as_bytes();
    let n_len = needle_lower.len();
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle_lower) {
        let abs = start + pos;
        let left_ok = abs == 0 || !h_bytes[abs - 1].is_ascii_alphanumeric();
        let right_idx = abs + n_len;
        let right_ok = right_idx >= h_bytes.len() || !h_bytes[right_idx].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
        while start < haystack_lower.len() && !haystack_lower.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

pub fn news_matches_symbol(item: &NewsWireItem, symbol: &str) -> bool {
    let exact = symbol.trim().to_ascii_uppercase();
    if exact.is_empty() {
        return false;
    }
    if item
        .symbols
        .iter()
        .any(|tag| tag.eq_ignore_ascii_case(&exact))
    {
        return true;
    }

    let pair = exact
        .strip_suffix("_SPOT")
        .or_else(|| exact.strip_suffix("_PERP"))
        .or_else(|| exact.strip_suffix(".PERP"))
        .or_else(|| exact.strip_suffix(".SPOT"))
        .unwrap_or(&exact)
        .to_string();

    if item
        .symbols
        .iter()
        .any(|tag| tag.eq_ignore_ascii_case(&pair))
    {
        return true;
    }

    let mut terms = vec![exact.to_ascii_lowercase(), pair.to_ascii_lowercase()];
    let aliases: &[(&str, &[&str])] = &[
        ("BTC", &["bitcoin"]),
        ("ETH", &["ethereum", "ether"]),
        ("SOL", &["solana"]),
        ("XAU", &["gold", "bullion"]),
        ("XAG", &["silver"]),
        ("EUR", &["euro"]),
        ("GBP", &["sterling", "british pound"]),
        ("JPY", &["yen"]),
    ];
    for (asset, names) in aliases {
        if pair == *asset
            || pair == format!("{asset}USD")
            || pair == format!("{asset}USDT")
        {
            terms.push(asset.to_ascii_lowercase());
            for name in *names {
                terms.push((*name).to_string());
            }
        }
    }

    let text = format!(
        "{} {}",
        item.title.to_ascii_lowercase(),
        item.summary.to_ascii_lowercase()
    );
    terms.iter().any(|term| contains_word_ci(&text, term))
}

pub fn news_matches_search(item: &NewsWireItem, query: &str) -> bool {
    let trimmed = query.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return true;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {} {} {} {}",
        item.title,
        item.summary,
        item.content,
        item.source,
        item.category.as_deref().unwrap_or(""),
        item.symbols.join(" ")
    )
    .to_ascii_lowercase();
    tokens.iter().all(|token| haystack.contains(token))
}

pub fn filter_news_items<'a>(
    items: &'a [NewsWireItem],
    symbol: Option<&str>,
    query: &str,
) -> Vec<&'a NewsWireItem> {
    items
        .iter()
        .filter(|item| {
            let sym_ok = symbol
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none_or(|sym| news_matches_symbol(item, sym));
            sym_ok && news_matches_search(item, query)
        })
        .collect()
}

fn event_metric_value(value: Option<&Value>) -> String {
    let Some(val) = value else {
        return "—".to_string();
    };
    match val {
        Value::Number(num) => match num.as_f64().filter(|n| n.is_finite()) {
            Some(_) => num.to_string(),
            None => "—".to_string(),
        },
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty()
                || matches!(
                    trimmed.to_ascii_lowercase().as_str(),
                    "—" | "-" | "na" | "n/a" | "null" | "pending"
                )
            {
                "—".to_string()
            } else {
                trimmed.to_string()
            }
        }
        _ => "—".to_string(),
    }
}

fn parse_calendar_timestamp_ms(row: &Value, default_tz: Option<&str>) -> Option<i64> {
    if let Some(ts) = row.get("timestamp") {
        if let Some(n) = json_f64(ts) {
            let ms = if n < 1_000_000_000_000.0 {
                n * 1000.0
            } else {
                n
            };
            return (ms.is_finite() && ms > 0.0 && ms <= MAX_SAFE_TIMESTAMP_MS as f64)
                .then_some(ms as i64);
        }
    }

    let raw = if let Some(s) = row.get("timestamp").and_then(Value::as_str) {
        s.trim().to_string()
    } else {
        let date = row.get("date").and_then(Value::as_str).map(str::trim)?;
        if date.contains('T') {
            date.to_string()
        } else {
            let time = row.get("time").and_then(Value::as_str).map(str::trim)?;
            if time.is_empty() {
                return None;
            }
            format!("{date}T{time}")
        }
    };

    if raw.len() < 16 {
        return None;
    }
    let date_part = raw.get(..10)?;
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d").ok()?;

    let zone = row
        .get("timezone")
        .and_then(Value::as_str)
        .map(str::trim)
        .or(default_tz);

    let has_explicit_tz = raw.ends_with('Z')
        || raw.ends_with('z')
        || raw
            .rsplit_once(['+', '-'])
            .is_some_and(|(prefix, offset)| prefix.contains('T') && offset.contains(':'));

    let normalized = if has_explicit_tz {
        normalize_iso_seconds(&raw)
    } else {
        let z = zone?;
        let suffix = if z.eq_ignore_ascii_case("UTC")
            || z.eq_ignore_ascii_case("GMT")
            || z.eq_ignore_ascii_case("Z")
        {
            "Z"
        } else if z.len() == 6
            && (z.starts_with('+') || z.starts_with('-'))
            && z.as_bytes()[3] == b':'
        {
            z
        } else {
            return None;
        };
        format!("{}{}", normalize_iso_seconds(&raw), suffix)
    };

    DateTime::parse_from_rfc3339(&normalized)
        .ok()
        .map(|dt| dt.timestamp_millis())
        .filter(|ms| *ms > 0 && *ms <= MAX_SAFE_TIMESTAMP_MS)
}

fn normalize_iso_seconds(raw: &str) -> String {
    // Allow `YYYY-MM-DDTHH:MM` (len 16) or `YYYY-MM-DDTHH:MMZ` -> insert `:00`.
    if let Some((date_time, tz_suffix)) = split_tz_suffix(raw) {
        if date_time.len() == 16 && date_time.as_bytes().get(10) == Some(&b'T') {
            return format!("{date_time}:00{tz_suffix}");
        }
    }
    raw.to_string()
}

fn split_tz_suffix(raw: &str) -> Option<(&str, &str)> {
    if let Some(base) = raw.strip_suffix('Z').or_else(|| raw.strip_suffix('z')) {
        return Some((base, "Z"));
    }
    if let Some(split_at) = raw.len().checked_sub(6) {
        if let (Some(base), Some(suffix)) = (raw.get(..split_at), raw.get(split_at..)) {
            if (suffix.starts_with('+') || suffix.starts_with('-'))
                && suffix.as_bytes().get(3) == Some(&b':')
                && base.contains('T')
            {
                return Some((base, suffix));
            }
        }
    }
    Some((raw, ""))
}

fn parse_calendar_impact(raw: Option<&str>) -> CalendarImpact {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("high") => CalendarImpact::High,
        Some("medium") => CalendarImpact::Medium,
        Some("low") => CalendarImpact::Low,
        _ => CalendarImpact::Unknown,
    }
}

pub fn decode_calendar_items(payload: &Value) -> Result<Vec<MacroCalendarItem>, String> {
    let data = payload.get("data").unwrap_or(payload);
    let rows = if let Some(arr) = data.as_array() {
        arr
    } else if let Some(arr) = data.get("events").and_then(Value::as_array) {
        arr
    } else if let Some(arr) = data.get("items").and_then(Value::as_array) {
        arr
    } else {
        return Err("Invalid calendar response".into());
    };

    let default_tz = json_first_str(data, &["timezone"])
        .or_else(|| json_first_str(payload, &["timezone"]));
    let default_source =
        json_first_str(data, &["source"]).or_else(|| json_first_str(payload, &["source"]));

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        if !row.is_object() {
            continue;
        }
        let title = json_first_str(row, &["title", "event"])
            .unwrap_or_else(|| "Untitled event".to_string());
        let timestamp_ms = parse_calendar_timestamp_ms(row, default_tz.as_deref());
        let time_label = timestamp_ms
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .map(|dt| dt.format("%d %b %H:%M").to_string())
            .unwrap_or_else(|| "Unverified".to_string());

        items.push(MacroCalendarItem {
            id: json_first_str(row, &["id"]),
            title,
            country: json_first_str(row, &["country"]),
            currency: json_first_str(row, &["currency"]),
            timestamp_ms,
            time_label,
            actual: event_metric_value(row.get("actual")),
            forecast: event_metric_value(row.get("forecast")),
            previous: event_metric_value(row.get("previous")),
            impact: parse_calendar_impact(row.get("impact").and_then(Value::as_str)),
            source: json_first_str(row, &["source"]).or_else(|| default_source.clone()),
        });
    }

    Ok(items)
}

pub fn calendar_item_phase(item: &MacroCalendarItem, now_ms: i64) -> CalendarPhase {
    if item.actual != "—" {
        return CalendarPhase::ActualReported;
    }
    match item.timestamp_ms {
        None => CalendarPhase::TimeUnverified,
        Some(ts) if ts > now_ms => CalendarPhase::Upcoming,
        Some(_) => CalendarPhase::AwaitingActual,
    }
}

pub fn filter_calendar_items<'a>(
    items: &'a [MacroCalendarItem],
    country: Option<&str>,
    impact: Option<CalendarImpact>,
) -> Vec<&'a MacroCalendarItem> {
    let country_filter = country.map(str::trim).filter(|s| !s.is_empty());
    items
        .iter()
        .filter(|item| {
            let country_ok = country_filter.is_none_or(|c| {
                item.country
                    .as_deref()
                    .is_some_and(|ic| ic.eq_ignore_ascii_case(c))
            });
            let impact_ok = impact.is_none_or(|imp| item.impact == imp);
            country_ok && impact_ok
        })
        .collect()
}

fn valid_iso_date(raw: &str) -> Option<NaiveDate> {
    if raw.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()
}

fn decode_liquidity_provider(provider: &Value) -> Result<UsLiquidityView, String> {
    if !provider.is_object() {
        return Err("Invalid liquidity provider payload".into());
    }

    let score = provider
        .get("score")
        .and_then(|v| {
            v.as_u64()
                .or_else(|| json_f64(v).filter(|n| n.fract() == 0.0 && *n >= 0.0).map(|n| n as u64))
        })
        .filter(|s| *s <= 100)
        .map(|s| s as u8);
    let label = json_first_str(provider, &["label"]);
    let net = provider.get("net_liquidity").and_then(json_f64);
    let trend = provider.get("trend").and_then(json_f64);

    let components = provider
        .get("components")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut fed = None;
    let mut tga = None;
    let mut rrp = None;
    let mut fed_date: Option<String> = None;

    for row in components {
        let Some(series) = row.get("series").and_then(Value::as_str) else {
            continue;
        };
        if row.get("unit").and_then(Value::as_str) != Some("T") {
            continue;
        }
        let Some(val) = row.get("value").and_then(json_nonneg_f64) else {
            continue;
        };
        let date_ok = row
            .get("date")
            .and_then(Value::as_str)
            .and_then(valid_iso_date)
            .map(|d| d.format("%Y-%m-%d").to_string());
        let Some(date_str) = date_ok else {
            continue;
        };
        match series {
            "WALCL" => {
                fed = Some(val);
                fed_date = Some(date_str);
            }
            "WTREGEN" => tga = Some(val),
            "RRPONTSYD" => rrp = Some(val),
            _ => {}
        }
    }

    let mut history_dates: Vec<String> = provider
        .get("history")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r.get("date").and_then(Value::as_str))
                .filter_map(valid_iso_date)
                .map(|d| d.format("%Y-%m-%d").to_string())
                .collect()
        })
        .unwrap_or_default();
    history_dates.sort();

    let as_of = history_dates
        .pop()
        .or(fed_date)
        .unwrap_or_else(|| "Latest".to_string());

    if score.is_none() && net.is_none() && fed.is_none() && tga.is_none() && rrp.is_none() {
        return Err("No usable liquidity metrics in provider payload".into());
    }

    Ok(UsLiquidityView {
        source: "provider".to_string(),
        as_of,
        score,
        label,
        net,
        trend,
        fed,
        tga,
        rrp,
    })
}

fn parse_fred_series(csv_val: Option<&Value>, id: &str) -> BTreeMap<NaiveDate, f64> {
    let mut readings = BTreeMap::new();
    let Some(csv) = csv_val.and_then(Value::as_str) else {
        return readings;
    };
    let mut lines = csv.trim().lines();
    let Some(header) = lines.next().map(str::trim) else {
        return readings;
    };
    if header != format!("observation_date,{id}") && header != format!("DATE,{id}") {
        return readings;
    }
    let divisor = if id == "RRPONTSYD" {
        1_000.0
    } else {
        1_000_000.0
    };
    for line in lines {
        let Some((date_raw, val_raw)) = line.split_once(',') else {
            continue;
        };
        let Some(date) = valid_iso_date(date_raw.trim()) else {
            continue;
        };
        let Ok(val) = val_raw.trim().parse::<f64>() else {
            continue;
        };
        if val.is_finite() && val >= 0.0 {
            readings.insert(date, val / divisor);
        }
    }
    readings
}

fn decode_liquidity_fred(csv: &Value) -> Result<UsLiquidityView, String> {
    if !csv.is_object() {
        return Err("Invalid FRED liquidity payload".into());
    }
    let fed = parse_fred_series(csv.get("WALCL"), "WALCL");
    let tga = parse_fred_series(csv.get("WTREGEN"), "WTREGEN");
    let rrp = parse_fred_series(csv.get("RRPONTSYD"), "RRPONTSYD");

    let weekly_date = fed.keys().rfind(|d| tga.contains_key(*d)).copied();
    let latest_date = weekly_date
        .or_else(|| fed.keys().chain(tga.keys()).max().copied())
        .or_else(|| rrp.keys().next_back().copied())
        .ok_or_else(|| "No FRED liquidity readings".to_string())?;

    let snapshot_at = |date: NaiveDate| -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
        let f = fed.get(&date).copied();
        let t = tga.get(&date).copied();
        let r = rrp
            .range(..=date)
            .next_back()
            .filter(|(repo_date, _)| (date - **repo_date) <= ChronoDuration::days(7))
            .map(|(_, val)| *val);
        let net = match (f, t, r) {
            (Some(fv), Some(tv), Some(rv)) => Some(fv - tv - rv),
            _ => None,
        };
        (f, t, r, net)
    };

    let (f, t, r, net) = snapshot_at(latest_date);
    let (_, _, _, prior_net) = snapshot_at(latest_date - ChronoDuration::days(28));
    let trend = match (net, prior_net) {
        (Some(cur), Some(prev)) => Some(cur - prev),
        _ => None,
    };

    Ok(UsLiquidityView {
        source: "fred".to_string(),
        as_of: latest_date.format("%Y-%m-%d").to_string(),
        score: None,
        label: None,
        net,
        trend,
        fed: f,
        tga: t,
        rrp: r,
    })
}

pub fn decode_us_liquidity(payload: &Value) -> Result<UsLiquidityView, String> {
    if !payload.is_object() {
        return Err("Invalid liquidity payload".into());
    }
    if let Some(provider) = payload.get("provider").filter(|v| !v.is_null()) {
        return decode_liquidity_provider(provider);
    }
    if let Some(csv) = payload.get("csv").filter(|v| !v.is_null()) {
        return decode_liquidity_fred(csv);
    }
    Err("Liquidity payload missing provider and csv fields".into())
}

pub fn format_liquidity_usd(value: Option<f64>) -> String {
    let Some(val) = value.filter(|v| v.is_finite()) else {
        return "N/A".to_string();
    };
    let sign = if val < 0.0 { "-" } else { "" };
    let abs = val.abs();
    if abs >= 1.0 {
        format!("{sign}${abs:.2}T")
    } else {
        format!("{sign}${:.0}B", abs * 1_000.0)
    }
}

pub fn fear_greed_classification(score: f64) -> &'static str {
    if score <= 20.0 {
        "Extreme Fear"
    } else if score <= 40.0 {
        "Fear"
    } else if score <= 60.0 {
        "Neutral"
    } else if score <= 80.0 {
        "Greed"
    } else {
        "Extreme Greed"
    }
}

pub fn decode_fear_greed(payload: &Value) -> Result<FearGreedView, String> {
    if !payload.is_object() {
        return Err("Fear & Greed payload must be a JSON object".into());
    }

    let score = json_first_f64(payload, &["score", "value"])
        .filter(|s| (0.0..=100.0).contains(s))
        .ok_or_else(|| "Fear & Greed score missing or out of range".to_string())?;

    let label = json_first_str(payload, &["classification", "label"])
        .unwrap_or_else(|| fear_greed_classification(score).to_string());

    let timestamp_ms = payload
        .get("ts")
        .or_else(|| payload.get("updated_at"))
        .or_else(|| payload.get("timestamp"))
        .or_else(|| payload.get("date"))
        .and_then(json_timestamp_ms);

    let mut components = Vec::new();
    if let Some(arr) = payload.get("components").and_then(Value::as_array) {
        for item in arr {
            let Some(name) = json_first_str(item, &["name"]) else {
                continue;
            };
            let Some(val) = json_first_f64(item, &["val", "score"])
                .filter(|v| (0.0..=100.0).contains(v))
            else {
                continue;
            };
            let desc = json_first_str(item, &["desc", "description"]);
            components.push(FearGreedComponent { name, val, desc });
        }
    } else if let Some(obj) = payload.get("components").and_then(Value::as_object) {
        for (name, v) in obj {
            let clean = name.trim();
            if clean.is_empty() {
                continue;
            }
            if let Some(val) = json_f64(v).filter(|n| (0.0..=100.0).contains(n)) {
                components.push(FearGreedComponent {
                    name: clean.to_string(),
                    val,
                    desc: None,
                });
            }
        }
    }

    Ok(FearGreedView {
        score,
        label,
        timestamp_ms,
        components,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decode_orderbook_sorts_levels_computes_spread_mid_and_handles_malformed_json() {
        // Unsorted bids/asks + invalid negative/zero/NaN levels filtered out
        let payload = json!({
            "symbol": "BTCUSDT_PERP",
            "venue": "Bybit",
            "instrument_id": "BTCUSDT",
            "size_unit": "BTC",
            "depth_type": "exchange_l2_snapshot",
            "is_live": true,
            "synthetic": false,
            "source_timestamp_ms": 1_700_000_000_000_i64,
            "received_at_ms": 1_700_000_000_050_i64,
            "bids": [
                { "price": 89_990.0, "size": 1.0 },
                { "price": 90_000.0, "size": 2.0 },
                { "price": 89_980.0, "size": 15.0 },
                { "price": 89_970.0, "size": -3.0 },
                { "price": 89_960.0, "size": 0.0 },
                { "price": -100.0, "size": 1.0 },
                { "price": "NaN", "size": 1.0 }
            ],
            "asks": [
                { "price": 90_030.0, "size": 1.5 },
                { "price": 90_010.0, "size": 2.5 },
                { "price": 90_020.0, "size": 1.0 },
                { "price": 90_040.0, "size": "bad" }
            ]
        });

        let book = decode_orderbook(&payload).expect("valid orderbook should decode");
        assert_eq!(book.symbol, "BTCUSDT_PERP");
        assert_eq!(book.bids.len(), 3);
        assert_eq!(book.asks.len(), 3);
        // Sorted bids descending, asks ascending
        assert_eq!(book.bids[0].price, 90_000.0);
        assert_eq!(book.bids[1].price, 89_990.0);
        assert_eq!(book.bids[2].price, 89_980.0);
        assert_eq!(book.asks[0].price, 90_010.0);
        assert_eq!(book.asks[1].price, 90_020.0);
        assert_eq!(book.asks[2].price, 90_030.0);
        // Cumulative depth & wall detection
        assert!((book.bids[2].cumulative - 18.0).abs() < 1e-9);
        assert!((book.asks[2].cumulative - 5.0).abs() < 1e-9);
        assert!(book.bids[2].is_wall);
        assert!(!book.bids[0].is_wall);
        // Spread & mid
        assert!((book.spread - 10.0).abs() < 1e-9);
        assert!((book.mid - 90_005.0).abs() < 1e-9);
        assert!(book.is_live);
        assert!(book.spread_bps.is_some());

        // Empty book
        let empty = json!({ "symbol": "BTCUSDT_PERP", "bids": [], "asks": [] });
        assert!(decode_orderbook(&empty).is_err());

        // Inverted spread (best bid >= best ask)
        let inverted = json!({
            "symbol": "BTCUSDT_PERP",
            "bids": [{ "price": 90_020.0, "size": 1.0 }],
            "asks": [{ "price": 90_010.0, "size": 1.0 }]
        });
        assert!(decode_orderbook(&inverted).is_err());

        // Malformed / non-object JSON
        assert!(decode_orderbook(&Value::Null).is_err());
        assert!(decode_orderbook(&json!("broken")).is_err());
    }

    #[test]
    fn decode_us_liquidity_and_fear_greed_handle_partial_and_null_fields() {
        // Provider partial / null optional fields
        let liq_partial = json!({
            "provider": {
                "score": 64,
                "label": "Expanding",
                "net_liquidity": 6.15,
                "trend": null,
                "components": [
                    { "series": "WALCL", "unit": "T", "value": 7.12, "date": "2026-12-10" },
                    { "series": "WTREGEN", "unit": "T", "value": null, "date": "2026-12-10" },
                    { "series": "RRPONTSYD", "unit": "T", "value": -0.5, "date": "2026-12-10" }
                ],
                "history": null
            }
        });
        let liq = decode_us_liquidity(&liq_partial).expect("partial provider payload should decode");
        assert_eq!(liq.source, "provider");
        assert_eq!(liq.score, Some(64));
        assert_eq!(liq.label.as_deref(), Some("Expanding"));
        assert_eq!(liq.net, Some(6.15));
        assert_eq!(liq.trend, None);
        assert_eq!(liq.fed, Some(7.12));
        assert_eq!(liq.tga, None);
        assert_eq!(liq.rrp, None);

        // FRED CSV partial (missing RRPONTSYD, "." values)
        let liq_fred = json!({
            "csv": {
                "WALCL": "observation_date,WALCL\n2026-12-10,7000000\n",
                "WTREGEN": "observation_date,WTREGEN\n2026-12-10,800000\n",
                "RRPONTSYD": null
            }
        });
        let fred = decode_us_liquidity(&liq_fred).expect("partial FRED csv should decode");
        assert_eq!(fred.source, "fred");
        assert_eq!(fred.fed, Some(7.0));
        assert_eq!(fred.tga, Some(0.8));
        assert_eq!(fred.rrp, None);
        assert_eq!(fred.net, None);

        // Completely empty / null liquidity rejected
        assert!(decode_us_liquidity(&Value::Null).is_err());
        assert!(decode_us_liquidity(&json!({})).is_err());

        // Fear & Greed with null ts and mixed valid/invalid components
        let fg_partial = json!({
            "score": 28.5,
            "ts": null,
            "components": [
                { "name": "Momentum", "val": 22.0, "desc": "Weak" },
                { "name": "Broken", "val": null },
                { "name": "OutOfRange", "val": 120.0 },
                { "name": "", "val": 50.0 }
            ]
        });
        let fg = decode_fear_greed(&fg_partial).expect("partial fear & greed should decode");
        assert!((fg.score - 28.5).abs() < 1e-9);
        assert_eq!(fg.label, "Fear");
        assert_eq!(fg.timestamp_ms, None);
        assert_eq!(fg.components.len(), 1);
        assert_eq!(fg.components[0].name, "Momentum");

        // Out of range / null score rejected
        assert!(decode_fear_greed(&json!({ "score": null })).is_err());
        assert!(decode_fear_greed(&json!({ "score": 101.0 })).is_err());
        assert!(decode_fear_greed(&json!({ "score": -1.0 })).is_err());
    }

    #[test]
    fn group_cross_assets_and_market_movers_rank_gainers_and_losers_by_category() {
        let now_ms = 1_700_000_000_000_i64;
        let payload = json!({
            "items": [
                { "symbol": "BTCUSDT_PERP", "name": "Bitcoin Perp", "category": "Crypto", "price": 91000.0, "change_24h_pct": 5.2, "volume_24h": 50000.0, "received_at_ms": now_ms - 1000 },
                { "symbol": "ETHUSDT_PERP", "name": "Ethereum Perp", "category": "Crypto", "price": 3200.0, "change_24h_pct": -3.1, "volume_24h": 30000.0, "received_at_ms": now_ms - 1000 },
                { "symbol": "SOLUSDT_PERP", "name": "Solana Perp", "category": "Crypto", "price": 180.0, "change_24h_pct": 8.4, "volume_24h": 20000.0, "received_at_ms": now_ms - 1000 },
                { "symbol": "DOGEUSDT_PERP", "name": "Dogecoin Perp", "category": "Crypto", "price": 0.25, "change_24h_pct": -6.5, "volume_24h": 10000.0, "received_at_ms": now_ms - 1000 },
                { "symbol": "OLDCOIN_PERP", "name": "Stale Coin", "category": "Crypto", "price": 1.0, "change_24h_pct": 50.0, "received_at_ms": now_ms - 400_000 },
                { "symbol": "EURUSD", "name": "Euro / USD", "category": "Forex", "price": 1.085, "change_24h_pct": 0.4, "received_at_ms": now_ms - 1000 },
                { "symbol": "BADROW", "name": "Broken", "category": "Crypto", "price": "NaN", "change_24h_pct": 10.0 }
            ]
        });

        let rows = decode_prices_rows(&payload);
        assert_eq!(rows.len(), 6);

        let groups = group_cross_assets(&rows, 3);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].category, "Crypto");
        assert_eq!(groups[0].total, 5);
        assert_eq!(groups[0].rows.len(), 3);
        assert_eq!(groups[1].category, "Forex");
        assert_eq!(groups[1].total, 1);

        let movers = compute_market_movers(&rows, Some("crypto"), now_ms);
        assert_eq!(movers.loaded, 5);
        assert_eq!(movers.valid, 4);
        assert_eq!(movers.stale, 1);
        assert_eq!(movers.advancing, 2);
        assert_eq!(movers.declining, 2);
        assert_eq!(movers.gainers[0].symbol, "SOLUSDT_PERP");
        assert_eq!(movers.gainers[1].symbol, "BTCUSDT_PERP");
        assert_eq!(movers.losers[0].symbol, "DOGEUSDT_PERP");
        assert_eq!(movers.losers[1].symbol, "ETHUSDT_PERP");
    }

    #[test]
    fn decode_news_and_calendar_filter_by_symbol_and_impact() {
        let news_payload = json!({
            "items": [
                {
                    "id": "n1",
                    "title": "Bitcoin &amp; Institutional ETF Inflows Hit Record",
                    "source_name": "Reuters",
                    "summary": "Spot demand accelerates across venues.",
                    "published_at": 1_700_000_100,
                    "impact_level": "high",
                    "symbols": ["BTCUSDT"]
                },
                {
                    "id": "n2",
                    "title": "Gold prices steady ahead of CPI",
                    "source": "Bloomberg",
                    "summary": "Bullion holds near highs.",
                    "published_at": 1_700_000_200,
                    "impact_level": "medium",
                    "symbols": []
                }
            ]
        });
        let news = decode_news_items(&news_payload);
        assert_eq!(news.len(), 2);
        // Sorted newest first
        assert_eq!(news[0].id, "n2");
        assert_eq!(news[1].id, "n1");
        assert_eq!(news[1].title, "Bitcoin & Institutional ETF Inflows Hit Record");
        assert!(news_matches_symbol(&news[1], "BTCUSDT_PERP"));
        assert!(!news_matches_symbol(&news[0], "BTCUSDT_PERP"));
        assert!(news_matches_symbol(&news[0], "XAUUSD"));
        assert!(news_matches_search(&news[1], "etf inflows"));

        let cal_payload = json!({
            "data": {
                "timezone": "UTC",
                "events": [
                    {
                        "id": "c1",
                        "title": "US CPI YoY",
                        "country": "US",
                        "date": "2026-12-16",
                        "time": "13:30",
                        "actual": "2.7%",
                        "forecast": "2.6%",
                        "previous": "2.5%",
                        "impact": "high"
                    },
                    {
                        "id": "c2",
                        "title": "ECB Speech",
                        "country": "EU",
                        "date": "2026-12-16",
                        "time": "15:00",
                        "actual": null,
                        "forecast": null,
                        "previous": "-",
                        "impact": "low"
                    }
                ]
            }
        });
        let events = decode_calendar_items(&cal_payload).expect("calendar should decode");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].actual, "2.7%");
        assert_eq!(events[1].actual, "—");
        assert_eq!(events[1].previous, "—");

        let us_high = filter_calendar_items(&events, Some("US"), Some(CalendarImpact::High));
        assert_eq!(us_high.len(), 1);
        assert_eq!(us_high[0].title, "US CPI YoY");
    }

    #[test]
    fn decode_orderbook_guards_overflow_and_defaults_is_live_false() {
        let omitted_live = json!({
            "symbol": "BTCUSDT_PERP",
            "bids": [[100.0, 1.0]],
            "asks": [[101.0, 2.0]]
        });
        let book = decode_orderbook(&omitted_live).expect("book without is_live should decode");
        assert!(!book.is_live);
        assert!(book.spread_bps.is_some());

        let coalesced_extreme = json!({
            "symbol": "BTCUSDT_PERP",
            "bids": [
                [100.0_f64, 1e308],
                [100.0_f64, 1e308]
            ],
            "asks": [
                [101.0_f64, 1e308]
            ]
        });
        let coalesced_book =
            decode_orderbook(&coalesced_extreme).expect("coalesced extreme book should stay finite");
        assert!(!coalesced_book.is_live);
        assert_eq!(coalesced_book.bids.len(), 1);
        assert!(coalesced_book.bids[0].size.is_finite());
        assert!(coalesced_book.wall_threshold.is_finite());
        assert!(coalesced_book.max_cumulative.is_finite());

        let extreme = json!({
            "symbol": "BTCUSDT_PERP",
            "bids": [
                [1e-308, 1e308],
                [1e-308, 1e308]
            ],
            "asks": [
                [1e305, 1e308],
                [1.1e305, 1e308]
            ]
        });
        let extreme_book = decode_orderbook(&extreme).expect("extreme book should stay finite");
        assert!(!extreme_book.is_live);
        assert_eq!(extreme_book.spread_bps, None);
        assert!(extreme_book.spread.is_finite());
        assert!(extreme_book.mid.is_finite());
        assert!(extreme_book.wall_threshold.is_finite());
        assert!(extreme_book.max_level_size.is_finite());
        assert!(extreme_book.max_cumulative.is_finite());
        for level in extreme_book.bids.iter().chain(extreme_book.asks.iter()) {
            assert!(level.price.is_finite());
            assert!(level.size.is_finite());
            assert!(level.cumulative.is_finite());
        }
    }

    #[test]
    fn decode_calendar_handles_multibyte_utf8_timestamps_without_panic() {
        let cal_payload = json!({
            "data": {
                "timezone": "UTC",
                "events": [
                    {
                        "id": "utf8-1",
                        "title": "Malformed TZ Offset 1",
                        "country": "US",
                        "date": "2026-12-16T13:30é-0:é",
                        "time": "13:30",
                        "impact": "high"
                    },
                    {
                        "id": "utf8-2",
                        "title": "Malformed TZ Offset 2",
                        "country": "EU",
                        "date": "2026-12-16",
                        "time": "2026-12-16T13:30🔥+01:00",
                        "impact": "medium"
                    }
                ]
            }
        });
        let items = decode_calendar_items(&cal_payload)
            .expect("multibyte utf8 malformed timestamps should not panic");
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn decode_news_items_normalizes_media_fields_and_protocol_relative_urls() {
        let payload = json!({
            "items": [
                {
                    "id": "n-1",
                    "title": "CamelCase URL",
                    "imageUrl": "//cdn.example.com/pic.jpg"
                },
                {
                    "id": "n-2",
                    "title": "UrlToImage field",
                    "urlToImage": "//cdn.example.com/pic2.jpg"
                },
                {
                    "id": "n-3",
                    "title": "Standard field",
                    "media_url": "https://cdn.example.com/pic3.png"
                }
            ]
        });
        let items = decode_news_items(&payload);
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[0].media_url.as_deref(),
            Some("https://cdn.example.com/pic.jpg")
        );
        assert_eq!(
            items[1].media_url.as_deref(),
            Some("https://cdn.example.com/pic2.jpg")
        );
        assert_eq!(
            items[2].media_url.as_deref(),
            Some("https://cdn.example.com/pic3.png")
        );
    }

    #[test]
    fn decode_news_items_supports_nested_data_envelope_and_sorts_newest_first() {
        let payload = json!({
            "data": {
                "items": [
                    {
                        "id": "old-1",
                        "title": "Older Headline",
                        "published_at": 1_700_000_000
                    },
                    {
                        "id": "new-2",
                        "title": "Newest Headline",
                        "published_at": 1_700_005_000
                    }
                ]
            }
        });
        let items = decode_news_items(&payload);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "new-2");
        assert_eq!(items[1].id, "old-1");
    }

    #[test]
    fn decode_social_posts_filters_platforms_validates_urls_and_sorts_newest_first() {
        let payload = json!({
            "data": {
                "items": [
                    {
                        "event_id": "x-old",
                        "platform": "twitter",
                        "author_display_name": "Desk Alpha",
                        "author_username": "@DeskAlpha",
                        "text": "Yields &amp; DXY steady ahead of FOMC",
                        "url": "https://x.com/DeskAlpha/status/111",
                        "created_at": 1_700_000_000,
                        "media_urls": ["//pbs.twimg.com/media/abc.jpg", "http://insecure.example/x.png"],
                        "sentiment": "bullish"
                    },
                    {
                        "post_id": "x-new",
                        "platform": "x",
                        "author_username": "WatcherGuru",
                        "text": "Spot BTC ETF flows surge",
                        "url": "javascript:alert(1)",
                        "created_at": 1_700_005_000,
                        "media_urls": ["https://pbs.twimg.com/media/xyz.png"]
                    },
                    {
                        "id": "x-mid",
                        "platform": "twitter",
                        "author_username": "MacroDesk",
                        "text": "Chart breakdown across formats",
                        "created_at": 1_700_002_500,
                        "media_urls": "[{\"media_url_https\": \"https://pbs.twimg.com/media/json_arr.jpg\"}, \"https://pbs.twimg.com/media/dup.png\"]",
                        "media": [
                            { "media_url_https": "https://pbs.twimg.com/media/obj.png" },
                            { "url": "https://pbs.twimg.com/media/dup.png" }
                        ],
                        "media_url": "https://pbs.twimg.com/media/single.jpg"
                    },
                    {
                        "id": "ig-1",
                        "platform": "instagram",
                        "text": "Should be ignored"
                    }
                ]
            }
        });

        let posts = decode_social_posts(&payload).expect("valid social payload");
        assert_eq!(posts.len(), 3);
        assert_eq!(posts[0].id, "x-new");
        assert_eq!(posts[0].author_display_name, "WatcherGuru");
        assert_eq!(posts[0].author_username, "WatcherGuru");
        assert!(posts[0].url.is_none(), "javascript: URL must be rejected");
        assert_eq!(
            posts[0].media_urls,
            vec!["https://pbs.twimg.com/media/xyz.png".to_string()]
        );

        assert_eq!(posts[1].id, "x-mid");
        assert_eq!(
            posts[1].media_urls,
            vec![
                "https://pbs.twimg.com/media/json_arr.jpg".to_string(),
                "https://pbs.twimg.com/media/dup.png".to_string(),
                "https://pbs.twimg.com/media/obj.png".to_string(),
                "https://pbs.twimg.com/media/single.jpg".to_string(),
            ]
        );

        assert_eq!(posts[2].id, "x-old");
        assert_eq!(posts[2].text, "Yields & DXY steady ahead of FOMC");
        assert_eq!(
            posts[2].url.as_deref(),
            Some("https://x.com/DeskAlpha/status/111")
        );
        assert_eq!(
            posts[2].media_urls,
            vec!["https://pbs.twimg.com/media/abc.jpg".to_string()]
        );
        assert_eq!(posts[2].sentiment.as_deref(), Some("BULLISH"));
        assert!(social_post_matches_query(&posts[2], "deskalpha"));
        assert!(!social_post_matches_query(&posts[2], "ethereum"));

        let err_payload = json!({ "data": { "error": "upstream rate limit" } });
        assert_eq!(
            decode_social_posts(&err_payload).unwrap_err(),
            "upstream rate limit"
        );
    }
}
