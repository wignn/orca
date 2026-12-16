//! `egui-charts` wrapper widget and PIA data adapter for ORCA Enterprise.

use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta, Utc};
use egui_charts::{
    Chart, ChartBuilder,
    config::ChartConfig,
    model::{Bar, BarClock, ChartType, Timeframe},
    theme::Theme,
    widget::SeriesId,
};
use orca_core::market_ipc::MarketTick;
use serde_json::{Value, json};

use crate::theme::{OrcaTheme, ResolvedTheme};

/// Interactive candlestick chart widget wrapping [`egui_charts::Chart`] with
/// Bloomberg Black-Glass theme synchronization, PIA JSON candle ingestion, and
/// live [`MarketTick`] coalescing onto the forming bar.
pub struct OrcaChartPanel {
    chart: Chart,
    symbol: String,
    timeframe: String,
    using_sample_data: bool,
}

impl OrcaChartPanel {
    /// Creates a new [`OrcaChartPanel`] styled to `theme` for `symbol` and `timeframe`.
    pub fn new(symbol: &str, timeframe: &str, theme: &OrcaTheme) -> Self {
        let chart_theme = to_egui_charts_theme(theme);
        let parsed_tf = parse_timeframe(timeframe);
        let mut config = ChartConfig::default();
        config.show_volume = true;
        config.show_ohlc_info = true;
        config.show_grid = true;
        config.show_right_axis = true;
        config.show_time_labels = true;
        config.show_watermark = true;
        config.show_countdown = true;
        let config = config.with_theme(&chart_theme);

        let chart = ChartBuilder::new()
            .with_symbol(symbol)
            .with_timeframe(parsed_tf)
            .with_theme(chart_theme)
            .with_chart_type(ChartType::Candles)
            .with_visible_candles(100)
            .with_config(config)
            .build();

        Self {
            chart,
            symbol: symbol.to_string(),
            timeframe: timeframe.to_string(),
            using_sample_data: false,
        }
    }

    /// Updates the displayed symbol and timeframe metadata.
    pub fn set_symbol_and_timeframe(&mut self, symbol: &str, timeframe: &str) {
        if self.symbol != symbol {
            self.symbol = symbol.to_string();
            self.chart.set_symbol(symbol);
        }
        if self.timeframe != timeframe {
            self.timeframe = timeframe.to_string();
            self.chart.set_timeframe(parse_timeframe(timeframe));
        }
    }

    /// Converts PIA / TradingView candle JSON rows to sorted [`Bar`]s, ignoring non-finite
    /// or incomplete rows, and replaces the chart's main series.
    pub fn set_bars(&mut self, bars: &[Value]) {
        let mut parsed: Vec<Bar> = bars.iter().filter_map(parse_candle_row).collect();
        parsed.sort_by_key(|bar| bar.time);
        self.using_sample_data = false;
        self.chart.set_data(SeriesId::MAIN, parsed);
        self.chart.enable_tracking_mode();
    }

    /// Loads deterministic offline sample bars for quick smoke rendering when signed out or offline.
    pub fn load_sample_bars(&mut self) {
        let rows = sample_candle_rows(&self.symbol, &self.timeframe, 120);
        let mut parsed: Vec<Bar> = rows.iter().filter_map(parse_candle_row).collect();
        parsed.sort_by_key(|bar| bar.time);
        self.using_sample_data = true;
        self.chart.set_data(SeriesId::MAIN, parsed);
        self.chart.enable_tracking_mode();
    }

