use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::auth::shared_http_client;

const HTTP_TIMEOUT: Duration = Duration::from_secs(6);
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) OrcaDataRuntime/1.0";

const CRYPTO_BASES: &[&str] = &[
    "BTC", "ETH", "SOL", "BNB", "XRP", "ADA", "DOGE", "AVAX", "LINK", "DOT",
];

/// Current price quote returned by a market fallback provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceQuote {
    pub symbol: String,
    pub price: f64,
    pub change_24h_pct: f64,
    pub high_24h: f64,
    pub low_24h: f64,
    pub volume_24h: f64,
    pub timestamp: String,
    pub provider: String,
}

/// Historical OHLCV candle returned by a market fallback provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FallbackCandle {
    pub time: i64,
    pub datetime_utc: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// Single price level in a Level-2 order book snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderBookLevel {
    pub price: f64,
    pub size: f64,
    pub total: f64,
}

/// Level-2 order book snapshot with cumulative bid/ask totals, spread, and mid price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderBookSnapshot {
    pub symbol: String,
    pub bids: Vec<OrderBookLevel>,
    pub asks: Vec<OrderBookLevel>,
    pub spread: f64,
    pub mid_price: f64,
    pub timestamp: String,
}

/// Recent executed trade print from the Binance tape endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradePrint {
    pub id: String,
    pub time: String,
    pub side: String,
    pub size: f64,
    pub price: f64,
    pub symbol: String,
}

/// Crypto Fear & Greed sentiment index reading from Alternative.me.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FearGreedReading {
    pub score: i64,
    pub classification: String,
    pub timestamp: String,
}

/// Returns `true` if `sym` routes to Binance crypto endpoints.
pub fn is_crypto_symbol(sym: &str) -> bool {
    let clean = strip_symbol_separators(sym);
    clean.ends_with("USDT")
        || clean.ends_with("BUSD")
        || clean.ends_with("USDC")
        || clean.ends_with("BTC")
        || CRYPTO_BASES.contains(&clean.as_str())
}

/// Normalizes a crypto symbol to a Binance spot pair (appending `USDT` for bare base tickers).
pub fn normalize_crypto_symbol(sym: &str) -> String {
    let clean = strip_symbol_separators(sym);
    if CRYPTO_BASES.contains(&clean.as_str()) {
        format!("{clean}USDT")
    } else {
        clean
    }
}

/// Maps traditional market symbols to Yahoo Finance tickers.
pub fn yahoo_symbol_for(sym: &str) -> String {
    let clean = sym.trim().to_ascii_uppercase();
    match clean.as_str() {
        "XAUUSD" | "GOLD" => "GC=F".to_owned(),
        "XAGUSD" | "SILVER" => "SI=F".to_owned(),
        "WTI" | "CRUDE" => "CL=F".to_owned(),
        "BRENT" => "BZ=F".to_owned(),
        "EURUSD" => "EURUSD=X".to_owned(),
        "GBPUSD" => "GBPUSD=X".to_owned(),
        "USDJPY" => "JPY=X".to_owned(),
        "AUDUSD" => "AUDUSD=X".to_owned(),
        "USDCAD" => "CAD=X".to_owned(),
        "USDCHF" => "CHF=X".to_owned(),
        "SPX" => "^GSPC".to_owned(),
        "NDX" => "^IXIC".to_owned(),
        "DJI" => "^DJI".to_owned(),
        "DXY" => "DX-Y.NYB".to_owned(),
        _ => clean,
    }
}

/// Maps traditional market symbols to Stooq CSV tickers.
pub fn stooq_symbol_for(sym: &str) -> String {
    let clean = sym.trim().to_ascii_lowercase();
    match clean.as_str() {
        "gold" => "xauusd".to_owned(),
        "silver" => "xagusd".to_owned(),
        "spx" => "^spx".to_owned(),
        "ndx" => "^ndq".to_owned(),
        "dji" => "^dji".to_owned(),
        _ => clean,
    }
}

fn strip_symbol_separators(sym: &str) -> String {
    sym.trim()
        .to_ascii_uppercase()
        .replace(['/', '-', '_'], "")
}

fn round_digits(val: f64, digits: i32) -> f64 {
    let factor = 10_f64.powi(digits);
    let scaled = val * factor;
    if factor.is_finite() && scaled.is_finite() {
        scaled.round() / factor
    } else {
        val
    }
}

