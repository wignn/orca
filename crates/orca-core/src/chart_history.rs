//! PIA-first history; explicit TradingView references only when PIA has no usable bars.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::Mutex;
use tradingview::{
    historical::{HistoricalClient, HistoricalRequest},
    prelude::OHLCV,
    DataServer, Interval,
};

/// Normalizes common commodity aliases to canonical PIA symbols.
pub fn canonical(symbol: &str) -> String {
    match symbol.trim().to_uppercase().as_str() {
        "USOIL" | "WTI" | "XTI" => "XTIUSD".into(),
        "UKOIL" | "BRENT" => "XBRUSD".into(),
        "NATGAS" => "NAT.GAS".into(),
        other => other.into(),
    }
}

fn reference(symbol: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match canonical(symbol).as_str() {
        "XTIUSD" => Some((
            "PEPPERSTONE",
            "SPOTCRUDE",
            "WTI spot CFD reference (different broker feed)",
        )),
        "XBRUSD" => Some((
            "PEPPERSTONE",
            "SPOTBRENT",
            "Brent spot CFD reference (different broker feed)",
        )),
        "20+ YEAR TREASURY BOND" => Some((
            "NASDAQ",
            "TLT",
            "iShares 20+ Year Treasury Bond ETF reference",
        )),
        "BUILD AMERICA BOND" => Some((
            "AMEX",
            "BAB",
            "Invesco taxable municipal bond ETF reference",
        )),
        "SENIOR LOAN" => Some(("AMEX", "BKLN", "Invesco Senior Loan ETF reference")),
        "US10Y" => Some(("TVC", "US10Y", "US 10-Year Treasury yield (%)")),
        _ => None,
    }
}

fn interval(tf: &str) -> Result<(Interval, i64), String> {
    match tf.to_lowercase().as_str() {
        "1" | "1m" => Ok((Interval::OneMinute, 60)),
        "5" | "5m" => Ok((Interval::FiveMinutes, 300)),
        "15" | "15m" => Ok((Interval::FifteenMinutes, 900)),
        "30" | "30m" => Ok((Interval::ThirtyMinutes, 1800)),
        "60" | "1h" => Ok((Interval::OneHour, 3600)),
        "240" | "4h" => Ok((Interval::FourHours, 14400)),
        "d" | "1d" => Ok((Interval::OneDay, 86400)),
        "w" | "1w" => Ok((Interval::OneWeek, 604800)),
        _ => Err("Unsupported TradingView chart interval".into()),
    }
}

/// Returns `true` when `payload` contains at least one valid OHLC bar with a positive finite timestamp.
pub fn has_bars(payload: &Value) -> bool {
    crate::market_ipc::candle_rows(payload).is_some_and(|rows| {
        rows.iter().any(|row| {
            ["time", "open", "high", "low", "close"].iter().all(|key| {
                row[*key]
                    .as_f64()
                    .or_else(|| row[*key].as_str()?.parse().ok())
                    .is_some_and(|v| v.is_finite() && v > 0.0)
            })
        })
    })
}

// Serialize short fallback fetches; keep native library health tasks inside an owned runtime.
type Cache = HashMap<String, (Instant, Result<Value, String>)>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Fetches historical OHLCV candles from explicit TradingView reference feeds.
pub async fn tradingview_chart_candles(
    symbol: String,
    timeframe: String,
    limit: Option<u32>,
    before: Option<i64>,
) -> Result<Value, String> {
    let symbol = canonical(&symbol);
    let (exchange, ticker, description) =
        reference(&symbol).ok_or("No explicit TradingView reference for this instrument")?;
    let (interval, seconds) = interval(&timeframe)?;
    let limit = limit.unwrap_or(300).clamp(1, 1000);
    let before = before.map(|v| if v > 100_000_000_000 { v / 1000 } else { v });
    let key = format!("{symbol}:{timeframe}:{limit}:{before:?}");
    let mut cache = CACHE.lock().await;
    if let Some((at, value)) = cache.get(&key) {
        let ttl = if value.is_err() {
            15
        } else if before.is_some() {
            600
        } else {
            60
        };
        if at.elapsed() < Duration::from_secs(ttl) {
            return value.clone();
        }
    }
    let display = symbol.clone();
    let result = tokio::task::spawn_blocking(move || {
        crate::tls::initialize();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "TradingView runtime unavailable")?;
        let result = runtime.block_on(async {
            let mut request = HistoricalRequest::builder()
                .symbol(ticker.to_owned())
                .exchange(exchange.to_owned())
                .interval(interval)
                .num_bars(u64::from(limit))
                .timeout(Duration::from_secs(12))
                .build();
            if let Some(end) = before {
                if end <= 0 {
                    return Err("Invalid history cursor".to_owned());
                }
                // Calendar gaps need a wider window; return only the newest requested bars.
                request.range = Some(tradingview::chart::Range::FromTo(
                    end.saturating_sub(seconds * i64::from(limit) * 5).max(1) as u64,
                    end as u64,
                ));
            }
            let token =
                std::env::var("TV_AUTH_TOKEN").unwrap_or_else(|_| "unauthorized_user_token".into());
            let client = HistoricalClient::new(&token, DataServer::Data);
            let history =
                tokio::time::timeout(Duration::from_secs(16), client.retrieve(request))
                    .await
                    .map_err(|_| "TradingView chart request timed out".to_owned())?
                    .map_err(|_| format!("TradingView history unavailable for {exchange}:{ticker}"))?;
            let mut rows: Vec<Value> = history
                .data
                .iter()
                .filter(|bar| {
                    bar.datetime().timestamp() > 0
                        && before.is_none_or(|end| bar.datetime().timestamp() < end)
                        && [bar.open(), bar.high(), bar.low(), bar.close()]
                            .iter()
                            .all(|v| v.is_finite() && *v > 0.0)
                })
                .map(|bar| {
                    json!({
                        "time": bar.datetime().timestamp(),
                        "open": bar.open(),
                        "high": bar.high(),
                        "low": bar.low(),
                        "close": bar.close(),
                        "volume": bar.volume(),
                    })
                })
                .collect();
            rows.sort_by_key(|row| row["time"].as_i64().unwrap_or(0));
            rows.dedup_by_key(|row| row["time"].as_i64().unwrap_or(0));
            if rows.len() > limit as usize {
                rows.drain(..rows.len() - limit as usize);
            }
            if rows.is_empty() {
                return Err(format!(
                    "No TradingView bars for {exchange}:{ticker} at this interval"
                ));
            }
            let cursor = rows.first().and_then(|row| row["time"].as_i64());
            Ok(json!({
                "symbol": display,
                "items": rows,
                "source": "TradingView",
                "provider_symbol": format!("{exchange}:{ticker}"),
                "reference": description,
                "next_before": cursor,
                "has_more": rows.len() >= limit as usize,
            }))
        });
        runtime.shutdown_timeout(Duration::from_secs(1));
        result
    })
    .await
    .map_err(|_| "TradingView history task failed".to_owned())?;
    if cache.len() >= 64 {
        cache.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
    }
    if cache.len() >= 64 {
        cache.clear();
    }
    cache.insert(key, (Instant::now(), result.clone()));
    result
}

