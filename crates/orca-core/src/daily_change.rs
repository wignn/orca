use chrono::{Datelike, DateTime, FixedOffset, NaiveDate, TimeZone, Timelike, Utc, Weekday};
use serde_json::Value;

const DAY_MS: i64 = 86_400_000;
const TWELVE_HOURS_MS: i64 = 12 * 3_600_000;
const MAX_SPARK_POINTS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HourlyCandle {
    pub time_ms: i64,
    pub open: f64,
    pub close: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DailyChangeResult {
    pub baseline_close: Option<f64>,
    pub spark_closes: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionTimeZone {
    Utc,
    Jakarta,
    NewYork,
    Tokyo,
    HongKong,
    Berlin,
    London,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SessionParams {
    time_zone: SessionTimeZone,
    close_minutes: u32,
}

const IDX_SYMBOLS: &[&str] = &[
    "IHSG", "BBCA", "BBRI", "BMRI", "BBNI", "TLKM", "ASII", "UNVR", "GOTO", "AMMN", "BREN", "BRIS",
    "ICBP", "INDF", "KLBF", "PGAS", "PTBA", "SMGR", "TPIA", "ADRO", "ANTM", "CPIN", "MDKA", "MEDC",
    "INCO", "INKP", "ITMG", "UNTR", "ACES", "AKRA", "BUKK", "ESSA", "HRUM", "ISAT", "MAPA", "MAPI",
    "MIKA", "MYOR", "PGEO", "SCMA", "TBIG", "TOWR", "BYAN", "MORA", "DCII", "EMAS", "CASA", "PANI",
    "AADI", "DNET", "DSSA", "SRAJ", "MPRO", "BRPT", "EXCL", "TKIM", "ARTO", "BUKA", "MBMA", "CUAN",
    "PTRO", "SMMA", "BSDE", "CTRA", "PWON", "SMRA", "BBTN", "BDMN", "BNGA", "CMRY", "GGRM", "HMSP",
    "SILO", "HEAL", "ENRG", "BRMS", "BUMI", "DOID", "INDY",
];

const FOREX_METALS_COMMODITIES: &[&str] = &[
    "EURUSD", "USDJPY", "GBPUSD", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD", "XAUUSD", "XAGUSD",
    "XTIUSD", "XBRUSD", "BRENT", "WTI", "NAT.GAS", "NATGAS", "COPPER",
];

fn strip_market_suffix(sym: &str) -> &str {
    for suffix in ["_PERP", ".PERP", "_SPOT", ".SPOT"] {
        if let Some(base) = sym.strip_suffix(suffix) {
            if !base.is_empty() {
                return base;
            }
        }
    }
    sym
}

fn is_crypto_symbol(sym: &str) -> bool {
    let base = strip_market_suffix(sym);
    sym.ends_with("USDT")
        || sym.ends_with("USDT_PERP")
        || sym.ends_with("USDT_SPOT")
        || base.ends_with("USDT")
        || base.ends_with("BUSD")
        || base.ends_with("USDC")
        || (base.ends_with("USD")
            && (base.starts_with("BTC") || base.starts_with("ETH") || base.starts_with("SOL")))
}

fn session_params_for_symbol(symbol: &str) -> SessionParams {
    let sym = symbol.trim().to_ascii_uppercase();
    if is_crypto_symbol(&sym) {
        return SessionParams {
            time_zone: SessionTimeZone::Utc,
            close_minutes: 24 * 60,
        };
    }

    if IDX_SYMBOLS.contains(&sym.as_str()) {
        return SessionParams {
            time_zone: SessionTimeZone::Jakarta,
            close_minutes: 16 * 60,
        };
    }

    if FOREX_METALS_COMMODITIES.contains(&sym.as_str()) {
        return SessionParams {
            time_zone: SessionTimeZone::NewYork,
            close_minutes: 17 * 60,
        };
    }

    if matches!(sym.as_str(), "N225" | "JP225") {
        return SessionParams {
            time_zone: SessionTimeZone::Tokyo,
            close_minutes: 15 * 60 + 30,
        };
    }

    if matches!(sym.as_str(), "HSI" | "HK50") {
        return SessionParams {
            time_zone: SessionTimeZone::HongKong,
            close_minutes: 16 * 60,
        };
    }

    if sym == "DE30" {
        return SessionParams {
            time_zone: SessionTimeZone::Berlin,
            close_minutes: 17 * 60 + 30,
        };
    }

    if matches!(sym.as_str(), "FTSE" | "UK100") {
        return SessionParams {
            time_zone: SessionTimeZone::London,
            close_minutes: 16 * 60 + 30,
        };
    }

    SessionParams {
        time_zone: SessionTimeZone::NewYork,
        close_minutes: 16 * 60,
    }
}

fn nth_weekday_of_month(year: i32, month: u32, weekday: Weekday, nth: u32) -> Option<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    let offset = (7 + weekday.num_days_from_monday() as i64
        - first.weekday().num_days_from_monday() as i64)
        % 7;
    let day = 1 + offset + (nth as i64 - 1) * 7;
    NaiveDate::from_ymd_opt(year, month, day as u32)
}

fn last_weekday_of_month(year: i32, month: u32, weekday: Weekday) -> Option<NaiveDate> {
    let next_month = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    let last = next_month.pred_opt()?;
    let back = (7 + last.weekday().num_days_from_monday() as i64
        - weekday.num_days_from_monday() as i64)
        % 7;
    last.checked_sub_signed(chrono::Duration::days(back))
}

fn is_us_eastern_dst(utc_dt: DateTime<Utc>) -> bool {
    let year = utc_dt.year();
    let (Some(start_date), Some(end_date)) = (
        nth_weekday_of_month(year, 3, Weekday::Sun, 2),
        nth_weekday_of_month(year, 11, Weekday::Sun, 1),
    ) else {
        return false;
    };
    // 2nd Sunday of March at 02:00 EST = 07:00 UTC; 1st Sunday of Nov at 02:00 EDT = 06:00 UTC.
    let Some(start_naive) = start_date.and_hms_opt(7, 0, 0) else {
        return false;
    };
    let Some(end_naive) = end_date.and_hms_opt(6, 0, 0) else {
        return false;
    };
    let start_utc = Utc.from_utc_datetime(&start_naive);
    let end_utc = Utc.from_utc_datetime(&end_naive);
    utc_dt >= start_utc && utc_dt < end_utc
}

fn is_eu_dst(utc_dt: DateTime<Utc>) -> bool {
    let year = utc_dt.year();
    let (Some(start_date), Some(end_date)) = (
        last_weekday_of_month(year, 3, Weekday::Sun),
        last_weekday_of_month(year, 10, Weekday::Sun),
    ) else {
        return false;
    };
    // EU DST transitions at 01:00 UTC on last Sunday of March and October.
    let Some(start_naive) = start_date.and_hms_opt(1, 0, 0) else {
        return false;
    };
    let Some(end_naive) = end_date.and_hms_opt(1, 0, 0) else {
        return false;
    };
    let start_utc = Utc.from_utc_datetime(&start_naive);
    let end_utc = Utc.from_utc_datetime(&end_naive);
    utc_dt >= start_utc && utc_dt < end_utc
}

fn offset_seconds_at(tz: SessionTimeZone, utc_dt: DateTime<Utc>) -> i32 {
    match tz {
        SessionTimeZone::Utc => 0,
        SessionTimeZone::Jakarta => 7 * 3600,
        SessionTimeZone::NewYork => {
            if is_us_eastern_dst(utc_dt) {
                -4 * 3600
            } else {
                -5 * 3600
            }
        }
        SessionTimeZone::Tokyo => 9 * 3600,
        SessionTimeZone::HongKong => 8 * 3600,
        SessionTimeZone::Berlin => {
            if is_eu_dst(utc_dt) {
                2 * 3600
            } else {
                3600
            }
        }
        SessionTimeZone::London => {
            if is_eu_dst(utc_dt) {
                3600
            } else {
                0
            }
        }
    }
}

fn session_day_key(time_ms: i64, params: SessionParams) -> NaiveDate {
    let Some(utc_dt) = DateTime::from_timestamp_millis(time_ms) else {
        return NaiveDate::from_ymd_opt(1970, 1, 1).expect("epoch date valid");
    };
    let offset_secs = offset_seconds_at(params.time_zone, utc_dt);
    let offset = FixedOffset::east_opt(offset_secs)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("zero offset valid"));
    let local_dt = utc_dt.with_timezone(&offset);
    let minutes_from_midnight = local_dt.hour() * 60 + local_dt.minute();

    if params.close_minutes < 24 * 60 && minutes_from_midnight > params.close_minutes {
        if let Some(next_utc) = DateTime::from_timestamp_millis(time_ms.saturating_add(TWELVE_HOURS_MS)) {
            let next_offset_secs = offset_seconds_at(params.time_zone, next_utc);
            let next_offset = FixedOffset::east_opt(next_offset_secs).unwrap_or(offset);
            return next_utc.with_timezone(&next_offset).date_naive();
        }
    }
    local_dt.date_naive()
}

fn json_f64(value: &Value, key: &str) -> Option<f64> {
    let field = value.get(key)?;
    field
        .as_f64()
        .or_else(|| field.as_str()?.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

fn extract_candle_rows(payload: &Value) -> Option<&[Value]> {
    if let Some(arr) = payload.as_array() {
        return Some(arr.as_slice());
    }
    for key in ["items", "candles", "data"] {
        if let Some(arr) = payload.get(key).and_then(Value::as_array) {
            return Some(arr.as_slice());
        }
    }
    payload
        .get("data")
        .and_then(|d| d.get("items"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
}

/// Parses hourly OHLC candle payloads (`items`, `candles`, `data`, `data.items`, or bare array),
/// normalizing timestamps to milliseconds, sorting ascending, and keeping the latest entry per timestamp.
pub fn parse_hourly_candles(payload: &Value) -> Vec<HourlyCandle> {
    let Some(rows) = extract_candle_rows(payload) else {
        return Vec::new();
    };

    let mut parsed = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(raw_time) = json_f64(row, "time").or_else(|| json_f64(row, "timestamp")) else {
            continue;
        };
        if raw_time <= 0.0 {
            continue;
        }
        let time_ms = if raw_time < 100_000_000_000.0 {
            (raw_time * 1000.0) as i64
        } else {
            raw_time as i64
        };
        if time_ms <= 0 {
            continue;
        }
        let Some(close) = json_f64(row, "close").filter(|c| *c > 0.0) else {
            continue;
        };
        let open = json_f64(row, "open")
            .filter(|o| *o > 0.0)
            .unwrap_or(close);

        parsed.push(HourlyCandle {
            time_ms,
            open,
            close,
        });
    }

    parsed.sort_by_key(|c| c.time_ms);

    // Keep the latest candle if duplicate timestamps appear in the feed.
    let mut deduped: Vec<HourlyCandle> = Vec::with_capacity(parsed.len());
    for candle in parsed {
        if let Some(last) = deduped.last_mut() {
            if last.time_ms == candle.time_ms {
                *last = candle;
                continue;
            }
        }
        deduped.push(candle);
    }
    deduped
}

/// Computes the official session baseline close matching `src/lib/daily-change.ts`:
/// 1. Last candle closing in a prior session day (UTC 00:00 for crypto; exchange close otherwise).
/// 2. Fallback: last candle at or before `now_ms - 24h`.
/// 3. Fallback: earliest available candle's open (or close).
pub fn compute_baseline_close(candles: &[HourlyCandle], now_ms: i64, symbol: &str) -> Option<f64> {
    if candles.is_empty() {
        return None;
    }

    let mut valid: Vec<HourlyCandle> = candles
        .iter()
        .copied()
        .filter(|c| c.time_ms > 0 && c.close.is_finite() && c.close > 0.0)
        .collect();
    if valid.is_empty() {
        return None;
    }
    valid.sort_by_key(|c| c.time_ms);

    let params = session_params_for_symbol(symbol);
    let latest_time = valid.last()?.time_ms;
    let latest_session_key = session_day_key(latest_time, params);

    if let Some(prior) = valid
        .iter()
        .rev()
        .find(|c| session_day_key(c.time_ms, params) < latest_session_key)
    {
        return Some(prior.close);
    }

    let rolling_target = now_ms.saturating_sub(DAY_MS);
    if let Some(past) = valid.iter().rev().find(|c| c.time_ms <= rolling_target) {
        return Some(past.close);
    }

    let first = valid.first()?;
    if first.open.is_finite() && first.open > 0.0 {
        Some(first.open)
    } else {
        Some(first.close)
    }
}

/// Computes baseline close and up to 24 recent hourly closes for watchlist sparklines.
pub fn compute_daily_change_from_payload(
    symbol: &str,
    payload: &Value,
    now_ms: i64,
) -> DailyChangeResult {
    let candles = parse_hourly_candles(payload);
    if candles.is_empty() {
        return DailyChangeResult::default();
    }
    let baseline_close = compute_baseline_close(&candles, now_ms, symbol);
    let start = candles.len().saturating_sub(MAX_SPARK_POINTS);
    let spark_closes = candles[start..].iter().map(|c| c.close).collect();
    DailyChangeResult {
        baseline_close,
        spark_closes,
    }
}

/// Computes `((current_price - baseline_close) / baseline_close) * 100.0` for positive finite inputs.
pub fn pct_change_from_baseline(current_price: f64, baseline_close: f64) -> Option<f64> {
    if !current_price.is_finite()
        || !baseline_close.is_finite()
        || current_price <= 0.0
        || baseline_close <= 0.0
    {
        return None;
    }
    let pct = ((current_price - baseline_close) / baseline_close) * 100.0;
    pct.is_finite().then_some(pct)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn utc_ms(year: i32, month: u32, day: u32, hour: u32, min: u32) -> i64 {
        Utc.with_ymd_and_hms(year, month, day, hour, min, 0)
            .single()
            .expect("valid test datetime")
            .timestamp_millis()
    }

    #[test]
    fn crypto_baseline_uses_last_candle_before_utc_day_rollover() {
        let candles = vec![
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 10, 22, 0),
                open: 99.0,
                close: 100.0,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 10, 23, 0),
                open: 100.0,
                close: 102.5,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 11, 0, 0),
                open: 102.5,
                close: 104.0,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 11, 3, 0),
                open: 104.0,
                close: 105.0,
            },
        ];

        let baseline = compute_baseline_close(
            &candles,
            utc_ms(2026, 5, 11, 3, 30),
            "BTCUSDT_PERP",
        );
        assert_eq!(baseline, Some(102.5));
        let pct = pct_change_from_baseline(107.625, baseline.unwrap()).unwrap();
        assert!((pct - 5.0).abs() < 1e-9);
    }

    #[test]
    fn us_equities_and_forex_roll_session_at_ny_close() {
        // May is EDT (UTC-4). NY 16:00 EDT == 20:00 UTC; NY 17:00 EDT == 21:00 UTC.
        let candles = vec![
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 12, 19, 0), // 15:00 EDT -> May 12 session
                open: 500.0,
                close: 505.0,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 12, 20, 0), // 16:00 EDT -> May 12 close boundary
                open: 505.0,
                close: 510.0,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 12, 21, 0), // 17:00 EDT -> strictly after 16:00 ET, next session
                open: 510.0,
                close: 512.0,
            },
        ];

        // US equity (16:00 ET close): 21:00 UTC starts May 13 session, so baseline is 20:00 UTC (510.0).
        let eq_baseline =
            compute_baseline_close(&candles, utc_ms(2026, 5, 12, 21, 30), "FH_NAS100");
        assert_eq!(eq_baseline, Some(510.0));

        // Forex (17:00 ET close): 21:00 UTC is still at 17:00 EDT (not > 17:00), so all 3 are May 12;
        // falls back to earliest open (500.0) unless a candle > 17:00 ET exists.
        let mut fx_candles = candles.clone();
        fx_candles.push(HourlyCandle {
            time_ms: utc_ms(2026, 5, 12, 22, 0), // 18:00 EDT -> May 13 forex session
            open: 512.0,
            close: 515.0,
        });
        let fx_baseline =
            compute_baseline_close(&fx_candles, utc_ms(2026, 5, 12, 22, 30), "EURUSD");
        assert_eq!(fx_baseline, Some(512.0));
    }

    #[test]
    fn falls_back_to_rolling_24h_and_earliest_open_when_same_session() {
        let now_ms = utc_ms(2026, 5, 11, 23, 0);
        // Same UTC day, but first candle is >= 24h prior to now_ms.
        let rolling_candles = vec![
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 10, 22, 0), // 25h ago, only if same session key tested via forced gap:
                open: 90.0,
                close: 95.0,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 10, 23, 0), // 24h ago
                open: 95.0,
                close: 98.0,
            },
        ];
        // Both are on May 10 UTC -> latest_session_key == May 10 -> no prior session -> rolling 24h picks 23:00 (98.0).
        assert_eq!(
            compute_baseline_close(&rolling_candles, now_ms, "BTCUSDT"),
            Some(98.0)
        );

        // Same session and all candles within last 24h -> earliest open.
        let intraday = vec![
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 11, 2, 0),
                open: 101.0,
                close: 103.0,
            },
            HourlyCandle {
                time_ms: utc_ms(2026, 5, 11, 5, 0),
                open: 103.0,
                close: 106.0,
            },
        ];
        assert_eq!(
            compute_baseline_close(&intraday, utc_ms(2026, 5, 11, 6, 0), "BTCUSDT"),
            Some(101.0)
        );
    }

    #[test]
    fn payload_parser_extracts_nested_data_items_and_caps_spark_at_24_points() {
        let mut items = Vec::new();
        let base_sec = 1_700_000_000_i64;
        for i in 0..30_i64 {
            items.push(json!({
                "time": base_sec + i * 3600,
                "open": 100.0 + i as f64,
                "close": 101.0 + i as f64,
            }));
        }
        // Duplicate timestamp later in payload should overwrite earlier close, invalid row skipped.
        items.push(json!({ "time": base_sec + 29 * 3600, "close": 199.5 }));
        items.push(json!({ "time": base_sec + 30 * 3600, "close": 0.0 }));

        let payload = json!({ "data": { "items": items } });
        let res = compute_daily_change_from_payload(
            "BTCUSDT_PERP",
            &payload,
            (base_sec + 30 * 3600) * 1000,
        );
        assert!(res.baseline_close.is_some());
        assert_eq!(res.spark_closes.len(), 24);
        assert_eq!(res.spark_closes.last().copied(), Some(199.5));
        assert_eq!(res.spark_closes.first().copied(), Some(107.0));
    }

    #[test]
    fn empty_or_invalid_payload_returns_empty_result() {
        let empty = compute_daily_change_from_payload("BTCUSDT", &json!({ "items": [] }), 1_000_000);
        assert_eq!(empty, DailyChangeResult::default());
        assert_eq!(pct_change_from_baseline(100.0, 0.0), None);
        assert_eq!(pct_change_from_baseline(f64::NAN, 100.0), None);
    }
}