fn parse_finite_str_f64(raw: &str, context: &str) -> Result<f64, String> {
    let num = raw
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("Invalid float in {context}: {raw}"))?;
    if !num.is_finite() {
        return Err(format!("Non-finite float in {context}: {raw}"));
    }
    Ok(num)
}

fn parse_finite_f64_value(value: &Value, context: &str) -> Result<f64, String> {
    let num = match value {
        Value::Number(n) => n
            .as_f64()
            .ok_or_else(|| format!("Invalid numeric value in {context}"))?,
        Value::String(s) => return parse_finite_str_f64(s, context),
        _ => return Err(format!("Expected numeric value in {context}")),
    };
    if !num.is_finite() {
        return Err(format!("Non-finite float in {context}"));
    }
    Ok(num)
}

fn parse_required_f64(obj: &Value, key: &str) -> Result<f64, String> {
    let val = obj
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| format!("Missing required field: {key}"))?;
    parse_finite_f64_value(val, key)
}

fn parse_optional_f64(obj: &Value, key: &str, default: f64) -> Result<f64, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(val) => parse_finite_f64_value(val, key),
    }
}

fn parse_i64_value(value: &Value, context: &str) -> Result<i64, String> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| format!("Expected integer in {context}")),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("Invalid integer in {context}: {s}")),
        _ => Err(format!("Expected integer in {context}")),
    }
}

fn format_utc_timestamp(ts_sec: i64, fmt: &str) -> Result<String, String> {
    DateTime::<Utc>::from_timestamp(ts_sec, 0)
        .map(|dt| dt.format(fmt).to_string())
        .ok_or_else(|| format!("Out-of-range timestamp: {ts_sec}"))
}

fn url_encode_component(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

async fn fetch_text(url: &str, accept: &str, provider: &str) -> Result<String, String> {
    let client = shared_http_client()?;
    let response = client
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", accept)
        .timeout(HTTP_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("{provider} request failed: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("{provider} returned HTTP {status}"));
    }

    response
        .text()
        .await
        .map_err(|e| format!("{provider} response body error: {e}"))
}

/// Parses a Binance `/api/v3/ticker/24hr` JSON payload into a [`PriceQuote`].
pub fn parse_binance_ticker(symbol: &str, raw_json: &str) -> Result<PriceQuote, String> {
    let data: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid Binance ticker JSON: {e}"))?;
    if !data.is_object() {
        return Err("Binance ticker payload must be a JSON object".to_owned());
    }

    let resolved_symbol = data
        .get("symbol")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| normalize_crypto_symbol(symbol));

    Ok(PriceQuote {
        symbol: resolved_symbol,
        price: parse_required_f64(&data, "lastPrice")?,
        change_24h_pct: parse_required_f64(&data, "priceChangePercent")?,
        high_24h: parse_required_f64(&data, "highPrice")?,
        low_24h: parse_required_f64(&data, "lowPrice")?,
        volume_24h: parse_required_f64(&data, "volume")?,
        timestamp: Utc::now().to_rfc3339(),
        provider: "Binance".to_owned(),
    })
}

/// Parses a Binance `/api/v3/klines` JSON payload into OHLCV [`FallbackCandle`] items.
pub fn parse_binance_klines(raw_json: &str) -> Result<Vec<FallbackCandle>, String> {
    let raw: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid Binance klines JSON: {e}"))?;
    let rows = raw
        .as_array()
        .ok_or_else(|| "Binance klines payload must be a JSON array".to_owned())?;

    let mut candles = Vec::with_capacity(rows.len());
    for (idx, row) in rows.iter().enumerate() {
        let cols = row
            .as_array()
            .ok_or_else(|| format!("Binance kline row {idx} is not an array"))?;
        if cols.len() < 6 {
            return Err(format!("Binance kline row {idx} has fewer than 6 fields"));
        }
        let open_time_ms = parse_i64_value(&cols[0], "kline.open_time")?;
        let ts_sec = open_time_ms / 1000;
        candles.push(FallbackCandle {
            time: ts_sec,
            datetime_utc: format_utc_timestamp(ts_sec, "%Y-%m-%d %H:%M:%S")?,
            open: parse_finite_f64_value(&cols[1], "kline.open")?,
            high: parse_finite_f64_value(&cols[2], "kline.high")?,
            low: parse_finite_f64_value(&cols[3], "kline.low")?,
            close: parse_finite_f64_value(&cols[4], "kline.close")?,
            volume: parse_finite_f64_value(&cols[5], "kline.volume")?,
        });
    }
    Ok(candles)
}

fn parse_orderbook_side(rows: &[Value], limit: usize, side_name: &str) -> Result<Vec<OrderBookLevel>, String> {
    let mut levels = Vec::with_capacity(rows.len().min(limit));
    let mut running_total = 0.0;
    for (idx, entry) in rows.iter().take(limit).enumerate() {
        let pair = entry
            .as_array()
            .ok_or_else(|| format!("Orderbook {side_name} level {idx} is not an array"))?;
        if pair.len() < 2 {
            return Err(format!("Orderbook {side_name} level {idx} missing price/size"));
        }
        let price = parse_finite_f64_value(&pair[0], "orderbook.price")?;
        let size = parse_finite_f64_value(&pair[1], "orderbook.size")?;
        running_total += size;
        levels.push(OrderBookLevel {
            price,
            size,
            total: round_digits(running_total, 4),
        });
    }
    Ok(levels)
}

/// Parses a Binance `/api/v3/depth` JSON payload into an [`OrderBookSnapshot`].
pub fn parse_binance_orderbook(
    symbol: &str,
    raw_json: &str,
    depth: usize,
) -> Result<OrderBookSnapshot, String> {
    let data: Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("Invalid Binance orderbook JSON: {e}"))?;
    if !data.is_object() {
        return Err("Binance orderbook payload must be a JSON object".to_owned());
    }

    let raw_bids = data
        .get("bids")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing bids array in Binance orderbook".to_owned())?;
    let raw_asks = data
        .get("asks")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing asks array in Binance orderbook".to_owned())?;

    let bids = parse_orderbook_side(raw_bids, depth, "bids")?;
    let asks = parse_orderbook_side(raw_asks, depth, "asks")?;

    let top_bid = bids.first().map(|b| b.price).unwrap_or(0.0);
    let top_ask = asks.first().map(|a| a.price).unwrap_or(0.0);
    let (spread, mid_price) = if top_bid > 0.0 && top_ask > 0.0 {
        (
            round_digits(top_ask - top_bid, 4),
            round_digits((top_bid + top_ask) / 2.0, 4),
        )
    } else {
        (0.0, 0.0)
    };

    Ok(OrderBookSnapshot {
        symbol: normalize_crypto_symbol(symbol),
        bids,
        asks,
        spread,
        mid_price,
        timestamp: Utc::now().to_rfc3339(),
    })
}

