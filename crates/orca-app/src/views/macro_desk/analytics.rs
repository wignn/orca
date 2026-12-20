use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration as ChronoDuration, Timelike, Utc, Weekday};

use crate::views::monitor::models::{CalendarImpact, MacroCalendarItem};

pub const MIN_CORRELATION_RETURNS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MacroBasketPreset {
    #[default]
    GlobalMacro,
    CryptoRisk,
    FxMajors,
    Commodities,
}

impl MacroBasketPreset {
    pub const ALL: [Self; 4] = [
        Self::GlobalMacro,
        Self::CryptoRisk,
        Self::FxMajors,
        Self::Commodities,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::GlobalMacro => "GLOBAL MACRO",
            Self::CryptoRisk => "CRYPTO RISK",
            Self::FxMajors => "FX MAJORS",
            Self::Commodities => "COMMODITIES",
        }
    }

    pub const fn canonical_symbols(self) -> &'static [&'static str] {
        match self {
            Self::GlobalMacro => &[
                "BTCUSDT_PERP",
                "XAUUSD",
                "FH_SPX500",
                "FH_NAS100",
                "DXY",
                "EURUSD",
            ],
            Self::CryptoRisk => &[
                "BTCUSDT_PERP",
                "ETHUSDT_PERP",
                "SOLUSDT_PERP",
                "FH_NAS100",
                "DXY",
                "XAUUSD",
            ],
            Self::FxMajors => &[
                "DXY",
                "EURUSD",
                "GBPUSD",
                "USDJPY",
                "XAUUSD",
                "BTCUSDT_PERP",
            ],
            Self::Commodities => &["XAUUSD", "XAGUSD", "XTIUSD", "XBRUSD", "DXY", "FH_SPX500"],
        }
    }
}

fn alias_candidates(alias: &str) -> &'static [&'static str] {
    match alias {
        "BTCUSDT_PERP" => &["BTCUSDT_PERP", "BTCUSDT", "BTCUSD"],
        "ETHUSDT_PERP" => &["ETHUSDT_PERP", "ETHUSDT", "ETHUSD"],
        "SOLUSDT_PERP" => &["SOLUSDT_PERP", "SOLUSDT", "SOLUSD"],
        "FH_SPX500" => &["FH_SPX500", "US500", "SPX500", "SP500"],
        "FH_NAS100" => &["FH_NAS100", "NAS100", "US100", "USTECH"],
        "XAUUSD" => &["XAUUSD", "GOLD"],
        "XAGUSD" => &["XAGUSD", "SILVER"],
        "XTIUSD" => &["XTIUSD", "USOIL", "WTI"],
        "XBRUSD" => &["XBRUSD", "UKOIL", "BRENT"],
        "DXY" => &["DXY", "USDX"],
        _ => &[],
    }
}

pub fn resolve_macro_symbol(alias: &str, catalog: &[String]) -> String {
    let upper = alias.trim().to_ascii_uppercase();
    if catalog.is_empty() {
        return upper;
    }
    if let Some(found) = catalog.iter().find(|s| s.eq_ignore_ascii_case(&upper)) {
        return found.clone();
    }
    for candidate in alias_candidates(&upper) {
        if let Some(found) = catalog.iter().find(|s| s.eq_ignore_ascii_case(candidate)) {
            return found.clone();
        }
    }
    upper
}

