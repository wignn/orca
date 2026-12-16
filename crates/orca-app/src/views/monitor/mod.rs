pub mod feeds;
pub mod models;
pub mod orderbook;
pub mod watchlist;

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};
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
use self::models::{
    apply_tick_to_row, decode_calendar_items, decode_fear_greed, decode_news_items,
    decode_orderbook, decode_prices_rows, decode_us_liquidity, row_from_treasury, FearGreedView,
    MacroCalendarItem, NewsWireItem, OrderBookView, TradeTapeEntry, UsLiquidityView, WatchlistRow,
};
use self::orderbook::{render_orderbook_panel, render_trade_tape_panel};
use self::watchlist::{render_market_movers_panel, render_watchlist_panel, WatchlistTab};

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
    pub movers_category: String,
    pub watchlist_rows: Vec<WatchlistRow>,
    pub treasury_row: Option<WatchlistRow>,
    pub orderbook: Option<OrderBookView>,
    pub orderbook_error: Option<String>,
    pub trade_tape: VecDeque<TradeTapeEntry>,
    pub news: Vec<NewsWireItem>,
    pub news_filter: NewsPanelFilter,
    pub news_syncing: bool,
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
            movers_category: "ALL".to_string(),
            watchlist_rows: Vec::new(),
            treasury_row: None,
            orderbook: None,
            orderbook_error: None,
            trade_tape: VecDeque::with_capacity(MAX_TRADE_TAPE_ENTRIES),
            news: Vec::new(),
            news_filter: NewsPanelFilter::default(),
            news_syncing: false,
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
        self.poll_timers.mark_orderbook_stale();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: &OrcaTheme,
        chart_panel: &mut OrcaChartPanel,
        ticks: &HashMap<String, MarketTick>,
        active_symbol: &str,
        active_tf: &str,
        ws_connected: bool,
        tick_msg_count: u64,
        candles_summary: Option<&str>,
    ) -> Vec<MonitorAction> {
        let mut actions = Vec::new();
        let now_ms = Utc::now().timestamp_millis();

        egui::ScrollArea::vertical()
            .id_salt("f1_monitor_workspace_scroll")
            .show(ui, |ui| {
                let avail_w = ui.available_width().max(1020.0);
                let gap = 8.0;
                let usable_w = (avail_w - gap * 2.0).max(960.0);
                let left_w = (usable_w * 0.24).floor().max(220.0);
                let center_w = (usable_w * 0.48).floor().max(380.0);
                let right_w = (usable_w - left_w - center_w).max(240.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;

                    // Left: Watchlist + Cross-Asset + US10Y yield
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 460.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            if let Some(sym) = render_watchlist_panel(
                                ui,
                                theme,
                                &mut self.watchlist_tab,
                                &self.watchlist_rows,
                                self.treasury_row.as_ref(),
                                ticks,
                                active_symbol,
                                ws_connected,
                            ) {
                                actions.push(MonitorAction::SelectSymbol(sym));
                            }
                        },
                    );

                    // Center: Quick Chart (OrcaDatafeed + EMA20/EMA50 + Volume + TF + Detach)
                    ui.allocate_ui_with_layout(
                        egui::vec2(center_w, 460.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            render_quick_chart_panel(
                                ui,
                                theme,
                                chart_panel,
                                ticks,
                                active_symbol,
                                active_tf,
                                ws_connected,
                                candles_summary,
                                &mut actions,
                            );
                        },
                    );

                    // Right: News Wire + LiveTV stacked
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, 460.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            if let Some(news_action) = render_news_wire_panel(
                                ui,
                                theme,
                                &self.news,
                                active_symbol,
                                &mut self.news_filter,
                                self.news_syncing,
                            ) {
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
                            ui.add_space(6.0);
                            self.live_tv.show(ui, theme);
                        },
                    );
                });

                ui.add_space(8.0);

                // Bottom row: Orderbook/Depth/Tape · Calendar/Movers · Fear&Greed/US Liquidity
                ui.columns(3, |cols| {
                    cols[0].vertical(|ui| {
                        render_orderbook_panel(
                            ui,
                            theme,
                            self.orderbook.as_ref(),
                            self.orderbook_error.as_deref(),
                        );
                        ui.add_space(6.0);
                        render_trade_tape_panel(
                            ui,
                            theme,
                            &self.trade_tape,
                            active_symbol,
                            tick_msg_count,
                        );
                    });

                    cols[1].vertical(|ui| {
                        if render_macro_calendar_panel(
                            ui,
                            theme,
                            &self.calendar,
                            &mut self.calendar_filter,
                            now_ms,
                        ) {
                            actions.push(MonitorAction::RefreshCalendar);
                        }
                        ui.add_space(6.0);
                        if let Some(sym) = render_market_movers_panel(
                            ui,
                            theme,
                            &self.watchlist_rows,
                            &mut self.movers_category,
                            now_ms,
                        ) {
                            actions.push(MonitorAction::SelectSymbol(sym));
                        }
                    });

                    cols[2].vertical(|ui| {
                        render_fear_greed_panel(
                            ui,
                            theme,
                            self.fear_greed.as_ref(),
                            self.fear_greed_error.as_deref(),
                        );
                        ui.add_space(6.0);
                        render_us_liquidity_panel(
                            ui,
                            theme,
                            self.us_liquidity.as_ref(),
                            self.us_liquidity_error.as_deref(),
                        );
                    });
                });
            });

        actions
    }
}

