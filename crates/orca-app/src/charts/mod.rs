//! `egui-charts` wrapper widget and PIA data adapter for ORCA Enterprise.

mod alpha;
pub mod datafeed;
#[allow(dead_code)] // Wired into AlphaWorkspaceState in Step 6.
pub mod footprint;
pub mod orderflow;
#[allow(dead_code)] // Wired into AlphaWorkspaceState in Step 6.
pub mod replay;

use std::collections::HashSet;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
#[cfg(test)]
use egui_charts::studies::EMA;
use egui_charts::{
    config::{ChartConfig, DrawingToolType, NavigationButtons},
    data::Datafeed,
    drawings::Drawing,
    model::{Bar, BarClock, ChartType, LineStyle, Marker, PriceLine, Timeframe},
    studies::{CustomIndicator, Indicator, IndicatorFactory, InputValue, StudyTemplate, Volume},
    theme::Theme,
    widget::{ChartEvent, ImageExportOptions, SeriesId, StudyEventKind},
    Chart, ChartBuilder,
};
use orca_core::{db::StoredIndicator, market_ipc::MarketTick};
use serde_json::{json, Value};

use self::datafeed::OrcaDatafeed;
use crate::theme::{OrcaTheme, ResolvedTheme};

/// Group identifier assigned to overlays plotted by the ORCA Alpha AI technical agent.
pub const AI_DRAWING_GROUP: &str = "orca_ai";

/// Summary of mutations observed while rendering the interactive chart for a single frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ChartMutationFlags {
    pub studies_changed: bool,
    pub drawings_changed: bool,
}

/// Interactive candlestick chart widget wrapping [`egui_charts::Chart`] with
/// Bloomberg Black-Glass theme synchronization, PIA JSON candle ingestion, and
/// live [`MarketTick`] coalescing onto the forming bar.
pub struct OrcaChartPanel {
    chart: Chart,
    symbol: String,
    timeframe: String,
    theme: OrcaTheme,
    using_sample_data: bool,
    feed_paused: bool,
    monitor_readonly: bool,
    pre_readonly_unlocked_ids: Vec<usize>,
    alpha_workspace: bool,
    alpha_preset: bool,
    alpha_studies: Vec<(SeriesId, String)>,
    dismissed_alpha_preset_studies: HashSet<String>,
    replay_restore_state: Option<(bool, bool)>,
}

impl OrcaChartPanel {
    fn build_chart(
        symbol: &str,
        timeframe: &str,
        theme: &OrcaTheme,
        feed: Option<Arc<dyn Datafeed>>,
    ) -> Chart {
        let chart_theme = to_egui_charts_theme(theme);
        let parsed_tf = parse_timeframe(timeframe);
        let mut config = ChartConfig::default();
        config.show_volume = true;
        config.show_ohlc_info = false;
        config.show_grid = true;
        config.show_right_axis = true;
        config.show_time_labels = true;
        config.show_watermark = false;
        config.show_countdown = true;
        let config = config.with_theme(&chart_theme);

        let mut builder = ChartBuilder::new()
            .with_symbol(symbol)
            .with_timeframe(parsed_tf)
            .with_theme(chart_theme)
            .with_chart_type(ChartType::Candles)
            .with_visible_candles(100)
            .with_config(config);

        if let Some(datafeed) = feed {
            builder = builder.with_feed(datafeed).with_initial_bars(300);
        }

        let mut chart = builder.build();
        chart.set_watermark(None);
        chart
    }

    fn apply_view_mode(&mut self, readonly: bool) {
        let cfg = self.chart.config_mut();
        cfg.show_watermark = false;
        cfg.show_quote_boxes = false;
        cfg.show_plus_button = false;
        if readonly {
            cfg.show_ohlc_info = false;
            cfg.show_scale_mode_buttons = false;
            cfg.navigation_buttons = NavigationButtons::Never;
            cfg.pane_buttons = NavigationButtons::Never;
            cfg.show_realtime_btn = false;
            cfg.show_symbol_labels = false;
            cfg.show_indicator_labels = false;
            cfg.show_indicator_last_val = false;
            cfg.show_symbol_last_val = true;
            cfg.show_countdown = true;
        } else {
            cfg.show_ohlc_info = true;
            cfg.show_scale_mode_buttons = true;
            cfg.navigation_buttons = NavigationButtons::OnHover;
            cfg.pane_buttons = NavigationButtons::OnHover;
            cfg.show_realtime_btn = true;
            cfg.show_indicator_labels = true;
            cfg.show_indicator_last_val = true;
        }
        self.chart.set_watermark(None);
        self.chart.set_settings_buttons_visible(!readonly);
    }

    /// Creates a new [`OrcaChartPanel`] styled to `theme` for `symbol` and `timeframe`.
    pub fn new(symbol: &str, timeframe: &str, theme: &OrcaTheme) -> Self {
        let chart = Self::build_chart(symbol, timeframe, theme, None);
        let mut panel = Self {
            chart,
            symbol: symbol.to_string(),
            timeframe: timeframe.to_string(),
            theme: theme.clone(),
            using_sample_data: false,
            feed_paused: false,
            monitor_readonly: true,
            pre_readonly_unlocked_ids: Vec::new(),
            alpha_workspace: false,
            alpha_preset: true,
            alpha_studies: Vec::new(),
            dismissed_alpha_preset_studies: HashSet::new(),
            replay_restore_state: None,
        };
        panel.apply_view_mode(true);
        panel
    }

    /// Creates a new [`OrcaChartPanel`] connected to an async [`OrcaDatafeed`].
    #[cfg_attr(not(test), allow(dead_code))] // Reserved for M2 Alpha/Detached chart workspaces; tested in unit suite.
    pub fn new_with_feed(
        symbol: &str,
        timeframe: &str,
        theme: &OrcaTheme,
        feed: Arc<OrcaDatafeed>,
    ) -> Self {
        let chart = Self::build_chart(symbol, timeframe, theme, Some(feed));
        let mut panel = Self {
            chart,
            symbol: symbol.to_string(),
            timeframe: timeframe.to_string(),
            theme: theme.clone(),
            using_sample_data: false,
            feed_paused: false,
            monitor_readonly: true,
            pre_readonly_unlocked_ids: Vec::new(),
            alpha_workspace: false,
            alpha_preset: true,
            alpha_studies: Vec::new(),
            dismissed_alpha_preset_studies: HashSet::new(),
            replay_restore_state: None,
        };
        panel.apply_view_mode(true);
        panel
    }

    /// Switches between read-only F1 Monitor view (clean plot, pan/zoom/crosshair only, locked drawings)
    /// and interactive F2 Alpha view.
    pub fn set_monitor_readonly(&mut self, readonly: bool) {
        let prev = self.monitor_readonly;
        self.monitor_readonly = readonly;
        self.apply_view_mode(readonly);
        if prev != readonly {
            if readonly {
                let unlocked: Vec<usize> = self
                    .chart
                    .drawings()
                    .drawings
                    .iter()
                    .filter(|d| !d.locked)
                    .map(|d| d.id)
                    .collect();
                self.pre_readonly_unlocked_ids = unlocked;
                let dm = self.chart.drawings_mut();
                dm.set_active_tool(None);
                dm.set_eraser_mode(false);
                dm.deselect();
                for d in &mut dm.drawings {
                    d.locked = true;
                }
            } else {
                let to_restore = std::mem::take(&mut self.pre_readonly_unlocked_ids);
                let dm = self.chart.drawings_mut();
                for d in &mut dm.drawings {
                    if to_restore.contains(&d.id) {
                        d.locked = false;
                    }
                }
            }
        } else if readonly {
            let dm = self.chart.drawings_mut();
            dm.set_active_tool(None);
            dm.set_eraser_mode(false);
            dm.deselect();
        }
    }

