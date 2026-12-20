use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use egui_charts::{
    model::{Bar, Timeframe},
    theme::Theme,
};
use serde_json::{json, Value};

use crate::theme::{OrcaTheme, ResolvedTheme};
pub(crate) const THREE_MIN_SECS: NonZeroU64 = NonZeroU64::new(180).expect("180 is non-zero");
pub(crate) const TWO_HOUR_SECS: NonZeroU64 = NonZeroU64::new(7_200).expect("7200 is non-zero");


/// Maps ORCA resolution strings (`"1"`, `"3m"`, `"5"`, `"15"`, `"60"`, `"2h"`, `"240"`, `"1D"`, `"1W"`, etc.)
/// to [`egui_charts::model::Timeframe`].
pub fn parse_timeframe(raw: &str) -> Timeframe {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "1" | "1m" | "1min" => Timeframe::Min1,
        "3" | "3m" | "3min" => Timeframe::Custom(THREE_MIN_SECS),
        "5" | "5m" | "5min" => Timeframe::Min5,
        "15" | "15m" | "15min" => Timeframe::Min15,
        "30" | "30m" | "30min" => Timeframe::Min30,
        "60" | "60m" | "1h" => Timeframe::Hour1,
        "120" | "120m" | "2h" => Timeframe::Custom(TWO_HOUR_SECS),
        "240" | "240m" | "4h" => Timeframe::Hour4,
        "d" | "1d" => Timeframe::Day1,
        "w" | "1w" => Timeframe::Week1,
        "m" | "1month" => Timeframe::Month1,
        _ => Timeframe::from_resolution(trimmed).unwrap_or(Timeframe::Min5),
    }
}

/// Maps [`OrcaTheme`] tokens onto a self-contained [`egui_charts::theme::Theme`].
pub fn to_egui_charts_theme(theme: &OrcaTheme) -> Theme {
    let is_dark = theme.resolved() == ResolvedTheme::Dark;
    let mut out = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };

    out.ui.panel_bg = theme.panel();
    out.ui.panel_bg_secondary = theme.bar_2();
    out.ui.panel_bg_floating = theme.bar();
    out.ui.text = theme.text();
    out.ui.text_secondary = theme.text_2();
    out.ui.text_muted = theme.muted();
    out.ui.btn_bg_hover = theme.bar();
    out = out.with_accent(theme.accent());
    out.ui.focus = egui::Color32::TRANSPARENT;

    out.ui.border = theme.line_2();
    out.ui.border_control = theme.line();
    out.ui.btn_bg_active = theme.sel();
    out.ui.success = theme.up();
    out.ui.danger_bg = theme.down();
    out.ui.warning = theme.warn();
    out.ui.error = theme.down();
    out.ui.info = theme.s1();
    out.ui.take_profit = theme.up();
    out.ui.stop_loss = theme.down();

    out.chart.bg = theme.bg();
    out.chart.bg_axis = theme.bg();
    out.chart.bg_tooltip = theme.bar();
    out.chart.grid_line = theme.line_2();
    out.chart.grid_line_major = theme.line();
    out.chart.axis_text = theme.text();
    out.chart.axis_text_secondary = theme.muted();
    out.chart.crosshair_line = theme.muted();
    out.chart.crosshair_label_bg = theme.bar();
    out.chart.crosshair_label_text = theme.text();
    out.chart.candle_up = theme.up();
    out.chart.candle_down = theme.down();

    out
}

