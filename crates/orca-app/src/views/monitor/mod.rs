pub mod feeds;
pub mod heatmap;
pub mod models;
pub mod orderbook;
pub mod pulse;
pub mod thumbs;
pub mod watchlist;

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::{Align, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke};
use orca_core::{market_ipc::MarketTick, treasury::TreasuryQuote, RepaintHook};
use serde_json::Value;

use crate::charts::OrcaChartPanel;
use crate::media::live_tv::LiveTvPlayer;
use crate::shell::{format_price, ViewId};
use crate::theme::OrcaTheme;

use self::feeds::{
    render_fear_greed_panel, render_macro_calendar_panel, render_news_wire_panel,
    render_us_liquidity_panel, CalendarPanelFilter, NewsPanelAction, NewsPanelFilter,
};
use self::heatmap::{render_market_map_panel, HeatmapPanelAction, HeatmapUniverse};
use self::models::{
    apply_tick_to_row, decode_calendar_items, decode_fear_greed, decode_news_items,
    decode_orderbook, decode_prices_rows, decode_us_liquidity, row_from_treasury, FearGreedView,
    MacroCalendarItem, NewsWireItem, OrderBookView, TradeTapeEntry, UsLiquidityView, WatchlistRow,
};
use self::orderbook::{render_orderbook_panel, render_trade_tape_panel};
use self::pulse::{push_tick_pulse_point, render_tick_pulse_panel, TickPulsePoint};
use self::thumbs::NewsThumbCache;
use self::watchlist::{
    render_market_breadth_panel, render_market_movers_panel, render_watchlist_panel,
    WatchlistPanelAction, WatchlistTab,
};