/// Parses a Binance `/api/v3/trades` JSON payload into recent [`TradePrint`] entries (newest first).
pub fn parse_binance_trades(symbol: &str, raw_json: &str) -> Result<Vec<TradePrint>, String> {
    let raw: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid Binance trades JSON: {e}"))?;
    let rows = raw
        .as_array()
        .ok_or_else(|| "Binance trades payload must be a JSON array".to_owned())?;

    let sym_clean = normalize_crypto_symbol(symbol);
    let mut trades = Vec::with_capacity(rows.len());
    for row in rows.iter().rev() {
        if !row.is_object() {
            return Err("Binance trade entry must be a JSON object".to_owned());
        }
        let id = match row.get("id") {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_owned(),
            _ => return Err("Missing trade id in Binance trades payload".to_owned()),
        };
        let ts_ms = row
            .get("time")
            .ok_or_else(|| "Missing trade time in Binance trades payload".to_owned())
            .and_then(|v| parse_i64_value(v, "trade.time"))?;
        let side = if row
            .get("isBuyerMaker")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            "SELL"
        } else {
            "BUY"
        };
        let qty = parse_required_f64(row, "qty")?;
        let price = parse_required_f64(row, "price")?;

        trades.push(TradePrint {
            id,
            time: format_utc_timestamp(ts_ms / 1000, "%H:%M:%S")?,
            side: side.to_owned(),
            size: round_digits(qty, 4),
            price,
            symbol: sym_clean.clone(),
        });
    }
    Ok(trades)
}