    pub fn set_alpha_workspace(&mut self, enabled: bool) {
        if self.alpha_workspace == enabled {
            return;
        }
        self.alpha_workspace = enabled;
        self.set_monitor_readonly(!enabled);
        self.apply_workspace_style();
        self.refresh_alpha_studies();
        if enabled && self.using_sample_data {
            self.fit_sample_view();
        }
    }

    fn apply_workspace_style(&mut self) {
        let mut theme = to_egui_charts_theme(&self.theme);
        if self.alpha_workspace {
            theme.chart.bg = self.theme.bg();
            theme.chart.bg_axis = self.theme.bg();
            theme.chart.grid_line = self.theme.line_2().gamma_multiply(0.65);
            theme.chart.grid_line_major = theme.chart.grid_line;
        }
        self.chart.set_theme_override(Some(theme));
        let mut options = self.chart.chart_options().clone();
        options.tooltip.on_long_press = self.alpha_workspace;
        options.time_scale.lock_visible_time_range_on_resize = self.alpha_workspace;
        self.chart.set_chart_options(options);
        let cfg = self.chart.config_mut();
        if self.alpha_workspace {
            cfg.background_color = self.theme.bg();
            cfg.grid_color = self.theme.line_2().gamma_multiply(0.65);
            cfg.right_axis_width = 60.0;
            cfg.volume_height_fraction = 0.24;
            cfg.show_indicator_backdrop = false;
            cfg.show_symbol_labels = true;
            cfg.show_legend_volume = true;
            cfg.title_as_description = false;
            cfg.show_market_status = false;
            cfg.show_prev_close_line = false;
            cfg.show_symbol_prev_close = false;
            cfg.show_high_low = false;
            cfg.show_bid_ask = false;
            cfg.show_extended_session_price = false;
            cfg.show_currency = true;
            cfg.show_countdown = !self.using_sample_data;
        } else {
            cfg.background_color = self.theme.bg();
            cfg.grid_color = self.theme.line_2();
            let defaults = ChartConfig::default();
            cfg.right_axis_width = defaults.right_axis_width;
            cfg.volume_height_fraction = defaults.volume_height_fraction;
            cfg.show_indicator_backdrop = defaults.show_indicator_backdrop;
            cfg.show_legend_volume = defaults.show_legend_volume;
            cfg.title_as_description = defaults.title_as_description;
            cfg.show_market_status = defaults.show_market_status;
            cfg.show_prev_close_line = defaults.show_prev_close_line;
            cfg.show_symbol_prev_close = defaults.show_symbol_prev_close;
            cfg.show_high_low = defaults.show_high_low;
            cfg.show_bid_ask = defaults.show_bid_ask;
            cfg.show_extended_session_price = defaults.show_extended_session_price;
            cfg.show_currency = defaults.show_currency;
        }
    }

    pub fn alpha_preset(&self) -> bool {
        self.alpha_preset
    }

    pub fn set_alpha_preset(&mut self, enabled: bool) {
        if enabled {
            self.dismissed_alpha_preset_studies.clear();
        }
        if self.alpha_preset != enabled {
            self.alpha_preset = enabled;
            self.refresh_alpha_studies();
        } else if enabled {
            self.refresh_alpha_studies();
        }
    }

    pub fn dismissed_alpha_preset_studies(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .dismissed_alpha_preset_studies
            .iter()
            .cloned()
            .collect();
        names.sort();
        names
    }

    pub fn set_dismissed_alpha_preset_studies(&mut self, names: impl IntoIterator<Item = String>) {
        self.dismissed_alpha_preset_studies = names.into_iter().collect();
        if self.alpha_workspace {
            self.refresh_alpha_studies();
        }
    }

    pub fn restore_alpha_preset_studies(&mut self) {
        self.dismissed_alpha_preset_studies.clear();
        self.alpha_preset = true;
        self.refresh_alpha_studies();
    }

    fn refresh_alpha_studies(&mut self) {
        for (id, _) in self.alpha_studies.drain(..) {
            self.chart.set_indicator_user_edit_enabled(id, true);
            self.chart.remove_series(id);
        }
        if !self.alpha_workspace || !self.alpha_preset {
            return;
        }
        for (study, caption) in alpha::studies(&self.theme).into_iter().zip([
            "20 Simple 2",
            "5–60 EMA",
            "24 70 Up / down",
            "14 SMA 14",
        ]) {
            let name = study.name().to_owned();
            if self.dismissed_alpha_preset_studies.contains(&name) {
                continue;
            }
            if self
                .chart
                .indicators()
                .any(|(_, current)| current.name() == name)
            {
                continue;
            }
            let is_overlay = study.is_overlay();
            let id = self.chart.add_indicator(study);
            self.chart.set_indicator_inputs(id, caption);
            self.chart.set_indicator_user_edit_enabled(id, true);
            self.alpha_studies.push((id, name));
            if !is_overlay {
                if let Some(pane) = self.chart.series_pane(id) {
                    self.chart.set_pane_height(pane, 138.0);
                }
            }
        }
    }

    fn is_user_study(&self, id: SeriesId, study: &dyn Indicator, exclude: &[SeriesId]) -> bool {
        !study.is_volume()
            && !self.alpha_studies.iter().any(|(sid, _)| *sid == id)
            && !exclude.contains(&id)
    }

    #[cfg(test)]
    pub fn user_studies(&self, exclude: &[SeriesId]) -> Vec<(SeriesId, String)> {
        self.chart
            .indicators()
            .filter(|(id, study)| self.is_user_study(*id, *study, exclude))
            .map(|(id, study)| (id, study.name().to_owned()))
            .collect()
    }

    /// Returns all non-volume, non-script studies currently attached to the chart as
    /// `(id, display_name, is_alpha_preset)` for display and direct removal in F2 UI.
    pub fn removable_studies(&self, exclude: &[SeriesId]) -> Vec<(SeriesId, String, bool)> {
        self.chart
            .indicators()
            .filter(|(id, study)| !study.is_volume() && !exclude.contains(id))
            .map(|(id, study)| {
                let is_preset = self.alpha_studies.iter().any(|(sid, _)| *sid == id);
                (id, study.name().to_owned(), is_preset)
            })
            .collect()
    }

    pub fn remove_all_studies(&mut self, exclude: &[SeriesId]) -> usize {
        let ids: Vec<SeriesId> = self
            .removable_studies(exclude)
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        let mut count = 0;
        for id in ids {
            if self.remove_study(id) {
                count += 1;
            }
        }
        count
    }

    pub fn stored_user_indicators(&self, exclude: &[SeriesId]) -> Vec<StoredIndicator> {
        let studies = self
            .chart
            .indicators()
            .filter(|(id, study)| self.is_user_study(*id, *study, exclude));
        stored_indicators(studies, &self.symbol)
    }

    pub fn indicators_fingerprint(&self, exclude: &[SeriesId]) -> String {
        serde_json::to_string(&self.stored_user_indicators(exclude)).unwrap_or_default()
    }