pub fn short_symbol_label(symbol: &str) -> String {
    let upper = symbol.trim().to_ascii_uppercase();
    if upper.starts_with("BTC") {
        "BTC".to_string()
    } else if upper.starts_with("ETH") {
        "ETH".to_string()
    } else if upper.starts_with("SOL") {
        "SOL".to_string()
    } else if upper.contains("XAU") || upper.contains("GOLD") {
        "XAU".to_string()
    } else if upper.contains("XAG") || upper.contains("SILVER") {
        "XAG".to_string()
    } else if upper.contains("XTI") || upper.contains("USOIL") || upper.contains("WTI") {
        "WTI".to_string()
    } else if upper.contains("XBR") || upper.contains("UKOIL") || upper.contains("BRENT") {
        "BRN".to_string()
    } else if upper.contains("SPX") || upper.contains("SP500") || upper.contains("US500") {
        "SPX".to_string()
    } else if upper.contains("NAS") || upper.contains("US100") || upper.contains("USTECH") {
        "NAS".to_string()
    } else if upper == "DXY" || upper == "USDX" {
        "DXY".to_string()
    } else if upper.starts_with("EURUSD") {
        "EUR".to_string()
    } else if upper.starts_with("GBPUSD") {
        "GBP".to_string()
    } else if upper.starts_with("USDJPY") {
        "JPY".to_string()
    } else {
        upper
            .trim_start_matches("FH_")
            .trim_end_matches("_PERP")
            .trim_end_matches("_SPOT")
            .chars()
            .take(6)
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CorrelationHorizon {
    #[default]
    H1,
    H4,
    D1,
}

impl CorrelationHorizon {
    pub const ALL: [Self; 3] = [Self::H1, Self::H4, Self::D1];

    pub const fn label(self) -> &'static str {
        match self {
            Self::H1 => "1H",
            Self::H4 => "4H",
            Self::D1 => "1D",
        }
    }

    pub const fn timeframe(self) -> &'static str {
        match self {
            Self::H1 => "60",
            Self::H4 => "240",
            Self::D1 => "1D",
        }
    }

    pub const fn bucket_secs(self) -> i64 {
        match self {
            Self::H1 => 3_600,
            Self::H4 => 14_400,
            Self::D1 => 86_400,
        }
    }

    pub const fn max_points(self) -> usize {
        match self {
            Self::H1 => 96,
            Self::H4 => 90,
            Self::D1 => 60,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MacroSeries {
    pub symbol: String,
    pub short_label: String,
    pub points: Vec<(i64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CorrelationMatrix {
    pub symbols: Vec<String>,
    pub labels: Vec<String>,
    pub cells: Vec<Vec<Option<(f64, usize)>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedSeries {
    pub symbol: String,
    pub short_label: String,
    pub points: Vec<(i64, f64)>,
    pub latest_pct: f64,
    pub latest_price: f64,
    pub stale: bool,
}

fn bucket_series(points: &[(i64, f64)], bucket_secs: i64) -> BTreeMap<i64, f64> {
    let step = bucket_secs.max(60);
    let mut map = BTreeMap::new();
    for &(ts, price) in points {
        if price.is_finite() && price > 0.0 {
            let bucket = ts - ts.rem_euclid(step);
            map.insert(bucket, price);
        }
    }
    map
}

pub fn pearson_return_correlation(
    a: &[(i64, f64)],
    b: &[(i64, f64)],
    bucket_secs: i64,
) -> Option<(f64, usize)> {
    let map_a = bucket_series(a, bucket_secs);
    let map_b = bucket_series(b, bucket_secs);
    if map_a.len() <= MIN_CORRELATION_RETURNS || map_b.len() <= MIN_CORRELATION_RETURNS {
        return None;
    }

    let shared: Vec<i64> = map_a
        .keys()
        .filter(|ts| map_b.contains_key(ts))
        .copied()
        .collect();
    if shared.len() <= MIN_CORRELATION_RETURNS {
        return None;
    }

    let mut ret_a = Vec::with_capacity(shared.len() - 1);
    let mut ret_b = Vec::with_capacity(shared.len() - 1);
    for pair in shared.windows(2) {
        let (t0, t1) = (pair[0], pair[1]);
        let (pa0, pa1) = (map_a[&t0], map_a[&t1]);
        let (pb0, pb1) = (map_b[&t0], map_b[&t1]);
        let ra = (pa1 / pa0).ln();
        let rb = (pb1 / pb0).ln();
        if ra.is_finite() && rb.is_finite() {
            ret_a.push(ra);
            ret_b.push(rb);
        }
    }

    let n = ret_a.len();
    if n < MIN_CORRELATION_RETURNS {
        return None;
    }

    let mean_a = ret_a.iter().sum::<f64>() / n as f64;
    let mean_b = ret_b.iter().sum::<f64>() / n as f64;

    let mut cov = 0.0_f64;
    let mut var_a = 0.0_f64;
    let mut var_b = 0.0_f64;
    for (ra, rb) in ret_a.iter().zip(ret_b.iter()) {
        let da = ra - mean_a;
        let db = rb - mean_b;
        cov += da * db;
        var_a += da * da;
        var_b += db * db;
    }

    if var_a <= 1e-18 || var_b <= 1e-18 {
        return None;
    }

    let r = (cov / (var_a.sqrt() * var_b.sqrt())).clamp(-1.0, 1.0);
    r.is_finite().then_some((r, n))
}

pub fn compute_correlation_matrix(series: &[MacroSeries], bucket_secs: i64) -> CorrelationMatrix {
    let n = series.len();
    let symbols: Vec<String> = series.iter().map(|s| s.symbol.clone()).collect();
    let labels: Vec<String> = series.iter().map(|s| s.short_label.clone()).collect();
    let mut cells = vec![vec![None; n]; n];

    for i in 0..n {
        if series[i].points.len() >= 2 {
            cells[i][i] = Some((1.0, series[i].points.len().saturating_sub(1)));
        }
        for j in (i + 1)..n {
            let corr = pearson_return_correlation(&series[i].points, &series[j].points, bucket_secs);
            cells[i][j] = corr;
            cells[j][i] = corr;
        }
    }

    CorrelationMatrix {
        symbols,
        labels,
        cells,
    }
}

pub const fn describe_correlation(r: f64) -> &'static str {
    if r >= 0.70 {
        "Strong Positive"
    } else if r >= 0.35 {
        "Moderate Positive"
    } else if r > -0.35 {
        "Weak / Neutral"
    } else if r > -0.70 {
        "Moderate Inverse"
    } else {
        "Strong Inverse"
    }
}

pub fn compute_normalized_returns(
    series: &[MacroSeries],
    max_points: usize,
    bucket_secs: i64,
) -> Vec<NormalizedSeries> {
    let cap = max_points.max(2);
    let step = bucket_secs.max(60);

    let anchor_end = series
        .iter()
        .filter_map(|s| s.points.last().map(|(ts, _)| *ts))
        .max();
    let Some(end_ts) = anchor_end else {
        return Vec::new();
    };
    let cutoff_ts = end_ts.saturating_sub((cap as i64).saturating_mul(step));

    let mut fresh_slices: Vec<(&MacroSeries, Vec<(i64, f64)>)> = Vec::new();
    let mut stale_entries: Vec<(usize, NormalizedSeries)> = Vec::new();

    for (idx, meta) in series.iter().enumerate() {
        let valid: Vec<(i64, f64)> = meta
            .points
            .iter()
            .copied()
            .filter(|(_, p)| p.is_finite() && *p > 0.0)
            .collect();
        if valid.len() < 2 {
            continue;
        }
        let in_window: Vec<(i64, f64)> = valid
            .iter()
            .copied()
            .filter(|(ts, _)| *ts >= cutoff_ts)
            .collect();
        if in_window.len() < 2 {
            let start = valid.len().saturating_sub(cap);
            let slice = &valid[start..];
            let base = slice[0].1;
            let last = slice.last().map(|(_, p)| *p).unwrap_or(base);
            let latest_pct = (last / base - 1.0) * 100.0;
            stale_entries.push((
                idx,
                NormalizedSeries {
                    symbol: meta.symbol.clone(),
                    short_label: meta.short_label.clone(),
                    points: Vec::new(),
                    latest_pct,
                    latest_price: last,
                    stale: true,
                },
            ));
        } else {
            fresh_slices.push((meta, in_window));
        }
    }

    let candidate_shared = fresh_slices
        .iter()
        .filter_map(|(_, pts)| pts.first().map(|(ts, _)| *ts))
        .max();
    let effective_start = match candidate_shared {
        Some(shared) => {
            let surviving = fresh_slices
                .iter()
                .filter(|(_, pts)| pts.iter().filter(|(ts, _)| *ts >= shared).count() >= 2)
                .count();
            if surviving >= 2 {
                shared
            } else {
                cutoff_ts
            }
        }
        None => cutoff_ts,
    };

    let mut ordered: Vec<(usize, NormalizedSeries)> = Vec::with_capacity(series.len());
    ordered.extend(stale_entries);

    for (meta, in_window) in fresh_slices {
        let orig_idx = series
            .iter()
            .position(|s| s.symbol == meta.symbol)
            .unwrap_or(0);
        let common: Vec<(i64, f64)> = in_window
            .iter()
            .copied()
            .filter(|(ts, _)| *ts >= effective_start)
            .collect();
        let window = if common.len() >= 2 {
            common
        } else {
            in_window
        };
        let base = window[0].1;
        let norm_points: Vec<(i64, f64)> = window
            .iter()
            .map(|&(ts, p)| (ts, (p / base - 1.0) * 100.0))
            .collect();
        let latest_pct = norm_points.last().map(|(_, v)| *v).unwrap_or(0.0);
        let latest_price = window.last().map(|(_, p)| *p).unwrap_or(base);
        ordered.push((
            orig_idx,
            NormalizedSeries {
                symbol: meta.symbol.clone(),
                short_label: meta.short_label.clone(),
                points: norm_points,
                latest_pct,
                latest_price,
                stale: false,
            },
        ));
    }

    ordered.sort_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, s)| s).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketSessionBand {
    pub name: &'static str,
    pub short: &'static str,
    pub open_hour_utc: u32,
    pub close_hour_utc: u32,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarketSessionsSnapshot {
    pub bands: [MarketSessionBand; 4],
    pub utc_hour_fraction: f32,
    pub utc_clock: String,
    pub is_weekend: bool,
    pub headline: String,
    pub next_transition_label: String,
    pub overlap_active: bool,
}

fn is_hour_in_session(hour: u32, open: u32, close: u32) -> bool {
    if open < close {
        hour >= open && hour < close
    } else {
        hour >= open || hour < close
    }
}

fn duration_until_sunday_open(utc_now: DateTime<Utc>) -> i64 {
    let days_until_sun = match utc_now.weekday() {
        Weekday::Fri => 2,
        Weekday::Sat => 1,
        Weekday::Sun => 0,
        _ => return 0,
    };
    let target_date = utc_now.date_naive() + ChronoDuration::days(days_until_sun);
    let Some(target_dt) = target_date.and_hms_opt(22, 0, 0) else {
        return 0;
    };
    (target_dt.and_utc() - utc_now).num_seconds().max(0)
}

fn format_short_duration(delta_secs: i64) -> String {
    let secs = delta_secs.max(0);
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours:02}h")
    } else if hours > 0 {
        format!("{hours:02}h {mins:02}m")
    } else {
        format!("{mins:02}m")
    }
}

pub fn compute_market_sessions(utc_now: DateTime<Utc>) -> MarketSessionsSnapshot {
    let hour = utc_now.hour();
    let min = utc_now.minute();
    let sec = utc_now.second();
    let utc_hour_fraction = (hour as f32 + min as f32 / 60.0 + sec as f32 / 3600.0).clamp(0.0, 24.0);
    let weekday = utc_now.weekday();
    let is_weekend = matches!(
        (weekday, hour),
        (Weekday::Fri, 21..=23) | (Weekday::Sat, _) | (Weekday::Sun, 0..=21)
    );

    let specs = [
        ("SYDNEY", "SYD", 22_u32, 7_u32),
        ("TOKYO", "TYO", 0_u32, 9_u32),
        ("LONDON", "LON", 7_u32, 16_u32),
        ("NEW YORK", "NY", 12_u32, 21_u32),
    ];
    let bands = specs.map(|(name, short, open, close)| MarketSessionBand {
        name,
        short,
        open_hour_utc: open,
        close_hour_utc: close,
        active: !is_weekend && is_hour_in_session(hour, open, close),
    });

    let syd_on = bands[0].active;
    let tyo_on = bands[1].active;
    let lon_on = bands[2].active;
    let ny_on = bands[3].active;
    let overlap_active = (lon_on && ny_on) || (tyo_on && lon_on);

    let headline = if is_weekend {
        "WEEKEND · FX/EQ CLOSED · CRYPTO 24/7".to_string()
    } else if lon_on && ny_on {
        "LONDON + NY OVERLAP".to_string()
    } else if tyo_on && lon_on {
        "TOKYO + LONDON OVERLAP".to_string()
    } else if tyo_on || syd_on {
        if syd_on && !tyo_on {
            "SYDNEY SESSION".to_string()
        } else {
            "ASIA SESSION".to_string()
        }
    } else if lon_on {
        "LONDON SESSION".to_string()
    } else if ny_on {
        "NEW YORK SESSION".to_string()
    } else {
        "INTER-SESSION · CRYPTO 24/7".to_string()
    };

    let next_transition_label = if is_weekend {
        format!(
            "SYDNEY OPEN IN {}",
            format_short_duration(duration_until_sunday_open(utc_now))
        )
    } else {
        let secs_into_day = (hour * 3_600 + min * 60 + sec) as i64;
        let transitions: &[(i64, &str)] = &[
            (0, "TOKYO OPEN"),
            (7 * 3_600, "LONDON OPEN"),
            (9 * 3_600, "TOKYO CLOSE"),
            (12 * 3_600, "NY OPEN"),
            (16 * 3_600, "LONDON CLOSE"),
            (21 * 3_600, "NY CLOSE"),
            (22 * 3_600, "SYDNEY OPEN"),
            (24 * 3_600, "TOKYO OPEN"),
        ];
        let (target_secs, label) = transitions
            .iter()
            .copied()
            .find(|(s, _)| *s > secs_into_day)
            .unwrap_or((24 * 3_600, "TOKYO OPEN"));
        format!(
            "{label} IN {}",
            format_short_duration(target_secs - secs_into_day)
        )
    };

    MarketSessionsSnapshot {
        bands,
        utc_hour_fraction,
        utc_clock: utc_now.format("%H:%M UTC").to_string(),
        is_weekend,
        headline,
        next_transition_label,
        overlap_active,
    }
}

pub fn next_high_impact_event(
    items: &[MacroCalendarItem],
    now_ms: i64,
) -> Option<(&MacroCalendarItem, i64)> {
    let pick = |impact: CalendarImpact| {
        items
            .iter()
            .filter_map(|item| {
                let ts = item.timestamp_ms?;
                if item.impact == impact && ts > now_ms {
                    Some((item, (ts - now_ms) / 1_000))
                } else {
                    None
                }
            })
            .min_by_key(|(_, delta)| *delta)
    };
    pick(CalendarImpact::High).or_else(|| pick(CalendarImpact::Medium))
}

pub fn format_countdown(delta_secs: i64) -> String {
    if delta_secs <= 0 {
        return "LIVE".to_string();
    }
    let days = delta_secs / 86_400;
    let hours = (delta_secs % 86_400) / 3_600;
    let mins = (delta_secs % 3_600) / 60;
    let secs = delta_secs % 60;
    if days > 0 {
        format!("T-{days}d {hours:02}h")
    } else if hours > 0 {
        format!("T-{hours:02}h {mins:02}m")
    } else {
        format!("T-{mins:02}m {secs:02}s")
    }
}

fn offline_profile(symbol: &str) -> (f64, f64, f64, f64) {
    let upper = symbol.trim().to_ascii_uppercase();
    if upper.contains("BTC") {
        (95_000.0, 0.014, 1.0, 0.35)
    } else if upper.contains("ETH") {
        (3_350.0, 0.018, 1.0, 0.25)
    } else if upper.contains("SOL") {
        (190.0, 0.024, 1.0, 0.45)
    } else if upper.contains("NAS") || upper.contains("US100") {
        (21_200.0, 0.008, 0.85, 0.15)
    } else if upper.contains("SPX") || upper.contains("US500") || upper.contains("SP500") {
        (6_020.0, 0.006, 0.82, 0.1)
    } else if upper.contains("XAU") || upper.contains("GOLD") {
        (2_650.0, 0.007, -0.45, 0.7)
    } else if upper.contains("XAG") || upper.contains("SILVER") {
        (31.2, 0.012, -0.35, 0.85)
    } else if upper.contains("XTI") || upper.contains("WTI") || upper.contains("XBR") {
        (71.4, 0.013, 0.25, 1.2)
    } else if upper == "DXY" || upper == "USDX" {
        (106.4, 0.0035, -0.9, 0.05)
    } else if upper.starts_with("EURUSD") {
        (1.085, 0.0032, 0.88, 0.2)
    } else if upper.starts_with("GBPUSD") {
        (1.272, 0.0038, 0.84, 0.4)
    } else if upper.starts_with("USDJPY") {
        (153.2, 0.0042, -0.65, 0.9)
    } else {
        (100.0, 0.009, 0.5, 0.6)
    }
}

/// Deterministic cross-correlated preview series used exclusively when offline/signed-out.
pub fn build_offline_sample_series(symbol: &str, tf: &str, count: usize) -> Vec<(i64, f64)> {
    let step_secs = match tf.trim() {
        "60" | "1h" => 3_600_i64,
        "240" | "4h" => 14_400_i64,
        "1D" | "D" => 86_400_i64,
        _ => 3_600_i64,
    };
    let n = count.clamp(16, 120);
    let now = Utc::now().timestamp();
    let end = now - now.rem_euclid(step_secs);
    let start = end - (n as i64 - 1) * step_secs;

    let (base, vol, factor_weight, phase) = offline_profile(symbol);
    let mut price = base;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64;
        let common_factor = (t * 0.24).sin() * 0.7 + (t * 0.09).cos() * 0.3;
        let idio = (t * 0.53 + phase * 3.1).sin() * 0.45 + (t * 0.17 + phase).cos() * 0.2;
        let ret = (factor_weight * common_factor + 0.55 * idio) * vol * 0.35;
        if i > 0 {
            price = (price * ret.exp()).max(base * 0.4);
        }
        out.push((start + i as i64 * step_secs, price));
    }
    out
}