/// Parses a Yahoo Finance `/v8/finance/chart` JSON payload into a [`PriceQuote`].
pub fn parse_yahoo_chart(symbol: &str, raw_json: &str) -> Result<PriceQuote, String> {
    let data: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid Yahoo chart JSON: {e}"))?;
    let meta = data
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|res| res.get("meta"))
        .filter(|m| m.is_object())
        .ok_or_else(|| "Missing chart.result[0].meta in Yahoo chart response".to_owned())?;

    let cur_p = parse_required_f64(meta, "regularMarketPrice")?;
    let prev_close = parse_optional_f64(meta, "chartPreviousClose", cur_p)?;
    let pct_chg = if prev_close != 0.0 {
        let raw_pct = (cur_p - prev_close) / prev_close * 100.0;
        if !raw_pct.is_finite() {
            return Err("Non-finite percentage change in Yahoo chart response".to_owned());
        }
        round_digits(raw_pct, 2)
    } else {
        0.0
    };

    Ok(PriceQuote {
        symbol: symbol.trim().to_ascii_uppercase(),
        price: cur_p,
        change_24h_pct: pct_chg,
        high_24h: parse_optional_f64(meta, "regularMarketDayHigh", cur_p)?,
        low_24h: parse_optional_f64(meta, "regularMarketDayLow", cur_p)?,
        volume_24h: parse_optional_f64(meta, "regularMarketVolume", 0.0)?,
        timestamp: Utc::now().to_rfc3339(),
        provider: "YahooFinance".to_owned(),
    })
}

/// Parses a Yahoo Finance `/v8/finance/chart` JSON payload into OHLCV [`FallbackCandle`] items.
pub fn parse_yahoo_chart_candles(
    raw_json: &str,
    limit: usize,
) -> Result<Vec<FallbackCandle>, String> {
    let data: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid Yahoo chart JSON: {e}"))?;
    let res = data
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| "Missing chart.result[0] in Yahoo chart response".to_owned())?;

    let timestamps = res
        .get("timestamp")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing timestamp array in Yahoo chart response".to_owned())?;
    let quote = res
        .get("indicators")
        .and_then(|ind| ind.get("quote"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| "Missing indicators.quote[0] in Yahoo chart response".to_owned())?;

    let empty = Vec::new();
    let opens = quote.get("open").and_then(Value::as_array).unwrap_or(&empty);
    let highs = quote.get("high").and_then(Value::as_array).unwrap_or(&empty);
    let lows = quote.get("low").and_then(Value::as_array).unwrap_or(&empty);
    let closes = quote.get("close").and_then(Value::as_array).unwrap_or(&empty);
    let volumes = quote.get("volume").and_then(Value::as_array).unwrap_or(&empty);

    let mut candles = Vec::with_capacity(timestamps.len());
    for (i, ts_val) in timestamps.iter().enumerate() {
        let (Some(o_val), Some(h_val), Some(l_val), Some(c_val)) = (
            opens.get(i).filter(|v| !v.is_null()),
            highs.get(i).filter(|v| !v.is_null()),
            lows.get(i).filter(|v| !v.is_null()),
            closes.get(i).filter(|v| !v.is_null()),
        ) else {
            continue;
        };

        let ts_sec = parse_i64_value(ts_val, "yahoo.timestamp")?;
        let volume = match volumes.get(i) {
            None | Some(Value::Null) => 0.0,
            Some(v) => parse_finite_f64_value(v, "yahoo.volume")?,
        };

        candles.push(FallbackCandle {
            time: ts_sec,
            datetime_utc: format_utc_timestamp(ts_sec, "%Y-%m-%d %H:%M:%S")?,
            open: round_digits(parse_finite_f64_value(o_val, "yahoo.open")?, 4),
            high: round_digits(parse_finite_f64_value(h_val, "yahoo.high")?, 4),
            low: round_digits(parse_finite_f64_value(l_val, "yahoo.low")?, 4),
            close: round_digits(parse_finite_f64_value(c_val, "yahoo.close")?, 4),
            volume,
        });
    }

    if candles.len() > limit {
        let drop_count = candles.len() - limit;
        candles.drain(..drop_count);
    }
    Ok(candles)
}

fn parse_stooq_timestamp(raw_date: &str) -> Result<(i64, String), String> {
    let trimmed = raw_date.trim();
    if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        let utc_dt = dt.and_utc();
        return Ok((
            utc_dt.timestamp(),
            utc_dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        ));
    }
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| format!("Invalid Stooq CSV date: {trimmed}"))?;
    let utc_dt = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| format!("Invalid Stooq CSV date: {trimmed}"))?
        .and_utc();
    Ok((
        utc_dt.timestamp(),
        utc_dt.format("%Y-%m-%d %H:%M:%S").to_string(),
    ))
}

