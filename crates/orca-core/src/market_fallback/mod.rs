//! Pure-Rust market data and macroeconomic fallback engine (port of `python/orca_market`).

pub mod macro_data;
pub mod providers;

pub use macro_data::{get_macro_snapshot, MacroCountrySnapshot, MacroHistory};
pub use providers::{
    fetch_candles, fetch_fear_greed, fetch_orderbook, fetch_price, fetch_prices,
    fetch_recent_trades, is_crypto_symbol, normalize_crypto_symbol, parse_binance_klines,
    parse_binance_orderbook, parse_binance_ticker, parse_binance_trades, parse_fear_greed,
    parse_stooq_csv, parse_stooq_csv_quote, parse_yahoo_chart, parse_yahoo_chart_candles,
    stooq_symbol_for, yahoo_symbol_for, FallbackCandle, FearGreedReading, OrderBookLevel,
    OrderBookSnapshot, PriceQuote, TradePrint,
};

use serde_json::{json, Value};

/// Pure-Rust market data & macro fallback dispatcher replacing `python/orca_market/worker.py`.
#[derive(Debug, Default, Clone)]
pub struct MarketFallback;

impl MarketFallback {
    /// Creates a new [`MarketFallback`] instance.
    pub fn new() -> Self {
        Self
    }

    /// Returns the baseline macroeconomic snapshot for all countries or a filtered country code/name.
    pub fn get_macro_snapshot(country: Option<&str>) -> Value {
        macro_data::get_macro_snapshot(country)
    }

    /// Dispatches a JSON-RPC fallback request matching `python/orca_market/worker.py::dispatch`.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        if !params.is_object() {
            return Err("params must be an object".to_owned());
        }

        match method {
            "ping" => Ok(json!({ "status": "ready", "protocol": 1 })),
            "price" => {
                let symbol = require_str_param(&params, "symbol")?;
                let quote = providers::fetch_price(&symbol).await?;
                serde_json::to_value(quote).map_err(|e| e.to_string())
            }
            "prices" => {
                let symbols = require_str_array_param(&params, "symbols")?;
                let quotes = providers::fetch_prices(&symbols).await?;
                serde_json::to_value(quotes).map_err(|e| e.to_string())
            }
            "candles" => {
                let symbol = require_str_param(&params, "symbol")?;
                let timeframe = optional_str_param(&params, "timeframe", "1h")?;
                let limit = optional_usize_param(&params, "limit", 100)?;
                let candles = providers::fetch_candles(&symbol, &timeframe, limit).await?;
                serde_json::to_value(candles).map_err(|e| e.to_string())
            }
            "orderbook" => {
                let symbol = require_str_param(&params, "symbol")?;
                let depth = optional_usize_param(&params, "depth", 20)?;
                let book = providers::fetch_orderbook(&symbol, depth).await?;
                serde_json::to_value(book).map_err(|e| e.to_string())
            }
            "tape" => {
                let symbol = require_str_param(&params, "symbol")?;
                let limit = optional_usize_param(&params, "limit", 30)?;
                let trades = providers::fetch_recent_trades(&symbol, limit).await?;
                serde_json::to_value(trades).map_err(|e| e.to_string())
            }
            "fear_greed" => {
                let reading = providers::fetch_fear_greed().await?;
                serde_json::to_value(reading).map_err(|e| e.to_string())
            }
            "macro_indicators" => {
                let country = match params.get("country") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.as_str()),
                    Some(_) => return Err("country parameter must be a string".to_owned()),
                };
                Ok(Self::get_macro_snapshot(country))
            }
            _ => Err(format!("Unknown method: {method}")),
        }
    }
}

fn require_str_param(params: &Value, key: &str) -> Result<String, String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("Missing or invalid string parameter: {key}"))
}

fn optional_str_param(params: &Value, key: &str, default: &str) -> Result<String, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default.to_owned()),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.trim().to_owned()),
        Some(_) => Err(format!("Invalid string parameter: {key}")),
    }
}