    pub fn set_visible_time_range(&mut self, from: DateTime<Utc>, to: DateTime<Utc>) -> bool {
        self.chart
            .set_visible_time_range(egui_charts::widget::VisibleTimeRange::new(from, to))
    }

    pub fn reset_time_scale(&mut self) {
        self.chart.reset_chart_view();
        self.chart.enable_tracking_mode();
    }

    pub fn zoom_chart(&mut self, delta: i32) {
        let (spacing, offset) = self.chart.get_time_scale_state();
        self.chart
            .apply_synced_time_scale(spacing * 1.25_f32.powi(delta), offset);
    }

    pub fn drawing_toolbar_state(&self) -> (Option<DrawingToolType>, bool, bool, bool) {
        let drawings = self.chart.drawings();
        (
            self.active_drawing_tool(),
            drawings.options.magnet_mode,
            drawings.is_locked(),
            drawings.is_hidden(),
        )
    }

    pub fn toggle_drawing_magnet(&mut self) {
        let drawings = self.chart.drawings_mut();
        drawings.options.magnet_mode = !drawings.options.magnet_mode;
    }

    pub fn toggle_drawings_lock(&mut self) {
        let drawings = self.chart.drawings_mut();
        drawings.set_locked(!drawings.is_locked());
    }

    pub fn toggle_drawings_hidden(&mut self) {
        let drawings = self.chart.drawings_mut();
        drawings.set_hidden(!drawings.is_hidden());
    }

    pub fn delete_selected_drawings(&mut self) {
        self.chart.delete_selected_drawings();
    }

    pub fn undo(&mut self) -> bool {
        self.chart.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.chart.redo()
    }

    /// Attaches an async [`OrcaDatafeed`] to this chart panel for live/paginated history.
    pub fn attach_feed(&mut self, feed: Arc<OrcaDatafeed>) {
        self.chart.set_feed(feed);
        self.chart.set_feed_paused(false);
        self.feed_paused = false;
        self.using_sample_data = false;
    }

    /// Resumes an attached [`OrcaDatafeed`] after offline sample preview and clears sample mode.
    pub fn resume_feed(&mut self) {
        if self.has_feed() {
            self.chart.set_feed_paused(false);
            self.feed_paused = false;
            self.using_sample_data = false;
        }
    }

    /// Returns `true` when this chart panel is backed by a [`Datafeed`].
    pub fn has_feed(&self) -> bool {
        self.chart.feed().is_some()
    }

    /// Returns `true` when an attached feed is paused (for example during offline sample preview).
    #[cfg_attr(not(test), allow(dead_code))] // Inspected by unit tests and M2 feed status overlays.
    pub fn is_feed_paused(&self) -> bool {
        self.feed_paused
    }

    /// Attaches the default F1 Monitor studies: Volume histogram, EMA(20) amber, and EMA(50) cyan.
    #[cfg(test)]
    pub fn enable_default_monitor_studies(&mut self) {
        self.chart.config_mut().show_volume = true;
        let factory = IndicatorFactory::new();

        if !self.chart.indicators().any(|(_, s)| s.is_volume()) {
            let chart_theme = to_egui_charts_theme(&self.theme);
            let mut volume = factory
                .create("Volume")
                .unwrap_or_else(|| Box::new(Volume::default()));
            volume.set_colors(vec![
                chart_theme.chart.volume_up(),
                chart_theme.chart.volume_down(),
            ]);
            self.chart.add_indicator(volume);
        }

        if !has_ema_period(&self.chart, 20) {
            let ema20 = build_ema_indicator(&factory, 20, self.theme.accent());
            self.chart.add_indicator(ema20);
        }

        if !has_ema_period(&self.chart, 50) {
            let ema50 = build_ema_indicator(&factory, 50, self.theme.s1());
            self.chart.add_indicator(ema50);
        }
    }

    /// Synchronizes non-volume studies from F2's persisted `indicators` rows for the active symbol.
    pub fn sync_indicators_from_stored(&mut self, stored: &[StoredIndicator]) {
        apply_stored_indicators_to_chart(&mut self.chart, stored, &self.theme, self.alpha_workspace);
        self.refresh_alpha_studies();
    }

    /// Returns active non-volume studies as `(label, color)` badges for the panel header.
    pub fn non_volume_study_badges(&self) -> Vec<(String, egui::Color32)> {
        self.chart
            .indicators()
            .filter(|(_, s)| !s.is_volume())
            .map(|(_, s)| {
                let lbl = s
                    .line_names()
                    .first()
                    .cloned()
                    .unwrap_or_else(|| s.name().to_string());
                let col = s
                    .colors()
                    .first()
                    .copied()
                    .unwrap_or_else(|| self.theme.accent());
                (lbl, col)
            })
            .collect()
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
        if self.has_feed() && !self.feed_paused {
            self.using_sample_data = false;
        }
    }

    /// Replaces the chart's bars from pre-parsed [`Bar`] rows (used when cloning active bars
    /// into a freshly detached chart window).
    pub fn set_bars_direct(&mut self, bars: &[Bar], is_sample: bool) {
        self.using_sample_data = is_sample;
        self.chart.set_data(SeriesId::MAIN, bars.to_vec());
        self.chart.enable_tracking_mode();
    }

    /// Converts PIA / TradingView candle JSON rows to sorted [`Bar`]s, ignoring non-finite
    /// or incomplete rows, and replaces the chart's main series.
    pub fn set_bars(&mut self, bars: &[Value]) {
        let mut parsed: Vec<Bar> = bars.iter().filter_map(parse_candle_row).collect();
        parsed.sort_by_key(|bar| bar.time);
        self.using_sample_data = false;
        if self.has_feed() {
            self.chart.set_feed_paused(false);
            self.feed_paused = false;
        }
        self.chart.set_data(SeriesId::MAIN, parsed);
        self.chart.enable_tracking_mode();
    }

    /// Loads deterministic offline sample bars for quick smoke rendering when signed out or offline.
    pub fn load_sample_bars(&mut self) {
        if self.has_feed() {
            self.chart.set_feed_paused(true);
            self.feed_paused = true;
        }
        let parsed = sample_bars_for_symbol(&self.symbol, &self.timeframe, 120);
        self.using_sample_data = true;
        self.chart.set_data(SeriesId::MAIN, parsed);
        self.chart.enable_tracking_mode();
        if self.alpha_workspace {
            self.fit_sample_view();
        }
    }