const MAX_TRADE_TAPE_ENTRIES: usize = 120;
const PRICES_DISCONNECTED_INTERVAL: Duration = Duration::from_secs(5);
const PRICES_CONNECTED_INTERVAL: Duration = Duration::from_secs(30);
const ORDERBOOK_INTERVAL: Duration = Duration::from_secs(3);
const NEWS_INTERVAL: Duration = Duration::from_secs(60);
const CALENDAR_INTERVAL: Duration = Duration::from_secs(300);
const US_LIQUIDITY_INTERVAL: Duration = Duration::from_secs(21_600);
const US_LIQUIDITY_RETRY_INTERVAL: Duration = Duration::from_secs(900);
const FEAR_GREED_INTERVAL: Duration = Duration::from_secs(300);
const TREASURY_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorAction {
    SelectSymbol(String),
    SelectTimeframe(String),
    RefreshNews,
    RefreshCalendar,
    OpenArticleUrl(String),
    DetachChart { symbol: String, timeframe: String },
    OpenUniverse,
    OpenHeatmap,
    FetchNewsThumbnails(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorGridLayout {
    pub total_w: f32,
    pub gap: f32,
    pub col_widths: [f32; 4],
    pub row1_h: f32,
    pub row2_h: f32,
    pub lower_col_w: f32,
    pub lower_span2_w: f32,
    pub lower_row1_h: f32,
    pub lower_row2_h: f32,
}

/// Computes pixel dimensions matching `src/globals.css:222-279` and `src/components/monitor-layout.css:2-106`.
pub fn compute_monitor_grid(avail_w: f32) -> MonitorGridLayout {
    let gap = 6.0_f32;
    let total_w = avail_w.max(960.0);
    let upper_track_w = (total_w - gap * 3.0).max(800.0);
    let unit = upper_track_w / 4.90;
    let c0 = (unit * 1.05).floor().max(190.0);
    let c1 = (unit * 1.55).floor().max(260.0);
    let c2 = (unit * 1.25).floor().max(220.0);
    let c3 = (upper_track_w - c0 - c1 - c2).max(190.0);

    let (row1_h, row2_h) = if avail_w > 1440.0 {
        (460.0, 300.0)
    } else if avail_w > 1200.0 {
        (390.0, 265.0)
    } else {
        (340.0, 240.0)
    };

    let lower_col_w = ((total_w - gap * 3.0) / 4.0).floor().max(200.0);
    let lower_span2_w = (total_w - lower_col_w * 2.0 - gap * 2.0).max(400.0);
    let (lower_row1_h, lower_row2_h) = if avail_w >= 1600.0 {
        (300.0, 280.0)
    } else {
        (280.0, 260.0)
    };

    MonitorGridLayout {
        total_w,
        gap,
        col_widths: [c0, c1, c2, c3],
        row1_h,
        row2_h,
        lower_col_w,
        lower_span2_w,
        lower_row1_h,
        lower_row2_h,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonitorPollDue {
    pub prices: bool,
    pub orderbook: bool,
    pub news: bool,
    pub calendar: bool,
    pub us_liquidity: bool,
    pub fear_greed: bool,
    pub treasury: bool,
}

impl MonitorPollDue {
    pub fn any(&self) -> bool {
        self.prices
            || self.orderbook
            || self.news
            || self.calendar
            || self.us_liquidity
            || self.fear_greed
            || self.treasury
    }
}

#[derive(Debug, Default)]
pub struct MonitorPollTimers {
    last_prices: Option<Instant>,
    last_orderbook: Option<Instant>,
    last_news: Option<Instant>,
    last_calendar: Option<Instant>,
    last_us_liquidity: Option<Instant>,
    last_fear_greed: Option<Instant>,
    last_treasury: Option<Instant>,
    pub us_liquidity_had_error: bool,
}

fn is_elapsed(last: Option<Instant>, now: Instant, interval: Duration) -> bool {
    match last {
        None => true,
        Some(prev) => now.saturating_duration_since(prev) >= interval,
    }
}

impl MonitorPollTimers {
    pub fn due_feeds(
        &self,
        now: Instant,
        active_view: ViewId,
        ws_connected: bool,
    ) -> MonitorPollDue {
        let is_monitor = active_view == ViewId::Monitor;
        let is_news_active = is_monitor || active_view == ViewId::News;

        let prices_interval = if ws_connected {
            PRICES_CONNECTED_INTERVAL
        } else {
            PRICES_DISCONNECTED_INTERVAL
        };
        let liquidity_interval = if self.us_liquidity_had_error {
            US_LIQUIDITY_RETRY_INTERVAL
        } else {
            US_LIQUIDITY_INTERVAL
        };

        MonitorPollDue {
            prices: is_elapsed(self.last_prices, now, prices_interval),
            orderbook: is_monitor && is_elapsed(self.last_orderbook, now, ORDERBOOK_INTERVAL),
            news: is_news_active && is_elapsed(self.last_news, now, NEWS_INTERVAL),
            calendar: is_monitor && is_elapsed(self.last_calendar, now, CALENDAR_INTERVAL),
            us_liquidity: is_monitor && is_elapsed(self.last_us_liquidity, now, liquidity_interval),
            fear_greed: is_monitor && is_elapsed(self.last_fear_greed, now, FEAR_GREED_INTERVAL),
            treasury: is_monitor && is_elapsed(self.last_treasury, now, TREASURY_INTERVAL),
        }
    }

    pub fn mark_dispatched(&mut self, due: &MonitorPollDue, now: Instant) {
        if due.prices {
            self.last_prices = Some(now);
        }
        if due.orderbook {
            self.last_orderbook = Some(now);
        }
        if due.news {
            self.last_news = Some(now);
        }
        if due.calendar {
            self.last_calendar = Some(now);
        }
        if due.us_liquidity {
            self.last_us_liquidity = Some(now);
        }
        if due.fear_greed {
            self.last_fear_greed = Some(now);
        }
        if due.treasury {
            self.last_treasury = Some(now);
        }
    }

    pub fn mark_orderbook_stale(&mut self) {
        self.last_orderbook = None;
    }

    pub fn mark_news_dispatched(&mut self, now: Instant) {
        self.last_news = Some(now);
    }

    pub fn mark_calendar_dispatched(&mut self, now: Instant) {
        self.last_calendar = Some(now);
    }

    pub fn set_us_liquidity_error(&mut self, had_error: bool) {
        self.us_liquidity_had_error = had_error;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

pub struct MonitorState {
    pub watchlist_tab: WatchlistTab,
    pub heatmap_universe: HeatmapUniverse,
    pub movers_category: String,
    pub watchlist_rows: Vec<WatchlistRow>,
    pub treasury_row: Option<WatchlistRow>,
    pub orderbook: Option<OrderBookView>,
    pub orderbook_error: Option<String>,
    pub trade_tape: VecDeque<TradeTapeEntry>,
    pub tick_pulse: VecDeque<TickPulsePoint>,
    pub news: Vec<NewsWireItem>,
    pub news_filter: NewsPanelFilter,
    pub news_syncing: bool,
    pub news_thumbs: NewsThumbCache,
    pub calendar: Vec<MacroCalendarItem>,
    pub calendar_filter: CalendarPanelFilter,
    pub us_liquidity: Option<UsLiquidityView>,
    pub us_liquidity_error: Option<String>,
    pub fear_greed: Option<FearGreedView>,
    pub fear_greed_error: Option<String>,
    pub live_tv: LiveTvPlayer,
    pub poll_timers: MonitorPollTimers,
}

impl MonitorState {
    pub fn new(repaint: RepaintHook) -> Self {
        Self {
            watchlist_tab: WatchlistTab::Watchlist,
            heatmap_universe: HeatmapUniverse::UsTech,
            movers_category: "ALL".to_string(),
            watchlist_rows: Vec::new(),
            treasury_row: None,
            orderbook: None,
            orderbook_error: None,
            trade_tape: VecDeque::with_capacity(MAX_TRADE_TAPE_ENTRIES),
            tick_pulse: VecDeque::with_capacity(240),
            news: Vec::new(),
            news_filter: NewsPanelFilter::default(),
            news_syncing: false,
            news_thumbs: NewsThumbCache::new(),
            calendar: Vec::new(),
            calendar_filter: CalendarPanelFilter::default(),
            us_liquidity: None,
            us_liquidity_error: None,
            fear_greed: None,
            fear_greed_error: None,
            live_tv: LiveTvPlayer::new(repaint),
            poll_timers: MonitorPollTimers::default(),
        }
    }

    pub fn on_prices_loaded(&mut self, payload: &Value) {
        if payload.get("error").is_some()
            && payload
                .get("items")
                .or_else(|| payload.get("data"))
                .or_else(|| payload.get("prices"))
                .is_none()
        {
            return;
        }
        self.watchlist_rows = decode_prices_rows(payload);
    }

    pub fn on_orderbook_loaded(&mut self, symbol: &str, active_symbol: &str, payload: &Value) {
        if !symbol.trim().eq_ignore_ascii_case(active_symbol) {
            return;
        }
        if let Some(err) = payload.get("error").and_then(Value::as_str) {
            self.orderbook_error = Some(err.to_string());
            return;
        }
        match decode_orderbook(payload) {
            Ok(mut book) => {
                if book.symbol.is_empty() {
                    book.symbol = active_symbol.trim().to_ascii_uppercase();
                }
                self.orderbook = Some(book);
                self.orderbook_error = None;
            }
            Err(err) => {
                self.orderbook_error = Some(err);
            }
        }
    }

    pub fn on_news_loaded(&mut self, payload: &Value) {
        self.news_syncing = false;
        if payload.get("error").is_some()
            && payload
                .get("items")
                .or_else(|| payload.get("articles"))
                .or_else(|| payload.get("data"))
                .is_none()
        {
            return;
        }
        self.news = decode_news_items(payload);
    }

    pub fn on_calendar_loaded(&mut self, payload: &Value) {
        if payload.get("error").is_some() {
            return;
        }
        if let Ok(items) = decode_calendar_items(payload) {
            self.calendar = items;
        }
    }

    pub fn on_us_liquidity_loaded(&mut self, payload: &Value) {
        if let Some(err) = payload.get("error").and_then(Value::as_str) {
            self.us_liquidity_error = Some(err.to_string());
            self.poll_timers.set_us_liquidity_error(true);
            return;
        }
        match decode_us_liquidity(payload) {
            Ok(view) => {
                self.us_liquidity = Some(view);
                self.us_liquidity_error = None;
                self.poll_timers.set_us_liquidity_error(false);
            }
            Err(err) => {
                self.us_liquidity_error = Some(err);
                self.poll_timers.set_us_liquidity_error(true);
            }
        }
    }

    pub fn on_fear_greed_loaded(&mut self, payload: &Value) {
        if let Some(err) = payload.get("error").and_then(Value::as_str) {
            self.fear_greed_error = Some(err.to_string());
            return;
        }
        match decode_fear_greed(payload) {
            Ok(view) => {
                self.fear_greed = Some(view);
                self.fear_greed_error = None;
            }
            Err(err) => {
                self.fear_greed_error = Some(err);
            }
        }
    }

    pub fn on_treasury_loaded(&mut self, quote: &TreasuryQuote) {
        if let Some(row) = row_from_treasury(quote) {
            self.treasury_row = Some(row);
        }
    }

    pub fn on_tick(&mut self, tick: &MarketTick, active_symbol: &str) {
        let sym = tick.s.trim();
        if sym.is_empty() {
            return;
        }
        if let Some(row) = self
            .watchlist_rows
            .iter_mut()
            .find(|r| r.symbol.eq_ignore_ascii_case(sym))
        {
            apply_tick_to_row(row, tick);
        }
        if sym.eq_ignore_ascii_case(active_symbol) {
            push_tick_pulse_point(&mut self.tick_pulse, tick.p, Utc::now().timestamp_millis());
            if let Some(entry) = TradeTapeEntry::from_tick(tick) {
                if self.trade_tape.len() >= MAX_TRADE_TAPE_ENTRIES {
                    self.trade_tape.pop_back();
                }
                self.trade_tape.push_front(entry);
            }
        }
    }

    pub fn on_symbol_changed(&mut self, _new_symbol: &str) {
        self.orderbook = None;
        self.orderbook_error = None;
        self.trade_tape.clear();
        self.tick_pulse.clear();
        self.poll_timers.mark_orderbook_stale();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: &OrcaTheme,
        chart_panel: &mut OrcaChartPanel,
        ticks: &HashMap<String, MarketTick>,
        available_symbols: &[String],
        active_symbol: &str,
        active_tf: &str,
        ws_connected: bool,
        tick_msg_count: u64,
        candles_summary: Option<&str>,
    ) -> Vec<MonitorAction> {
        let mut actions = Vec::new();
        let now_ms = Utc::now().timestamp_millis();
        self.news_thumbs.poll_uploads(ui.ctx());

        egui::ScrollArea::both()
            .id_salt("f1_monitor_workspace_scroll")
            .show(ui, |ui| {
                let grid = compute_monitor_grid(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                // Row 1: MON (col 0) | CHART (cols 1+2) | NEWS (col 3)
                let chart_w = grid.col_widths[1] + grid.gap + grid.col_widths[2];
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = grid.gap;

                    if let Some(w_act) = render_watchlist_panel(
                        ui,
                        theme,
                        &mut self.watchlist_tab,
                        &self.watchlist_rows,
                        self.treasury_row.as_ref(),
                        ticks,
                        active_symbol,
                        ws_connected,
                        grid.col_widths[0],
                        grid.row1_h,
                    ) {
                        match w_act {
                            WatchlistPanelAction::SelectSymbol(sym) => {
                                actions.push(MonitorAction::SelectSymbol(sym));
                            }
                            WatchlistPanelAction::OpenUniverse => {
                                actions.push(MonitorAction::OpenUniverse);
                            }
                        }
                    }

                    render_quick_chart_panel(
                        ui,
                        theme,
                        chart_panel,
                        ticks,
                        available_symbols,
                        active_symbol,
                        active_tf,
                        candles_summary,
                        chart_w,
                        grid.row1_h,
                        &mut actions,
                    );

                    let (news_action, missing_thumbs) = render_news_wire_panel(
                        ui,
                        theme,
                        &self.news,
                        active_symbol,
                        &mut self.news_filter,
                        self.news_syncing,
                        &mut self.news_thumbs,
                        grid.col_widths[3],
                        grid.row1_h,
                    );
                    if !missing_thumbs.is_empty() {
                        actions.push(MonitorAction::FetchNewsThumbnails(missing_thumbs));
                    }
                    if let Some(news_action) = news_action {
                        match news_action {
                            NewsPanelAction::Sync => {
                                self.news_syncing = true;
                                actions.push(MonitorAction::RefreshNews);
                            }
                            NewsPanelAction::OpenArticle(item) => {
                                if !item.url.trim().is_empty() {
                                    actions.push(MonitorAction::OpenArticleUrl(item.url));
                                }
                            }
                        }
                    }
                });

                ui.add_space(grid.gap);

                // Row 2: TV (col 0) | TAPE (col 1) | IMAP (col 2) | BOOK (col 3)
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = grid.gap;

                    self.live_tv.show(ui, theme, grid.col_widths[0], grid.row2_h);

                    render_trade_tape_panel(
                        ui,
                        theme,
                        &self.trade_tape,
                        active_symbol,
                        tick_msg_count,
                        grid.col_widths[1],
                        grid.row2_h,
                    );

                    if let Some(map_act) = render_market_map_panel(
                        ui,
                        theme,
                        &mut self.heatmap_universe,
                        &self.watchlist_rows,
                        ticks,
                        active_symbol,
                        grid.col_widths[2],
                        grid.row2_h,
                    ) {
                        match map_act {
                            HeatmapPanelAction::SelectSymbol(sym) => {
                                actions.push(MonitorAction::SelectSymbol(sym));
                            }
                            HeatmapPanelAction::OpenFullHeatmap => {
                                actions.push(MonitorAction::OpenHeatmap);
                            }
                        }
                    }

                    render_orderbook_panel(
                        ui,
                        theme,
                        self.orderbook.as_ref(),
                        self.orderbook_error.as_deref(),
                        grid.col_widths[3],
                        grid.row2_h,
                    );
                });

                ui.add_space(grid.gap);

                // Row 3 (lower desk top): FGI (col 0) | TICK (col 1) | ECON (cols 2+3)
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = grid.gap;

                    render_fear_greed_panel(
                        ui,
                        theme,
                        self.fear_greed.as_ref(),
                        self.fear_greed_error.as_deref(),
                        grid.lower_col_w,
                        grid.lower_row1_h,
                    );

                    render_tick_pulse_panel(
                        ui,
                        theme,
                        &self.tick_pulse,
                        active_symbol,
                        ws_connected,
                        now_ms,
                        grid.lower_col_w,
                        grid.lower_row1_h,
                    );

                    if render_macro_calendar_panel(
                        ui,
                        theme,
                        &self.calendar,
                        &mut self.calendar_filter,
                        now_ms,
                        grid.lower_span2_w,
                        grid.lower_row1_h,
                    ) {
                        actions.push(MonitorAction::RefreshCalendar);
                    }
                });

                ui.add_space(grid.gap);

                // Row 4 (lower desk bottom): MOVE (cols 0+1) | BRDT (col 2) | LIQ (col 3)
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = grid.gap;

                    if let Some(sym) = render_market_movers_panel(
                        ui,
                        theme,
                        &self.watchlist_rows,
                        &mut self.movers_category,
                        now_ms,
                        grid.lower_span2_w,
                        grid.lower_row2_h,
                    ) {
                        actions.push(MonitorAction::SelectSymbol(sym));
                    }

                    render_market_breadth_panel(
                        ui,
                        theme,
                        &self.watchlist_rows,
                        &self.movers_category,
                        now_ms,
                        grid.lower_col_w,
                        grid.lower_row2_h,
                    );

                    render_us_liquidity_panel(
                        ui,
                        theme,
                        self.us_liquidity.as_ref(),
                        self.us_liquidity_error.as_deref(),
                        grid.lower_col_w,
                        grid.lower_row2_h,
                    );
                });
            });

        actions
    }
}

