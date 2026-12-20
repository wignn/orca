pub mod analytics;
mod calendar;
mod correlation;
mod regime;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};
use orca_core::market_ipc::MarketTick;
use orca_core::Database;
use serde_json::Value;

use self::analytics::{
    build_offline_sample_series, compute_correlation_matrix, compute_market_sessions,
    compute_normalized_returns, resolve_macro_symbol, short_symbol_label, CorrelationHorizon,
    MacroBasketPreset, MacroSeries,
};
use self::calendar::render_calendar_desk_card;
use self::correlation::{
    correlation_matrix_card_height, render_correlation_matrix_card,
    render_relative_performance_card,
};
use self::regime::render_regime_strip;
use crate::charts::parse_candle_row;
use crate::theme::OrcaTheme;
use crate::views::monitor::feeds::CalendarPanelFilter;
use crate::views::monitor::models::{
    FearGreedView, MacroCalendarItem, UsLiquidityView, WatchlistRow,
};

const FETCH_DEDUP_WINDOW: Duration = Duration::from_secs(20);
const MIN_READY_BARS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroDeskAction {
    OpenSymbolInAlpha(String),
    LoadBasketIntoAlphaQuad(Vec<String>),
    FetchSeries(Vec<(String, String)>),
    RefreshAll,
    RefreshCalendar,
}

pub struct MacroDeskInputs<'a> {
    pub theme: &'a OrcaTheme,
    pub catalog: &'a [String],
    pub ticks: &'a HashMap<String, MarketTick>,
    pub calendar: &'a [MacroCalendarItem],
    pub us_liquidity: Option<&'a UsLiquidityView>,
    pub us_liquidity_error: Option<&'a str>,
    pub treasury_row: Option<&'a WatchlistRow>,
    pub fear_greed: Option<&'a FearGreedView>,
    pub fear_greed_error: Option<&'a str>,
    pub offline_preview: bool,
}

#[derive(Debug, Default)]
pub struct MacroDeskState {
    pub preset: MacroBasketPreset,
    pub horizon: CorrelationHorizon,
    series_cache: HashMap<(String, String), Vec<(i64, f64)>>,
    in_flight: HashMap<(String, String), Instant>,
    pub hidden_symbols: HashSet<String>,
    pub selected_pair: Option<(String, String)>,
    pub calendar_filter: CalendarPanelFilter,
    pub calendar_query: String,
}

fn cache_key(symbol: &str, timeframe: &str) -> (String, String) {
    (symbol.trim().to_ascii_uppercase(), timeframe.trim().to_string())
}

fn parse_points_from_json(bars: &[Value]) -> Vec<(i64, f64)> {
    let mut pts: Vec<(i64, f64)> = bars
        .iter()
        .filter_map(parse_candle_row)
        .filter(|bar| bar.close.is_finite() && bar.close > 0.0)
        .map(|bar| (bar.time.timestamp(), bar.close))
        .collect();
    pts.sort_by_key(|(ts, _)| *ts);
    pts.dedup_by_key(|(ts, _)| *ts);
    pts
}

impl MacroDeskState {
    pub fn resolved_basket_symbols(&self, catalog: &[String]) -> Vec<String> {
        self.preset
            .canonical_symbols()
            .iter()
            .map(|alias| resolve_macro_symbol(alias, catalog))
            .collect()
    }

    pub fn hydrate_from_db(&mut self, db: &Database, catalog: &[String]) {
        let tf = self.horizon.timeframe();
        for sym in self.resolved_basket_symbols(catalog) {
            let key = cache_key(&sym, tf);
            if self
                .series_cache
                .get(&key)
                .is_some_and(|pts| pts.len() >= MIN_READY_BARS)
            {
                continue;
            }
            if let Ok(Some(cached)) = db.load_candle_cache(&sym, tf) {
                let pts = parse_points_from_json(&cached.bars);
                if !pts.is_empty() {
                    self.series_cache.insert(key, pts);
                }
            }
        }
    }

    pub fn ingest_candles(&mut self, symbol: &str, timeframe: &str, bars: &[Value]) {
        let key = cache_key(symbol, timeframe);
        self.in_flight.remove(&key);
        let pts = parse_points_from_json(bars);
        if !pts.is_empty() {
            self.series_cache.insert(key, pts);
        }
    }

