use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::{Align, CentralPanel, CornerRadius, Frame, Key, Layout, Margin, Panel, RichText, Stroke};
use orca_core::{
    auth::{self, AuthProfile},
    market_ipc::MarketTick,
    paths::AppPaths,
    private_analytics, CoreEvent, CoreServices, PiaService, RepaintHook,
};

use crate::charts::{datafeed::OrcaDatafeed, OrcaChartPanel};
use crate::shell::{
    command_bar_id, format_price, parse_command_with_symbols, render_command_bar, render_fkeys,
    render_status_line, CommandAction, StatusAction, TopBarAction, ViewId, PRIORITY_SYMBOLS,
};
use crate::theme::{DarkSurface, OrcaTheme, ThemePreference};
use crate::views::monitor::{MonitorAction, MonitorState};

const MAX_LOG_LINES: usize = 500;
const LAST_CHART_KEY: &str = "orca_last_chart";

pub struct OrcaApp {
    pub core: Arc<CoreServices>,
    repaint: RepaintHook,
    datafeed: Option<Arc<OrcaDatafeed>>,
    pub auth: Option<AuthProfile>,
    pub auth_checked: bool,
    pub auth_busy: bool,
    pub auth_error: Option<String>,
    pub active_view: ViewId,
    pub active_symbol: String,
    pub active_tf: String,
    pub symbols: Vec<String>,
    pub ticks: HashMap<String, MarketTick>,
    pub tick_msg_count: u64,
    pub ws_connected: bool,
    pub theme: OrcaTheme,
    pub cmd_input: String,
    pub cmd_hint: Option<String>,
    cmd_hint_until: Option<Instant>,
    pub log_lines: VecDeque<String>,
    pub research_enabled: bool,
    focus_cmd_requested: bool,
    realtime_started: bool,
    show_help_modal: bool,
    show_universe_modal: bool,
    show_auth_modal: bool,
    universe_filter: String,
    pub offline_preview: bool,
    pub chart_panel: OrcaChartPanel,
    pub monitor: MonitorState,
    last_candles_summary: Option<String>,
    ws_notice: Option<String>,
    runtime_error: Option<String>,
}

