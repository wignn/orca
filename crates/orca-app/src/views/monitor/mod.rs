pub mod feeds;
pub mod heatmap;
pub mod logos;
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
use crate::views::watchlist_groups::WatchlistGroupsState;

use self::feeds::{
    render_fear_greed_panel, render_macro_calendar_panel, render_news_wire_panel,
    render_us_liquidity_panel, CalendarPanelFilter, NewsPanelAction, NewsPanelFilter,
};
use self::heatmap::{render_market_map_panel, HeatmapPanelAction, HeatmapUniverse};
use self::logos::SymbolLogoCache;
use self::models::{
    apply_tick_to_row, decode_calendar_items, decode_fear_greed, decode_news_items,
    decode_orderbook, decode_prices_rows, decode_social_posts, decode_us_liquidity,
    has_news_items_array, row_from_treasury, FearGreedView, MacroCalendarItem, NewsWireItem,
    OrderBookView, SocialPostItem, TradeTapeEntry, UsLiquidityView, WatchlistRow,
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
const NEWS_RETRY_INTERVAL: Duration = Duration::from_secs(10);
const SOCIAL_INTERVAL: Duration = Duration::from_secs(60);
const SOCIAL_RETRY_INTERVAL: Duration = Duration::from_secs(15);
const CALENDAR_INTERVAL: Duration = Duration::from_secs(300);
const US_LIQUIDITY_INTERVAL: Duration = Duration::from_secs(21_600);
const US_LIQUIDITY_RETRY_INTERVAL: Duration = Duration::from_secs(900);
const FEAR_GREED_INTERVAL: Duration = Duration::from_secs(300);
const TREASURY_INTERVAL: Duration = Duration::from_secs(30);
pub const DAILY_CHANGE_BASIS: &str = "Cached hourly baseline (approx.)";
const DAILY_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const DAILY_CACHE_RETRY_TTL: Duration = Duration::from_secs(5 * 60);
const DAILY_CACHE_MAX_SYMBOLS: usize = 500;
const MACRO_BENCHMARK_SYMBOLS: &[&str] = &["DXY", "FH_SPX500", "XTIUSD", "XAUUSD", "FH_NAS100"];

#[derive(Debug, Clone)]
pub struct DailyChangeCacheEntry {
    pub baseline_close: Option<f64>,
    pub spark_closes: Vec<f64>,
    pub fetched_at: Instant,
    pub ok: bool,
}

fn apply_daily_cache_to_row(
    row: &mut WatchlistRow,
    cache: &HashMap<String, DailyChangeCacheEntry>,
) {
    let key = row.symbol.trim().to_ascii_uppercase();
    let Some(entry) = cache.get(&key) else {
        return;
    };
    if row.spark.len() < 2 && entry.spark_closes.len() >= 2 {
        row.spark = entry.spark_closes.clone();
    }
    if row.pct_24h.is_none() || row.change_basis.as_deref() == Some(DAILY_CHANGE_BASIS) {
        if let Some(base) = entry.baseline_close {
            if let Some(pct) = orca_core::daily_change::pct_change_from_baseline(row.last, base) {
                row.pct_24h = Some(pct);
                row.change_basis = Some(DAILY_CHANGE_BASIS.to_string());
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum MonitorAction {
    SelectSymbol(String),
    SelectTimeframe(String),
    RefreshNews,
    RefreshCalendar,
    OpenArticle(NewsWireItem),
    DetachChart { symbol: String, timeframe: String },
    OpenUniverse,
    OpenHeatmap,
    WatchlistGroupsChanged,
    FetchNewsThumbnails(Vec<String>),
    FetchSymbolLogos(Vec<String>),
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
    let total_w = avail_w.floor().max(320.0);
    let upper_track_w = (total_w - gap * 3.0).max(240.0);
    let unit = upper_track_w / 4.90;
    let c0 = (unit * 1.05).floor().max(1.0);
    let c1 = (unit * 1.55).floor().max(1.0);
    let c2 = (unit * 1.25).floor().max(1.0);
    let c3 = (upper_track_w - c0 - c1 - c2).max(1.0);

    let (row1_h, row2_h) = if avail_w > 1440.0 {
        (460.0, 300.0)
    } else if avail_w > 1200.0 {
        (390.0, 265.0)
    } else {
        (340.0, 240.0)
    };

    let lower_col_w = ((total_w - gap * 3.0) / 4.0).floor().max(1.0);
    let lower_span2_w = (total_w - lower_col_w * 2.0 - gap * 2.0).max(1.0);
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
    pub social: bool,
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
            || self.social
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
    last_social: Option<Instant>,
    last_calendar: Option<Instant>,
    last_us_liquidity: Option<Instant>,
    last_fear_greed: Option<Instant>,
    last_treasury: Option<Instant>,
    pub news_had_error: bool,
    pub social_had_error: bool,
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
        let is_macro_active = is_monitor || active_view == ViewId::Macro;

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

        let news_interval = if self.news_had_error {
            NEWS_RETRY_INTERVAL
        } else {
            NEWS_INTERVAL
        };
        let social_interval = if self.social_had_error {
            SOCIAL_RETRY_INTERVAL
        } else {
            SOCIAL_INTERVAL
        };

        MonitorPollDue {
            prices: is_elapsed(self.last_prices, now, prices_interval),
            orderbook: is_monitor && is_elapsed(self.last_orderbook, now, ORDERBOOK_INTERVAL),
            news: is_news_active && is_elapsed(self.last_news, now, news_interval),
            social: active_view == ViewId::News
                && is_elapsed(self.last_social, now, social_interval),
            calendar: is_macro_active && is_elapsed(self.last_calendar, now, CALENDAR_INTERVAL),
            us_liquidity: is_macro_active
                && is_elapsed(self.last_us_liquidity, now, liquidity_interval),
            fear_greed: is_macro_active
                && is_elapsed(self.last_fear_greed, now, FEAR_GREED_INTERVAL),
            treasury: is_macro_active && is_elapsed(self.last_treasury, now, TREASURY_INTERVAL),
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
        if due.social {
            self.last_social = Some(now);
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

    pub fn mark_social_dispatched(&mut self, now: Instant) {
        self.last_social = Some(now);
    }

    pub fn mark_calendar_dispatched(&mut self, now: Instant) {
        self.last_calendar = Some(now);
    }

    pub fn mark_macro_stale(&mut self) {
        self.last_calendar = None;
        self.last_us_liquidity = None;
        self.last_fear_greed = None;
        self.last_treasury = None;
    }

    pub fn set_news_error(&mut self, had_error: bool) {
        self.news_had_error = had_error;
    }

    pub fn set_social_error(&mut self, had_error: bool) {
        self.social_had_error = had_error;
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
    pub watchlist_groups: WatchlistGroupsState,
    pub heatmap_universe: HeatmapUniverse,
    pub movers_category: String,
    pub watchlist_rows: Vec<WatchlistRow>,
    watchlist_index: HashMap<String, usize>,
    pub daily_cache: HashMap<String, DailyChangeCacheEntry>,
    pub treasury_row: Option<WatchlistRow>,
    pub orderbook: Option<OrderBookView>,
    pub orderbook_error: Option<String>,
    pub trade_tape: VecDeque<TradeTapeEntry>,
    pub tick_pulse: VecDeque<TickPulsePoint>,
    pub news: Vec<NewsWireItem>,
    pub news_filter: NewsPanelFilter,
    pub news_syncing: bool,
    pub news_error: Option<String>,
    pub social_posts: Vec<SocialPostItem>,
    pub social_syncing: bool,
    pub social_error: Option<String>,
    pub news_thumbs: NewsThumbCache,
    pub social_media: NewsThumbCache,
    pub symbol_logos: SymbolLogoCache,
    pub calendar: Vec<MacroCalendarItem>,
    pub calendar_filter: CalendarPanelFilter,
    pub us_liquidity: Option<UsLiquidityView>,
    pub us_liquidity_error: Option<String>,
    pub fear_greed: Option<FearGreedView>,
    pub fear_greed_error: Option<String>,
    pub live_tv: LiveTvPlayer,
    pub poll_timers: MonitorPollTimers,
    #[cfg(test)]
    pub last_workspace_scroll_y: f32,
}

impl MonitorState {
    pub fn new(repaint: RepaintHook) -> Self {
        Self {
            watchlist_tab: WatchlistTab::Watchlist,
            watchlist_groups: WatchlistGroupsState::default(),
            heatmap_universe: HeatmapUniverse::UsTech,
            movers_category: "ALL".to_string(),
            watchlist_rows: Vec::new(),
            watchlist_index: HashMap::new(),
            daily_cache: HashMap::new(),
            treasury_row: None,
            orderbook: None,
            orderbook_error: None,
            trade_tape: VecDeque::with_capacity(MAX_TRADE_TAPE_ENTRIES),
            tick_pulse: VecDeque::with_capacity(240),
            news: Vec::new(),
            news_filter: NewsPanelFilter::default(),
            news_syncing: false,
            news_error: None,
            social_posts: Vec::new(),
            social_syncing: false,
            social_error: None,
            news_thumbs: NewsThumbCache::new(),
            social_media: NewsThumbCache::with_prefix("social-media", 64, 6),
            symbol_logos: SymbolLogoCache::new(),
            calendar: Vec::new(),
            calendar_filter: CalendarPanelFilter::default(),
            us_liquidity: None,
            us_liquidity_error: None,
            fear_greed: None,
            fear_greed_error: None,
            live_tv: LiveTvPlayer::new(repaint),
            poll_timers: MonitorPollTimers::default(),
            #[cfg(test)]
            last_workspace_scroll_y: 0.0,
        }
    }

    fn rebuild_watchlist_index(&mut self) {
        self.watchlist_index.clear();
        for (idx, row) in self.watchlist_rows.iter().enumerate() {
            let key = row.symbol.trim().to_ascii_uppercase();
            if !key.is_empty() {
                self.watchlist_index.entry(key).or_insert(idx);
            }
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
        let existing_by_sym: HashMap<String, &WatchlistRow> = self
            .watchlist_rows
            .iter()
            .filter_map(|r| {
                let key = r.symbol.trim().to_ascii_uppercase();
                (!key.is_empty()).then_some((key, r))
            })
            .collect();
        let mut rows = decode_prices_rows(payload);
        for row in &mut rows {
            apply_daily_cache_to_row(row, &self.daily_cache);
            let key = row.symbol.trim().to_ascii_uppercase();
            if let Some(prev) = existing_by_sym.get(&key) {
                let prev_is_newer = !prev.stale
                    && match (prev.received_at_ms, row.received_at_ms) {
                        (Some(p), Some(r)) => p > r,
                        (Some(_), None) => true,
                        _ => false,
                    };
                if prev_is_newer {
                    row.last = prev.last;
                    if prev.bid.is_some() {
                        row.bid = prev.bid;
                    }
                    if prev.ask.is_some() {
                        row.ask = prev.ask;
                    }
                    if prev.pct_24h.is_some() {
                        row.pct_24h = prev.pct_24h;
                        row.change_basis = prev.change_basis.clone();
                    }
                    if row.spark.len() < 2 && prev.spark.len() >= 2 {
                        row.spark = prev.spark.clone();
                    }
                    row.received_at_ms = prev.received_at_ms;
                    row.stale = false;
                }
            }
        }
        self.watchlist_rows = rows;
        self.rebuild_watchlist_index();
    }

    pub fn on_daily_change_loaded(
        &mut self,
        symbol: &str,
        baseline_close: Option<f64>,
        spark_closes: Vec<f64>,
        ok: bool,
    ) {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return;
        }
        let now = Instant::now();
        if !ok {
            let prev = self.daily_cache.get(&sym).cloned();
            self.daily_cache.insert(
                sym.clone(),
                DailyChangeCacheEntry {
                    baseline_close: prev.as_ref().and_then(|p| p.baseline_close),
                    spark_closes: prev.map(|p| p.spark_closes).unwrap_or_default(),
                    fetched_at: now,
                    ok: false,
                },
            );
        } else {
            self.daily_cache.insert(
                sym.clone(),
                DailyChangeCacheEntry {
                    baseline_close,
                    spark_closes,
                    fetched_at: now,
                    ok: true,
                },
            );
        }

        while self.daily_cache.len() > DAILY_CACHE_MAX_SYMBOLS {
            if let Some(oldest_key) = self
                .daily_cache
                .iter()
                .min_by_key(|(_, entry)| entry.fetched_at)
                .map(|(k, _)| k.clone())
            {
                self.daily_cache.remove(&oldest_key);
            } else {
                break;
            }
        }

        for row in &mut self.watchlist_rows {
            if row.symbol.eq_ignore_ascii_case(&sym) {
                apply_daily_cache_to_row(row, &self.daily_cache);
            }
        }
    }

    pub fn clear_daily_cache(&mut self) {
        self.daily_cache.clear();
    }

    pub fn collect_daily_change_targets(&self, active_symbol: &str) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let mut candidates = Vec::new();

        let active = active_symbol.trim().to_ascii_uppercase();
        if !active.is_empty() && seen.insert(active.clone()) {
            candidates.push(active);
        }

        if self.watchlist_rows.is_empty() {
            for &sym in crate::shell::PRIORITY_SYMBOLS {
                let clean = sym.trim().to_ascii_uppercase();
                if !clean.is_empty() && seen.insert(clean.clone()) {
                    candidates.push(clean);
                }
            }
        } else {
            for row in self.watchlist_rows.iter().take(40) {
                let clean = row.symbol.trim().to_ascii_uppercase();
                if !clean.is_empty() && seen.insert(clean.clone()) {
                    candidates.push(clean);
                }
            }
        }

        for &sym in MACRO_BENCHMARK_SYMBOLS {
            let clean = sym.trim().to_ascii_uppercase();
            if !clean.is_empty() && seen.insert(clean.clone()) {
                candidates.push(clean);
            }
        }

        candidates
            .into_iter()
            .filter(|sym| match self.daily_cache.get(sym) {
                None => true,
                Some(entry) => {
                    let ttl = if entry.ok {
                        DAILY_CACHE_TTL
                    } else {
                        DAILY_CACHE_RETRY_TTL
                    };
                    entry.fetched_at.elapsed() >= ttl
                }
            })
            .collect()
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
        if payload.get("error").is_some() && !has_news_items_array(payload) {
            let err = payload
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| "Failed to load news wire".to_string());
            self.news_error = Some(err);
            self.poll_timers.set_news_error(true);
            return;
        }
        self.news = decode_news_items(payload);
        self.news_error = None;
        self.poll_timers.set_news_error(false);
    }

    pub fn on_social_posts_loaded(&mut self, payload: &Value) {
        self.social_syncing = false;
        match decode_social_posts(payload) {
            Ok(posts) => {
                self.social_posts = posts;
                self.social_error = None;
                self.poll_timers.set_social_error(false);
            }
            Err(err) => {
                self.social_error = Some(err);
                self.poll_timers.set_social_error(true);
            }
        }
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

    fn update_watchlist_from_tick(&mut self, tick: &MarketTick) {
        let sym = tick.s.trim();
        if sym.is_empty() {
            return;
        }
        let key = sym.to_ascii_uppercase();
        if self.watchlist_index.len() != self.watchlist_rows.len() {
            self.rebuild_watchlist_index();
        }
        let mut idx = self.watchlist_index.get(&key).copied();
        if idx.is_none() && !self.watchlist_rows.is_empty() {
            self.rebuild_watchlist_index();
            idx = self.watchlist_index.get(&key).copied();
        }
        if let Some(i) = idx {
            if let Some(row) = self.watchlist_rows.get_mut(i) {
                apply_tick_to_row(row, tick);
                if tick.chg24.is_none()
                    && (row.change_basis.is_none()
                        || row.change_basis.as_deref() == Some(DAILY_CHANGE_BASIS))
                {
                    if let Some(base) = self.daily_cache.get(&key).and_then(|e| e.baseline_close) {
                        if let Some(pct) =
                            orca_core::daily_change::pct_change_from_baseline(row.last, base)
                        {
                            row.pct_24h = Some(pct);
                            row.change_basis = Some(DAILY_CHANGE_BASIS.to_string());
                        }
                    }
                }
            }
        }
    }

    pub fn on_tick_watchlist_only(&mut self, tick: &MarketTick) {
        self.update_watchlist_from_tick(tick);
    }

    pub fn on_active_tick(&mut self, tick: &MarketTick, active_symbol: &str) {
        let sym = tick.s.trim();
        if sym.is_empty() {
            return;
        }
        self.update_watchlist_from_tick(tick);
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

    pub fn on_tick(&mut self, tick: &MarketTick, active_symbol: &str) {
        self.on_active_tick(tick, active_symbol);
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
        signed_in: bool,
        tick_msg_count: u64,
        candles_summary: Option<&str>,
    ) -> Vec<MonitorAction> {
        let mut actions = Vec::new();
        let now_ms = Utc::now().timestamp_millis();
        self.news_thumbs.poll_uploads(ui.ctx());
        self.symbol_logos.poll_uploads(ui.ctx());

        let outer_scroll = egui::ScrollArea::vertical()
            .id_salt("f1_monitor_workspace_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = (ui.available_width() - 4.0).floor().max(320.0);
                let grid = compute_monitor_grid(avail_w);
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                // Row 1: MON (col 0) | CHART (cols 1+2) | NEWS (col 3)
                let chart_w = grid.col_widths[1] + grid.gap + grid.col_widths[2];
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = grid.gap;

                    if let Some(w_act) = render_watchlist_panel(
                        ui,
                        theme,
                        &mut self.watchlist_tab,
                        &mut self.watchlist_groups,
                        &self.watchlist_rows,
                        &self.daily_cache,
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
                            WatchlistPanelAction::GroupsChanged => {
                                actions.push(MonitorAction::WatchlistGroupsChanged);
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
                        self.news_error.as_deref(),
                        signed_in,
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
                                actions.push(MonitorAction::OpenArticle(item));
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

                    let (map_act, missing_logos) = render_market_map_panel(
                        ui,
                        theme,
                        &mut self.heatmap_universe,
                        &self.watchlist_rows,
                        ticks,
                        active_symbol,
                        &mut self.symbol_logos,
                        grid.col_widths[2],
                        grid.row2_h,
                    );
                    if !missing_logos.is_empty() {
                        actions.push(MonitorAction::FetchSymbolLogos(missing_logos));
                    }
                    if let Some(map_act) = map_act {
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
        #[cfg(test)]
        {
            self.last_workspace_scroll_y = outer_scroll.state.clamped_offset().y;
        }
        let _ = outer_scroll;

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
        |ui, (chart_panel, actions)| {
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
                            .color(if active { theme.on_accent() } else { theme.muted() }),
                    )
                    .fill(if active { theme.accent() } else { theme.panel() })
                    .stroke(Stroke::new(
                        1.0,
                        if active { theme.accent() } else { theme.line() },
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
                            .color(if active { theme.on_accent() } else { theme.muted() }),
                    )
                    .fill(if active { theme.accent() } else { theme.panel() })
                    .stroke(Stroke::new(
                        1.0,
                        if active { theme.accent() } else { theme.line() },
                    ))
                    .corner_radius(CornerRadius::ZERO);
                    if ui.add(btn).clicked() {
                        actions.push(MonitorAction::SelectTimeframe(tf_val.to_string()));
                    }
                }
            });

            // Dynamic active study badges synced from F2 indicators (empty when none configured)
            if width >= 580.0 {
                let badges = chart_panel.non_volume_study_badges();
                if !badges.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        for (lbl, color) in badges.into_iter().take(3) {
                            let (sw, _) =
                                ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    Pos2::new(sw.left(), sw.center().y),
                                    Pos2::new(sw.right(), sw.center().y),
                                ],
                                Stroke::new(2.0, color),
                            );
                            ui.label(
                                RichText::new(lbl)
                                    .size(10.0)
                                    .monospace()
                                    .color(theme.muted()),
                            );
                        }
                    });
                }
            }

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
                        .color(theme.accent()),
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
                                    ui.label(RichText::new(lbl).size(10.0).strong().monospace().color(theme.accent_dim()));
                                    ui.label(RichText::new(val).size(10.0).monospace().color(theme.text_2()));
                                });
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                ui.label(RichText::new("V").size(10.0).strong().monospace().color(theme.accent_dim()));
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
                            if width >= 660.0 {
                                if let Some(summary) = candles_summary {
                                    ui.label(
                                        RichText::new(summary)
                                            .size(9.5)
                                            .monospace()
                                            .color(theme.muted()),
                                    );
                                }
                            }
                        });
                    });
                });

            let chart_h = (body_h - strip_h - 2.0).max(160.0);
            ui.allocate_ui(
                egui::vec2(ui.available_width().max(1.0), chart_h),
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
                theme.on_accent()
            } else {
                theme.text_2()
            }),
    )
    .fill(if active { theme.accent() } else { theme.bar() })
    .stroke(Stroke::new(
        1.0,
        if active { theme.accent() } else { theme.line() },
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
    let (panel_rect, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
    ui.painter()
        .rect_filled(panel_rect, CornerRadius::same(3), theme.panel());

    let inner_rect = panel_rect.shrink(1.0);
    let inner_w = inner_rect.width().max(1.0);
    let inner_h = inner_rect.height().max(1.0);
    let body_h = (inner_h - header_height - accent_h).max(20.0);

    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("monitor_panel", code))
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    panel_ui.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
    panel_ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

    if top_amber_accent {
        let (accent_rect, _) =
            panel_ui.allocate_exact_size(egui::vec2(inner_w, accent_h), Sense::hover());
        panel_ui
            .painter()
            .rect_filled(accent_rect, CornerRadius::ZERO, theme.accent());
    }

    // Flush panel header (.ph)
    let (hdr_rect, _) =
        panel_ui.allocate_exact_size(egui::vec2(inner_w, header_height), Sense::hover());
    let hdr_bg = if is_primary { theme.bar() } else { theme.bar_2() };
    panel_ui
        .painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, hdr_bg);
    panel_ui.painter().line_segment(
        [
            Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
            Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
        ],
        Stroke::new(1.0, theme.line()),
    );

    // Left flush .code block matching globals.css:198
    let code_galley = panel_ui.painter().layout_no_wrap(
        code.to_string(),
        egui::FontId::monospace(10.5),
        theme.accent(),
    );
    let code_w = (code_galley.size().x + 14.0).max(40.0).min(inner_w);
    let code_rect = Rect::from_min_size(hdr_rect.min, egui::vec2(code_w, header_height));
    panel_ui
        .painter()
        .rect_filled(code_rect, CornerRadius::ZERO, theme.code_bg());
    panel_ui.painter().line_segment(
        [
            Pos2::new(code_rect.right(), code_rect.top()),
            Pos2::new(code_rect.right(), code_rect.bottom()),
        ],
        Stroke::new(1.0, theme.line()),
    );
    panel_ui.painter().galley(
        Pos2::new(
            code_rect.center().x - code_galley.size().x * 0.5,
            code_rect.center().y - code_galley.size().y * 0.5,
        ),
        code_galley,
        theme.accent(),
    );

    let hdr_left = (code_rect.right() + 6.0).min(hdr_rect.right());
    let hdr_right = (hdr_rect.right() - 6.0).max(hdr_left);
    let inner_hdr_rect = Rect::from_min_max(
        Pos2::new(hdr_left, hdr_rect.top()),
        Pos2::new(hdr_right, hdr_rect.bottom()),
    );
    let mut hdr_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("hdr")
            .max_rect(inner_hdr_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.set_clip_rect(inner_hdr_rect.intersect(panel_ui.clip_rect()));
    hdr_ui.spacing_mut().item_spacing.x = 6.0;
    let hdr_out = add_header(&mut hdr_ui, state);

    // Body region constrained to remaining exact height without expanding parent row width
    let body_rect = Rect::from_min_max(
        Pos2::new(inner_rect.left(), hdr_rect.bottom()),
        inner_rect.max,
    );
    let mut body_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("body")
            .max_rect(body_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    body_ui.set_clip_rect(body_rect.intersect(panel_ui.clip_rect()));
    body_ui.set_min_size(egui::vec2(inner_w, body_h));
    body_ui.set_max_size(egui::vec2(inner_w, body_h));
    let body_out = add_body(&mut body_ui, state, body_h);

    ui.painter().rect_stroke(
        panel_rect,
        CornerRadius::same(3),
        Stroke::new(1.0, theme.line()),
        egui::StrokeKind::Inside,
    );

    (hdr_out, body_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_grid_geometry_matches_legacy_tauri_proportions() {
        for avail_w in [640.0_f32, 880.0, 960.0, 1060.0, 1260.0, 1420.0, 1680.0, 1900.0] {
            let g = compute_monitor_grid(avail_w);
            let row1_sum = g.col_widths.iter().sum::<f32>() + g.gap * 3.0;
            let row2_sum = g.col_widths.iter().sum::<f32>() + g.gap * 3.0;
            let lower_r1_sum = g.lower_col_w * 2.0 + g.lower_span2_w + g.gap * 2.0;
            let lower_r2_sum = g.lower_span2_w + g.lower_col_w * 2.0 + g.gap * 2.0;
            assert!(
                row1_sum <= avail_w + 1e-3,
                "row1 overflow at {avail_w}: {row1_sum}"
            );
            assert!(
                row2_sum <= avail_w + 1e-3,
                "row2 overflow at {avail_w}: {row2_sum}"
            );
            assert!(
                lower_r1_sum <= avail_w + 1e-3,
                "lower1 overflow at {avail_w}: {lower_r1_sum}"
            );
            assert!(
                lower_r2_sum <= avail_w + 1e-3,
                "lower2 overflow at {avail_w}: {lower_r2_sum}"
            );
        }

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
    fn monitor_workspace_fits_viewport_width_without_horizontal_overflow() {
        use self::models::{
            CalendarImpact, FearGreedComponent, MacroCalendarItem, OrderBookLevelView,
            TradeTapeSide,
        };

        let repaint: RepaintHook = std::sync::Arc::new(|| {});
        let mut state = MonitorState::new(repaint);
        let theme = OrcaTheme::default();
        let mut chart_panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        chart_panel.load_sample_bars();
        chart_panel.enable_default_monitor_studies();

        let now_ms = Utc::now().timestamp_millis();
        state.watchlist_rows = vec![
            WatchlistRow {
                symbol: "BTCUSDT_PERP".to_string(),
                name: "Bitcoin Perp".to_string(),
                category: "CRYPTO".to_string(),
                last: 95_420.5,
                bid: Some(95_419.0),
                ask: Some(95_422.0),
                pct_24h: Some(2.45),
                change_basis: Some("24H".to_string()),
                high_24h: Some(96_100.0),
                low_24h: Some(92_800.0),
                volume_24h: Some(1_250_000_000.0),
                spark: vec![93_000.0, 94_100.0, 94_850.0, 95_420.5],
                source: Some("BINANCE".to_string()),
                received_at_ms: Some(now_ms),
                stale: false,
            },
            WatchlistRow {
                symbol: "ETHUSDT_PERP".to_string(),
                name: "Ethereum Perp".to_string(),
                category: "CRYPTO".to_string(),
                last: 3_320.25,
                bid: Some(3_319.8),
                ask: Some(3_320.6),
                pct_24h: Some(-1.12),
                change_basis: Some("24H".to_string()),
                high_24h: Some(3_400.0),
                low_24h: Some(3_250.0),
                volume_24h: Some(420_000_000.0),
                spark: vec![3_380.0, 3_350.0, 3_310.0, 3_320.25],
                source: Some("BINANCE".to_string()),
                received_at_ms: Some(now_ms),
                stale: false,
            },
        ];
        state.news = vec![NewsWireItem {
            id: "n-1".to_string(),
            title: "Institutional desk flows accelerate across sovereign bond and crypto futures".to_string(),
            source: "REUTERS".to_string(),
            url: "https://example.com/news/1".to_string(),
            media_url: Some("https://example.com/img/1.jpg".to_string()),
            published_at: Some(now_ms / 1000),
            impact: Some("HIGH".to_string()),
            sentiment: Some("BULLISH".to_string()),
            summary: "Long institutional headline summary to exercise wrapping inside the narrow column without overflowing.".to_string(),
            content: String::new(),
            symbols: vec!["BTCUSDT_PERP".to_string()],
            category: Some("MACRO".to_string()),
        }];
        state.calendar = vec![MacroCalendarItem {
            id: Some("c-1".to_string()),
            title: "FOMC Policy Rate Decision and Press Conference Statement".to_string(),
            country: Some("US".to_string()),
            currency: Some("USD".to_string()),
            timestamp_ms: Some(now_ms + 3_600_000),
            time_label: "19:00 UTC".to_string(),
            actual: "—".to_string(),
            forecast: "4.50%".to_string(),
            previous: "4.75%".to_string(),
            impact: CalendarImpact::High,
            source: Some("FED".to_string()),
        }];
        state.orderbook = Some(OrderBookView {
            symbol: "BTCUSDT_PERP".to_string(),
            bids: vec![OrderBookLevelView {
                price: 95_419.0,
                size: 4.2,
                cumulative: 4.2,
                is_wall: false,
            }],
            asks: vec![OrderBookLevelView {
                price: 95_422.0,
                size: 3.1,
                cumulative: 3.1,
                is_wall: false,
            }],
            best_bid: 95_419.0,
            best_ask: 95_422.0,
            spread: 3.0,
            spread_bps: Some(0.31),
            mid: 95_420.5,
            wall_threshold: 50.0,
            max_level_size: 4.2,
            max_cumulative: 4.2,
            venue: Some("BINANCE".to_string()),
            instrument_id: None,
            size_unit: Some("BTC".to_string()),
            depth_type: Some("L2".to_string()),
            source_timestamp_ms: Some(now_ms),
            received_at_ms: Some(now_ms),
            is_live: true,
        });
        state.trade_tape.push_back(TradeTapeEntry {
            symbol: "BTCUSDT_PERP".to_string(),
            side: TradeTapeSide::Buy,
            price: 95_420.5,
            size: 1.5,
            bid: Some(95_419.0),
            ask: Some(95_422.0),
            timestamp_ms: now_ms,
        });
        state.tick_pulse.push_back(TickPulsePoint {
            received_at_ms: now_ms,
            price: 95_420.5,
            count: 3,
        });
        state.fear_greed = Some(FearGreedView {
            score: 64.0,
            label: "Greed".to_string(),
            timestamp_ms: Some(now_ms),
            components: vec![FearGreedComponent {
                name: "Momentum".to_string(),
                val: 72.0,
                desc: None,
            }],
        });
        state.us_liquidity = Some(UsLiquidityView {
            source: "FRED".to_string(),
            as_of: "2026-12-16".to_string(),
            score: Some(61),
            label: Some("Neutral".to_string()),
            net: Some(5.91e12),
            trend: Some(4.2e10),
            fed: Some(6.85e12),
            tga: Some(7.4e11),
            rrp: Some(2.0e11),
        });

        let mut ticks = HashMap::new();
        ticks.insert(
            "BTCUSDT_PERP".to_string(),
            MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 95_420.5,
                t: now_ms,
                v: 1.5,
                d: 1,
                ..Default::default()
            },
        );
        let symbols = vec!["BTCUSDT_PERP".to_string(), "ETHUSDT_PERP".to_string()];

        for vw in [1080.0_f32, 1280.0, 1440.0, 1920.0] {
            let ctx = egui::Context::default();
            let mut inner_w_observed = 0.0_f32;
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(vw, 800.0))),
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default()
                        .frame(
                            Frame::NONE
                                .fill(theme.bg())
                                .inner_margin(Margin::symmetric(10, 6)),
                        )
                        .show(ui, |ui| {
                            let _ = state.show(
                                ui,
                                &theme,
                                &mut chart_panel,
                                &ticks,
                                &symbols,
                                "BTCUSDT_PERP",
                                "5",
                                true,
                                true,
                                42,
                                Some("PIA 200 bars · 5m"),
                            );
                            inner_w_observed = ui.min_rect().width();
                        });
                })
                .drop_without_applying_deltas();
            }
            let budget = vw - 20.0;
            assert!(
                inner_w_observed <= budget + 0.5,
                "horizontal overflow at viewport {vw}: min_rect width = {inner_w_observed}, budget = {budget}",
            );
        }
        state.live_tv.shutdown();
    }

    #[test]
    fn monitor_poll_scheduler_pauses_f1_only_feeds_when_hidden() {
        let mut timers = MonitorPollTimers::default();
        let t0 = Instant::now();

        let hidden = timers.due_feeds(t0, ViewId::GlobalMap, false);
        assert!(hidden.prices);
        assert!(!hidden.orderbook);
        assert!(!hidden.news);
        assert!(!hidden.social);
        assert!(!hidden.calendar);
        assert!(!hidden.us_liquidity);
        assert!(!hidden.fear_greed);
        assert!(!hidden.treasury);

        let news_view = timers.due_feeds(t0, ViewId::News, false);
        assert!(news_view.news);
        assert!(news_view.social);
        assert!(!news_view.orderbook);

        let macro_view = timers.due_feeds(t0, ViewId::Macro, false);
        assert!(macro_view.prices);
        assert!(!macro_view.orderbook);
        assert!(!macro_view.news);
        assert!(!macro_view.social);
        assert!(macro_view.calendar);
        assert!(macro_view.us_liquidity);
        assert!(macro_view.fear_greed);
        assert!(macro_view.treasury);

        let active = timers.due_feeds(t0, ViewId::Monitor, false);
        assert!(active.prices);
        assert!(active.orderbook);
        assert!(active.news);
        assert!(!active.social);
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

    #[test]
    fn monitor_chart_and_inner_panels_isolate_mouse_wheel_from_outer_scroll() {
        let theme = OrcaTheme::default();
        let repaint: RepaintHook = std::sync::Arc::new(|| {});
        let mut state = MonitorState::new(repaint);
        let mut chart_panel = OrcaChartPanel::new("BTCUSDT_PERP", "5", &theme);
        chart_panel.load_sample_bars();
        let ticks = HashMap::new();
        let symbols = vec!["BTCUSDT_PERP".to_string(), "ETHUSDT_PERP".to_string()];
        let ctx = egui::Context::default();
        let vp_size = egui::vec2(1280.0, 720.0);
        let grid = compute_monitor_grid((vp_size.x - 4.0).floor());

        let run_frame = |state: &mut MonitorState,
                         chart_panel: &mut OrcaChartPanel,
                         events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vp_size)),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE.fill(theme.bg()))
                    .show(ui, |ui| {
                        let _ = state.show(
                            ui,
                            &theme,
                            chart_panel,
                            &ticks,
                            &symbols,
                            "BTCUSDT_PERP",
                            "5",
                            true,
                            false,
                            0,
                            Some("SAMPLE"),
                        );
                    });
            })
            .drop_without_applying_deltas();
        };

        // Warmup layout pass
        run_frame(&mut state, &mut chart_panel, vec![]);
        let initial_spacing = chart_panel.chart().get_time_scale_state().0;

        // 1. Scroll over Monitor Chart -> zooms chart and keeps outer workspace scroll at 0.
        let chart_pos = Pos2::new(
            grid.col_widths[0] + grid.gap + (grid.col_widths[1] + grid.col_widths[2]) * 0.45,
            180.0,
        );
        run_frame(&mut state, &mut chart_panel, vec![egui::Event::PointerMoved(chart_pos)]);
        run_frame(
            &mut state,
            &mut chart_panel,
            vec![
                egui::Event::PointerMoved(chart_pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -180.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        run_frame(&mut state, &mut chart_panel, vec![egui::Event::PointerMoved(chart_pos)]);
        assert!(
            state.last_workspace_scroll_y.abs() < 0.1,
            "scrolling over Monitor Chart leaked to outer workspace scroll: {}",
            state.last_workspace_scroll_y
        );
        assert_ne!(
            chart_panel.chart().get_time_scale_state().0,
            initial_spacing,
            "expected mouse wheel over Monitor Chart to zoom the chart time scale"
        );

        // 2. Scroll over inner Watchlist -> does NOT chain to outer workspace scroll.
        let watchlist_pos = Pos2::new(grid.col_widths[0] * 0.5, 120.0);
        run_frame(&mut state, &mut chart_panel, vec![egui::Event::PointerMoved(watchlist_pos)]);
        run_frame(
            &mut state,
            &mut chart_panel,
            vec![
                egui::Event::PointerMoved(watchlist_pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -180.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        run_frame(&mut state, &mut chart_panel, vec![egui::Event::PointerMoved(watchlist_pos)]);
        assert!(
            state.last_workspace_scroll_y.abs() < 0.1,
            "scrolling over inner Watchlist panel leaked to outer workspace scroll: {}",
            state.last_workspace_scroll_y
        );

        // 3. Scroll over non-scrollable Monitor card (Row 2 col 0 LiveTV) -> outer workspace scrolls down.
        let outer_scroll_pos = Pos2::new(grid.col_widths[0] * 0.5, grid.row1_h + grid.gap + 80.0);
        run_frame(&mut state, &mut chart_panel, vec![egui::Event::PointerMoved(outer_scroll_pos)]);
        run_frame(
            &mut state,
            &mut chart_panel,
            vec![
                egui::Event::PointerMoved(outer_scroll_pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -180.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        run_frame(&mut state, &mut chart_panel, vec![egui::Event::PointerMoved(outer_scroll_pos)]);
        assert!(
            state.last_workspace_scroll_y > 1.0,
            "expected mouse wheel outside chart/inner scroll panels to scroll Monitor workspace, got {}",
            state.last_workspace_scroll_y
        );

        state.live_tv.shutdown();
    }

    #[test]
    fn prices_snapshot_preserves_newer_live_ws_tick_and_index_updates_in_place() {
        let repaint: RepaintHook = std::sync::Arc::new(|| {});
        let mut state = MonitorState::new(repaint);

        state.on_prices_loaded(&serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "price": 90_000.0,
                    "timestamp_ms": 1_700_000_000_000_i64,
                    "change_24h_pct": 1.25
                },
                {
                    "symbol": "ETHUSDT_PERP",
                    "price": 3_200.0,
                    "timestamp_ms": 1_700_000_000_000_i64
                }
            ]
        }));
        assert_eq!(state.watchlist_rows.len(), 2);

        state.on_tick(
            &MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 91_450.0,
                t: 1_700_000_050_000,
                v: 0.5,
                d: 1,
                bid: Some(91_449.0),
                ask: Some(91_451.0),
                live: Some(true),
                ..Default::default()
            },
            "BTCUSDT_PERP",
        );
        assert_eq!(state.watchlist_rows[0].last, 91_450.0);
        assert_eq!(state.trade_tape.len(), 1);
        assert_eq!(state.tick_pulse.len(), 1);

        // Stale REST snapshot arriving after newer WS tick must NOT overwrite newer live price.
        state.on_prices_loaded(&serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "price": 90_100.0,
                    "timestamp_ms": 1_700_000_010_000_i64
                },
                {
                    "symbol": "ETHUSDT_PERP",
                    "price": 3_250.0,
                    "timestamp_ms": 1_700_000_020_000_i64
                }
            ]
        }));
        assert_eq!(state.watchlist_rows[0].last, 91_450.0);
        assert_eq!(state.watchlist_rows[0].received_at_ms, Some(1_700_000_050_000));
        assert_eq!(state.watchlist_rows[1].last, 3_250.0);

        // on_tick_watchlist_only updates watchlist without pushing duplicate tape/pulse entry.
        state.on_tick_watchlist_only(&MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 91_500.0,
            t: 1_700_000_060_000,
            v: 0.1,
            d: 1,
            live: Some(true),
            ..Default::default()
        });
        assert_eq!(state.watchlist_rows[0].last, 91_500.0);
        assert_eq!(state.trade_tape.len(), 1);
        state.live_tv.shutdown();
    }
}