    fn fit_sample_view(&mut self) {
        let bars = self.bars();
        if let (Some(first), Some(last)) = (bars.get(bars.len().saturating_sub(78)), bars.last()) {
            self.chart
                .set_visible_time_range(egui_charts::widget::VisibleTimeRange::new(
                    first.time, last.time,
                ));
        }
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
        self.theme = theme.clone();
        let chart_theme = to_egui_charts_theme(theme);
        let volume_colors = [
            chart_theme.chart.volume_up(),
            chart_theme.chart.volume_down(),
        ];
        self.apply_workspace_style();
        self.refresh_alpha_studies();

        let ema20_id = self
            .chart
            .indicators()
            .find(|(_, s)| is_ema_period(*s, 20))
            .map(|(id, _)| id);
        if let Some(id) = ema20_id {
            if let Some(ema20) = self.chart.indicator_mut(id) {
                if ema20.colors().first() != Some(&theme.accent()) {
                    ema20.set_colors(vec![theme.accent()]);
                }
            }
        }

        let ema50_id = self
            .chart
            .indicators()
            .find(|(_, s)| is_ema_period(*s, 50))
            .map(|(id, _)| id);
        if let Some(id) = ema50_id {
            if let Some(ema50) = self.chart.indicator_mut(id) {
                if ema50.colors().first() != Some(&theme.s1()) {
                    ema50.set_colors(vec![theme.s1()]);
                }
            }
        }

        let vol_id = self
            .chart
            .indicators()
            .find(|(_, s)| s.is_volume())
            .map(|(id, _)| id);
        if let Some(id) = vol_id {
            if let Some(vol) = self.chart.indicator_mut(id) {
                let mut updated = vol.colors();
                if updated.len() >= 2
                    && (updated[0] != volume_colors[0] || updated[1] != volume_colors[1])
                {
                    updated[0] = volume_colors[0];
                    updated[1] = volume_colors[1];
                    vol.set_colors(updated);
                }
            }
        }
    }