/// Parses a Stooq historical CSV payload (`Date,Open,High,Low,Close[,Volume]`) into [`FallbackCandle`] items.
pub fn parse_stooq_csv(_symbol: &str, csv_text: &str) -> Result<Vec<FallbackCandle>, String> {
    let mut lines = csv_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());

    let header_line = lines
        .next()
        .ok_or_else(|| "Empty Stooq CSV response".to_owned())?;
    if header_line.eq_ignore_ascii_case("no data") {
        return Err("Stooq returned no data".to_owned());
    }

    let headers: Vec<String> = header_line
        .split(',')
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();

    let col_idx = |name: &str| -> Result<usize, String> {
        headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("Missing Stooq CSV column: {name}"))
    };

    let date_idx = col_idx("date")?;
    let open_idx = col_idx("open")?;
    let high_idx = col_idx("high")?;
    let low_idx = col_idx("low")?;
    let close_idx = col_idx("close")?;
    let volume_idx = headers.iter().position(|h| h == "volume");

    let mut candles = Vec::new();
    for (row_idx, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        let required_max = [date_idx, open_idx, high_idx, low_idx, close_idx]
            .into_iter()
            .max()
            .unwrap_or(0);
        if cols.len() <= required_max {
            return Err(format!("Truncated Stooq CSV row {}", row_idx + 1));
        }

        let (ts_sec, datetime_utc) = parse_stooq_timestamp(cols[date_idx])?;
        let open = parse_finite_str_f64(cols[open_idx], "stooq.open")?;
        let high = parse_finite_str_f64(cols[high_idx], "stooq.high")?;
        let low = parse_finite_str_f64(cols[low_idx], "stooq.low")?;
        let close = parse_finite_str_f64(cols[close_idx], "stooq.close")?;
        let volume = match volume_idx.and_then(|idx| cols.get(idx)).copied() {
            Some(raw) if !raw.is_empty() => parse_finite_str_f64(raw, "stooq.volume")?,
            _ => 0.0,
        };

        candles.push(FallbackCandle {
            time: ts_sec,
            datetime_utc,
            open: round_digits(open, 4),
            high: round_digits(high, 4),
            low: round_digits(low, 4),
            close: round_digits(close, 4),
            volume,
        });
    }

    if candles.is_empty() {
        return Err("Stooq CSV contained no candle rows".to_owned());
    }
    Ok(candles)
}

/// Converts a Stooq historical CSV payload into a [`PriceQuote`] using the latest row.
pub fn parse_stooq_csv_quote(symbol: &str, csv_text: &str) -> Result<PriceQuote, String> {
    let candles = parse_stooq_csv(symbol, csv_text)?;
    let latest = candles
        .last()
        .ok_or_else(|| "Stooq CSV contained no candle rows".to_owned())?;
    let prev_close = if candles.len() >= 2 {
        candles[candles.len() - 2].close
    } else {
        latest.open
    };
    let pct_chg = if prev_close != 0.0 {
        let raw_pct = (latest.close - prev_close) / prev_close * 100.0;
        if !raw_pct.is_finite() {
            return Err("Non-finite percentage change in Stooq quote".to_owned());
        }
        round_digits(raw_pct, 2)
    } else {
        0.0
    };

    Ok(PriceQuote {
        symbol: symbol.trim().to_ascii_uppercase(),
        price: latest.close,
        change_24h_pct: pct_chg,
        high_24h: latest.high,
        low_24h: latest.low,
        volume_24h: latest.volume,
        timestamp: Utc::now().to_rfc3339(),
        provider: "Stooq".to_owned(),
    })
}

/// Parses an Alternative.me `/fng/` JSON payload into a [`FearGreedReading`].
pub fn parse_fear_greed(raw_json: &str) -> Result<FearGreedReading, String> {
    let data: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid Fear & Greed JSON: {e}"))?;
    let item = data
        .get("data")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .filter(|v| v.is_object())
        .ok_or_else(|| "Missing data[0] in Fear & Greed response".to_owned())?;

    let score = item
        .get("value")
        .ok_or_else(|| "Missing value in Fear & Greed response".to_owned())
        .and_then(|v| parse_i64_value(v, "fear_greed.value"))?;
    let classification = item
        .get("value_classification")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing value_classification in Fear & Greed response".to_owned())?
        .to_owned();
    let ts_sec = item
        .get("timestamp")
        .ok_or_else(|| "Missing timestamp in Fear & Greed response".to_owned())
        .and_then(|v| parse_i64_value(v, "fear_greed.timestamp"))?;

    Ok(FearGreedReading {
        score,
        classification,
        timestamp: format_utc_timestamp(ts_sec, "%Y-%m-%d %H:%M:%S UTC")?,
    })
}