fn resolve_quick_symbols(available: &[String]) -> Vec<(String, &'static str)> {
    let defs = [
        ("BTCUSDT", "BTC"),
        ("ETHUSDT", "ETH"),
        ("SOLUSDT", "SOL"),
        ("XAUUSD", "GOLD"),
    ];
    let mut out = Vec::with_capacity(defs.len());
    for (bare, label) in defs {
        if let Some(exact) = available.iter().find(|s| s.eq_ignore_ascii_case(bare)) {
            out.push((exact.clone(), label));
        } else {
            let perp = format!("{bare}_PERP");
            if let Some(found_perp) = available.iter().find(|s| s.eq_ignore_ascii_case(&perp)) {
                out.push((found_perp.clone(), label));
            } else {
                out.push((bare.to_string(), label));
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_quick_chart_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    chart_panel: &mut OrcaChartPanel,
    ticks: &HashMap<String, MarketTick>,
    available_symbols: &[String],
    active_symbol: &str,
    active_tf: &str,
    candles_summary: Option<&str>,
    width: f32,
    height: f32,
    actions: &mut Vec<MonitorAction>,
) {
    let quick_syms = resolve_quick_symbols(available_symbols);
    let mut ctx = (chart_panel, actions);

    render_monitor_panel(
        ui,
        theme,
        width,
        height,
        "CHART",
        true,
        true,
        24.0,
        &mut ctx,
        |ui, (_, actions)| {
            // Segmented quick symbols + UNIV button matching ChartHeader.tsx:484-503
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (sym, label) in &quick_syms {
                    let active = sym.eq_ignore_ascii_case(active_symbol);
                    let btn = egui::Button::new(
                        RichText::new(*label)
                            .size(10.0)
                            .strong()
                            .monospace()
                            .color(if active { theme.on_amber() } else { theme.muted() }),
                    )
                    .fill(if active { theme.amber() } else { theme.panel() })
                    .stroke(Stroke::new(
                        1.0,
                        if active { theme.amber() } else { theme.line() },
                    ))
                    .corner_radius(CornerRadius::ZERO);
                    if ui.add(btn).on_hover_text(format!("Switch chart to {sym}")).clicked() {
                        actions.push(MonitorAction::SelectSymbol(sym.clone()));
                    }
                }
                let univ_btn = egui::Button::new(
                    RichText::new("v UNIV")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.text_2()),
                )
                .fill(theme.bar())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::ZERO);
                if ui.add(univ_btn).clicked() {
                    actions.push(MonitorAction::OpenUniverse);
                }
            });

            // Segmented timeframes: 1M, 5M, 15M, 1H, 4H
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (label, tf_val) in
                    [("1M", "1"), ("5M", "5"), ("15M", "15"), ("1H", "60"), ("4H", "240")]
                {
                    let active = active_tf == tf_val;
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .size(10.0)
                            .strong()
                            .monospace()
                            .color(if active { theme.on_amber() } else { theme.muted() }),
                    )
                    .fill(if active { theme.amber() } else { theme.panel() })
                    .stroke(Stroke::new(
                        1.0,
                        if active { theme.amber() } else { theme.line() },
                    ))
                    .corner_radius(CornerRadius::ZERO);
                    if ui.add(btn).clicked() {
                        actions.push(MonitorAction::SelectTimeframe(tf_val.to_string()));
                    }
                }
            });

            // Inline EMA20 & EMA50 legend
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for (color, lbl) in [(theme.amber(), "EMA20"), (theme.s1(), "EMA50")] {
                    let (sw, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().line_segment(
                        [Pos2::new(sw.left(), sw.center().y), Pos2::new(sw.right(), sw.center().y)],
                        Stroke::new(2.0, color),
                    );
                    ui.label(RichText::new(lbl).size(10.0).monospace().color(theme.muted()));
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if width >= 680.0 {
                    ui.label(
                        RichText::new("L2 REALTIME")
                            .size(9.5)
                            .monospace()
                            .color(theme.muted()),
                    );
                }
                let detach_btn = egui::Button::new(
                    RichText::new("DETACH")
                        .size(9.5)
                        .strong()
                        .monospace()
                        .color(theme.amber()),
                )
                .fill(theme.panel())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(2));
                if ui.add(detach_btn).clicked() {
                    actions.push(MonitorAction::DetachChart {
                        symbol: active_symbol.to_string(),
                        timeframe: active_tf.to_string(),
                    });
                }
            });
        },
        |ui, (chart_panel, _), body_h| {
            let strip_h = 18.0;
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.set_min_height(strip_h - 4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if let Some(last_bar) = chart_panel.bars().last() {
                            for (lbl, val) in [
                                ("O", format_price(last_bar.open)),
                                ("H", format_price(last_bar.high)),
                                ("L", format_price(last_bar.low)),
                                ("C", format_price(last_bar.close)),
                            ] {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    ui.label(RichText::new(lbl).size(10.0).strong().monospace().color(theme.amber_dim()));
                                    ui.label(RichText::new(val).size(10.0).monospace().color(theme.text_2()));
                                });
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                ui.label(RichText::new("V").size(10.0).strong().monospace().color(theme.amber_dim()));
                                ui.label(RichText::new(format!("{:.0}", last_bar.volume)).size(10.0).monospace().color(theme.text_2()));
                            });
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(tick) = ticks.get(active_symbol) {
                                let col = if tick.d > 0 {
                                    theme.up()
                                } else if tick.d < 0 {
                                    theme.down()
                                } else {
                                    theme.text()
                                };
                                ui.label(
                                    RichText::new(format!("LAST {}", format_price(tick.p)))
                                        .size(10.5)
                                        .strong()
                                        .monospace()
                                        .color(col),
                                );
                            }
                            if let Some(summary) = candles_summary {
                                ui.label(
                                    RichText::new(summary)
                                        .size(9.5)
                                        .monospace()
                                        .color(theme.muted()),
                                );
                            }
                        });
                    });
                });

            let chart_h = (body_h - strip_h - 2.0).max(160.0);
            ui.allocate_ui(
                egui::vec2(ui.available_width().max(260.0), chart_h),
                |ui| {
                    chart_panel.show(ui);
                },
            );
        },
    );
}