pub(super) fn json_f64(row: &Value, key: &str) -> Option<f64> {
    let field = row.get(key)?;
    field
        .as_f64()
        .or_else(|| field.as_str()?.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

pub(crate) fn json_value_timestamp(field: &Value) -> Option<DateTime<Utc>> {
    if let Some(num) = field
        .as_f64()
        .or_else(|| field.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        let ms = if num < 1e11 {
            (num * 1000.0).round() as i64
        } else {
            num.round() as i64
        };
        return DateTime::from_timestamp_millis(ms);
    }
    if let Some(text) = field.as_str() {
        if let Ok(dt) = DateTime::parse_from_rfc3339(text.trim()) {
            return Some(dt.with_timezone(&Utc));
        }
    }
    None
}

fn json_timestamp(row: &Value) -> Option<DateTime<Utc>> {
    for key in ["time", "timestamp", "ts", "t"] {
        let Some(field) = row.get(key) else {
            continue;
        };
        if let Some(dt) = json_value_timestamp(field) {
            return Some(dt);
        }
    }
    None
}

pub(crate) fn parse_candle_row(row: &Value) -> Option<Bar> {
    let time = json_timestamp(row)?;
    let open = json_f64(row, "open").filter(|v| *v > 0.0)?;
    let high = json_f64(row, "high").filter(|v| *v > 0.0)?;
    let low = json_f64(row, "low").filter(|v| *v > 0.0)?;
    let close = json_f64(row, "close").filter(|v| *v > 0.0)?;
    let high = high.max(open).max(close);
    let low = low.min(open).min(close);
    let volume = json_f64(row, "volume")
        .or_else(|| json_f64(row, "tick_count"))
        .unwrap_or(0.0)
        .max(0.0);

    Some(Bar::new(time, open, high, low, close, volume))
}

fn base_price_for_symbol(symbol: &str) -> (f64, f64) {
    let upper = symbol.trim().to_ascii_uppercase();
    if upper.contains("BTC") {
        (95_000.0, 420.0)
    } else if upper.contains("ETH") {
        (3_350.0, 22.0)
    } else if upper.contains("SOL") {
        (190.0, 1.8)
    } else if upper.contains("XAU") || upper.contains("GOLD") {
        (2_650.0, 8.5)
    } else if upper.contains("NAS") || upper.contains("NQ") {
        (21_200.0, 85.0)
    } else if upper.contains("SPX") || upper.contains("SP500") {
        (6_020.0, 18.0)
    } else if upper.contains("EURUSD") {
        (1.0850, 0.0018)
    } else if upper.contains("GBPUSD") {
        (1.2720, 0.0022)
    } else if upper.contains("USDJPY") {
        (153.20, 0.35)
    } else if upper.contains("XTI") || upper.contains("WTI") || upper.contains("XBR") {
        (71.40, 0.65)
    } else {
        (100.0, 1.2)
    }
}

pub(super) fn sample_candle_rows(symbol: &str, timeframe: &str, count: usize) -> Vec<Value> {
    let tf = parse_timeframe(timeframe);
    let step_secs = tf.duration().num_seconds().max(60);
    let now_secs = Utc::now().timestamp();
    let latest_open = now_secs - now_secs.rem_euclid(step_secs);
    let (base, amplitude) = base_price_for_symbol(symbol);

    let seed: u64 = symbol.bytes().fold(0x9E37_79B9_7F4A_7C15_u64, |acc, b| {
        acc.wrapping_mul(131).wrapping_add(u64::from(b))
    });

    let mut rows = Vec::with_capacity(count);
    let mut prev_close = base;
    for i in 0..count {
        let idx = (count - 1 - i) as i64;
        let ts = latest_open - idx * step_secs;
        let phase = (i as f64 + (seed % 97) as f64) * 0.27;
        let delta = amplitude * (0.45 * phase.sin() + 0.30 * (phase * 2.13).cos());
        let open = prev_close;
        let close = (open + delta).max(amplitude * 2.0);
        let wick_up = amplitude * (0.20 + 0.25 * (phase * 1.7).sin().abs());
        let wick_dn = amplitude * (0.20 + 0.25 * (phase * 1.3).cos().abs());
        let high = open.max(close) + wick_up;
        let low = (open.min(close) - wick_dn).max(amplitude);
        let volume = 120.0 + 95.0 * (phase * 0.85).cos().abs();
        prev_close = close;

        rows.push(json!({
            "time": ts,
            "open": open,
            "high": high,
            "low": low,
            "close": close,
            "volume": volume,
        }));
    }
    rows
}

/// Generates deterministic ascending sample OHLCV [`Bar`]s for offline previews and multi-chart slots.
pub(crate) fn sample_bars_for_symbol(symbol: &str, timeframe: &str, count: usize) -> Vec<Bar> {
    let rows = sample_candle_rows(symbol, timeframe, count);
    let mut parsed: Vec<Bar> = rows.iter().filter_map(parse_candle_row).collect();
    parsed.sort_by_key(|bar| bar.time);
    parsed
}