/// Fetches a live price quote for `symbol` via Binance (crypto) or Yahoo Finance with Stooq fallback.
pub async fn fetch_price(symbol: &str) -> Result<PriceQuote, String> {
    let sym_clean = symbol.trim().to_ascii_uppercase();
    if sym_clean.is_empty() {
        return Err("symbol must be non-empty".to_owned());
    }

    if is_crypto_symbol(&sym_clean) {
        let norm = normalize_crypto_symbol(&sym_clean);
        let url = format!(
            "https://api.binance.com/api/v3/ticker/24hr?symbol={}",
            url_encode_component(&norm)
        );
        let body = fetch_text(&url, "application/json", "Binance").await?;
        parse_binance_ticker(&norm, &body)
    } else {
        let y_sym = yahoo_symbol_for(&sym_clean);
        let url = format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{}?interval=1d&range=2d",
            url_encode_component(&y_sym)
        );
        match fetch_text(&url, "application/json", "YahooFinance").await {
            Ok(body) => match parse_yahoo_chart(&sym_clean, &body) {
                Ok(quote) => Ok(quote),
                Err(yahoo_err) => fetch_stooq_quote_fallback(&sym_clean, yahoo_err).await,
            },
            Err(yahoo_err) => fetch_stooq_quote_fallback(&sym_clean, yahoo_err).await,
        }
    }
}

async fn fetch_stooq_quote_fallback(
    sym_clean: &str,
    yahoo_err: String,
) -> Result<PriceQuote, String> {
    let s_sym = stooq_symbol_for(sym_clean);
    let url = format!(
        "https://stooq.com/q/d/l/?s={}&i=d",
        url_encode_component(&s_sym)
    );
    match fetch_text(&url, "text/csv,text/plain", "Stooq").await {
        Ok(csv) => parse_stooq_csv_quote(sym_clean, &csv)
            .map_err(|stooq_err| format!("{yahoo_err}; Stooq fallback failed: {stooq_err}")),
        Err(stooq_err) => Err(format!("{yahoo_err}; Stooq fallback failed: {stooq_err}")),
    }
}

/// Fetches quotes for multiple symbols concurrently without substituting zeros on provider failure.
pub async fn fetch_prices(symbols: &[String]) -> Result<BTreeMap<String, PriceQuote>, String> {
    let mut join_set = tokio::task::JoinSet::new();
    for symbol in symbols {
        let sym = symbol.clone();
        join_set.spawn(async move {
            let quote = fetch_price(&sym).await?;
            Ok::<(String, PriceQuote), String>((sym, quote))
        });
    }

    let mut out = BTreeMap::new();
    while let Some(res) = join_set.join_next().await {
        let (sym, quote) = res.map_err(|e| format!("Price fetch task failed: {e}"))??;
        out.insert(sym, quote);
    }
    Ok(out)
}

/// Fetches historical OHLCV candles via Binance (crypto) or Yahoo Finance with Stooq fallback.
pub async fn fetch_candles(
    symbol: &str,
    timeframe: &str,
    limit: usize,
) -> Result<Vec<FallbackCandle>, String> {
    let sym_clean = symbol.trim().to_ascii_uppercase();
    if sym_clean.is_empty() {
        return Err("symbol must be non-empty".to_owned());
    }
    let bounded_limit = limit.clamp(1, 1000);

    if is_crypto_symbol(&sym_clean) {
        let norm = normalize_crypto_symbol(&sym_clean);
        let interval = match timeframe.trim().to_ascii_lowercase().as_str() {
            "1m" => "1m",
            "5m" => "5m",
            "15m" => "15m",
            "30m" => "30m",
            "1h" => "1h",
            "4h" => "4h",
            "1d" => "1d",
            "1w" => "1w",
            _ => "1h",
        };
        let url = format!(
            "https://api.binance.com/api/v3/klines?symbol={}&interval={interval}&limit={bounded_limit}",
            url_encode_component(&norm)
        );
        let body = fetch_text(&url, "application/json", "Binance").await?;
        parse_binance_klines(&body)
    } else {
        let y_sym = yahoo_symbol_for(&sym_clean);
        let (interval, range) = match timeframe.trim().to_ascii_lowercase().as_str() {
            "1m" => ("1m", "1d"),
            "5m" => ("5m", "5d"),
            "15m" => ("15m", "5d"),
            "30m" => ("30m", "1mo"),
            "1h" => ("60m", "1mo"),
            "4h" => ("60m", "3mo"),
            "1d" => ("1d", "1y"),
            _ => ("60m", "1mo"),
        };
        let url = format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{}?interval={interval}&range={range}",
            url_encode_component(&y_sym)
        );
        match fetch_text(&url, "application/json", "YahooFinance").await {
            Ok(body) => match parse_yahoo_chart_candles(&body, bounded_limit) {
                Ok(candles) if !candles.is_empty() => Ok(candles),
                Ok(_) => {
                    fetch_stooq_candles_fallback(
                        &sym_clean,
                        bounded_limit,
                        "Yahoo returned no candles".to_owned(),
                    )
                    .await
                }
                Err(yahoo_err) => {
                    fetch_stooq_candles_fallback(&sym_clean, bounded_limit, yahoo_err).await
                }
            },
            Err(yahoo_err) => {
                fetch_stooq_candles_fallback(&sym_clean, bounded_limit, yahoo_err).await
            }
        }
    }
}