    /// Merges a live [`MarketTick`] into the latest forming bar if it falls in the active
    /// bucket, or opens a new candle bucket when time advances past the active bar.
    pub fn apply_tick(&mut self, tick: &MarketTick) {
        let tick_sym = tick.s.trim();
        if tick_sym.is_empty() || !tick_sym.eq_ignore_ascii_case(&self.symbol) {
            return;
        }
        if !tick.p.is_finite() || tick.p <= 0.0 || tick.t <= 0 {
            return;
        }
        let tick_ms = if tick.t < 100_000_000_000 {
            tick.t.saturating_mul(1000)
        } else {
            tick.t
        };
        let Some(tick_time) = DateTime::from_timestamp_millis(tick_ms) else {
            return;
        };
        let tick_vol = if tick.v.is_finite() && tick.v > 0.0 {
            tick.v
        } else {
            0.0
        };

        let tf = parse_timeframe(&self.timeframe);
        let clock = BarClock::new(tf);
        let tick_bucket = clock.bar_open(tick_time);

        let updated = match self.chart.bars(SeriesId::MAIN).last() {
            Some(last) => {
                let last_bucket = clock.bar_open(last.time);
                let tf_dur = tf.duration();
                let in_last_bucket = if last_bucket == last.time {
                    tick_bucket == last_bucket
                } else if tf_dur > TimeDelta::zero() {
                    tick_time >= last.time && tick_time < last.time + tf_dur
                } else {
                    tick_bucket == last_bucket
                };

                if in_last_bucket {
                    Bar::new(
                        last.time,
                        last.open,
                        last.high.max(tick.p),
                        last.low.min(tick.p),
                        tick.p,
                        last.volume + tick_vol,
                    )
                } else if tick_time > last.time && tick_bucket > last_bucket {
                    Bar::new(tick_bucket, tick.p, tick.p, tick.p, tick.p, tick_vol)
                } else {
                    // Ignore delayed ticks predating the current tail bar so history stays intact.
                    return;
                }
            }
            None => Bar::new(tick_bucket, tick.p, tick.p, tick.p, tick.p, tick_vol),
        };

        self.chart.update(SeriesId::MAIN, updated);
    }

    /// Applies ORCA's Bloomberg Black-Glass palette onto this chart instance without mutating
    /// global `egui` context styles or fonts.
    pub fn set_theme(&mut self, theme: &OrcaTheme) {
        self.chart
            .set_theme_override(Some(to_egui_charts_theme(theme)));
    }

    /// Renders the interactive `egui-charts` widget in `ui` and drains pending chart events.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let size = egui::vec2(
            ui.available_width().max(240.0),
            ui.available_height().max(260.0),
        );
        ui.allocate_ui(size, |ui| {
            self.chart.show(ui);
        });
        for _ in self.chart.drain_events() {}
    }

    /// Returns the currently loaded main-series bars (oldest first).
    pub fn bars(&self) -> &[Bar] {
        self.chart.bars(SeriesId::MAIN)
    }

    /// Returns the chart's symbol string.
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// Returns the chart's timeframe string.
    pub fn timeframe(&self) -> &str {
        &self.timeframe
    }

    /// Returns `true` when the chart is currently displaying deterministic offline sample bars.
    pub fn is_sample_data(&self) -> bool {
        self.using_sample_data
    }

    /// Returns read access to the underlying [`egui_charts::Chart`] (used in unit tests).
    #[cfg(test)]
    pub(crate) fn chart(&self) -> &Chart {
        &self.chart
    }
}

const THREE_MIN_SECS: NonZeroU64 = NonZeroU64::new(180).expect("180 is non-zero");
const TWO_HOUR_SECS: NonZeroU64 = NonZeroU64::new(7_200).expect("7200 is non-zero");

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
    }
    .with_accent(theme.amber());

    out.ui.panel_bg = theme.panel();
    out.ui.panel_bg_secondary = theme.bar_2();
    out.ui.panel_bg_floating = theme.bar();
    out.ui.text = theme.text();
    out.ui.text_secondary = theme.text_2();
    out.ui.text_muted = theme.muted();
    out.ui.border = theme.line();
    out.ui.border_control = theme.line_2();
    out.ui.btn_bg_hover = theme.bar();
    out.ui.btn_bg_active = theme.sel();
    out.ui.success = theme.up();
    out.ui.danger_bg = theme.down();
    out.ui.warning = theme.warn();
    out.ui.take_profit = theme.up();
    out.ui.stop_loss = theme.down();

    out.chart.bg = theme.bg();
    out.chart.bg_axis = theme.panel();
    out.chart.bg_tooltip = theme.bar();
    out.chart.grid_line = theme.line_2();
    out.chart.grid_line_major = theme.line();
    out.chart.axis_text = theme.text_2();
    out.chart.axis_text_secondary = theme.muted();
    out.chart.crosshair_line = theme.amber_dim();
    out.chart.crosshair_label_bg = theme.bar();
    out.chart.crosshair_label_text = theme.text();
    out.chart.candle_up = theme.up();
    out.chart.candle_down = theme.down();

    out
}