    pub fn missing_fetch_requests(
        &mut self,
        catalog: &[String],
        force: bool,
    ) -> Vec<(String, String)> {
        let now = Instant::now();
        self.in_flight
            .retain(|_, ts| now.saturating_duration_since(*ts) < FETCH_DEDUP_WINDOW);

        let tf = self.horizon.timeframe();
        let mut reqs = Vec::new();
        for sym in self.resolved_basket_symbols(catalog) {
            let key = cache_key(&sym, tf);
            let needs_fetch = force
                || self
                    .series_cache
                    .get(&key)
                    .is_none_or(|pts| pts.len() < MIN_READY_BARS);
            if !needs_fetch {
                continue;
            }
            if !force && self.in_flight.contains_key(&key) {
                continue;
            }
            self.in_flight.insert(key.clone(), now);
            reqs.push((sym, tf.to_string()));
        }
        reqs
    }

    pub fn build_series(
        &self,
        catalog: &[String],
        ticks: &HashMap<String, MarketTick>,
        offline_preview: bool,
    ) -> Vec<MacroSeries> {
        let tf = self.horizon.timeframe();
        let bucket_secs = self.horizon.bucket_secs();
        let max_pts = self.horizon.max_points();

        self.resolved_basket_symbols(catalog)
            .into_iter()
            .map(|sym| {
                let key = cache_key(&sym, tf);
                let mut points = if offline_preview {
                    self.series_cache
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| build_offline_sample_series(&sym, tf, max_pts))
                } else {
                    self.series_cache.get(&key).cloned().unwrap_or_default()
                };

                if let Some(tick) = ticks.get(&sym).or_else(|| {
                    ticks
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&sym))
                        .map(|(_, v)| v)
                }) {
                    if tick.p.is_finite() && tick.p > 0.0 && !points.is_empty() {
                        let tick_secs = if tick.t > 1_000_000_000_000 {
                            tick.t / 1_000
                        } else {
                            tick.t
                        };
                        let tick_bucket = tick_secs - tick_secs.rem_euclid(bucket_secs);
                        if let Some((last_ts, last_price)) = points.last_mut() {
                            let last_bucket = *last_ts - last_ts.rem_euclid(bucket_secs);
                            if tick_bucket == last_bucket {
                                *last_price = tick.p;
                            } else if tick_bucket > last_bucket {
                                points.push((tick_bucket, tick.p));
                            }
                        }
                    }
                }

                let short_label = short_symbol_label(&sym);
                MacroSeries {
                    symbol: sym,
                    short_label,
                    points,
                }
            })
            .collect()
    }
}