pub(crate) fn render_filter_chip(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    label: &str,
    active: bool,
) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(10.0)
            .strong()
            .monospace()
            .color(if active {
                theme.on_amber()
            } else {
                theme.text_2()
            }),
    )
    .fill(if active { theme.amber() } else { theme.bar() })
    .stroke(Stroke::new(
        1.0,
        if active { theme.amber() } else { theme.line() },
    ))
    .corner_radius(CornerRadius::same(2));
    ui.add(btn)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_monitor_panel<S, H, B>(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    width: f32,
    height: f32,
    code: &str,
    is_primary: bool,
    top_amber_accent: bool,
    header_height: f32,
    state: &mut S,
    add_header: impl FnOnce(&mut egui::Ui, &mut S) -> H,
    add_body: impl FnOnce(&mut egui::Ui, &mut S, f32) -> B,
) -> (H, B) {
    let w = width.max(80.0);
    let h = height.max(header_height + 24.0);
    let accent_h = if top_amber_accent { 2.0 } else { 0.0 };
    let body_h = (h - header_height - accent_h - 2.0).max(20.0);

    ui.allocate_ui_with_layout(egui::vec2(w, h), Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(egui::vec2(w, h));
        ui.set_max_size(egui::vec2(w, h));

        Frame::NONE
            .fill(theme.panel())
            .stroke(Stroke::new(1.0, theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_min_size(egui::vec2(w, h));
                ui.set_max_size(egui::vec2(w, h));
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                if top_amber_accent {
                    let (accent_rect, _) = ui.allocate_exact_size(
                        egui::vec2(w, accent_h),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(accent_rect, CornerRadius::ZERO, theme.amber());
                }

                // Flush panel header (.ph)
                let (hdr_rect, _) = ui.allocate_exact_size(
                    egui::vec2(w, header_height),
                    Sense::hover(),
                );
                let hdr_bg = if is_primary { theme.bar() } else { theme.bar_2() };
                ui.painter().rect_filled(hdr_rect, CornerRadius::ZERO, hdr_bg);
                ui.painter().line_segment(
                    [
                        Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
                        Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
                    ],
                    Stroke::new(1.0, theme.line()),
                );

                // Left flush .code block matching globals.css:198
                let code_galley = ui.painter().layout_no_wrap(
                    code.to_string(),
                    egui::FontId::monospace(10.5),
                    theme.amber(),
                );
                let code_w = (code_galley.size().x + 14.0).max(40.0);
                let code_rect = Rect::from_min_size(hdr_rect.min, egui::vec2(code_w, header_height));
                ui.painter()
                    .rect_filled(code_rect, CornerRadius::ZERO, theme.code_bg());
                ui.painter().line_segment(
                    [
                        Pos2::new(code_rect.right(), code_rect.top()),
                        Pos2::new(code_rect.right(), code_rect.bottom()),
                    ],
                    Stroke::new(1.0, theme.line()),
                );
                ui.painter().galley(
                    Pos2::new(
                        code_rect.center().x - code_galley.size().x * 0.5,
                        code_rect.center().y - code_galley.size().y * 0.5,
                    ),
                    code_galley,
                    theme.amber(),
                );

                let inner_hdr_rect = Rect::from_min_max(
                    Pos2::new(code_rect.right() + 6.0, hdr_rect.top()),
                    Pos2::new((hdr_rect.right() - 6.0).max(code_rect.right() + 10.0), hdr_rect.bottom()),
                );
                let hdr_out = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(inner_hdr_rect), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            add_header(ui, state)
                        })
                        .inner
                    })
                    .inner;

                // Body region constrained to remaining exact height
                let body_out = ui
                    .allocate_ui_with_layout(
                        egui::vec2(w, body_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_size(egui::vec2(w, body_h));
                            ui.set_max_size(egui::vec2(w, body_h));
                            ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                            add_body(ui, state, body_h)
                        },
                    )
                    .inner;
                (hdr_out, body_out)
            })
            .inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_grid_geometry_matches_legacy_tauri_proportions() {
        let g1440 = compute_monitor_grid(1420.0);
        assert_eq!(g1440.row1_h, 390.0);
        assert_eq!(g1440.row2_h, 265.0);
        assert_eq!(g1440.lower_row1_h, 280.0);
        assert_eq!(g1440.lower_row2_h, 260.0);
        let row1_sum = g1440.col_widths.iter().sum::<f32>() + g1440.gap * 3.0;
        let lower_r1_sum = g1440.lower_col_w * 2.0 + g1440.lower_span2_w + g1440.gap * 2.0;
        assert!((row1_sum - g1440.total_w).abs() < 1e-3);
        assert!((lower_r1_sum - g1440.total_w).abs() < 1e-3);

        let g1680 = compute_monitor_grid(1680.0);
        assert_eq!(g1680.row1_h, 460.0);
        assert_eq!(g1680.row2_h, 300.0);
        assert_eq!(g1680.lower_row1_h, 300.0);
        assert_eq!(g1680.lower_row2_h, 280.0);
    }

    #[test]
    fn monitor_poll_scheduler_pauses_f1_only_feeds_when_hidden() {
        let mut timers = MonitorPollTimers::default();
        let t0 = Instant::now();

        let hidden = timers.due_feeds(t0, ViewId::GlobalMap, false);
        assert!(hidden.prices);
        assert!(!hidden.orderbook);
        assert!(!hidden.news);
        assert!(!hidden.calendar);
        assert!(!hidden.us_liquidity);
        assert!(!hidden.fear_greed);
        assert!(!hidden.treasury);

        let news_view = timers.due_feeds(t0, ViewId::News, false);
        assert!(news_view.news);
        assert!(!news_view.orderbook);

        let active = timers.due_feeds(t0, ViewId::Monitor, false);
        assert!(active.prices);
        assert!(active.orderbook);
        assert!(active.news);
        assert!(active.calendar);
        assert!(active.us_liquidity);
        assert!(active.fear_greed);
        assert!(active.treasury);

        timers.mark_dispatched(&active, t0);
        let immediate_next = timers.due_feeds(t0 + Duration::from_secs(1), ViewId::Monitor, true);
        assert!(!immediate_next.prices);
        assert!(!immediate_next.orderbook);

        let after_3s = timers.due_feeds(t0 + Duration::from_secs(3), ViewId::Monitor, true);
        assert!(after_3s.orderbook);
        assert!(!after_3s.prices);
        assert!(!after_3s.calendar);
        assert!(!after_3s.us_liquidity);

        let after_900s = timers.due_feeds(t0 + Duration::from_secs(900), ViewId::Monitor, true);
        assert!(!after_900s.us_liquidity);
        timers.set_us_liquidity_error(true);
        let after_900s_err =
            timers.due_feeds(t0 + Duration::from_secs(900), ViewId::Monitor, true);
        assert!(after_900s_err.us_liquidity);
    }
}