fn require_str_array_param(params: &Value, key: &str) -> Result<Vec<String>, String> {
    let arr = params
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("Missing or invalid array parameter: {key}"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("All entries in {key} must be non-empty strings"))?;
        out.push(s.to_owned());
    }
    Ok(out)
}

fn optional_usize_param(params: &Value, key: &str, default: usize) -> Result<usize, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| format!("Invalid integer parameter: {key}")),
        Some(_) => Err(format!("Invalid integer parameter: {key}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn macro_snapshot_returns_g20_asean_and_filters_by_country() {
        let all = MarketFallback::get_macro_snapshot(None);
        assert_eq!(all["status"], "ok");
        assert_eq!(all["count"], 17);
        for code in ["US", "ID", "CN", "JP", "DE", "GB"] {
            assert!(
                all["countries"].get(code).is_some(),
                "missing baseline country {code}"
            );
        }

        let id = MarketFallback::get_macro_snapshot(Some("ID"));
        assert_eq!(id["status"], "ok");
        assert_eq!(id["country"]["iso3"], "IDN");
        assert_eq!(id["country"]["central_bank"], "Bank Indonesia");

        let by_iso3 = MarketFallback::get_macro_snapshot(Some("idn"));
        assert_eq!(by_iso3["status"], "ok");
        assert_eq!(by_iso3["country"]["id"], "ID");
    }

    #[test]
    fn macro_snapshot_handles_unknown_country_without_panicking() {
        let missing = MarketFallback::get_macro_snapshot(Some("ZZZ"));
        assert_eq!(missing["status"], "not_found");
        assert_eq!(missing["country_id"], "ZZZ");
    }

    #[test]
    fn parsers_reject_malformed_json_and_nan_fields() {
        assert!(parse_binance_ticker("BTCUSDT", "{truncated").is_err());
        assert!(parse_binance_ticker("BTCUSDT", r#"{"symbol":"BTCUSDT"}"#).is_err());
        assert!(parse_binance_ticker(
            "BTCUSDT",
            r#"{"symbol":"BTCUSDT","lastPrice":"NaN","priceChangePercent":"1.0","highPrice":"100","lowPrice":"90","volume":"10"}"#
        )
        .is_err());

        assert!(parse_yahoo_chart("XAUUSD", "{truncated").is_err());
        assert!(parse_yahoo_chart("XAUUSD", r#"{"chart":{"result":[]}}"#).is_err());
        assert!(parse_yahoo_chart(
            "XAUUSD",
            r#"{"chart":{"result":[{"meta":{"regularMarketPrice":"NaN"}}]}}"#
        )
        .is_err());
        assert!(parse_yahoo_chart(
            "XAUUSD",
            r#"{"chart":{"result":[{"meta":{"regularMarketPrice":2650.5,"regularMarketDayHigh":"Infinity"}}]}}"#
        )
        .is_err());

        assert!(parse_stooq_csv("XAUUSD", "").is_err());
        assert!(parse_stooq_csv("XAUUSD", "No data\n").is_err());
        assert!(parse_stooq_csv("XAUUSD", "Date,Open,High,Low,Close,Volume\n").is_err());
        assert!(parse_stooq_csv(
            "XAUUSD",
            "Date,Open,High,Low,Close,Volume\n2026-01-02,NaN,10,9,10,100\n"
        )
        .is_err());
    }

    #[tokio::test]
    async fn dispatch_ping_returns_ready_protocol_1() {
        let fallback = MarketFallback::new();
        let data = fallback
            .request("ping", json!({}))
            .await
            .expect("ping should succeed");
        assert_eq!(data["status"], "ready");
        assert_eq!(data["protocol"], 1);
    }

    #[test]
    fn parsers_decode_valid_provider_payloads_and_routing() {
        assert!(is_crypto_symbol("btc"));
        assert!(is_crypto_symbol("ETH-USDT"));
        assert!(!is_crypto_symbol("XAUUSD"));
        assert_eq!(normalize_crypto_symbol("btc"), "BTCUSDT");
        assert_eq!(normalize_crypto_symbol("SOL/USDT"), "SOLUSDT");
        assert_eq!(yahoo_symbol_for("xauusd"), "GC=F");
        assert_eq!(stooq_symbol_for("gold"), "xauusd");

        let binance_quote = parse_binance_ticker(
            "BTC",
            r#"{"symbol":"BTCUSDT","lastPrice":"95123.45","priceChangePercent":"2.35","highPrice":"96000.0","lowPrice":"92000.0","volume":"12345.6"}"#,
        )
        .expect("valid binance ticker");
        assert_eq!(binance_quote.symbol, "BTCUSDT");
        assert_eq!(binance_quote.price, 95123.45);
        assert_eq!(binance_quote.provider, "Binance");

        let yahoo_quote = parse_yahoo_chart(
            "XAUUSD",
            r#"{"chart":{"result":[{"meta":{"regularMarketPrice":2650.0,"chartPreviousClose":2600.0,"regularMarketDayHigh":2660.0,"regularMarketDayLow":2595.0,"regularMarketVolume":150000}}]}}"#,
        )
        .expect("valid yahoo chart");
        assert_eq!(yahoo_quote.symbol, "XAUUSD");
        assert_eq!(yahoo_quote.price, 2650.0);
        assert_eq!(yahoo_quote.change_24h_pct, 1.92);
        assert_eq!(yahoo_quote.provider, "YahooFinance");

        let stooq_quote = parse_stooq_csv_quote(
            "XAUUSD",
            "Date,Open,High,Low,Close,Volume\n2026-01-01,2600,2620,2590,2610,100\n2026-01-02,2610,2650,2605,2636.1,150\n",
        )
        .expect("valid stooq csv");
        assert_eq!(stooq_quote.price, 2636.1);
        assert_eq!(stooq_quote.change_24h_pct, 1.0);
        assert_eq!(stooq_quote.provider, "Stooq");

        let ob = parse_binance_orderbook(
            "BTC",
            r#"{"bids":[["95000.0","1.5"],["94990.0","2.5"]],"asks":[["95010.0","1.0"]]}"#,
            20,
        )
        .expect("valid orderbook");
        assert_eq!(ob.symbol, "BTCUSDT");
        assert_eq!(ob.bids[1].total, 4.0);
        assert_eq!(ob.spread, 10.0);
        assert_eq!(ob.mid_price, 95005.0);

        let trades = parse_binance_trades(
            "ETH",
            r#"[{"id":1,"time":1700000000000,"isBuyerMaker":false,"qty":"0.5","price":"3500.0"},{"id":2,"time":1700000001000,"isBuyerMaker":true,"qty":"1.25","price":"3499.5"}]"#,
        )
        .expect("valid trades");
        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].id, "2");
        assert_eq!(trades[0].side, "SELL");
        assert_eq!(trades[1].side, "BUY");

        let fg = parse_fear_greed(
            r#"{"data":[{"value":"72","value_classification":"Greed","timestamp":"1700000000"}]}"#,
        )
        .expect("valid fear & greed");
        assert_eq!(fg.score, 72);
        assert_eq!(fg.classification, "Greed");
    }

    #[tokio::test]
    async fn dispatch_macro_indicators_and_invalid_requests() {
        let fallback = MarketFallback::new();

        let macro_res = fallback
            .request("macro_indicators", json!({ "country": "ID" }))
            .await
            .expect("macro_indicators should succeed");
        assert_eq!(macro_res["status"], "ok");
        assert_eq!(macro_res["country"]["iso3"], "IDN");

        let bad_params = fallback.request("ping", json!(["not", "an", "object"])).await;
        assert!(bad_params.is_err());

        let unknown_method = fallback.request("nonexistent_method", json!({})).await;
        assert!(unknown_method.is_err());

        let missing_symbol = fallback.request("price", json!({})).await;
        assert!(missing_symbol.is_err());
    }
}