pub fn render_macro_desk_view(
    ui: &mut egui::Ui,
    state: &mut MacroDeskState,
    inputs: MacroDeskInputs<'_>,
) -> Vec<MacroDeskAction> {
    let mut actions = Vec::new();
    let theme = inputs.theme;
    let avail_w = ui.available_width().max(320.0);

    // Top control bar
    Frame::NONE
        .fill(theme.bar_2())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                ui.label(
                    RichText::new("MACRO & CORRELATION DESK")
                        .size(12.0)
                        .strong()
                        .color(theme.accent()),
                );
                ui.separator();

                let mut changed = false;
                for preset in MacroBasketPreset::ALL {
                    let active = state.preset == preset;
                    let btn = egui::Button::new(
                        RichText::new(preset.label())
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(if active {
                                theme.on_accent()
                            } else {
                                theme.text_2()
                            }),
                    )
                    .fill(if active {
                        theme.accent()
                    } else {
                        theme.bar()
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if active { theme.accent() } else { theme.line() },
                    ))
                    .corner_radius(CornerRadius::same(2));
                    if ui.add(btn).clicked() && !active {
                        state.preset = preset;
                        state.selected_pair = None;
                        state.hidden_symbols.clear();
                        changed = true;
                    }
                }

                ui.separator();
                for horizon in CorrelationHorizon::ALL {
                    let active = state.horizon == horizon;
                    let btn = egui::Button::new(
                        RichText::new(horizon.label())
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(if active {
                                theme.accent()
                            } else {
                                theme.muted()
                            }),
                    )
                    .fill(if active {
                        theme.sel()
                    } else {
                        theme.bar()
                    })
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(2));
                    if ui.add(btn).clicked() && !active {
                        state.horizon = horizon;
                        changed = true;
                    }
                }

                if changed {
                    let reqs = state.missing_fetch_requests(inputs.catalog, false);
                    actions.push(MacroDeskAction::FetchSeries(reqs));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let refresh_btn = egui::Button::new(
                        RichText::new("REFRESH")
                            .size(9.5)
                            .monospace()
                            .color(theme.text_2()),
                    )
                    .fill(theme.bar())
                    .stroke(Stroke::new(1.0, theme.line()))
                    .corner_radius(CornerRadius::same(2));
                    if ui.add(refresh_btn).clicked() {
                        actions.push(MacroDeskAction::RefreshAll);
                    }

                    let quad_btn = egui::Button::new(
                        RichText::new("LOAD 2x2 IN ALPHA")
                            .size(9.5)
                            .strong()
                            .monospace()
                            .color(theme.on_accent()),
                    )
                    .fill(theme.accent())
                    .stroke(Stroke::new(1.0, theme.accent()))
                    .corner_radius(CornerRadius::same(2));
                    if ui
                        .add(quad_btn)
                        .on_hover_text("Load top 4 basket symbols into F2 Alpha 2x2 grid")
                        .clicked()
                    {
                        let syms: Vec<String> = state
                            .resolved_basket_symbols(inputs.catalog)
                            .into_iter()
                            .take(4)
                            .collect();
                        actions.push(MacroDeskAction::LoadBasketIntoAlphaQuad(syms));
                    }
                });
            });
        });

    ui.add_space(6.0);

    let series = state.build_series(inputs.catalog, inputs.ticks, inputs.offline_preview);
    let loaded_count = series
        .iter()
        .filter(|s| s.points.len() >= MIN_READY_BARS)
        .count();
    let total_count = series.len();
    let matrix = compute_correlation_matrix(&series, state.horizon.bucket_secs());
    let normalized =
        compute_normalized_returns(&series, state.horizon.max_points(), state.horizon.bucket_secs());
    let sessions = compute_market_sessions(Utc::now());

    let fit_w = ui.available_width().max(320.0);
    let fit_h = ui.available_height().max(300.0);
    let gap = 8.0_f32;
    let regime_h = 104.0_f32;
    let matrix_h = correlation_matrix_card_height(matrix.labels.len(), state.selected_pair.is_some());

    if fit_w >= 980.0 && fit_h >= 520.0 {
        let content_w = fit_w.floor();
        render_regime_strip(
            ui,
            theme,
            content_w,
            regime_h,
            inputs.us_liquidity,
            inputs.us_liquidity_error,
            inputs.treasury_row,
            inputs.fear_greed,
            inputs.fear_greed_error,
            &sessions,
        );
        ui.add_space(gap);

        let body_h = (ui.available_height()).max(400.0);
        let left_w = ((content_w - gap) * 0.55).floor().max(420.0);
        let right_w = (content_w - gap - left_w).floor().max(320.0);
        let perf_h = (body_h - matrix_h - gap).max(170.0);
        let right_h = (matrix_h + gap + perf_h).min(body_h).max(body_h);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, right_h),
                Layout::top_down(Align::Min),
                |ui| {
                    render_correlation_matrix_card(
                        ui,
                        theme,
                        &matrix,
                        &mut state.selected_pair,
                        state.horizon.label(),
                        loaded_count,
                        total_count,
                        inputs.offline_preview,
                        left_w,
                        matrix_h,
                        &mut actions,
                    );
                    ui.add_space(gap);
                    render_relative_performance_card(
                        ui,
                        theme,
                        &normalized,
                        &mut state.hidden_symbols,
                        state.horizon.label(),
                        inputs.offline_preview,
                        left_w,
                        perf_h,
                    );
                },
            );
            render_calendar_desk_card(
                ui,
                theme,
                inputs.calendar,
                &mut state.calendar_filter,
                &mut state.calendar_query,
                right_w,
                right_h,
                &mut actions,
            );
        });
    } else {
        egui::ScrollArea::vertical()
            .id_salt("orca_macro_desk_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let content_w = (ui.available_width() - 8.0).max(300.0);
                render_regime_strip(
                    ui,
                    theme,
                    content_w,
                    regime_h,
                    inputs.us_liquidity,
                    inputs.us_liquidity_error,
                    inputs.treasury_row,
                    inputs.fear_greed,
                    inputs.fear_greed_error,
                    &sessions,
                );
                ui.add_space(gap);
                render_correlation_matrix_card(
                    ui,
                    theme,
                    &matrix,
                    &mut state.selected_pair,
                    state.horizon.label(),
                    loaded_count,
                    total_count,
                    inputs.offline_preview,
                    content_w,
                    matrix_h,
                    &mut actions,
                );
                ui.add_space(gap);
                render_relative_performance_card(
                    ui,
                    theme,
                    &normalized,
                    &mut state.hidden_symbols,
                    state.horizon.label(),
                    inputs.offline_preview,
                    content_w,
                    240.0,
                );
                ui.add_space(gap);
                render_calendar_desk_card(
                    ui,
                    theme,
                    inputs.calendar,
                    &mut state.calendar_filter,
                    &mut state.calendar_query,
                    content_w,
                    380.0,
                    &mut actions,
                );
            });
    }

    let _ = avail_w;
    actions
}