fn json_f64(row: &Value, key: &str) -> Option<f64> {
    let field = row.get(key)?;
    field
        .as_f64()
        .or_else(|| field.as_str()?.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn json_timestamp(row: &Value) -> Option<DateTime<Utc>> {
    for key in ["time", "timestamp", "ts", "t"] {
        let Some(field) = row.get(key) else {
            continue;
        };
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
    }
    None
}

fn parse_candle_row(row: &Value) -> Option<Bar> {
    let time = json_timestamp(row)?;
    let open = json_f64(row, "open").filter(|v| *v > 0.0)?;
    let high = json_f64(row, "high").filter(|v| *v > 0.0)?;
    let low = json_f64(row, "low").filter(|v| *v > 0.0)?;
    let close = json_f64(row, "close").filter(|v| *v > 0.0)?;
    let high = high.max(open).max(close);
    let low = low.min(open).min(close);
    let volume = json_f64(row, "volume").unwrap_or(0.0).max(0.0);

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

fn sample_candle_rows(symbol: &str, timeframe: &str, count: usize) -> Vec<Value> {
    let tf = parse_timeframe(timeframe);
    let step_secs = tf.duration().num_seconds().max(60);
    let now_secs = Utc::now().timestamp();
    let latest_open = now_secs - now_secs.rem_euclid(step_secs);
    let (base, amplitude) = base_price_for_symbol(symbol);

    let seed: u64 = symbol
        .bytes()
        .fold(0x9E37_79B9_7F4A_7C15_u64, |acc, b| acc.wrapping_mul(131).wrapping_add(u64::from(b)));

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{DarkSurface, ThemePreference};
    use serde_json::json;

    #[test]
    fn converts_pia_candle_json_to_egui_charts_bars_and_ignores_non_finite() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);

        // 3 valid unsorted PIA candle JSON rows + 1 row with null/NaN close.
        let rows = vec![
            json!({
                "time": 1_700_000_400,
                "open": 95_100.0,
                "high": 95_250.0,
                "low": 95_050.0,
                "close": 95_200.0,
                "volume": 12.5
            }),
            json!({
                "time": 1_700_000_100_000_i64,
                "open": "94900.0",
                "high": "95150.0",
                "low": "94850.0",
                "close": "95100.0",
                "volume": "8.0"
            }),
            json!({
                "time": 1_700_000_700,
                "open": 95_200.0,
                "high": 95_300.0,
                "low": 95_150.0,
                "close": serde_json::Value::Null,
                "volume": 4.0
            }),
            json!({
                "time": 1_700_001_000,
                "open": 95_200.0,
                "high": 95_400.0,
                "low": 95_100.0,
                "close": 95_350.0,
                "volume": 15.0
            }),
        ];

        panel.set_bars(&rows);

        let bars = panel.bars();
        assert_eq!(
            bars.len(),
            3,
            "expected 3 valid bars after filtering non-finite row"
        );
        assert!(bars[0].time < bars[1].time && bars[1].time < bars[2].time);
        assert_eq!(bars[0].time.timestamp(), 1_700_000_100);
        assert_eq!(bars[0].open, 94_900.0);
        assert_eq!(bars[1].time.timestamp(), 1_700_000_400);
        assert_eq!(bars[1].close, 95_200.0);
        assert_eq!(bars[2].time.timestamp(), 1_700_001_000);
        assert_eq!(bars[2].volume, 15.0);

        // Also ensure string "NaN" close rows are dropped cleanly.
        let mut with_nan = rows;
        with_nan.push(json!({
            "time": 1_700_001_300,
            "open": 95_350.0,
            "high": 95_450.0,
            "low": 95_300.0,
            "close": "NaN",
            "volume": 9.0
        }));
        panel.set_bars(&with_nan);
        assert_eq!(panel.bars().len(), 3);
    }

    #[test]
    fn apply_tick_updates_last_bar_high_low_close() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);

        // Two 5m-aligned bars: 22:10:00Z (1_699_999_800) and 22:15:00Z (1_700_000_100).
        let rows = vec![
            json!({
                "time": 1_699_999_800,
                "open": 99.0,
                "high": 101.0,
                "low": 98.5,
                "close": 100.0,
                "volume": 5.0
            }),
            json!({
                "time": 1_700_000_100,
                "open": 100.0,
                "high": 105.0,
                "low": 98.0,
                "close": 102.0,
                "volume": 10.0
            }),
        ];
        panel.set_bars(&rows);
        assert_eq!(panel.bars().len(), 2);

        // Tick inside 22:15:00Z..22:20:00Z pushing a new high.
        panel.apply_tick(&MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 108.5,
            t: 1_700_000_220_000,
            v: 2.5,
            d: 1,
            ..Default::default()
        });
        assert_eq!(panel.bars().len(), 2);
        let last = panel.bars().last().expect("last bar");
        assert_eq!(last.open, 100.0);
        assert_eq!(last.high, 108.5);
        assert_eq!(last.low, 98.0);
        assert_eq!(last.close, 108.5);
        assert_eq!(last.volume, 12.5);

        // Second tick inside same 5m bucket breaking the bar's low.
        panel.apply_tick(&MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 96.25,
            t: 1_700_000_290_000,
            v: 1.5,
            d: -1,
            ..Default::default()
        });
        assert_eq!(panel.bars().len(), 2);
        let last = panel.bars().last().expect("last bar");
        assert_eq!(last.open, 100.0);
        assert_eq!(last.high, 108.5);
        assert_eq!(last.low, 96.25);
        assert_eq!(last.close, 96.25);
        assert_eq!(last.volume, 14.0);
    }

    #[test]
    fn theme_sync_updates_chart_config_without_mutating_global_style() {
        let mut theme = OrcaTheme::new(ThemePreference::Dark, DarkSurface::Obsidian);
        let mut panel = OrcaChartPanel::new("XAUUSD", "60", &theme);
        assert_eq!(panel.chart().config().background_color, theme.bg());
        assert_eq!(panel.chart().config().bullish_color, theme.up());
        assert_eq!(panel.chart().config().bearish_color, theme.down());

        theme.set_dark_surface(DarkSurface::PitchBlack);
        panel.set_theme(&theme);
        assert_eq!(panel.chart().config().background_color, theme.bg());

        theme.set_preference(ThemePreference::Light);
        panel.set_theme(&theme);
        assert_eq!(panel.chart().config().background_color, theme.bg());
        assert_eq!(panel.chart().config().bullish_color, theme.up());
        assert_eq!(panel.chart().config().bearish_color, theme.down());
    }

    #[test]
    fn sample_bars_populate_valid_ascending_candles() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("FH_NAS100", "15", &theme);
        panel.load_sample_bars();
        assert!(panel.is_sample_data());
        assert_eq!(panel.bars().len(), 120);
        assert!(panel.bars().windows(2).all(|w| w[0].time < w[1].time));
    }

    #[test]
    fn apply_tick_ignores_empty_whitespace_and_mismatched_symbols() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        panel.set_bars(&[json!({
            "time": 1_700_000_100,
            "open": 95_000.0,
            "high": 95_100.0,
            "low": 94_900.0,
            "close": 95_050.0,
            "volume": 10.0
        })]);
        let before = panel.bars().to_vec();

        for bad_sym in ["", "   ", "ETHUSDT_PERP"] {
            panel.apply_tick(&MarketTick {
                s: bad_sym.to_string(),
                p: 99_999.0,
                t: 1_700_000_200_000,
                v: 5.0,
                d: 1,
                ..Default::default()
            });
            assert_eq!(
                panel.bars(),
                before.as_slice(),
                "tick with symbol {bad_sym:?} must not mutate chart bars"
            );
        }
    }

    #[test]
    fn parse_timeframe_maps_custom_and_shorthand_resolutions() {
        assert_eq!(parse_timeframe("1"), Timeframe::Min1);
        assert_eq!(parse_timeframe("3m"), Timeframe::Custom(THREE_MIN_SECS));
        assert_eq!(parse_timeframe("3"), Timeframe::Custom(THREE_MIN_SECS));
        assert_eq!(parse_timeframe("5m"), Timeframe::Min5);
        assert_eq!(parse_timeframe("15"), Timeframe::Min15);
        assert_eq!(parse_timeframe("60"), Timeframe::Hour1);
        assert_eq!(parse_timeframe("2h"), Timeframe::Custom(TWO_HOUR_SECS));
        assert_eq!(parse_timeframe("120"), Timeframe::Custom(TWO_HOUR_SECS));
        assert_eq!(parse_timeframe("240"), Timeframe::Hour4);
        assert_eq!(parse_timeframe("d"), Timeframe::Day1);
        assert_eq!(parse_timeframe("D"), Timeframe::Day1);
        assert_eq!(parse_timeframe("1d"), Timeframe::Day1);
        assert_eq!(parse_timeframe("w"), Timeframe::Week1);
        assert_eq!(parse_timeframe("W"), Timeframe::Week1);
        assert_eq!(parse_timeframe("1w"), Timeframe::Week1);
    }
}