async fn fetch_stooq_candles_fallback(
    sym_clean: &str,
    limit: usize,
    yahoo_err: String,
) -> Result<Vec<FallbackCandle>, String> {
    let s_sym = stooq_symbol_for(sym_clean);
    let url = format!(
        "https://stooq.com/q/d/l/?s={}&i=d",
        url_encode_component(&s_sym)
    );
    match fetch_text(&url, "text/csv,text/plain", "Stooq").await {
        Ok(csv) => {
            let mut candles = parse_stooq_csv(sym_clean, &csv)
                .map_err(|stooq_err| format!("{yahoo_err}; Stooq fallback failed: {stooq_err}"))?;
            if candles.len() > limit {
                let drop_count = candles.len() - limit;
                candles.drain(..drop_count);
            }
            Ok(candles)
        }
        Err(stooq_err) => Err(format!("{yahoo_err}; Stooq fallback failed: {stooq_err}")),
    }
}

/// Fetches a Level-2 order book snapshot from Binance.
pub async fn fetch_orderbook(symbol: &str, depth: usize) -> Result<OrderBookSnapshot, String> {
    let sym_clean = normalize_crypto_symbol(symbol);
    if sym_clean.is_empty() {
        return Err("symbol must be non-empty".to_owned());
    }
    let limit = depth.clamp(5, 100);
    let url = format!(
        "https://api.binance.com/api/v3/depth?symbol={}&limit={limit}",
        url_encode_component(&sym_clean)
    );
    let body = fetch_text(&url, "application/json", "Binance").await?;
    parse_binance_orderbook(&sym_clean, &body, depth)
}

/// Fetches recent executed trades from Binance.
pub async fn fetch_recent_trades(symbol: &str, limit: usize) -> Result<Vec<TradePrint>, String> {
    let sym_clean = normalize_crypto_symbol(symbol);
    if sym_clean.is_empty() {
        return Err("symbol must be non-empty".to_owned());
    }
    let bounded_limit = limit.clamp(1, 100);
    let url = format!(
        "https://api.binance.com/api/v3/trades?symbol={}&limit={bounded_limit}",
        url_encode_component(&sym_clean)
    );
    let body = fetch_text(&url, "application/json", "Binance").await?;
    parse_binance_trades(&sym_clean, &body)
}

/// Fetches the current Crypto Fear & Greed sentiment index from Alternative.me.
pub async fn fetch_fear_greed() -> Result<FearGreedReading, String> {
    let url = "https://api.alternative.me/fng/?limit=1";
    let body = fetch_text(url, "application/json", "AlternativeMe").await?;
    parse_fear_greed(&body)
}

#[cfg(test)]
mod tests {
    use super::round_digits;

    #[test]
    fn round_digits_guards_overflow_near_f64_max() {
        assert_eq!(round_digits(1.23456, 2), 1.23);
        assert_eq!(round_digits(f64::MAX, 4), f64::MAX);
        assert_eq!(round_digits(1e307, 4), 1e307);
        assert_eq!(round_digits(-1e307, 4), -1e307);
        assert!(round_digits(f64::NAN, 4).is_nan());
    }
}