impl OrcaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
        let paths = AppPaths::resolve()?;
        let egui_ctx = cc.egui_ctx.clone();
        let repaint: RepaintHook = Arc::new(move || egui_ctx.request_repaint());
        let core = Arc::new(CoreServices::new(paths, repaint)?);
        let app = Self::with_core(core, &cc.egui_ctx);
        app.spawn_auth_check();
        Ok(app)
    }

    pub fn with_core(core: Arc<CoreServices>, ctx: &egui::Context) -> Self {
        let theme = OrcaTheme::load_from_db(core.db());
        theme.apply_to_egui(ctx);

        let ctx_repaint = ctx.clone();
        let repaint: RepaintHook = Arc::new(move || ctx_repaint.request_repaint());

        let (initial_symbol, initial_tf) = load_last_chart_from_db(&core);
        let initial_symbols: Vec<String> =
            PRIORITY_SYMBOLS.iter().map(|s| (*s).to_string()).collect();
        let mut chart_panel = OrcaChartPanel::new(&initial_symbol, &initial_tf, &theme);
        chart_panel.load_sample_bars();
        let initial_summary = format!(
            "{initial_symbol} ({initial_tf}) · {} bars [SAMPLE]",
            chart_panel.bars().len()
        );
        let monitor = MonitorState::new(Arc::clone(&repaint));

        let mut app = Self {
            core,
            repaint,
            datafeed: None,
            auth: None,
            auth_checked: false,
            auth_busy: false,
            auth_error: None,
            active_view: ViewId::Monitor,
            active_symbol: initial_symbol,
            active_tf: initial_tf,
            symbols: initial_symbols,
            ticks: HashMap::new(),
            tick_msg_count: 0,
            ws_connected: false,
            theme,
            cmd_input: String::new(),
            cmd_hint: None,
            cmd_hint_until: None,
            log_lines: VecDeque::with_capacity(MAX_LOG_LINES),
            research_enabled: false,
            focus_cmd_requested: false,
            realtime_started: false,
            show_help_modal: false,
            show_universe_modal: false,
            show_auth_modal: false,
            universe_filter: String::new(),
            offline_preview: false,
            chart_panel,
            monitor,
            last_candles_summary: Some(initial_summary),
            ws_notice: None,
            runtime_error: None,
        };

        app.sync_chart_indicators_from_db();
        app.push_log("INFO", "ORCA Enterprise native shell initialized");
        app
    }

    fn push_log(&mut self, level: &str, message: impl AsRef<str>) {
        let ts = Utc::now().format("%H:%M:%S");
        let line = format!("[{ts} UTC] [{level}] {}", message.as_ref());
        if self.log_lines.len() >= MAX_LOG_LINES {
            self.log_lines.pop_front();
        }
        self.log_lines.push_back(line);
    }

    fn spawn_auth_check(&self) {
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn_blocking(move || {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let profile = auth::auth_status();
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::AuthChanged(profile));
            }
        });
    }

    fn trigger_google_login(&mut self) {
        if self.auth_busy {
            return;
        }
        self.auth_busy = true;
        self.auth_error = None;
        self.push_log("INFO", "Launching Google OAuth desktop sign-in...");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        if self
            .core
            .spawn(async move {
                match auth::google_login_with_cancel(&cancel).await {
                    Ok(profile) => events.emit(CoreEvent::AuthChanged(Some(profile))),
                    Err(err) => {
                        if !cancel.load(Ordering::SeqCst) {
                            events.emit(CoreEvent::Error(format!("Google sign-in failed: {err}")));
                        }
                    }
                }
            })
            .is_none()
        {
            self.auth_busy = false;
        }
    }

    fn trigger_sign_out(&mut self) {
        self.trigger_sign_out_with(auth::clear_credentials);
    }

    fn trigger_sign_out_with<F>(&mut self, clear_credentials: F)
    where
        F: FnOnce() -> Result<(), String> + Send + 'static,
    {
        if self.auth_busy {
            return;
        }
        self.auth_busy = true;
        self.auth_error = None;
        self.push_log("INFO", "Clearing session credentials...");
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        if self
            .core
            .spawn_blocking(move || match clear_credentials() {
                Ok(()) => {
                    pia.shutdown();
                    events.emit(CoreEvent::AuthChanged(None));
                }
                Err(err) => events.emit(CoreEvent::Error(format!("Sign-out failed: {err}"))),
            })
            .is_none()
        {
            self.auth_busy = false;
        }
    }

    fn start_realtime_and_catalog(&mut self) {
        if self.realtime_started {
            return;
        }
        self.realtime_started = true;
        self.research_enabled = private_analytics::private_research_enabled();

        let mut initial_symbols: Vec<String> =
            PRIORITY_SYMBOLS.iter().map(|s| (*s).to_string()).collect();
        if !self.active_symbol.is_empty() && !initial_symbols.contains(&self.active_symbol) {
            initial_symbols.insert(0, self.active_symbol.clone());
        }

        self.push_log("INFO", "Starting PIA realtime WebSocket and loading symbols...");
        let pia = Arc::clone(self.core.pia());
        let ticks = Arc::clone(self.core.ticks());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Err(err) = pia.start_realtime(initial_symbols).await {
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::Error(format!("PIA realtime start failed: {err}")));
                }
            }

            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(prices) = pia.get_prices().await {
                if let Some(items) = prices.get("items").and_then(|v| v.as_array()) {
                    let snapshot_ticks: Vec<MarketTick> = items
                        .iter()
                        .filter_map(|item| {
                            orca_core::market_ipc::market_tick_from_json(item, false)
                        })
                        .collect();
                    if !snapshot_ticks.is_empty() {
                        ticks.push_snapshot(snapshot_ticks);
                    }
                }
            }

            if cancel.load(Ordering::SeqCst) {
                return;
            }
            match load_all_symbols(&pia).await {
                Ok(syms) if !syms.is_empty() => events.emit(CoreEvent::SymbolsLoaded(syms)),
                Ok(_) => {}
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::Error(format!(
                            "Symbol catalog load failed: {err}"
                        )));
                    }
                }
            }
        });
    }

    pub fn drain_backend(&mut self) {
        for event in self.core.drain_events() {
            match event {
                CoreEvent::AuthChanged(profile) => {
                    self.auth_checked = true;
                    self.auth_busy = false;
                    self.auth_error = None;
                    let signed_in = profile.is_some();
                    self.auth = profile;
                    if signed_in {
                        self.offline_preview = false;
                        self.show_auth_modal = false;
                        self.ws_notice = None;
                        self.runtime_error = None;
                        let feed = match &self.datafeed {
                            Some(existing) => Arc::clone(existing),
                            None => {
                                let created = Arc::new(OrcaDatafeed::new(
                                    self.core.runtime_handle(),
                                    Arc::clone(self.core.pia()),
                                    Arc::clone(&self.repaint),
                                ));
                                self.datafeed = Some(Arc::clone(&created));
                                created
                            }
                        };
                        self.chart_panel.attach_feed(feed);
                        self.sync_chart_indicators_from_db();
                        self.monitor.poll_timers.reset();
                        self.push_log("INFO", "Authenticated with ORCA Enterprise");
                        self.start_realtime_and_catalog();
                        self.fetch_active_candles();
                    } else {
                        self.ws_connected = false;
                        self.realtime_started = false;
                        self.research_enabled = false;
                        self.ws_notice = None;
                        self.runtime_error = None;
                        self.monitor.live_tv.stop();
                        self.monitor.poll_timers.reset();
                        self.reset_to_sample_bars("SAMPLE");
                        self.push_log("INFO", "Signed out of ORCA Enterprise");
                    }
                }
                CoreEvent::RealtimeConnected(connected) => {
                    self.ws_connected = connected;
                    self.ws_notice = if connected {
                        None
                    } else if self.realtime_started {
                        Some("PIA realtime feed disconnected — reconnecting in background".to_string())
                    } else {
                        None
                    };
                    self.push_log(
                        if connected { "INFO" } else { "WARN" },
                        if connected {
                            "PIA realtime WebSocket connected"
                        } else {
                            "PIA realtime WebSocket disconnected"
                        },
                    );
                }
                CoreEvent::TicksUpdated => {}
                CoreEvent::CandlesLoaded {
                    symbol,
                    timeframe,
                    bars,
                    source,
                } => {
                    if symbol.eq_ignore_ascii_case(&self.active_symbol)
                        && timeframe == self.active_tf
                    {
                        self.chart_panel.set_bars(&bars);
                        let loaded_count = self.chart_panel.bars().len();
                        if loaded_count == 0 {
                            self.reset_to_sample_bars("SAMPLE FALLBACK");
                        } else {
                            self.last_candles_summary = Some(format!(
                                "{symbol} ({timeframe}) · {loaded_count} bars [{source}]"
                            ));
                        }
                    }
                    self.push_log(
                        "INFO",
                        format!("Loaded {} bars for {symbol} tf={timeframe} ({source})", bars.len()),
                    );
                }
                CoreEvent::SymbolsLoaded(syms) => {
                    let count = syms.len();
                    let previous_symbol = self.active_symbol.clone();
                    self.symbols = syms;
                    if (self.active_symbol.is_empty()
                        || !self.symbols.iter().any(|s| s == &self.active_symbol))
                        && !self.symbols.is_empty()
                    {
                        if let Some(first_priority) = PRIORITY_SYMBOLS
                            .iter()
                            .find(|p| self.symbols.iter().any(|s| s == *p))
                        {
                            self.active_symbol = (*first_priority).to_string();
                        } else {
                            self.active_symbol = self.symbols[0].clone();
                        }
                    }
                    if self.active_symbol != previous_symbol {
                        self.fetch_active_candles();
                    }
                    self.push_log("INFO", format!("Loaded {count} instruments from PIA catalog"));
                }
                CoreEvent::Error(err) => {
                    self.auth_busy = false;
                    if self.auth.is_none() {
                        self.auth_error = Some(err.clone());
                    } else {
                        self.runtime_error = Some(err.clone());
                    }
                    self.set_cmd_hint(err.clone());
                    self.push_log("ERROR", err);
                }
                CoreEvent::PricesLoaded(payload) => {
                    self.monitor.on_prices_loaded(&payload);
                }
                CoreEvent::OrderbookLoaded { symbol, payload } => {
                    self.monitor
                        .on_orderbook_loaded(&symbol, &self.active_symbol, &payload);
                }
                CoreEvent::NewsLoaded(payload) => {
                    if let Some(err) = payload.get("error").and_then(serde_json::Value::as_str) {
                        self.push_log("WARN", format!("News wire fetch error: {err}"));
                    }
                    self.monitor.on_news_loaded(&payload);
                }
                CoreEvent::CalendarLoaded(payload) => {
                    self.monitor.on_calendar_loaded(&payload);
                }
                CoreEvent::UsLiquidityLoaded(payload) => {
                    self.monitor.on_us_liquidity_loaded(&payload);
                }
                CoreEvent::FearGreedLoaded(payload) => {
                    self.monitor.on_fear_greed_loaded(&payload);
                }
                CoreEvent::TreasuryLoaded(quote) => {
                    self.monitor.on_treasury_loaded(&quote);
                }
                CoreEvent::FootprintLoaded { .. } => {}
            }
        }

        if let Some(until) = self.cmd_hint_until {
            if Instant::now() >= until {
                self.cmd_hint = None;
                self.cmd_hint_until = None;
            }
        }

        let drained_ticks = self.core.ticks().drain();
        if !drained_ticks.is_empty() {
            for tick in drained_ticks {
                self.monitor.on_tick(&tick, &self.active_symbol);
                if !self.chart_panel.is_sample_data()
                    && !self.chart_panel.has_feed()
                    && !tick.s.trim().is_empty()
                    && tick.s.trim().eq_ignore_ascii_case(&self.active_symbol)
                {
                    self.chart_panel.apply_tick(&tick);
                }
                self.ticks.insert(tick.s.clone(), tick);
                self.tick_msg_count = self.tick_msg_count.saturating_add(1);
            }
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut target_view = None;
        let mut escape_pressed = false;
        let mut focus_cmd = false;

        let any_modal_open =
            self.show_help_modal || self.show_universe_modal || self.show_auth_modal;
        let typing_active = ctx.text_edit_focused();

        ctx.input(|input| {
            for key in [
                Key::F1,
                Key::F2,
                Key::F3,
                Key::F4,
                Key::F5,
                Key::F6,
                Key::F7,
            ] {
                if input.key_pressed(key) {
                    target_view = ViewId::from_function_key(key);
                    break;
                }
            }

            if input.key_pressed(Key::Escape) {
                escape_pressed = true;
            }

            if !typing_active
                && !any_modal_open
                && (input.key_pressed(Key::Slash) || input.key_pressed(Key::Backtick))
            {
                focus_cmd = true;
            }
        });

        if let Some(view) = target_view {
            self.set_active_view(view);
        }

        if escape_pressed {
            self.show_help_modal = false;
            self.show_universe_modal = false;
            self.show_auth_modal = false;
        }

        if focus_cmd {
            self.focus_cmd_requested = true;
            ctx.memory_mut(|mem| mem.request_focus(command_bar_id()));
            ctx.input_mut(|input| {
                input.events.retain(|ev| {
                    !matches!(ev, egui::Event::Text(text) if text == "/" || text == "`")
                });
            });
        }
    }

    fn set_active_view(&mut self, view: ViewId) {
        if self.active_view != view {
            self.active_view = view;
            self.monitor
                .live_tv
                .set_view_active(view == ViewId::Monitor);
            self.push_log("INFO", format!("Switched view -> {}", view.title()));
        }
    }

    fn set_cmd_hint(&mut self, hint: impl Into<String>) {
        self.cmd_hint = Some(hint.into());
        self.cmd_hint_until = Some(Instant::now() + Duration::from_millis(2500));
    }

    fn clear_cmd_hint(&mut self) {
        self.cmd_hint = None;
        self.cmd_hint_until = None;
    }

    fn reset_to_sample_bars(&mut self, tag: &str) {
        self.chart_panel.load_sample_bars();
        self.last_candles_summary = Some(format!(
            "{} ({}) · {} bars [{tag}]",
            self.active_symbol,
            self.active_tf,
            self.chart_panel.bars().len()
        ));
    }

    fn fetch_active_candles(&mut self) {
        self.chart_panel
            .set_symbol_and_timeframe(&self.active_symbol, &self.active_tf);
        if self.auth.is_none() {
            self.reset_to_sample_bars("SAMPLE");
            return;
        }
        if self.chart_panel.has_feed() {
            self.chart_panel.resume_feed();
            self.last_candles_summary = Some(format!(
                "{} ({}) · LIVE FEED",
                self.active_symbol, self.active_tf
            ));
            return;
        }
        self.reset_to_sample_bars("SAMPLE");

        let symbol = self.active_symbol.clone();
        let tf = self.active_tf.clone();
        self.last_candles_summary = Some(format!("{symbol} ({tf}) · Loading…"));
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            match pia
                .get_candles_with_fallback(&symbol, &tf, Some(300), None)
                .await
            {
                Ok(payload) => {
                    let rows = orca_core::market_ipc::candle_rows(&payload)
                        .map(|s| s.to_vec())
                        .unwrap_or_default();
                    let source = payload
                        .get("source")
                        .and_then(|v| v.as_str())
                        .unwrap_or("PIA")
                        .to_string();
                    events.emit(CoreEvent::CandlesLoaded {
                        symbol,
                        timeframe: tf,
                        bars: rows,
                        source,
                    });
                }
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::Error(format!(
                            "Candle load failed for {symbol} ({tf}): {err}"
                        )));
                    }
                }
            }
        });
    }

    fn sync_chart_indicators_from_db(&mut self) {
        let stored = self
            .core
            .db()
            .load_symbol_indicators(&self.active_symbol)
            .unwrap_or_default();
        self.chart_panel.sync_indicators_from_stored(&stored);
    }

    fn select_symbol(&mut self, symbol: String) {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return;
        }
        self.active_symbol = clean.clone();
        self.monitor.on_symbol_changed(&clean);
        self.clear_cmd_hint();
        self.push_log("INFO", format!("Active instrument -> {clean}"));
        self.persist_last_chart_async();
        self.sync_chart_indicators_from_db();
        self.fetch_active_candles();

        if self.auth.is_some() {
            let pia = Arc::clone(self.core.pia());
            self.core.spawn(async move {
                let _ = pia.subscribe_symbols(vec![clean], None, Some(true)).await;
            });
        }
    }

    fn select_timeframe(&mut self, tf: String) {
        self.active_tf = tf.clone();
        self.set_cmd_hint(format!("TF: {tf}"));
        self.push_log("INFO", format!("Timeframe -> {tf}"));
        self.persist_last_chart_async();
        self.fetch_active_candles();
    }

    fn persist_last_chart_async(&self) {
        let db = Arc::clone(self.core.db());
        let payload = serde_json::json!({
            "symbol": self.active_symbol,
            "tf": self.active_tf,
        })
        .to_string();
        self.core.spawn_blocking(move || {
            let _ = db.set_setting(LAST_CHART_KEY, &payload);
        });
    }

    fn persist_theme_async(&self) {
        let db = Arc::clone(self.core.db());
        let theme = self.theme.clone();
        self.core.spawn_blocking(move || {
            let _ = theme.save_to_db(&db);
        });
    }

    fn apply_theme_and_persist(&mut self, ctx: &egui::Context) {
        self.theme.apply_to_egui(ctx);
        self.chart_panel.set_theme(&self.theme);
        self.persist_theme_async();
    }

    fn execute_command(&mut self, ctx: &egui::Context, raw: &str) {
        match parse_command_with_symbols(raw, &self.symbols) {
            CommandAction::Empty => {}
            CommandAction::SelectSymbol(sym) => self.select_symbol(sym),
            CommandAction::SelectTimeframe(tf) => self.select_timeframe(tf),
            CommandAction::Navigate(view) => {
                self.clear_cmd_hint();
                self.set_active_view(view);
            }
            CommandAction::SetTheme(pref) => {
                self.theme.set_preference(pref);
                self.apply_theme_and_persist(ctx);
                self.set_cmd_hint(format!("THEME: {}", pref.label()));
                self.push_log("INFO", format!("Theme -> {}", pref.label()));
            }
            CommandAction::SetDarkSurface(surface) => {
                self.theme.set_dark_surface(surface);
                self.apply_theme_and_persist(ctx);
                self.set_cmd_hint(format!("SURFACE: {}", surface.label()));
                self.push_log("INFO", format!("Dark surface -> {}", surface.label()));
            }
            CommandAction::OpenAuth => self.show_auth_modal = true,
            CommandAction::OpenHelp => self.show_help_modal = true,
            CommandAction::OpenUniverse => self.show_universe_modal = true,
            CommandAction::Unknown(cmd) => {
                let msg = format!("UNKNOWN COMMAND \"{cmd}\" · TYPE HELP");
                self.set_cmd_hint(msg.clone());
                self.push_log("WARN", msg);
            }
        }
    }

    fn render_sign_in_view(&mut self, ui: &mut egui::Ui) {
        ui.centered_and_justified(|ui| {
            Frame::NONE
                .fill(self.theme.panel())
                .stroke(Stroke::new(1.0, self.theme.line()))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_max_width(460.0);
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        ui.label(
                            RichText::new("ORCA ENTERPRISE TERMINAL")
                                .size(20.0)
                                .strong()
                                .color(self.theme.amber()),
                        );
                        if !self.auth_checked {
                            ui.label(
                                RichText::new("CHECKING SIGN-IN…")
                                    .size(13.0)
                                    .monospace()
                                    .color(self.theme.muted()),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "Sign in with your Google account to load institutional market data and realtime PIA feeds.",
                                )
                                .size(12.5)
                                .color(self.theme.text_2()),
                            );
                            let btn_label = if self.auth_busy {
                                "AWAITING BROWSER SIGN-IN…"
                            } else {
                                "SIGN IN WITH GOOGLE"
                            };
                            let btn = egui::Button::new(
                                RichText::new(btn_label)
                                    .size(13.0)
                                    .strong()
                                    .color(self.theme.on_amber()),
                            )
                            .fill(self.theme.amber())
                            .stroke(Stroke::NONE)
                            .min_size(egui::vec2(220.0, 34.0))
                            .corner_radius(CornerRadius::same(3));

                            if ui.add_enabled(!self.auth_busy, btn).clicked() {
                                self.trigger_google_login();
                            }

                            let preview_btn = egui::Button::new(
                                RichText::new("PREVIEW OFFLINE CHART (SAMPLE DATA)")
                                    .size(11.5)
                                    .monospace()
                                    .color(self.theme.text_2()),
                            )
                            .fill(self.theme.bar())
                            .stroke(Stroke::new(1.0, self.theme.line()))
                            .min_size(egui::vec2(220.0, 28.0))
                            .corner_radius(CornerRadius::same(3));

                            if ui.add(preview_btn).clicked() {
                                self.offline_preview = true;
                                self.fetch_active_candles();
                            }

                            if let Some(err) = &self.auth_error {
                                ui.label(
                                    RichText::new(err)
                                        .size(11.5)
                                        .monospace()
                                        .color(self.theme.down()),
                                );
                            }
                        }
                    });
                });
        });
    }

    fn render_panel_header(
        &self,
        ui: &mut egui::Ui,
        code: &str,
        title: &str,
        right: Option<&str>,
    ) {
        Frame::NONE
            .fill(self.theme.bar())
            .stroke(Stroke::new(1.0, self.theme.line()))
            .inner_margin(Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    Frame::NONE
                        .fill(self.theme.code_bg())
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(code)
                                    .size(10.5)
                                    .strong()
                                    .monospace()
                                    .color(self.theme.amber()),
                            );
                        });
                    ui.label(
                        RichText::new(title)
                            .size(12.0)
                            .strong()
                            .color(self.theme.text()),
                    );
                    if let Some(right_text) = right {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(right_text)
                                    .size(10.5)
                                    .monospace()
                                    .color(self.theme.muted()),
                            );
                        });
                    }
                });
            });
    }

    /// Isolated chart workspace slot rendering the interactive `egui-charts` widget.
    fn render_chart_slot(&mut self, ui: &mut egui::Ui, workspace_label: &str) {
        Frame::NONE
            .fill(self.theme.panel())
            .stroke(Stroke::new(1.0, self.theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                let status_badge = if self.chart_panel.is_sample_data() {
                    "SAMPLE · egui-charts"
                } else if self.ws_connected {
                    "LIVE · egui-charts"
                } else {
                    "HISTORY · egui-charts"
                };
                self.render_panel_header(
                    ui,
                    "CHART",
                    &format!(
                        "{} · {} ({})",
                        workspace_label,
                        self.chart_panel.symbol(),
                        self.chart_panel.timeframe()
                    ),
                    Some(status_badge),
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (label, tf_val) in
                        [("1M", "1"), ("5M", "5"), ("15M", "15"), ("1H", "60"), ("4H", "240")]
                    {
                        let active = self.active_tf == tf_val;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(11.0)
                                .strong()
                                .monospace()
                                .color(if active {
                                    self.theme.on_amber()
                                } else {
                                    self.theme.text_2()
                                }),
                        )
                        .fill(if active {
                            self.theme.amber()
                        } else {
                            self.theme.bar()
                        });
                        if ui.add(btn).clicked() {
                            self.select_timeframe(tf_val.to_string());
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(tick) = self.ticks.get(&self.active_symbol) {
                            let color = if tick.d > 0 {
                                self.theme.up()
                            } else if tick.d < 0 {
                                self.theme.down()
                            } else {
                                self.theme.text()
                            };
                            ui.label(
                                RichText::new(format!("LAST {}", format_price(tick.p)))
                                    .size(13.0)
                                    .strong()
                                    .monospace()
                                    .color(color),
                            );
                        }
                        if let Some(summary) = &self.last_candles_summary {
                            ui.label(
                                RichText::new(summary)
                                    .size(10.5)
                                    .monospace()
                                    .color(self.theme.muted()),
                            );
                        }
                    });
                });

                ui.add_space(6.0);
                self.chart_panel.show(ui);
            });
    }

    fn spawn_news_fetch(&self) {
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload = match tokio::time::timeout(
                Duration::from_secs(12),
                pia.get_news(Some(40), None, None, None, None),
            )
            .await
            {
                Ok(Ok(val)) => val,
                Ok(Err(err)) => serde_json::json!({ "error": err }),
                Err(_) => serde_json::json!({ "error": "News request timed out (12s)" }),
            };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::NewsLoaded(payload));
            }
        });
    }

    fn spawn_calendar_fetch(&self) {
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload = match pia.get_calendar().await {
                Ok(val) => val,
                Err(err) => serde_json::json!({ "error": err }),
            };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::CalendarLoaded(payload));
            }
        });
    }

    fn poll_f1_feeds(&mut self) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        let now = Instant::now();
        let due = self
            .monitor
            .poll_timers
            .due_feeds(now, self.active_view, self.ws_connected);
        if !due.any() {
            return;
        }
        self.monitor.poll_timers.mark_dispatched(&due, now);

        if due.prices {
            let pia = Arc::clone(self.core.pia());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(payload) = pia.get_prices().await {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::PricesLoaded(payload));
                    }
                }
            });
        }

        if due.orderbook {
            let symbol = self.active_symbol.clone();
            let pia = Arc::clone(self.core.pia());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let payload = match pia.get_orderbook(&symbol).await {
                    Ok(val) => val,
                    Err(err) => serde_json::json!({ "error": err }),
                };
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::OrderbookLoaded { symbol, payload });
                }
            });
        }

        if due.news {
            self.monitor.news_syncing = true;
            self.spawn_news_fetch();
        }

        if due.calendar {
            self.spawn_calendar_fetch();
        }

        if due.us_liquidity {
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let payload = match orca_core::us_liquidity::get_us_liquidity().await {
                    Ok(val) => val,
                    Err(err) => serde_json::json!({ "error": err }),
                };
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::UsLiquidityLoaded(payload));
                }
            });
        }

        if due.fear_greed {
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let payload = match orca_core::sentiment::get_market_fear_greed().await {
                    Ok(val) => val,
                    Err(err) => serde_json::json!({ "error": err }),
                };
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::FearGreedLoaded(payload));
                }
            });
        }

        if due.treasury {
            let treasury = Arc::clone(self.core.treasury());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(quote) = treasury.get().await {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::TreasuryLoaded(quote));
                    }
                }
            });
        }
    }

    fn render_monitor_view(&mut self, ui: &mut egui::Ui) {
        self.chart_panel.set_monitor_readonly(true);
        let actions = self.monitor.show(
            ui,
            &self.theme,
            &mut self.chart_panel,
            &self.ticks,
            &self.symbols,
            &self.active_symbol,
            &self.active_tf,
            self.ws_connected,
            self.auth.is_some(),
            self.tick_msg_count,
            self.last_candles_summary.as_deref(),
        );
        for action in actions {
            match action {
                MonitorAction::SelectSymbol(sym) => self.select_symbol(sym),
                MonitorAction::SelectTimeframe(tf) => self.select_timeframe(tf),
                MonitorAction::RefreshNews => {
                    self.monitor.news_syncing = true;
                    self.monitor.news_thumbs.clear_failed();
                    self.monitor.poll_timers.mark_news_dispatched(Instant::now());
                    self.spawn_news_fetch();
                }
                MonitorAction::RefreshCalendar => {
                    self.monitor
                        .poll_timers
                        .mark_calendar_dispatched(Instant::now());
                    self.spawn_calendar_fetch();
                }
                MonitorAction::OpenArticleUrl(url) => {
                    let trimmed = url.trim();
                    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
                        if let Err(err) = open::that(trimmed) {
                            self.push_log("WARN", format!("Failed to open article URL: {err}"));
                        }
                    } else {
                        self.push_log("WARN", "Ignored non-HTTP article URL");
                    }
                }
                MonitorAction::DetachChart { symbol, timeframe } => {
                    let msg = format!(
                        "DETACH CHART QUEUED ({symbol} · {timeframe}) — multi-viewport window lands in M2"
                    );
                    self.set_cmd_hint(msg.clone());
                    self.push_log("INFO", msg);
                }
                MonitorAction::OpenUniverse => {
                    self.show_universe_modal = true;
                }
                MonitorAction::OpenHeatmap => {
                    self.set_active_view(ViewId::Heatmap);
                }
                MonitorAction::FetchNewsThumbnails(urls) => {
                    for url in urls {
                        let tx = self.monitor.news_thumbs.sender();
                        let cancel = self.core.cancel_flag();
                        let repaint = Arc::clone(&self.repaint);
                        self.core.spawn(async move {
                            if cancel.load(Ordering::SeqCst) {
                                return;
                            }
                            let outcome =
                                match orca_core::news_reader::fetch_image_bytes(&url).await {
                                    Ok(bytes) => {
                                        if cancel.load(Ordering::SeqCst) {
                                            return;
                                        }
                                        match tokio::task::spawn_blocking(move || {
                                            crate::views::monitor::thumbs::decode_cover_thumbnail(
                                                &bytes,
                                                crate::views::monitor::thumbs::THUMB_DECODE_W,
                                                crate::views::monitor::thumbs::THUMB_DECODE_H,
                                            )
                                        })
                                        .await
                                        {
                                            Ok(res) => res,
                                            Err(err) => {
                                                Err(format!("Thumbnail decode task failed: {err}"))
                                            }
                                        }
                                    }
                                    Err(err) => Err(err),
                                };
                            if !cancel.load(Ordering::SeqCst) {
                                let _ = tx.send((url, outcome));
                                repaint();
                            }
                        });
                    }
                }
            }
        }
    }

    fn render_alpha_view(&mut self, ui: &mut egui::Ui) {
        self.chart_panel.set_monitor_readonly(false);
        let placeholder_reserve = 96.0;
        let chart_height = (ui.available_height() - placeholder_reserve).max(280.0);
        ui.allocate_ui(egui::vec2(ui.available_width(), chart_height), |ui| {
            self.render_chart_slot(ui, "ORCA ALPHA");
        });
        ui.add_space(8.0);
        self.render_placeholder_card(
            ui,
            "ALPHA",
            "PIASCRIPT · KRONOS · PAPER TRADING · AI AGENT (M2–M3)",
            "Multi-tab supercharts, PiaScript evaluator, pure-Rust Kronos Candle forecasts, footprint canvas, and AI Agent tool execution will dock around the chart here.",
        );
    }

    fn render_placeholder_card(
        &self,
        ui: &mut egui::Ui,
        code: &str,
        title: &str,
        description: &str,
    ) {
        Frame::NONE
            .fill(self.theme.panel())
            .stroke(Stroke::new(1.0, self.theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                self.render_panel_header(ui, code, title, Some("M0 SHELL"));
                ui.add_space(8.0);
                ui.label(
                    RichText::new(description)
                        .size(12.0)
                        .color(self.theme.text_2()),
                );
            });
    }

    fn render_log_view(&mut self, ui: &mut egui::Ui) {
        Frame::NONE
            .fill(self.theme.panel())
            .stroke(Stroke::new(1.0, self.theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("SYSTEM LOG")
                            .size(13.0)
                            .strong()
                            .color(self.theme.amber()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("CLEAR").clicked() {
                            self.log_lines.clear();
                        }
                        if ui.button("COPY ALL").clicked() {
                            let all = self
                                .log_lines
                                .iter()
                                .cloned()
                                .collect::<Vec<_>>()
                                .join("\n");
                            ui.ctx().copy_text(all);
                        }
                    });
                });
                ui.separator();
                Frame::NONE
                    .fill(self.theme.log_bg())
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("orca_system_log_scroll")
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.log_lines {
                                    let color = if line.contains("[ERROR]") {
                                        self.theme.down()
                                    } else if line.contains("[WARN]") {
                                        self.theme.warn()
                                    } else {
                                        self.theme.text_2()
                                    };
                                    ui.label(
                                        RichText::new(line)
                                            .size(11.0)
                                            .monospace()
                                            .color(color),
                                    );
                                }
                            });
                    });
            });
    }

    fn render_settings_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Frame::NONE
            .fill(self.theme.panel())
            .stroke(Stroke::new(1.0, self.theme.line()))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("TERMINAL APPEARANCE & THEME")
                        .size(13.5)
                        .strong()
                        .color(self.theme.amber()),
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Theme Mode:").color(self.theme.text_2()));
                    for pref in [
                        ThemePreference::Dark,
                        ThemePreference::Light,
                        ThemePreference::System,
                    ] {
                        let active = self.theme.preference() == pref;
                        let btn = egui::Button::new(
                            RichText::new(pref.label())
                                .size(11.0)
                                .strong()
                                .color(if active {
                                    self.theme.on_amber()
                                } else {
                                    self.theme.text_2()
                                }),
                        )
                        .fill(if active {
                            self.theme.amber()
                        } else {
                            self.theme.bar()
                        });
                        if ui.add(btn).clicked() {
                            self.theme.set_preference(pref);
                            self.apply_theme_and_persist(ctx);
                        }
                    }
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Dark Surface:").color(self.theme.text_2()));
                    for surface in [DarkSurface::Obsidian, DarkSurface::PitchBlack] {
                        let active = self.theme.dark_surface() == surface;
                        let btn = egui::Button::new(
                            RichText::new(surface.label())
                                .size(11.0)
                                .strong()
                                .color(if active {
                                    self.theme.on_amber()
                                } else {
                                    self.theme.text_2()
                                }),
                        )
                        .fill(if active {
                            self.theme.amber()
                        } else {
                            self.theme.bar()
                        });
                        if ui.add(btn).clicked() {
                            self.theme.set_dark_surface(surface);
                            self.apply_theme_and_persist(ctx);
                        }
                    }
                });

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("ORCA ENTERPRISE ACCOUNT")
                        .size(13.5)
                        .strong()
                        .color(self.theme.amber()),
                );
                ui.add_space(6.0);
                if let Some(profile) = &self.auth {
                    let ident = profile
                        .email
                        .as_deref()
                        .or(profile.name.as_deref())
                        .unwrap_or("Authenticated User");
                    ui.label(
                        RichText::new(format!("Signed in as: {ident}"))
                            .size(12.0)
                            .color(self.theme.text()),
                    );
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(!self.auth_busy, egui::Button::new("SIGN OUT"))
                        .clicked()
                    {
                        self.trigger_sign_out();
                    }
                } else {
                    ui.label(
                        RichText::new("Not signed in.")
                            .size(12.0)
                            .color(self.theme.muted()),
                    );
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(
                            !self.auth_busy,
                            egui::Button::new(
                                RichText::new("SIGN IN WITH GOOGLE")
                                    .color(self.theme.on_amber())
                                    .strong(),
                            )
                            .fill(self.theme.amber()),
                        )
                        .clicked()
                    {
                        self.trigger_google_login();
                    }
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("LOCAL STORAGE & ENGINE")
                        .size(13.5)
                        .strong()
                        .color(self.theme.amber()),
                );
                ui.label(
                    RichText::new(format!(
                        "Isolated Dev DB: {}",
                        self.core.paths().dev_db_path().display()
                    ))
                    .size(11.0)
                    .monospace()
                    .color(self.theme.muted()),
                );
            });
    }

    fn render_alert_banner(&mut self, ui: &mut egui::Ui) {
        let tokens = *self.theme.tokens();
        let crit_bg = self.theme.crit_bg();
        let warn_bg = self.theme.warn_bg();
        if let Some(err) = self.runtime_error.clone() {
            let mut dismiss = false;
            Panel::top("orca_crit_alert_panel")
                .show_separator_line(false)
                .frame(
                    Frame::NONE
                        .fill(crit_bg)
                        .stroke(Stroke::new(1.0, tokens.down))
                        .inner_margin(Margin::symmetric(10, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ERROR:")
                                .size(11.0)
                                .strong()
                                .color(tokens.down),
                        );
                        ui.label(RichText::new(&err).size(11.0).color(tokens.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("DISMISS").clicked() {
                                dismiss = true;
                            }
                        });
                    });
                });
            if dismiss {
                self.runtime_error = None;
            }
        } else if let Some(notice) = &self.ws_notice {
            Panel::top("orca_warn_alert_panel")
                .show_separator_line(false)
                .frame(
                    Frame::NONE
                        .fill(warn_bg)
                        .stroke(Stroke::new(1.0, tokens.warn))
                        .inner_margin(Margin::symmetric(10, 4)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("NOTICE:")
                                .size(11.0)
                                .strong()
                                .color(tokens.warn),
                        );
                        ui.label(RichText::new(notice).size(11.0).color(tokens.text));
                    });
                });
        }
    }

    fn render_active_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.auth.is_none() && !self.offline_preview {
            self.render_sign_in_view(ui);
            return;
        }

        match self.active_view {
            ViewId::Monitor => self.render_monitor_view(ui),
            ViewId::Alpha => self.render_alpha_view(ui),
            ViewId::Heatmap => self.render_placeholder_card(
                ui,
                "HEAT",
                "GLOBAL MARKET HEATMAP (M4)",
                "Interactive multi-asset treemap heatmap powered by egui::Painter will render here in Milestone 4.",
            ),
            ViewId::GlobalMap => self.render_placeholder_card(
                ui,
                "MAP",
                "UNIFIED GLOBAL GEOINT MAP (M4)",
                "Native walkers map with Chokepoints, Shipping Lanes, Vessels AIS, Flights ADS-B, and Macro Choropleth layers will render here in Milestone 4.",
            ),
            ViewId::News => self.render_placeholder_card(
                ui,
                "NEWS",
                "NEWS INTELLIGENCE & SOCIAL FEED (M5)",
                "Full institutional news wire, article reader/translator, and social conversation panel will render here in Milestone 5.",
            ),
            ViewId::SystemLog => self.render_log_view(ui),
            ViewId::Settings => self.render_settings_view(ui, ctx),
            ViewId::Research => self.render_placeholder_card(
                ui,
                "RESEARCH",
                "PRIVATE RESEARCH WORKSPACE (M5)",
                "Private Research scanner and relative strength workspace will render here in Milestone 5.",
            ),
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
        if self.show_help_modal {
            let mut open = true;
            egui::Window::new("HELP · ORCA Enterprise Terminal Commands")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(520.0)
                .show(ctx, |ui| {
                    for (cmd, desc) in [
                        ("BTC · ETH · SOL · GOLD · NAS", "Switch active symbol"),
                        ("1M · 5M · 15M · 1H · 4H", "Change candle timeframe"),
                        ("MON · ALPHA · HEATMAP · MAP · NEWS · LOG · SET", "Navigate views (F1–F7)"),
                        ("DARK · LIGHT · SYSTEM · PITCHBLACK · OBSIDIAN", "Switch Bloomberg theme"),
                        ("LOGIN / UNIV / HELP", "Open Account, Symbols, or Help"),
                        ("/ or `", "Focus command bar when not typing"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(cmd)
                                    .monospace()
                                    .strong()
                                    .color(self.theme.amber()),
                            );
                            ui.label(RichText::new(desc).color(self.theme.text_2()));
                        });
                    }
                });
            if !open {
                self.show_help_modal = false;
            }
        }

        if self.show_universe_modal {
            let mut open = true;
            let mut picked_symbol = None;
            egui::Window::new("SYMBOLS · Multi-Asset Universe")
                .open(&mut open)
                .collapsible(false)
                .default_size([440.0, 420.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Filter:");
                        ui.text_edit_singleline(&mut self.universe_filter);
                    });
                    ui.separator();
                    let filter = self.universe_filter.trim().to_ascii_uppercase();
                    egui::ScrollArea::vertical()
                        .id_salt("universe_modal_scroll")
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for sym in &self.symbols {
                                if !filter.is_empty() && !sym.to_ascii_uppercase().contains(&filter) {
                                    continue;
                                }
                                let is_active = sym == &self.active_symbol;
                                if ui.selectable_label(is_active, sym).clicked() {
                                    picked_symbol = Some(sym.clone());
                                }
                            }
                        });
                });
            if let Some(sym) = picked_symbol {
                self.show_universe_modal = false;
                self.select_symbol(sym);
            } else if !open {
                self.show_universe_modal = false;
            }
        }

        if self.show_auth_modal {
            let mut open = true;
            egui::Window::new("LOGIN · ORCA Enterprise Account")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
                .show(ctx, |ui| {
                    if let Some(profile) = &self.auth {
                        let ident = profile
                            .name
                            .as_deref()
                            .or(profile.email.as_deref())
                            .unwrap_or("Authenticated User");
                        ui.label(
                            RichText::new(format!("SIGNED IN · {ident}"))
                                .strong()
                                .color(self.theme.amber()),
                        );
                        if let Some(email) = &profile.email {
                            ui.label(RichText::new(email).color(self.theme.text_2()));
                        }
                        ui.add_space(8.0);
                        if ui
                            .add_enabled(!self.auth_busy, egui::Button::new("SIGN OUT"))
                            .clicked()
                        {
                            self.trigger_sign_out();
                        }
                    } else {
                        ui.label(
                            RichText::new("SIGN IN TO ACCESS MARKET DATA")
                                .strong()
                                .color(self.theme.amber()),
                        );
                        ui.add_space(8.0);
                        let btn = egui::Button::new(
                            RichText::new(if self.auth_busy {
                                "AWAITING BROWSER SIGN-IN…"
                            } else {
                                "SIGN IN WITH GOOGLE"
                            })
                            .strong()
                            .color(self.theme.on_amber()),
                        )
                        .fill(self.theme.amber());
                        if ui.add_enabled(!self.auth_busy, btn).clicked() {
                            self.trigger_google_login();
                        }
                        if let Some(err) = &self.auth_error {
                            ui.label(RichText::new(err).color(self.theme.down()));
                        }
                    }
                });
            if !open {
                self.show_auth_modal = false;
            }
        }
    }
}