    /// Renders the interactive `egui-charts` widget in `ui` and drains pending chart events.
    pub fn show(&mut self, ui: &mut egui::Ui) -> ChartMutationFlags {
        let mut flags = ChartMutationFlags::default();
        if self.monitor_readonly {
            let dm = self.chart.drawings_mut();
            dm.set_active_tool(None);
            dm.set_eraser_mode(false);
            dm.deselect();
            for d in &mut dm.drawings {
                d.locked = true;
            }
        }
        let size = egui::vec2(
            ui.available_width().max(1.0),
            ui.available_height().max(1.0),
        );
        let chart_resp = ui.allocate_ui(size, |ui| {
            self.chart.show(ui);
        });
        crate::shell::consume_scroll_if_hovered(ui, chart_resp.response.rect);
        for event in self.chart.drain_events() {
            match event {
                ChartEvent::Study { id, kind } => {
                    flags.studies_changed = true;
                    if let Some(pos) = self.alpha_studies.iter().position(|(sid, _)| *sid == id) {
                        match kind {
                            StudyEventKind::Removed => {
                                let (_, name) = self.alpha_studies.remove(pos);
                                self.dismissed_alpha_preset_studies.insert(name);
                            }
                            StudyEventKind::Hidden
                            | StudyEventKind::Shown
                            | StudyEventKind::InputsChanged => {
                                let (_, name) = self.alpha_studies.remove(pos);
                                self.dismissed_alpha_preset_studies.insert(name);
                            }
                            _ => {}
                        }
                    }
                }
                ChartEvent::Drawing { .. } => {
                    flags.drawings_changed = true;
                }
                _ => {}
            }
        }
        if self.monitor_readonly {
            let _ = self.chart.take_right_click();
        }
        flags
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

    /// Returns the currently hovered bar/whitespace UTC time on this chart.
    pub fn hover_time(&self) -> Option<DateTime<Utc>> {
        self.chart.hover_time()
    }

    /// Displays or clears a synchronized crosshair time from another chart pane.
    pub fn set_synced_crosshair_time(&mut self, time: Option<DateTime<Utc>>) {
        self.chart.set_synced_crosshair_time(time);
    }

    /// Returns the current visible `[from, to]` UTC time range of this chart.
    pub fn visible_time_range(&self) -> Option<egui_charts::widget::VisibleTimeRange> {
        self.chart.visible_time_range()
    }

    /// Applies a synchronized visible UTC time range to this chart.
    pub fn set_synced_visible_time_range(&mut self, range: egui_charts::widget::VisibleTimeRange) {
        let _ = self.chart.set_visible_time_range(range);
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

#[allow(dead_code)] // Wired in Alpha Steps 3-6.
impl OrcaChartPanel {
    pub fn chart_type(&self) -> ChartType {
        self.chart.chart_type()
    }

    pub fn set_chart_type(&mut self, chart_type: ChartType) {
        self.chart.set_chart_type(chart_type);
    }

    pub fn chart_type_name(kind: ChartType) -> &'static str {
        match kind {
            ChartType::Bars => "Bars",
            ChartType::Candles => "Candles",
            ChartType::HollowCandles => "HollowCandles",
            ChartType::Line => "Line",
            ChartType::Area => "Area",
            ChartType::Heikin => "Heikin",
            _ => "Candles",
        }
    }

    pub fn parse_chart_type(raw: &str) -> ChartType {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bars" => ChartType::Bars,
            "hollowcandles" | "hollow_candles" => ChartType::HollowCandles,
            "line" => ChartType::Line,
            "area" => ChartType::Area,
            "heikin" | "heikin_ashi" => ChartType::Heikin,
            _ => ChartType::Candles,
        }
    }

    pub fn available_studies() -> Vec<String> {
        let mut names = IndicatorFactory::new().list();
        names.retain(|name| name != "Volume");
        names.sort();
        names
    }

    pub fn active_studies(&self) -> Vec<(SeriesId, String)> {
        self.chart
            .indicators()
            .map(|(id, study)| (id, study.name().to_string()))
            .collect()
    }

    pub fn add_study_by_name(&mut self, name: &str) -> Option<SeriesId> {
        let factory = IndicatorFactory::new();
        let mut study = factory.create(name)?;
        if study.is_volume() {
            let chart_theme = to_egui_charts_theme(&self.theme);
            study.set_colors(vec![
                chart_theme.chart.volume_up(),
                chart_theme.chart.volume_down(),
            ]);
        }
        Some(self.chart.add_indicator(study))
    }

    pub fn add_custom_indicator(&mut self, indicator: CustomIndicator) -> SeriesId {
        self.chart.add_indicator(Box::new(indicator))
    }

    pub fn remove_study(&mut self, id: SeriesId) -> bool {
        if let Some(pos) = self.alpha_studies.iter().position(|(sid, _)| *sid == id) {
            let (_, name) = self.alpha_studies.remove(pos);
            self.dismissed_alpha_preset_studies.insert(name);
            self.chart.set_indicator_user_edit_enabled(id, true);
        }
        self.chart.remove_series(id)
    }

    pub fn active_drawing_tool(&self) -> Option<DrawingToolType> {
        let drawings = self.chart.drawings();
        if drawings.is_eraser_mode() {
            Some(DrawingToolType::Eraser)
        } else {
            drawings.active_tool()
        }
    }

    pub fn set_drawing_tool(&mut self, tool: Option<DrawingToolType>) {
        let drawings = self.chart.drawings_mut();
        match tool {
            Some(DrawingToolType::Eraser) => drawings.set_eraser_mode(true),
            Some(DrawingToolType::FontIcon) => drawings.start_icon_insertion("★".to_owned()),
            other => {
                drawings.set_eraser_mode(false);
                drawings.set_active_tool(other);
            }
        }
    }

    pub fn create_drawing(
        &mut self,
        tool: DrawingToolType,
        points: &[(DateTime<Utc>, f64)],
    ) -> Result<usize, String> {
        let drawing = Drawing::new(0, tool);
        self.chart
            .create_drawing(drawing, points)
            .map_err(|e| format!("{e:?}"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_styled_drawing(
        &mut self,
        tool: DrawingToolType,
        points: &[(DateTime<Utc>, f64)],
        color: Option<[u8; 4]>,
        fill_color: Option<[u8; 4]>,
        line_style: Option<LineStyle>,
        stroke_width: Option<f32>,
        label: Option<String>,
        text: Option<String>,
        group: Option<String>,
    ) -> Result<usize, String> {
        let mut drawing = Drawing::new(0, tool);
        if let Some(c) = color {
            drawing.color = c;
        }
        if let Some(fc) = fill_color {
            drawing.fill_color = Some(fc);
        }
        if let Some(ls) = line_style {
            drawing.line_style = ls;
        }
        if let Some(sw) = stroke_width {
            drawing.stroke_width = sw;
        }
        if let Some(lbl) = label {
            drawing.label = Some(lbl);
        }
        if let Some(txt) = text {
            drawing.text = Some(txt);
        }
        if let Some(grp) = group {
            drawing.group = Some(grp);
        }
        self.chart
            .create_drawing(drawing, points)
            .map_err(|e| format!("{e:?}"))
    }

    pub fn clear_ai_drawings(&mut self) -> usize {
        let ids: Vec<usize> = self
            .chart
            .drawings()
            .drawings
            .iter()
            .filter(|d| !d.locked && d.group.as_deref() == Some(AI_DRAWING_GROUP))
            .map(|d| d.id)
            .collect();
        let count = ids.len();
        if !ids.is_empty() {
            self.chart.drawings_mut().delete_drawings(&ids);
        }
        count
    }

    pub fn list_drawings_summary(&self) -> Vec<Value> {
        self.chart
            .drawings()
            .drawings
            .iter()
            .map(|d| {
                let points = self.chart.drawing_points(d.id).unwrap_or_default();
                json!({
                    "id": d.id,
                    "tool": format!("{:?}", d.tool_type),
                    "label": d.label,
                    "text": d.text,
                    "group": d.group,
                    "locked": d.locked,
                    "points": points.into_iter().map(|(t, p)| json!({
                        "timestamp": t.timestamp(),
                        "price": p
                    })).collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    pub fn drawing_count(&self) -> usize {
        self.chart.drawings().drawings.len()
    }

    pub fn clear_chart_drawings(&mut self) -> usize {
        let ids: Vec<usize> = self
            .chart
            .drawings()
            .drawings
            .iter()
            .filter(|d| !d.locked)
            .map(|d| d.id)
            .collect();
        let count = ids.len();
        if !ids.is_empty() {
            self.chart.drawings_mut().delete_drawings(&ids);
        }
        count
    }

    pub fn export_drawings_json(&self) -> Result<String, String> {
        let storage = self.chart.save_drawings().map_err(|e| format!("{e:?}"))?;
        storage.to_json().map_err(|e| format!("{e:?}"))
    }

    pub fn import_drawings_json(&mut self, json: &str) -> Result<usize, String> {
        let skipped = self
            .chart
            .load_drawings(json)
            .map_err(|e| format!("{e:?}"))?;
        Ok(skipped.len())
    }

    pub fn set_markers(&mut self, markers: Vec<Marker>) {
        self.chart.set_markers(SeriesId::MAIN, markers);
    }

    pub fn set_price_lines(&mut self, lines: Vec<PriceLine>) {
        self.chart.set_price_lines(SeriesId::MAIN, lines);
    }

    pub fn set_replay_slice(&mut self, bars: &[Bar]) {
        self.replay_restore_state
            .get_or_insert((self.using_sample_data, self.feed_paused));
        if self.has_feed() {
            self.chart.set_feed_paused(true);
            self.feed_paused = true;
        }
        self.using_sample_data = false;
        self.chart.set_data(SeriesId::MAIN, bars.to_vec());
        self.chart.enable_tracking_mode();
    }

    pub fn restore_after_replay(&mut self, bars: Vec<Bar>) {
        self.chart.set_data(SeriesId::MAIN, bars);
        if let Some((sample, paused)) = self.replay_restore_state.take() {
            self.using_sample_data = sample;
            if self.has_feed() {
                self.chart.set_feed_paused(paused);
                self.feed_paused = paused;
            }
        }
        self.chart.enable_tracking_mode();
    }

    pub fn export_snapshot_png(
        &self,
        ctx: &egui::Context,
        save_dir: &Path,
    ) -> Result<PathBuf, String> {
        std::fs::create_dir_all(save_dir)
            .map_err(|e| format!("failed to create snapshot directory: {e}"))?;
        let png_bytes = self
            .chart
            .export_png(ctx, &ImageExportOptions::default())
            .map_err(|e| format!("chart PNG export failed: {e:?}"))?;
        let clean_sym: String = self
            .symbol
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let clean_tf: String = self
            .timeframe
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let path = save_dir.join(format!("{clean_sym}_{clean_tf}_{ts}.png"));
        std::fs::write(&path, &png_bytes)
            .map_err(|e| format!("failed to write PNG snapshot {}: {e}", path.display()))?;
        Ok(path)
    }
}

pub(crate) const THREE_MIN_SECS: NonZeroU64 = NonZeroU64::new(180).expect("180 is non-zero");
pub(crate) const TWO_HOUR_SECS: NonZeroU64 = NonZeroU64::new(7_200).expect("7200 is non-zero");

fn parse_hex_color(raw: &str) -> Option<egui::Color32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(egui::Color32::from_rgb(r, g, b))
    } else if hex.len() == 8 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
        Some(egui::Color32::from_rgba_unmultiplied(r, g, b, a))
    } else {
        None
    }
}

fn format_hex_color(c: egui::Color32) -> String {
    if c.a() == 255 {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c.r(), c.g(), c.b(), c.a())
    }
}

fn input_value_to_json(val: &InputValue) -> Value {
    match val {
        InputValue::Length(n) => json!(n),
        InputValue::Integer(n) => json!(n),
        InputValue::Number(n) => json!(n),
        InputValue::Choice(idx) => json!(idx),
        InputValue::Toggle(b) => json!(b),
        InputValue::Color(c) => json!(format_hex_color(*c)),
        InputValue::Timeframe(tf) => json!(tf.map(|t| t.as_str().into_owned())),
        InputValue::TimeOfDay(t) => json!(t.format("%H:%M").to_string()),
        InputValue::Symbol(s) | InputValue::Text(s) | InputValue::TimeZone(s) => json!(s),
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}

fn coerce_input_value(template: &InputValue, raw: &Value) -> Option<InputValue> {
    match template {
        InputValue::Length(_) => raw
            .as_u64()
            .or_else(|| raw.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .map(|n| InputValue::Length(n as usize)),
        InputValue::Integer(_) => raw
            .as_i64()
            .or_else(|| raw.as_f64().map(|f| f as i64))
            .map(|n| InputValue::Integer(n as i32)),
        InputValue::Number(_) => raw
            .as_f64()
            .filter(|f| f.is_finite())
            .map(InputValue::Number),
        InputValue::Choice(_) => raw
            .as_u64()
            .or_else(|| raw.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .map(|n| InputValue::Choice(n as usize)),
        InputValue::Toggle(_) => raw.as_bool().map(InputValue::Toggle),
        InputValue::Color(_) => raw
            .as_str()
            .and_then(parse_hex_color)
            .map(InputValue::Color),
        InputValue::Symbol(_) => raw.as_str().map(|s| InputValue::Symbol(s.to_string())),
        InputValue::TimeZone(_) => raw.as_str().map(|s| InputValue::TimeZone(s.to_string())),
        InputValue::Text(_) => raw.as_str().map(|s| InputValue::Text(s.to_string())),
        InputValue::TimeOfDay(_) => raw
            .as_str()
            .and_then(|s| chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").ok())
            .map(InputValue::TimeOfDay),
        InputValue::Timeframe(_) => {
            if raw.is_null() {
                Some(InputValue::Timeframe(None))
            } else {
                raw.as_str()
                    .and_then(|s| Timeframe::from_resolution(s.trim()))
                    .map(|tf| InputValue::Timeframe(Some(tf)))
            }
        }
        _ => None,
    }
}

/// Extracts all non-volume studies configured on `chart` into serializable [`StoredIndicator`] rows
/// for SQLite persistence and automatic synchronization onto F1 Monitor.
#[cfg(test)]
pub fn extract_stored_indicators(chart: &Chart, symbol: &str) -> Vec<StoredIndicator> {
    stored_indicators(
        chart.indicators().filter(|(_, study)| !study.is_volume()),
        symbol,
    )
}

fn stored_indicators<'a>(
    studies: impl Iterator<Item = (SeriesId, &'a dyn Indicator)>,
    symbol: &str,
) -> Vec<StoredIndicator> {
    let clean_sym = symbol.trim().to_ascii_uppercase();
    if clean_sym.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (idx, (_, study)) in studies.enumerate() {
        let template = StudyTemplate::from_study(study);
        let reg_name = study.registered_name().trim();
        let study_name = if reg_name.is_empty() {
            study.name().trim()
        } else {
            reg_name
        };
        if study_name.is_empty() {
            continue;
        }

        let mut params_map = serde_json::Map::new();
        for inp in study.inputs() {
            params_map.insert(inp.id, input_value_to_json(&inp.value));
        }
        let calc_params_json = Value::Object(params_map).to_string();

        let colors_hex: Vec<String> = study.colors().into_iter().map(format_hex_color).collect();
        let mut styles_obj = serde_json::Map::new();
        if let Some(first) = colors_hex.first() {
            styles_obj.insert("color".to_string(), json!(first));
        }
        if !colors_hex.is_empty() {
            styles_obj.insert("colors".to_string(), json!(colors_hex));
        }
        if let Ok(tpl_val) = serde_json::to_value(&template) {
            styles_obj.insert("template".to_string(), tpl_val);
        }

        let safe_id: String = study_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();

        out.push(StoredIndicator {
            id: format!("f2_{clean_sym}_{safe_id}_{idx}"),
            symbol: clean_sym.clone(),
            name: study_name.to_string(),
            pane_id: if study.is_overlay() {
                "main".to_string()
            } else {
                "sub".to_string()
            },
            calc_params_json,
            visible: study.is_visible(),
            styles_json: Some(Value::Object(styles_obj).to_string()),
        });
    }
    out
}

/// Applies persisted [`StoredIndicator`] rows onto `chart`.
/// When `include_hidden` is `false` (F1 Monitor), hidden rows are omitted so Monitor stays clean.
pub fn apply_stored_indicators_to_chart(
    chart: &mut Chart,
    stored: &[StoredIndicator],
    theme: &OrcaTheme,
    include_hidden: bool,
) {
    chart.config_mut().show_volume = true;
    let factory = IndicatorFactory::new();
    if !chart.indicators().any(|(_, s)| s.is_volume()) {
        let chart_theme = to_egui_charts_theme(theme);
        let mut volume = factory
            .create("Volume")
            .unwrap_or_else(|| Box::new(Volume::default()));
        volume.set_colors(vec![
            chart_theme.chart.volume_up(),
            chart_theme.chart.volume_down(),
        ]);
        chart.add_indicator(volume);
    }

    let existing_non_vol: Vec<SeriesId> = chart
        .indicators()
        .filter(|(_, s)| !s.is_volume())
        .map(|(id, _)| id)
        .collect();
    for id in existing_non_vol {
        let _ = chart.remove_series(id);
    }

    let catalog = factory.list();
    for item in stored {
        if !include_hidden && !item.visible {
            continue;
        }
        let trimmed = item.name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("volume") {
            continue;
        }

        let styles_val = item
            .styles_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok());

        if let Some(tpl_val) = styles_val.as_ref().and_then(|v| v.get("template")) {
            if let Ok(tpl) = serde_json::from_value::<StudyTemplate>(tpl_val.clone()) {
                if let Ok(mut study) = tpl.create_with(&factory) {
                    if !study.is_volume() {
                        study.set_visible(item.visible);
                        chart.add_indicator(study);
                        continue;
                    }
                }
            }
        }

        let Some(canonical_name) = catalog
            .iter()
            .find(|name| name.eq_ignore_ascii_case(trimmed))
            .cloned()
        else {
            continue;
        };
        let Some(mut study) = factory.create(&canonical_name) else {
            continue;
        };

        if let Ok(params_val) = serde_json::from_str::<Value>(&item.calc_params_json) {
            apply_stored_indicator_params(&mut *study, &params_val);
        }
        if let Some(sv) = styles_val.as_ref() {
            if let Some(arr) = sv.get("colors").and_then(Value::as_array) {
                let mut parsed_colors = Vec::new();
                for entry in arr {
                    if let Some(hex) = entry.as_str().and_then(parse_hex_color) {
                        parsed_colors.push(hex);
                    }
                }
                if !parsed_colors.is_empty() {
                    study.set_colors(parsed_colors);
                }
            } else if let Some(hex) = sv.get("color").and_then(Value::as_str) {
                if let Some(color) = parse_hex_color(hex) {
                    study.set_colors(vec![color]);
                }
            }
        }
        study.set_visible(item.visible);
        chart.add_indicator(study);
    }
}

fn apply_stored_indicator_params(study: &mut dyn Indicator, params_val: &Value) {
    let existing: Vec<(String, InputValue)> = study
        .inputs()
        .iter()
        .map(|inp| (inp.id.to_string(), inp.value.clone()))
        .collect();

    match params_val {
        Value::Array(arr) => {
            let numeric_slots: Vec<(String, InputValue)> = existing
                .into_iter()
                .filter(|(_, val)| {
                    matches!(
                        val,
                        InputValue::Length(_) | InputValue::Integer(_) | InputValue::Number(_)
                    )
                })
                .collect();
            for ((id, tpl), val) in numeric_slots.into_iter().zip(arr.iter()) {
                if let Some(coerced) = coerce_input_value(&tpl, val) {
                    let _ = study.set_input(&id, coerced);
                }
            }
        }
        Value::Object(map) => {
            for (id, tpl) in existing {
                if let Some(val) = map.get(&id) {
                    if let Some(coerced) = coerce_input_value(&tpl, val) {
                        let _ = study.set_input(&id, coerced);
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
fn build_ema_indicator(
    factory: &IndicatorFactory,
    period: usize,
    color: egui::Color32,
) -> Box<dyn Indicator> {
    let mut ema = factory
        .create("EMA")
        .unwrap_or_else(|| Box::new(EMA::new(period)));
    let _ = ema.set_input("period", InputValue::Length(period));
    ema.set_colors(vec![color]);
    ema
}

#[cfg(test)]
fn has_ema_period(chart: &Chart, period: usize) -> bool {
    chart
        .indicators()
        .any(|(_, study)| is_ema_period(study, period))
}

fn is_ema_period(study: &dyn Indicator, period: usize) -> bool {
    study.name() == "EMA"
        && study
            .inputs()
            .iter()
            .any(|input| input.id == "period" && input.value == InputValue::Length(period))
}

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

fn json_f64(row: &Value, key: &str) -> Option<f64> {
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

fn sample_candle_rows(symbol: &str, timeframe: &str, count: usize) -> Vec<Value> {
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

    #[test]
    fn monitor_quick_chart_attaches_ema20_and_ema50_indicators() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let pia = Arc::new(orca_core::PiaService::default());
        let feed = Arc::new(OrcaDatafeed::new(rt.handle().clone(), pia, Arc::new(|| {})));
        let mut theme = OrcaTheme::default();

        let mut panel = OrcaChartPanel::new_with_feed("BTCUSDT_PERP", "5", &theme, feed);
        assert!(panel.has_feed());
        assert!(!panel.is_sample_data());

        panel.enable_default_monitor_studies();
        // Calling twice must be idempotent without duplicating EMA or Volume studies.
        panel.enable_default_monitor_studies();

        assert!(panel.chart().config().show_volume);
        assert_eq!(
            panel
                .chart()
                .indicators()
                .filter(|(_, s)| s.is_volume())
                .count(),
            1
        );

        let emas: Vec<_> = panel
            .chart()
            .indicators()
            .filter(|(_, s)| s.name() == "EMA")
            .collect();
        assert_eq!(emas.len(), 2, "expected EMA20 and EMA50 overlays");
        assert!(emas.iter().all(|(_, s)| s.is_overlay()));
        assert!(emas.iter().any(|(_, s)| {
            s.line_names().first().map(String::as_str) == Some("EMA(20)")
                && s.colors().first() == Some(&theme.accent())
        }));
        assert!(emas.iter().any(|(_, s)| {
            s.line_names().first().map(String::as_str) == Some("EMA(50)")
                && s.colors().first() == Some(&theme.s1())
        }));

        panel.set_symbol_and_timeframe("ETHUSDT_PERP", "15");
        assert_eq!(panel.symbol(), "ETHUSDT_PERP");
        assert_eq!(panel.timeframe(), "15");
        assert_eq!(panel.chart().symbol(), "ETHUSDT_PERP");
        assert_eq!(panel.chart().timeframe(), Some(Timeframe::Min15));

        theme.set_preference(ThemePreference::Light);
        panel.set_theme(&theme);
        assert_eq!(panel.chart().config().background_color, theme.bg());
        assert!(panel
            .chart()
            .indicators()
            .any(|(_, s)| { is_ema_period(s, 20) && s.colors().first() == Some(&theme.accent()) }));
        assert!(panel
            .chart()
            .indicators()
            .any(|(_, s)| { is_ema_period(s, 50) && s.colors().first() == Some(&theme.s1()) }));

        // Verify attaching a feed to a sample-mode panel and rendering with studies succeeds.
        let pia2 = Arc::new(orca_core::PiaService::default());
        let feed2 = Arc::new(OrcaDatafeed::new(
            rt.handle().clone(),
            pia2,
            Arc::new(|| {}),
        ));
        let mut offline_panel = OrcaChartPanel::new("XAUUSD", "15", &theme);
        offline_panel.load_sample_bars();
        offline_panel.enable_default_monitor_studies();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 480.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            offline_panel.show(ui);
        })
        .drop_without_applying_deltas();
        assert!(!offline_panel.has_feed());
        offline_panel.attach_feed(feed2);
        assert!(offline_panel.has_feed());
        assert!(!offline_panel.is_sample_data());
        assert!(!offline_panel.is_feed_paused());
    }

    #[test]
    fn set_symbol_and_timeframe_while_feed_paused_preserves_sample_mode() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let pia = Arc::new(orca_core::PiaService::default());
        let feed = Arc::new(OrcaDatafeed::new(rt.handle().clone(), pia, Arc::new(|| {})));
        let theme = OrcaTheme::default();

        let mut panel = OrcaChartPanel::new_with_feed("BTCUSDT_PERP", "5", &theme, feed);
        assert!(panel.has_feed());
        assert!(!panel.is_feed_paused());
        assert!(!panel.is_sample_data());

        panel.load_sample_bars();
        assert!(panel.is_feed_paused());
        assert!(panel.is_sample_data());

        panel.set_symbol_and_timeframe("ETHUSDT_PERP", "15");
        assert_eq!(panel.symbol(), "ETHUSDT_PERP");
        assert_eq!(panel.timeframe(), "15");
        assert!(panel.is_feed_paused());
        assert!(panel.is_sample_data());

        panel.resume_feed();
        assert!(!panel.is_feed_paused());
        assert!(!panel.is_sample_data());

        panel.load_sample_bars();
        assert!(panel.is_feed_paused());
        assert!(panel.is_sample_data());

        panel.set_bars(&[json!({
            "time": 1_700_000_100,
            "open": 3_000.0,
            "high": 3_050.0,
            "low": 2_980.0,
            "close": 3_020.0,
            "volume": 12.0
        })]);
        assert!(!panel.is_feed_paused());
        assert!(!panel.is_sample_data());
    }

    #[test]
    fn chart_panel_supports_types_studies_drawings_persistence_markers_and_price_lines() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        panel.load_sample_bars();

        assert_eq!(panel.chart_type(), ChartType::Candles);
        panel.set_chart_type(ChartType::Heikin);
        assert_eq!(panel.chart_type(), ChartType::Heikin);

        let studies = OrcaChartPanel::available_studies();
        assert!(
            studies.len() > 50,
            "expected built-in study catalogue, got {}",
            studies.len()
        );
        let rsi_id = panel
            .add_study_by_name("RSI")
            .expect("RSI study should exist");
        assert!(panel
            .active_studies()
            .iter()
            .any(|(id, name)| *id == rsi_id && name == "RSI"));
        assert!(panel.remove_study(rsi_id));
        assert!(!panel.active_studies().iter().any(|(id, _)| *id == rsi_id));

        panel.set_drawing_tool(Some(DrawingToolType::TrendLine));
        assert_eq!(
            panel.active_drawing_tool(),
            Some(DrawingToolType::TrendLine)
        );
        panel.set_drawing_tool(None);
        assert_eq!(panel.active_drawing_tool(), None);

        let bar_time = panel.bars().last().expect("sample bars").time;
        panel
            .create_drawing(DrawingToolType::HorizontalLine, &[(bar_time, 95_000.0)])
            .expect("create_drawing should succeed");
        assert_eq!(panel.drawing_count(), 1);

        let exported = panel.export_drawings_json().expect("export drawings json");
        assert_eq!(panel.clear_chart_drawings(), 1);
        assert_eq!(panel.drawing_count(), 0);
        let _skipped = panel
            .import_drawings_json(&exported)
            .expect("import drawings json");
        assert_eq!(panel.drawing_count(), 1);

        panel.set_markers(vec![Marker::new(bar_time)]);
        panel.set_price_lines(vec![PriceLine::new(95_500.0, theme.accent())]);
    }

    #[test]
    fn monitor_readonly_mode_disables_watermark_and_overlays_and_locks_drawings() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        panel.load_sample_bars();
        assert!(!panel.chart().config().show_watermark);
        assert!(!panel.chart().config().show_ohlc_info);
        assert!(!panel.chart().config().show_realtime_btn);
        assert_eq!(
            panel.chart().config().navigation_buttons,
            NavigationButtons::Never
        );

        let bar_time = panel.bars().last().expect("sample bars").time;
        panel.set_monitor_readonly(false);
        assert!(panel.chart().config().show_ohlc_info);
        assert_eq!(
            panel.chart().config().navigation_buttons,
            NavigationButtons::OnHover
        );

        panel
            .create_drawing(DrawingToolType::HorizontalLine, &[(bar_time, 95_000.0)])
            .expect("create_drawing");
        panel.set_drawing_tool(Some(DrawingToolType::TrendLine));
        assert!(!panel.chart().drawings().drawings[0].locked);

        panel.set_monitor_readonly(true);
        assert!(panel.active_drawing_tool().is_none());
        assert!(panel.chart().drawings().drawings[0].locked);

        panel.set_monitor_readonly(false);
        assert!(!panel.chart().drawings().drawings[0].locked);
    }

    #[test]
    fn sync_indicators_from_stored_loads_visible_f2_studies_and_clears_when_empty() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        assert!(panel.non_volume_study_badges().is_empty());

        let stored = vec![
            StoredIndicator {
                id: "ind-ema".to_string(),
                symbol: "BTCUSDT_PERP".to_string(),
                name: "EMA".to_string(),
                pane_id: "main".to_string(),
                calc_params_json: "[21]".to_string(),
                visible: true,
                styles_json: Some(r##"{"color":"#ffaa00"}"##.to_string()),
            },
            StoredIndicator {
                id: "ind-hidden".to_string(),
                symbol: "BTCUSDT_PERP".to_string(),
                name: "RSI".to_string(),
                pane_id: "sub".to_string(),
                calc_params_json: "[14]".to_string(),
                visible: false,
                styles_json: None,
            },
        ];
        panel.sync_indicators_from_stored(&stored);
        let badges = panel.non_volume_study_badges();
        assert_eq!(badges.len(), 1);
        assert_eq!(badges[0].0, "EMA(21)");

        panel.sync_indicators_from_stored(&[]);
        assert!(panel.non_volume_study_badges().is_empty());
    }

    #[test]
    fn extract_and_sync_indicators_roundtrip_preserves_params_and_colors() {
        let theme = OrcaTheme::default();
        let mut f2_chart = ChartBuilder::new()
            .with_symbol("BTCUSDT_PERP")
            .with_timeframe(Timeframe::Min5)
            .with_theme(to_egui_charts_theme(&theme))
            .build();
        f2_chart.set_data(
            SeriesId::MAIN,
            sample_bars_for_symbol("BTCUSDT_PERP", "5", 60),
        );

        let factory = IndicatorFactory::new();
        let mut ema = factory.create("EMA").expect("EMA");
        let _ = ema.set_input("period", InputValue::Length(34));
        let custom_color = egui::Color32::from_rgb(0x12, 0xab, 0xef);
        ema.set_colors(vec![custom_color]);
        f2_chart.add_indicator(ema);

        let mut bb = factory.create("BB").expect("Bollinger Bands (BB)");
        let _ = bb.set_input("period", InputValue::Length(14));
        let bb_colors = vec![
            egui::Color32::from_rgb(0xff, 0x00, 0x66),
            egui::Color32::from_rgb(0xff, 0x99, 0x00),
            egui::Color32::from_rgb(0x00, 0xcc, 0xff),
        ];
        bb.set_colors(bb_colors.clone());
        f2_chart.add_indicator(bb);

        let mut rsi = factory.create("RSI").expect("RSI");
        let _ = rsi.set_input("period", InputValue::Length(9));
        f2_chart.add_indicator(rsi);

        let mut hidden_sma = factory.create("SMA").expect("SMA");
        hidden_sma.set_visible(false);
        f2_chart.add_indicator(hidden_sma);

        let extracted = extract_stored_indicators(&f2_chart, "BTCUSDT_PERP");
        assert_eq!(extracted.len(), 4);
        assert!(extracted.iter().any(|s| s.name == "EMA" && s.visible));
        assert!(extracted.iter().any(|s| s.name == "BB" && s.visible));
        assert!(extracted.iter().any(|s| s.name == "RSI" && s.visible));
        assert!(extracted.iter().any(|s| s.name == "SMA" && !s.visible));

        let mut f1_panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        f1_panel.sync_indicators_from_stored(&extracted);
        let badges = f1_panel.non_volume_study_badges();
        assert_eq!(
            badges.len(),
            3,
            "hidden study must be omitted on F1 Monitor"
        );
        assert!(badges
            .iter()
            .any(|(name, col)| name == "EMA(34)" && *col == custom_color));

        let bb_on_f1 = f1_panel
            .chart()
            .indicators()
            .find(|(_, s)| {
                s.registered_name() == "BB" || s.name() == "BB" || s.name().contains("Bollinger")
            })
            .map(|(_, s)| s)
            .expect("Bollinger Bands (BB) synced to F1");
        assert_eq!(&bb_on_f1.colors()[..3], bb_colors.as_slice());
    }

    #[test]
    fn alpha_preset_studies_are_user_removable_and_persist_dismissal() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        panel.load_sample_bars();
        panel.set_alpha_workspace(true);

        let before = panel.removable_studies(&[]);
        assert_eq!(before.len(), 4);
        assert!(before.iter().all(|(_, _, is_preset)| *is_preset));

        let (rsi_id, rsi_name, _) = before
            .iter()
            .find(|(_, name, _)| name == "RSI")
            .cloned()
            .expect("RSI preset present");
        assert!(panel.remove_study(rsi_id));
        assert_eq!(panel.removable_studies(&[]).len(), 3);
        assert!(panel
            .dismissed_alpha_preset_studies()
            .contains(&rsi_name));

        // Re-syncing from DB keeps the dismissed preset removed
        panel.sync_indicators_from_stored(&[]);
        assert_eq!(panel.removable_studies(&[]).len(), 3);

        // Restoring presets brings all 4 back
        panel.restore_alpha_preset_studies();
        assert_eq!(panel.removable_studies(&[]).len(), 4);
        assert!(panel.dismissed_alpha_preset_studies().is_empty());
    }

    #[test]
    fn create_styled_drawing_and_clear_ai_drawings_preserve_user_drawings() {
        let theme = OrcaTheme::default();
        let mut panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        panel.load_sample_bars();
        let bars = panel.bars().to_vec();
        let t1 = bars[bars.len() - 20].time;
        let t2 = bars[bars.len() - 2].time;

        panel
            .create_drawing(DrawingToolType::HorizontalLine, &[(t1, 95_000.0)])
            .expect("manual user drawing");
        panel
            .create_styled_drawing(
                DrawingToolType::TrendLine,
                &[(t1, 94_000.0), (t2, 96_000.0)],
                Some([56, 189, 248, 255]),
                None,
                Some(LineStyle::Dashed),
                Some(1.5),
                Some("AI Trend".to_string()),
                Some("AI Trend".to_string()),
                Some(AI_DRAWING_GROUP.to_string()),
            )
            .expect("AI drawing");
        assert_eq!(panel.drawing_count(), 2);

        let cleared = panel.clear_ai_drawings();
        assert_eq!(cleared, 1);
        assert_eq!(panel.drawing_count(), 1);
    }
}