/// Returns `primary` when it contains usable bars; otherwise falls back to TradingView if mapped.
pub async fn with_fallback(
    primary: Result<Value, String>,
    symbol: String,
    timeframe: String,
    limit: Option<u32>,
    before: Option<i64>,
) -> Result<Value, String> {
    match primary {
        Ok(payload) if has_bars(&payload) => Ok(payload),
        result if reference(&symbol).is_none() => result,
        _ => tradingview_chart_candles(symbol, timeframe, limit, before).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_routes_and_empty_history() {
        assert_eq!(canonical("usoil"), "XTIUSD");
        assert_eq!(canonical("BRENT"), "XBRUSD");
        assert_eq!(canonical("NATGAS"), "NAT.GAS");
        assert_eq!(reference("20+ YEAR TREASURY BOND").unwrap().1, "TLT");
        assert!(reference("UNRECOGNIZED BOND").is_none());
        assert!(!has_bars(&json!({"items":[]})));
        assert!(!has_bars(&json!({"items":[{"open":null}]})));
        assert!(!has_bars(
            &json!({"items":[{"open":1,"high":2,"low":1,"close":2}]})
        ));
        assert!(has_bars(
            &json!({"items":[{"time":1700000000,"open":"1","high":2,"low":1,"close":2}]})
        ));
        assert!(interval("1h").is_ok());
        assert!(interval("invalid").is_err());
    }

    #[tokio::test]
    async fn with_fallback_returns_primary_when_bars_present_and_preserves_unmapped_errors() {
        let primary_ok = Ok(json!({
            "items": [{"time": 1700000000, "open": 100.0, "high": 105.0, "low": 99.0, "close": 102.0}]
        }));
        let res = with_fallback(primary_ok, "XTIUSD".into(), "1h".into(), Some(10), None)
            .await
            .expect("valid primary should pass through");
        assert!(has_bars(&res));

        let unmapped_err = Err("upstream down".to_string());
        let res_err =
            with_fallback(unmapped_err, "UNRECOGNIZED BOND".into(), "1h".into(), Some(10), None)
                .await;
        assert_eq!(res_err, Err("upstream down".to_string()));
    }

    #[tokio::test]
    #[ignore = "live TradingView network acceptance"]
    async fn live_reference_history() {
        for symbol in [
            "XTIUSD",
            "XBRUSD",
            "20+ YEAR TREASURY BOND",
            "BUILD AMERICA BOND",
            "SENIOR LOAN",
            "US10Y",
        ] {
            let latest = tradingview_chart_candles(symbol.into(), "1d".into(), Some(10), None)
                .await
                .unwrap_or_else(|error| panic!("{symbol}: {error}"));
            assert!(has_bars(&latest), "{symbol}");
            let cursor = latest["next_before"].as_i64().unwrap();
            let older =
                tradingview_chart_candles(symbol.into(), "1d".into(), Some(10), Some(cursor))
                    .await
                    .unwrap_or_else(|error| panic!("{symbol} pagination: {error}"));
            assert!(has_bars(&older), "{symbol} pagination");
            assert!(older["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["time"].as_i64().unwrap() < cursor));
            println!(
                "{}: {} latest bars; {} older bars; {}",
                symbol,
                latest["items"].as_array().unwrap().len(),
                older["items"].as_array().unwrap().len(),
                latest["provider_symbol"]
            );
        }
    }
}