impl eframe::App for OrcaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_backend();
        self.poll_f1_feeds();
        if self.theme.preference() == ThemePreference::System
            && self.theme.sync_system_theme(ctx.system_theme())
        {
            self.theme.apply_to_egui(ctx);
            self.chart_panel.set_theme(&self.theme);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_backend();
        self.poll_f1_feeds();
        self.handle_global_shortcuts(&ctx);

        let mut pending_topbar_action = None;
        Panel::top("orca_command_bar_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bar_2()))
            .show(ui, |ui| {
                pending_topbar_action = render_command_bar(
                    ui,
                    &self.theme,
                    &self.active_symbol,
                    &mut self.cmd_input,
                    self.cmd_hint.as_deref(),
                    self.auth.as_ref(),
                    &mut self.focus_cmd_requested,
                );
            });

        if let Some(topbar_action) = pending_topbar_action {
            match topbar_action {
                TopBarAction::SubmitCommand(cmd) => self.execute_command(&ctx, &cmd),
                TopBarAction::OpenUniverse => self.show_universe_modal = true,
                TopBarAction::OpenAuth => self.show_auth_modal = true,
            }
        }

        let mut clicked_view = None;
        Panel::top("orca_fkeys_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bg()))
            .show(ui, |ui| {
                clicked_view = render_fkeys(
                    ui,
                    &self.theme,
                    self.active_view,
                    &self.active_symbol,
                    self.auth.is_some(),
                    self.research_enabled,
                );
            });
        if let Some(view) = clicked_view {
            self.set_active_view(view);
        }

        self.render_alert_banner(ui);

        let mut status_action = None;
        Panel::bottom("orca_status_line_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bar_2()))
            .show(ui, |ui| {
                status_action = render_status_line(
                    ui,
                    &self.theme,
                    self.ws_connected,
                    self.tick_msg_count,
                    self.ticks.len(),
                    env!("CARGO_PKG_VERSION"),
                );
            });
        if let Some(action) = status_action {
            match action {
                StatusAction::ToggleTheme => {
                    self.theme.toggle_light_dark();
                    self.apply_theme_and_persist(&ctx);
                }
                StatusAction::ToggleSurface => {
                    let next = match self.theme.dark_surface() {
                        DarkSurface::Obsidian => DarkSurface::PitchBlack,
                        DarkSurface::PitchBlack => DarkSurface::Obsidian,
                    };
                    self.theme.set_dark_surface(next);
                    self.apply_theme_and_persist(&ctx);
                }
            }
        }

        CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(self.theme.bg())
                    .inner_margin(Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| {
                self.render_active_view(ui, &ctx);
            });

        self.render_modals(&ctx);
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.bg().to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        self.monitor.live_tv.shutdown();
        self.core.shutdown();
    }
}

fn load_last_chart_from_db(core: &CoreServices) -> (String, String) {
    let default_sym = "BTCUSDT_PERP".to_string();
    let default_tf = "5".to_string();
    let Ok(Some(raw)) = core.db().get_setting(LAST_CHART_KEY) else {
        return (default_sym, default_tf);
    };
    let parsed: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return (default_sym, default_tf),
    };
    let sym = parsed["symbol"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(default_sym);
    let tf = parsed["tf"]
        .as_str()
        .map(str::trim)
        .filter(|s| matches!(*s, "1" | "5" | "15" | "60" | "240"))
        .map(str::to_string)
        .unwrap_or(default_tf);
    (sym, tf)
}

async fn load_all_symbols(pia: &PiaService) -> Result<Vec<String>, String> {
    let mut symbols = Vec::new();
    let mut offset = 0_u32;
    let page_size = 500_u32;
    loop {
        let page = pia.get_symbols(Some(page_size), Some(offset)).await?;
        let Some(items) = page.get("items").and_then(|v| v.as_array()) else {
            break;
        };
        let page_count = items.len() as u32;
        for item in items {
            if let Some(sym) = item.get("symbol").and_then(|v| v.as_str()) {
                let clean = sym.trim();
                if !clean.is_empty() && !symbols.iter().any(|existing| existing == clean) {
                    symbols.push(clean.to_string());
                }
            }
        }
        let total = page.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if page_count == 0 || (total > 0 && symbols.len() as u32 >= total) || page_count < page_size
        {
            break;
        }
        offset = offset.saturating_add(page_size);
    }
    Ok(symbols)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ResolvedTheme;
    use egui::Color32;

    fn test_app() -> (OrcaApp, std::path::PathBuf, egui::Context) {
        let dir = std::env::temp_dir().join(format!(
            "orca-app-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let paths = AppPaths::from_data_dir(dir.clone());
        let ctx = egui::Context::default();
        let ctx_repaint = ctx.clone();
        let core = Arc::new(
            CoreServices::new(paths, Arc::new(move || ctx_repaint.request_repaint()))
                .expect("CoreServices::new should succeed"),
        );
        let app = OrcaApp::with_core(core, &ctx);
        (app, dir, ctx)
    }

    #[test]
    fn theme_resolved_dark_surface_matches_clear_color() {
        let mut theme = OrcaTheme::default();
        assert_eq!(
            theme.bg().to_normalized_gamma_f32(),
            Color32::from_rgb(0x08, 0x09, 0x0b).to_normalized_gamma_f32()
        );
        theme.set_dark_surface(DarkSurface::PitchBlack);
        assert_eq!(
            theme.bg().to_normalized_gamma_f32(),
            Color32::from_rgb(0x00, 0x00, 0x00).to_normalized_gamma_f32()
        );
        theme.set_preference(ThemePreference::Light);
        assert_eq!(theme.resolved(), ResolvedTheme::Light);
    }

    #[test]
    fn drain_backend_updates_connection_symbols_ticks_and_logs() {
        let (mut app, dir, _ctx) = test_app();
        app.core.emit(CoreEvent::RealtimeConnected(true));
        app.core.emit(CoreEvent::SymbolsLoaded(vec![
            "XAUUSD".to_string(),
            "BTCUSDT_PERP".to_string(),
        ]));
        app.core.ticks().push(MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 98_500.0,
            t: 1_700_000_000_000,
            v: 2.5,
            d: 1,
            chg24: Some(1.75),
            ..Default::default()
        });

        app.drain_backend();

        assert!(app.ws_connected);
        assert_eq!(app.symbols, vec!["XAUUSD", "BTCUSDT_PERP"]);
        assert_eq!(app.tick_msg_count, 1);
        assert_eq!(
            app.ticks.get("BTCUSDT_PERP").map(|t| t.p),
            Some(98_500.0)
        );
        assert!(!app.log_lines.is_empty());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn execute_command_updates_view_symbol_tf_and_theme() {
        let (mut app, dir, ctx) = test_app();
        app.symbols = vec!["XAUUSD".to_string(), "FH_NAS100".to_string()];

        app.execute_command(&ctx, "MAP");
        assert_eq!(app.active_view, ViewId::GlobalMap);

        app.execute_command(&ctx, "gold");
        assert_eq!(app.active_symbol, "XAUUSD");

        app.execute_command(&ctx, "15m");
        assert_eq!(app.active_tf, "15");

        app.execute_command(&ctx, "light");
        assert_eq!(app.theme.resolved(), ResolvedTheme::Light);

        app.execute_command(&ctx, "pitchblack");
        app.execute_command(&ctx, "dark");
        assert_eq!(app.theme.dark_surface(), DarkSurface::PitchBlack);
        assert_eq!(app.theme.bg(), Color32::from_rgb(0x00, 0x00, 0x00));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_last_chart_restores_persisted_symbol_and_timeframe() {
        let dir = std::env::temp_dir().join(format!(
            "orca-last-chart-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let paths = AppPaths::from_data_dir(dir.clone());
        let ctx = egui::Context::default();
        let core = Arc::new(
            CoreServices::new(paths, Arc::new(|| {})).expect("CoreServices::new should succeed"),
        );
        core.db()
            .set_setting(
                LAST_CHART_KEY,
                r#"{"symbol":"XAUUSD","tf":"60"}"#,
            )
            .expect("persist last chart");

        let app = OrcaApp::with_core(core, &ctx);
        assert_eq!(app.active_symbol, "XAUUSD");
        assert_eq!(app.active_tf, "60");

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_candles_loaded_and_ticks_update_chart_panel() {
        let (mut app, dir, _ctx) = test_app();
        app.core.emit(CoreEvent::CandlesLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            timeframe: "5".to_string(),
            bars: vec![
                serde_json::json!({"time": 1_699_999_800, "open": 95_000.0, "high": 95_100.0, "low": 94_900.0, "close": 95_050.0, "volume": 10.0}),
                serde_json::json!({"time": 1_700_000_100, "open": 95_050.0, "high": 95_200.0, "low": 95_000.0, "close": 95_150.0, "volume": 12.0}),
            ],
            source: "PIA".to_string(),
        });
        // Stale event for another symbol should be ignored.
        app.core.emit(CoreEvent::CandlesLoaded {
            symbol: "XAUUSD".to_string(),
            timeframe: "5".to_string(),
            bars: vec![
                serde_json::json!({"time": 1_700_000_100, "open": 2_600.0, "high": 2_610.0, "low": 2_590.0, "close": 2_605.0}),
            ],
            source: "PIA".to_string(),
        });
        app.drain_backend();

        assert!(!app.chart_panel.is_sample_data());
        assert_eq!(app.chart_panel.bars().len(), 2);

        app.core.ticks().push(MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 95_325.0,
            t: 1_700_000_250_000,
            v: 3.0,
            d: 1,
            ..Default::default()
        });
        app.drain_backend();

        let last = app.chart_panel.bars().last().expect("last chart bar");
        assert_eq!(last.high, 95_325.0);
        assert_eq!(last.close, 95_325.0);
        assert_eq!(last.volume, 15.0);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_does_not_splice_live_ticks_onto_sample_bars() {
        let (mut app, dir, _ctx) = test_app();
        assert!(app.chart_panel.is_sample_data());
        let before_bars = app.chart_panel.bars().to_vec();
        let active_symbol = app.active_symbol.clone();
        let future_ts_ms = Utc::now().timestamp_millis() + 60_000;

        app.core.ticks().push(MarketTick {
            s: active_symbol.clone(),
            p: 199_999.5,
            t: future_ts_ms,
            v: 42.0,
            d: 1,
            ..Default::default()
        });
        app.drain_backend();

        assert!(app.chart_panel.is_sample_data());
        assert_eq!(app.tick_msg_count, 1);
        assert_eq!(
            app.ticks.get(&active_symbol).map(|t| t.p),
            Some(199_999.5)
        );
        assert_eq!(app.chart_panel.bars(), before_bars.as_slice());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn trigger_sign_out_failure_keeps_realtime_running_and_preserves_auth_state() {
        let (mut app, dir, _ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.realtime_started = true;
        app.ws_connected = true;
        app.core
            .block_on(app.core.pia().start_realtime(vec!["BTCUSDT_PERP".to_string()]))
            .expect("core runtime should be active")
            .expect("start_realtime");
        assert!(app.core.pia().is_realtime_running());

        app.trigger_sign_out_with(|| Err("keyring locked".to_string()));
        assert!(app.auth_busy);

        let deadline = Instant::now() + Duration::from_secs(2);
        while app.auth_busy {
            assert!(Instant::now() < deadline, "sign-out task timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.drain_backend();
        }

        assert!(app.auth.is_some());
        assert!(app.realtime_started);
        assert!(app.core.pia().is_realtime_running());
        assert_eq!(
            app.runtime_error.as_deref(),
            Some("Sign-out failed: keyring locked")
        );

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn trigger_sign_out_success_stops_realtime_and_clears_auth_state() {
        let (mut app, dir, _ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.realtime_started = true;
        app.ws_connected = true;
        app.core
            .block_on(app.core.pia().start_realtime(vec!["BTCUSDT_PERP".to_string()]))
            .expect("core runtime should be active")
            .expect("start_realtime");
        assert!(app.core.pia().is_realtime_running());

        app.trigger_sign_out_with(|| Ok(()));
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.auth_busy {
            assert!(Instant::now() < deadline, "sign-out task timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.drain_backend();
        }

        assert!(app.auth.is_none());
        assert!(!app.realtime_started);
        assert!(!app.ws_connected);
        assert!(!app.core.pia().is_realtime_running());
        assert!(app.chart_panel.is_sample_data());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_populates_monitor_orderbook_news_calendar_liquidity_and_fear_greed() {
        let (mut app, dir, _ctx) = test_app();

        app.core.emit(CoreEvent::PricesLoaded(serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "name": "Bitcoin Perp",
                    "category": "Crypto",
                    "price": 95_100.0,
                    "change_24h_pct": 2.4,
                    "received_at_ms": 1_700_000_000_000_i64
                }
            ]
        })));
        app.core.emit(CoreEvent::OrderbookLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            payload: serde_json::json!({
                "symbol": "BTCUSDT_PERP",
                "is_live": true,
                "bids": [[95_090.0, 2.0]],
                "asks": [[95_110.0, 3.0]]
            }),
        });
        app.core.emit(CoreEvent::NewsLoaded(serde_json::json!({
            "items": [
                {
                    "id": "news-1",
                    "title": "Bitcoin Liquidity Expands",
                    "source_name": "Reuters",
                    "published_at": 1_700_000_000
                }
            ]
        })));
        app.core.emit(CoreEvent::CalendarLoaded(serde_json::json!({
            "data": {
                "timezone": "UTC",
                "events": [
                    {
                        "id": "cal-1",
                        "title": "FOMC Rate Decision",
                        "country": "US",
                        "date": "2026-12-16",
                        "time": "19:00",
                        "impact": "high"
                    }
                ]
            }
        })));
        app.core.emit(CoreEvent::UsLiquidityLoaded(serde_json::json!({
            "provider": {
                "score": 68,
                "label": "Expanding",
                "net_liquidity": 6.18,
                "trend": 1.25,
                "components": [
                    { "series": "WALCL", "unit": "T", "value": 7.05, "date": "2026-12-16" },
                    { "series": "WTREGEN", "unit": "T", "value": 0.72, "date": "2026-12-16" },
                    { "series": "RRPONTSYD", "unit": "T", "value": 0.15, "date": "2026-12-16" }
                ]
            }
        })));
        app.core.emit(CoreEvent::FearGreedLoaded(serde_json::json!({
            "score": 71.0,
            "label": "Greed",
            "components": [
                { "name": "Momentum", "val": 75.0 }
            ]
        })));
        let mut quote = orca_core::treasury::TreasuryQuote::default();
        quote.last = 4.32;
        quote.pct = Some(0.55);
        quote.received_at = "2026-12-16T12:00:00Z".to_string();
        app.core.emit(CoreEvent::TreasuryLoaded(quote));

        app.drain_backend();

        assert_eq!(app.monitor.watchlist_rows.len(), 1);
        assert_eq!(app.monitor.watchlist_rows[0].symbol, "BTCUSDT_PERP");
        assert_eq!(
            app.monitor.orderbook.as_ref().map(|b| b.symbol.as_str()),
            Some("BTCUSDT_PERP")
        );
        assert_eq!(app.monitor.news.len(), 1);
        assert_eq!(app.monitor.news[0].id, "news-1");
        assert_eq!(app.monitor.calendar.len(), 1);
        assert_eq!(app.monitor.calendar[0].title, "FOMC Rate Decision");
        assert_eq!(
            app.monitor.us_liquidity.as_ref().and_then(|l| l.score),
            Some(68)
        );
        assert_eq!(
            app.monitor.fear_greed.as_ref().map(|fg| fg.label.as_str()),
            Some("Greed")
        );
        assert_eq!(
            app.monitor.treasury_row.as_ref().map(|r| r.symbol.as_str()),
            Some("US10Y")
        );

        app.monitor.live_tv.shutdown();
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }
}