#[allow(clippy::too_many_arguments)]
fn render_quick_chart_panel(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    chart_panel: &mut OrcaChartPanel,
    ticks: &HashMap<String, MarketTick>,
    active_symbol: &str,
    active_tf: &str,
    ws_connected: bool,
    candles_summary: Option<&str>,
    actions: &mut Vec<MonitorAction>,
) {
    Frame::NONE
        .fill(theme.panel())
        .stroke(Stroke::new(1.0, theme.line()))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let status_badge = if chart_panel.is_sample_data() {
                "SAMPLE · EMA20/50 · VOL"
            } else if ws_connected {
                "LIVE · EMA20/50 · VOL"
            } else {
                "HISTORY · EMA20/50 · VOL"
            };
            render_section_header(
                ui,
                theme,
                "CHART",
                &format!(
                    "QUICK CHART · {} ({})",
                    chart_panel.symbol(),
                    chart_panel.timeframe()
                ),
                Some(status_badge),
            );
            ui.add_space(5.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (label, tf_val) in
                    [("1M", "1"), ("5M", "5"), ("15M", "15"), ("1H", "60"), ("4H", "240")]
                {
                    if render_filter_chip(ui, theme, label, active_tf == tf_val).clicked() {
                        actions.push(MonitorAction::SelectTimeframe(tf_val.to_string()));
                    }
                }

                let detach_btn = egui::Button::new(
                    RichText::new("DETACH")
                        .size(10.0)
                        .strong()
                        .monospace()
                        .color(theme.text()),
                )
                .fill(theme.bar())
                .stroke(Stroke::new(1.0, theme.line()))
                .corner_radius(CornerRadius::same(2));
                if ui.add(detach_btn).clicked() {
                    actions.push(MonitorAction::DetachChart {
                        symbol: active_symbol.to_string(),
                        timeframe: active_tf.to_string(),
                    });
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(tick) = ticks.get(active_symbol) {
                        let color = if tick.d > 0 {
                            theme.up()
                        } else if tick.d < 0 {
                            theme.down()
                        } else {
                            theme.text()
                        };
                        ui.label(
                            RichText::new(format!("LAST {}", format_price(tick.p)))
                                .size(12.0)
                                .strong()
                                .monospace()
                                .color(color),
                        );
                    }
                    if let Some(summary) = candles_summary {
                        ui.label(
                            RichText::new(summary)
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                    }
                });
            });

            ui.add_space(5.0);
            ui.allocate_ui(egui::vec2(ui.available_width().max(320.0), 385.0), |ui| {
                chart_panel.show(ui);
            });
        });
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

pub(crate) fn render_section_header(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    code: &str,
    title: &str,
    right: Option<&str>,
) {
    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                Frame::NONE
                    .fill(theme.code_bg())
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(code)
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.amber()),
                        );
                    });
                ui.label(
                    RichText::new(title)
                        .size(11.5)
                        .strong()
                        .color(theme.text()),
                );
                if let Some(right_text) = right {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(right_text)
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                    });
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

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
