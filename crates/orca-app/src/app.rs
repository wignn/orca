use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use egui::{
    Align, CentralPanel, CornerRadius, Frame, Key, Layout, Margin, Panel, RichText, Stroke,
};
use orca_core::{
    ai_agent::{
        compute_technical_analysis, load_config_with_keyring, persist_keyring_credentials,
        run_agent_turn, serialize_config_without_secret, test_ai_connection, AgentChatMessage,
        AgentTurnContext, AiChartCommand, BarSnapshot,
    },
    ai_credentials,
    alert_delivery::{deliver_alert, AlertDeliveryConfig, AlertNotificationPayload},
    auth::{self, AuthProfile},
    discord_rpc::DiscordPresenceUpdate,
    market_ipc::MarketTick,
    paths::AppPaths,
    private_analytics,
    updater::{
        check_for_updates, download_and_verify_update_with_progress, UpdateCheckResult, UpdateInfo,
    },
    CoreEvent, CoreServices, PiaService, RepaintHook,
};

use crate::charts::{
    datafeed::OrcaDatafeed,
    orderflow::{
        build_cvd_indicator, build_session_vp_price_lines, compute_cvd_series,
        compute_session_volume_profile,
    },
    replay::ReplayController,
    OrcaChartPanel, AI_DRAWING_GROUP,
};
use crate::shell::{
    command_bar_id, handle_frameless_window_chrome, paint_frameless_window_border,
    parse_command_with_symbols, render_command_bar, render_custom_titlebar, render_fkeys,
    render_login_overlay_chrome, render_status_line, CommandAction, FKeysAction, StatusAction,
    TopBarAction, ViewId, WindowGeometryPrefs, LOGIN_WINDOW_SIZE, OFFLINE_WINDOW_SIZE,
    PRIORITY_SYMBOLS, TERMINAL_MIN_SIZE, TERMINAL_WINDOW_SIZE,
};
use crate::theme::{DarkSurface, OrcaTheme, ThemePreference};
use crate::views::alpha::{
    ai_agent::{
        compute_committee_risk_assessment, evaluate_sentinel_confluence, render_ai_agent_panel,
        AiAgentPanelAction, AiAgentPanelState,
    },
    alerts::{render_alerts_panel, AlertDirection, AlertsPanelAction, AlertsState, TriggeredAlert},
    dom::{render_dom_ladder_panel, DomLadderState, DomPanelAction},
    journal::{render_journal_panel, JournalPanelAction, TradeJournalState},
    paper::{
        render_import_export_modal, render_paper_trading_panel, PaperPanelAction, PaperTradingState,
    },
    piascript::{
        bars_to_pia_candles, pia_plot_to_indicator, pia_signals_to_markers, render_piascript_panel,
        PiaScriptPanelAction, PiaScriptPanelState,
    },
    screener::{render_screener_panel, ScreenerFilter},
    split::{
        render_split_grid, AlphaSplitState, SplitGridMode, SplitLayoutPrefs, SplitPaneAction,
        SplitSyncField,
    },
    workspace::{self, Action as AlphaAction, BottomTab, Range as AlphaRange, SidebarTab},
};
use crate::views::auth_screen::{
    decode_circular_avatar, load_login_bg_texture, paint_login_wallpaper, render_account_modal,
    render_help_modal, render_login_window, render_startup_update_screen, AuthScreenAction,
    StartupUpdateAction,
};
use crate::views::command_palette::{
    render_command_palette, CommandPaletteAction, CommandPaletteState,
};
use crate::views::detached::{
    render_detached_chart_windows, DetachedChartAction, DetachedChartWindow, MAX_DETACHED_CHARTS,
};
use crate::views::global_map::{
    render_global_map_view, AisFeedStatus, GlobalMapAction, GlobalMapState, MapTileKey,
};
use crate::views::heatmap::{render_heatmap_view, HeatmapViewAction, HeatmapViewState};
use crate::views::inspector::{render_instrument_inspector, InspectorAction, InspectorState};
use crate::views::monitor::{models::NewsWireItem, MonitorAction, MonitorState};
use crate::views::news::{
    render_news_reader_modal, render_news_view, render_social_lightbox_modal,
    render_social_media_gallery, CachedTranslation, NewsReaderAction, NewsReaderState,
    NewsViewAction, NewsViewState, SocialLightboxAction, SocialLightboxState,
};
use crate::views::research::{render_research_view, ResearchAction, ResearchViewState};
use crate::views::settings::{
    effective_news_target_lang, format_download_progress, format_notes_preview, render_progress_bar,
    render_settings_view as render_legacy_settings_matrix, AudioConfig, DiscordRpcPrefs,
    NewsLocalePrefs, SettingsAction, SettingsTelemetry, SettingsViewState, UpdaterStatus,
    AI_AGENT_CONFIG_KEY, AUDIO_CONFIG_KEY, DISCORD_RPC_KEY, NEWS_LOCALE_KEY,
};
use crate::views::symbol_picker::build_instruments;
use crate::views::watchlist_groups::{WatchlistGroupsState, GROUP_ALL_ID, GROUP_FAVORITES_ID};
use egui_charts::model::Instrument;
use egui_charts::ui::top_toolbar::components::{SymbolSearchConfig, SymbolSearchDialog};
use egui_charts::widget::SeriesId;
use egui_charts::{
    config::DrawingToolType,
    icons::icons,
    model::{LineStyle, Marker, PriceLine},
};
use orca_core::piascript::PiaScriptEngine;

const MAX_LOG_LINES: usize = 500;
const LAST_CHART_KEY: &str = "orca_last_chart";
const ALPHA_CHART_PREFS_KEY: &str = "orca_alpha_chart_prefs_v1";
const RECENT_SYMBOLS_KEY: &str = "orca_recent_symbols_v1";
const MAX_RECENT_SYMBOLS: usize = 8;
const MAX_CONCURRENT_DAILY_CHANGE: usize = 4;
const MAX_DAILY_CHANGE_QUEUE: usize = 80;
const STARTUP_UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone)]
struct AlertToastBanner {
    id: String,
    symbol: String,
    title: String,
    detail: String,
    expires_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupUpdateGate {
    Checking { started_at: Instant },
    Updating,
    Done,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct AlphaChartPrefs {
    chart_type: String,
    alpha_preset: bool,
    dismissed_preset_studies: Vec<String>,
}

impl Default for AlphaChartPrefs {
    fn default() -> Self {
        Self {
            chart_type: "Candles".to_string(),
            alpha_preset: true,
            dismissed_preset_studies: Vec::new(),
        }
    }
}

pub struct OrcaApp {
    pub core: Arc<CoreServices>,
    repaint: RepaintHook,
    datafeed: Option<Arc<OrcaDatafeed>>,
    pub auth: Option<AuthProfile>,
    auth_avatar_url: Option<String>,
    auth_avatar_tex: Option<egui::TextureHandle>,
    auth_avatar_tx: tokio::sync::mpsc::UnboundedSender<crate::views::monitor::thumbs::ThumbFetchOutcome>,
    auth_avatar_rx:
        tokio::sync::mpsc::UnboundedReceiver<crate::views::monitor::thumbs::ThumbFetchOutcome>,
    pub auth_checked: bool,
    pub auth_busy: bool,
    pub auth_error: Option<String>,
    auth_login_cancel: Option<Arc<AtomicBool>>,
    pub active_view: ViewId,
    pub active_symbol: String,
    pub active_tf: String,
    pub symbols: Vec<String>,
    recent_symbols: Vec<String>,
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
    show_auth_modal: bool,
    symbol_search: SymbolSearchDialog,
    command_palette: CommandPaletteState,
    symbol_instruments: Vec<Instrument>,
    window_login_mode: Option<bool>,
    startup_update_gate: StartupUpdateGate,
    terminal_geometry: Option<WindowGeometryPrefs>,
    terminal_geometry_dirty: bool,
    last_geometry_sync: Instant,
    login_bg_tex: Option<egui::TextureHandle>,
    pub offline_preview: bool,
    pub chart_panel: OrcaChartPanel,
    pub monitor: MonitorState,
    alpha_alerts: AlertsState,
    alert_toasts: VecDeque<AlertToastBanner>,
    alpha_paper: PaperTradingState,
    alpha_journal: TradeJournalState,
    alpha_split: AlphaSplitState,
    alpha_split_target_slot: Option<usize>,
    alpha_dom: DomLadderState,
    alpha_show_session_vp: bool,
    alpha_show_cvd: bool,
    alpha_cvd_series: Option<SeriesId>,
    alpha_piascript: PiaScriptPanelState,
    alpha_ai: AiAgentPanelState,
    alpha_screener: ScreenerFilter,
    alpha_sidebar: Option<SidebarTab>,
    alpha_bottom_panel: Option<BottomTab>,
    alpha_watchlist_filter: String,
    alpha_study_catalog: Vec<String>,
    alpha_study_filter: String,
    alpha_loaded_drawings: std::collections::HashSet<String>,
    alpha_last_ind_fingerprint: String,
    alpha_last_ind_check: Instant,
    alpha_range: Option<AlphaRange>,
    alpha_date_open: bool,
    alpha_date_input: String,
    alpha_replay: ReplayController,
    alpha_script_series: Vec<SeriesId>,
    alpha_footprint_active: bool,
    alpha_footprint_show_profile: bool,
    alpha_footprint_snapshot: Option<crate::charts::footprint::FootprintSnapshot>,
    alpha_footprint_status: Option<String>,
    alpha_footprint_fetching: bool,
    alpha_footprint_last_poll: Option<Instant>,
    detached_charts: Vec<DetachedChartWindow>,
    detached_chart_seq: u64,
    settings_state: SettingsViewState,
    heatmap_view: HeatmapViewState,
    global_map: GlobalMapState,
    map_tile_tx: std::sync::mpsc::Sender<(MapTileKey, Option<egui::ColorImage>)>,
    map_tile_rx: std::sync::mpsc::Receiver<(MapTileKey, Option<egui::ColorImage>)>,
    research_view: ResearchViewState,
    research_req_seq: u64,
    show_inspector: bool,
    inspector_state: InspectorState,
    alpha_news_show_social: bool,
    news_view: NewsViewState,
    news_reader: Option<NewsReaderState>,
    social_lightbox: Option<SocialLightboxState>,
    last_candles_summary: Option<String>,
    daily_change_queue: VecDeque<String>,
    daily_change_in_flight: HashSet<String>,
    ws_notice: Option<String>,
    runtime_error: Option<String>,
}

impl OrcaApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        offline_preview: bool,
        start_in_login_mode: bool,
    ) -> Result<Self, String> {
        let paths = AppPaths::resolve()?;
        let egui_ctx = cc.egui_ctx.clone();
        let repaint: RepaintHook = Arc::new(move || egui_ctx.request_repaint());
        let core = Arc::new(CoreServices::new(paths, repaint)?);
        let mut app = Self::with_core(core, &cc.egui_ctx);
        app.window_login_mode = Some(start_in_login_mode);
        if offline_preview {
            app.auth_checked = true;
            app.offline_preview = true;
            app.active_tf = "1".to_owned();
            app.fetch_active_candles();
            app.set_active_view(ViewId::Alpha);
        } else {
            app.spawn_auth_check();
            app.spawn_detect_ip_locale(false);
            if std::env::var_os("ORCA_SKIP_MEDIA_BOOTSTRAP").is_none() {
                app.spawn_media_runtime_bootstrap();
            }
            if !cfg!(test) && std::env::var_os("ORCA_SKIP_STARTUP_UPDATE").is_none() {
                app.startup_update_gate = StartupUpdateGate::Checking {
                    started_at: Instant::now(),
                };
                app.spawn_update_check(true);
            }
        }
        Ok(app)
    }

    pub fn with_core(core: Arc<CoreServices>, ctx: &egui::Context) -> Self {
        let theme = OrcaTheme::load_from_db(core.db());
        sync_theme_to_egui(ctx, &theme);

        let ctx_repaint = ctx.clone();
        let repaint: RepaintHook = Arc::new(move || ctx_repaint.request_repaint());

        let (initial_symbol, initial_tf) = load_last_chart_from_db(&core);
        let initial_symbols: Vec<String> =
            PRIORITY_SYMBOLS.iter().map(|s| (*s).to_string()).collect();
        let symbol_instruments = build_instruments(&initial_symbols);
        let mut symbol_search = SymbolSearchDialog::new().with_config(SymbolSearchConfig {
            show_exchange: true,
            show_description: true,
            max_results: 80,
            min_search_len: 1,
        });
        let recent_symbols = load_recent_symbols_from_db(core.db(), &initial_symbol);
        symbol_search.set_recent_symbols(recent_symbols.clone());
        let terminal_geometry = WindowGeometryPrefs::load_from_db(core.db());
        let (auth_avatar_tx, auth_avatar_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut chart_panel = OrcaChartPanel::new(&initial_symbol, &initial_tf, &theme);
        chart_panel.load_sample_bars();
        let initial_summary = format!(
            "{initial_symbol} ({initial_tf}) · {} bars [SAMPLE]",
            chart_panel.bars().len()
        );
        let mut monitor = MonitorState::new(Arc::clone(&repaint));
        monitor.watchlist_groups = WatchlistGroupsState::load_from_db(core.db());
        let mut alpha_alerts = AlertsState {
            alerts: core.db().list_alerts().unwrap_or_default(),
            ..AlertsState::default()
        };
        alpha_alerts.load_meta_from_db(core.db());
        let alert_delivery = AlertDeliveryConfig::load_from_db(core.db());
        let alpha_paper = core
            .db()
            .load_paper_account("default")
            .ok()
            .flatten()
            .and_then(|raw| PaperTradingState::from_json(&raw).ok())
            .unwrap_or_default();
        let alpha_journal = TradeJournalState::load_from_db(core.db());
        let split_prefs = SplitLayoutPrefs::load_from_db(core.db());
        let alpha_split = AlphaSplitState::from_prefs(split_prefs, &initial_symbol, &theme, None);

        let raw_ai = core.db().get_setting(AI_AGENT_CONFIG_KEY).ok().flatten();
        let (ai_config, credential_error) = load_config_with_keyring(raw_ai.as_deref());
        let audio = core
            .db()
            .get_setting(AUDIO_CONFIG_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<AudioConfig>(&s).ok())
            .unwrap_or_default();
        let news_locale = core
            .db()
            .get_setting(NEWS_LOCALE_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<NewsLocalePrefs>(&s).ok())
            .unwrap_or_default();
        let discord_prefs = core
            .db()
            .get_setting(DISCORD_RPC_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<DiscordRpcPrefs>(&s).ok())
            .unwrap_or_default();
        let settings_state = SettingsViewState {
            ai_draft: ai_config.clone(),
            ai_config,
            credential_error,
            audio,
            news_locale,
            discord_prefs,
            alert_delivery,
            ..SettingsViewState::default()
        };

        let alpha_prefs = core
            .db()
            .get_setting(ALPHA_CHART_PREFS_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<AlphaChartPrefs>(&s).ok())
            .unwrap_or_default();
        chart_panel.set_chart_type(OrcaChartPanel::parse_chart_type(&alpha_prefs.chart_type));
        chart_panel.set_alpha_preset(alpha_prefs.alpha_preset);
        chart_panel.set_dismissed_alpha_preset_studies(alpha_prefs.dismissed_preset_studies);

        let (map_tile_tx, map_tile_rx) = std::sync::mpsc::channel();
        let mut app = Self {
            core,
            repaint,
            datafeed: None,
            auth: None,
            auth_avatar_url: None,
            auth_avatar_tex: None,
            auth_avatar_tx,
            auth_avatar_rx,
            auth_checked: false,
            auth_busy: false,
            auth_error: None,
            auth_login_cancel: None,
            active_view: ViewId::Monitor,
            active_symbol: initial_symbol,
            active_tf: initial_tf,
            symbols: initial_symbols,
            recent_symbols,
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
            show_auth_modal: false,
            symbol_search,
            command_palette: CommandPaletteState::default(),
            symbol_instruments,
            window_login_mode: None,
            startup_update_gate: StartupUpdateGate::Done,
            terminal_geometry,
            terminal_geometry_dirty: false,
            last_geometry_sync: Instant::now(),
            login_bg_tex: None,
            offline_preview: false,
            chart_panel,
            monitor,
            alpha_alerts,
            alert_toasts: VecDeque::new(),
            alpha_paper,
            alpha_journal,
            alpha_split,
            alpha_split_target_slot: None,
            alpha_dom: DomLadderState::default(),
            alpha_show_session_vp: false,
            alpha_show_cvd: false,
            alpha_cvd_series: None,
            alpha_piascript: PiaScriptPanelState::default(),
            alpha_ai: AiAgentPanelState::default(),
            alpha_screener: ScreenerFilter::default(),
            alpha_sidebar: None,
            alpha_bottom_panel: None,
            alpha_watchlist_filter: String::new(),
            alpha_study_catalog: OrcaChartPanel::available_studies(),
            alpha_study_filter: String::new(),
            alpha_loaded_drawings: std::collections::HashSet::new(),
            alpha_last_ind_fingerprint: String::new(),
            alpha_last_ind_check: Instant::now(),
            alpha_range: None,
            alpha_date_open: false,
            alpha_date_input: String::new(),
            alpha_replay: ReplayController::new(),
            alpha_script_series: Vec::new(),
            alpha_footprint_active: false,
            alpha_footprint_show_profile: true,
            alpha_footprint_snapshot: None,
            alpha_footprint_status: None,
            alpha_footprint_fetching: false,
            alpha_footprint_last_poll: None,
            detached_charts: Vec::new(),
            detached_chart_seq: 0,
            settings_state,
            heatmap_view: HeatmapViewState::default(),
            global_map: GlobalMapState::default(),
            map_tile_tx,
            map_tile_rx,
            research_view: ResearchViewState::default(),
            research_req_seq: 0,
            show_inspector: false,
            inspector_state: InspectorState::default(),
            alpha_news_show_social: false,
            news_view: NewsViewState::default(),
            news_reader: None,
            social_lightbox: None,
            last_candles_summary: Some(initial_summary),
            daily_change_queue: VecDeque::new(),
            daily_change_in_flight: HashSet::new(),
            ws_notice: None,
            runtime_error: None,
        };

        app.sync_chart_indicators_from_db();
        app.alpha_last_ind_fingerprint = app
            .chart_panel
            .indicators_fingerprint(&app.alpha_script_series);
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

    fn spawn_media_runtime_bootstrap(&mut self) {
        let (need_ffmpeg, need_ytdlp) = self.monitor.live_tv.missing_media_tools();
        if !need_ffmpeg && !need_ytdlp {
            return;
        }
        self.push_log("INFO", "Auto-bundling LiveTV media runtime in background...");
        let paths = self.core.paths().clone();
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let mut ffmpeg_path = None;
            let mut ffplay_path = None;
            let mut ytdlp_path = None;
            let mut errors = Vec::new();

            if need_ytdlp {
                match orca_core::ytdlp::ensure_ytdlp_with_progress(&paths, &cancel, |_| {}).await {
                    Ok(path) => ytdlp_path = Some(path),
                    Err(err) => {
                        if !cancel.load(Ordering::SeqCst) {
                            errors.push(format!("yt-dlp: {err}"));
                        }
                    }
                }
            }

            if need_ffmpeg && !cancel.load(Ordering::SeqCst) {
                match orca_core::ffmpeg::ensure_ffmpeg_with_progress(&paths, &cancel, |_| {}).await
                {
                    Ok(installed) => {
                        ffmpeg_path = Some(installed.ffmpeg);
                        ffplay_path = installed.ffplay;
                    }
                    Err(err) => {
                        if !cancel.load(Ordering::SeqCst) {
                            errors.push(format!("ffmpeg: {err}"));
                        }
                    }
                }
            }

            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::MediaRuntimeReady {
                    ffmpeg: ffmpeg_path,
                    ffplay: ffplay_path,
                    ytdlp: ytdlp_path,
                    error: (!errors.is_empty()).then(|| errors.join("; ")),
                });
            }
        });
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

    fn is_startup_update_splash_active(&self) -> bool {
        !self.offline_preview && self.startup_update_gate != StartupUpdateGate::Done
    }

    fn is_login_only_mode(&self) -> bool {
        self.auth.is_none() && !self.offline_preview
    }

    fn is_compact_window_mode(&self) -> bool {
        !self.offline_preview && (self.is_startup_update_splash_active() || self.auth.is_none())
    }

    fn open_symbol_search(&mut self) {
        self.symbol_search.open();
    }

    fn cancel_google_login(&mut self) {
        if let Some(flag) = self.auth_login_cancel.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.auth_busy = false;
        self.push_log("INFO", "Google OAuth sign-in cancelled.");
    }

    fn trigger_google_login(&mut self) {
        if self.auth_busy {
            return;
        }
        self.auth_busy = true;
        self.auth_error = None;
        let login_cancel = Arc::new(AtomicBool::new(false));
        self.auth_login_cancel = Some(Arc::clone(&login_cancel));
        self.push_log("INFO", "Launching Google OAuth desktop sign-in...");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        if self
            .core
            .spawn(async move {
                match auth::google_login_with_cancel(&login_cancel).await {
                    Ok(profile) => events.emit(CoreEvent::AuthChanged(Some(profile))),
                    Err(err) => {
                        if !login_cancel.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
                            events.emit(CoreEvent::Error(format!("Google sign-in failed: {err}")));
                        }
                    }
                }
            })
            .is_none()
        {
            self.auth_login_cancel = None;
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

        self.push_log(
            "INFO",
            "Starting PIA realtime WebSocket and loading symbols...",
        );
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
                    events.emit(CoreEvent::Error(format!(
                        "PIA realtime start failed: {err}"
                    )));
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
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::PricesLoaded(prices));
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
                    self.stop_alpha_replay();
                    self.auth_checked = true;
                    self.auth_busy = false;
                    self.auth_login_cancel = None;
                    self.auth_error = None;
                    let next_avatar_url = profile
                        .as_ref()
                        .and_then(|p| p.avatar_url.as_deref())
                        .map(str::trim)
                        .filter(|u| !u.is_empty())
                        .map(str::to_string);
                    let signed_in = profile.is_some();
                    self.auth = profile;
                    if signed_in {
                        self.sync_auth_avatar(next_avatar_url);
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
                        self.enqueue_daily_change_targets();
                    } else {
                        self.auth_avatar_url = None;
                        self.auth_avatar_tex = None;
                        while self.auth_avatar_rx.try_recv().is_ok() {}
                        self.ws_connected = false;
                        self.realtime_started = false;
                        self.research_enabled = false;
                        self.ws_notice = None;
                        self.runtime_error = None;
                        self.daily_change_queue.clear();
                        self.daily_change_in_flight.clear();
                        self.monitor.clear_daily_cache();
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
                        Some(
                            "PIA realtime feed disconnected — reconnecting in background"
                                .to_string(),
                        )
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
                    if !self.alpha_replay.is_active()
                        && symbol.eq_ignore_ascii_case(&self.active_symbol)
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
                    for win in &mut self.detached_charts {
                        if win.symbol.eq_ignore_ascii_case(&symbol) && win.timeframe == timeframe {
                            if bars.is_empty() {
                                win.chart_panel.load_sample_bars();
                                win.status = Some("SAMPLE".to_string());
                            } else {
                                win.chart_panel.set_bars(&bars);
                                win.status = Some(format!(
                                    "{} bars [{source}]",
                                    win.chart_panel.bars().len()
                                ));
                            }
                        }
                    }
                    let _ = self
                        .alpha_split
                        .apply_candles(&symbol, &timeframe, &bars, &source);
                    self.push_log(
                        "INFO",
                        format!(
                            "Loaded {} bars for {symbol} tf={timeframe} ({source})",
                            bars.len()
                        ),
                    );
                }
                CoreEvent::SymbolsLoaded(syms) => {
                    let count = syms.len();
                    let previous_symbol = self.active_symbol.clone();
                    self.symbols = syms;
                    self.symbol_instruments = build_instruments(&self.symbols);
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
                    self.push_log(
                        "INFO",
                        format!("Loaded {count} instruments from PIA catalog"),
                    );
                    self.enqueue_daily_change_targets();
                }
                CoreEvent::Error(err) => {
                    self.auth_busy = false;
                    self.auth_login_cancel = None;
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
                    self.enqueue_daily_change_targets();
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
                CoreEvent::SocialPostsLoaded(payload) => {
                    if let Some(err) = payload
                        .get("error")
                        .or_else(|| payload.get("data").and_then(|d| d.get("error")))
                        .and_then(serde_json::Value::as_str)
                    {
                        self.push_log("WARN", format!("Social X feed fetch error: {err}"));
                    }
                    self.monitor.on_social_posts_loaded(&payload);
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
                CoreEvent::MaritimeLoaded(res) => {
                    if let Err(err) = &res {
                        self.push_log("WARN", format!("AIS maritime feed: {err}"));
                    }
                    self.global_map.on_maritime_loaded(res);
                }
                CoreEvent::FlightsLoaded(res) => {
                    if let Err(err) = &res {
                        self.push_log("WARN", format!("ADS-B flights feed: {err}"));
                    }
                    self.global_map.on_flights_loaded(res);
                }
                CoreEvent::FootprintLoaded {
                    symbol,
                    resolution,
                    payload,
                } => {
                    self.alpha_footprint_fetching = false;
                    if let Some(err) = payload.get("error").and_then(serde_json::Value::as_str) {
                        self.alpha_footprint_status = Some(err.to_string());
                    } else if resolve_footprint_symbol(&self.active_symbol) == Some(symbol.as_str())
                        && crate::charts::footprint::normalize_footprint_resolution(&self.active_tf)
                            == resolution
                    {
                        match crate::charts::footprint::parse_footprint_snapshot(
                            &payload,
                            &symbol,
                            &resolution,
                        ) {
                            Ok(snap) => {
                                let count = snap.candles.len();
                                self.alpha_footprint_snapshot = Some(snap);
                                self.alpha_footprint_status = Some(format!(
                                    "{symbol} ({resolution}) · {count} cluster candles"
                                ));
                            }
                            Err(err) => {
                                self.alpha_footprint_status = Some(err);
                            }
                        }
                    }
                }
                CoreEvent::DailyChangeLoaded {
                    symbol,
                    baseline_close,
                    spark_closes,
                    ok,
                } => {
                    let key = symbol.trim().to_ascii_uppercase();
                    self.daily_change_in_flight.remove(&key);
                    self.monitor
                        .on_daily_change_loaded(&key, baseline_close, spark_closes, ok);
                    self.pump_daily_change_queue();
                }
                CoreEvent::MediaRuntimeReady {
                    ffmpeg,
                    ffplay,
                    ytdlp,
                    error,
                } => {
                    let has_any = ffmpeg.is_some() || ffplay.is_some() || ytdlp.is_some();
                    self.monitor.live_tv.apply_runtime_paths(ffmpeg, ffplay, ytdlp);
                    if let Some(err) = error {
                        self.push_log(
                            "WARN",
                            format!("Background media runtime setup partial: {err}"),
                        );
                    } else if has_any {
                        self.push_log("INFO", "LiveTV media runtime ready");
                    }
                }
                CoreEvent::LocaleDetected(locale) => {
                    self.settings_state.detecting_ip = false;
                    self.settings_state.detected_locale = Some(locale);
                }
                CoreEvent::NewsArticleFetched { article_id, result } => {
                    let mut should_auto_translate = false;
                    if let Some(reader) = self.news_reader.as_mut() {
                        if reader.article.id == article_id {
                            reader.resolving = false;
                            match result {
                                Ok(fetched) => {
                                    if let Some(title) =
                                        fetched.title.as_deref().map(str::trim).filter(|t| !t.is_empty())
                                    {
                                        if reader.article.title.trim().is_empty() {
                                            reader.article.title = title.to_string();
                                        }
                                    }
                                    reader.fetched = Some(fetched);
                                    reader.fetch_error = None;
                                }
                                Err(err) => {
                                    reader.fetch_error = Some(err);
                                }
                            }
                            should_auto_translate =
                                self.settings_state.news_locale.auto_translate && !reader.translating;
                        }
                    }
                    if should_auto_translate {
                        self.trigger_news_reader_translate(None);
                    }
                }
                CoreEvent::NewsArticleTranslated {
                    article_id,
                    target_lang,
                    title,
                    body,
                } => {
                    if let Some(reader) = self.news_reader.as_mut() {
                        if reader.article.id == article_id {
                            reader.translating = false;
                            match (title, body) {
                                (Ok(tr_title), Ok(tr_body)) => {
                                    let detected = tr_body
                                        .detected_source_lang
                                        .or(tr_title.detected_source_lang);
                                    let provider = Some(tr_body.provider);
                                    let paragraphs: Vec<String> = tr_body
                                        .translated_text
                                        .split("\n\n")
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string)
                                        .collect();
                                    reader.translations.insert(
                                        target_lang.clone(),
                                        CachedTranslation {
                                            title: tr_title.translated_text,
                                            paragraphs,
                                            detected_source_lang: detected,
                                            provider,
                                        },
                                    );
                                    reader.active_target_lang = Some(target_lang);
                                    reader.show_translated = true;
                                    reader.translation_error = None;
                                }
                                (Err(err), _) | (_, Err(err)) => {
                                    reader.translation_error = Some(err);
                                }
                            }
                        }
                    }
                }
                CoreEvent::DiscordStatusUpdated(status) => {
                    self.settings_state.refreshing_discord = false;
                    self.settings_state.discord_status = Some(status);
                }
                CoreEvent::AiConnectionTested {
                    ok,
                    latency_ms: _,
                    message,
                } => {
                    self.settings_state.ai_testing = false;
                    self.settings_state.ai_status = Some((message, !ok));
                }
                CoreEvent::AiAgentProgress {
                    run_id,
                    status,
                    calls: _,
                } => {
                    if run_id == self.alpha_ai.active_run_id && self.alpha_ai.is_busy {
                        self.alpha_ai.status_line = Some(status);
                    }
                }
                CoreEvent::AiAgentChartCommand { run_id, command } => {
                    if run_id == self.alpha_ai.active_run_id {
                        self.apply_ai_chart_command(command);
                    }
                }
                CoreEvent::AiAgentCompleted {
                    run_id,
                    content,
                    thought,
                    calls,
                } => {
                    if run_id == self.alpha_ai.active_run_id {
                        self.alpha_ai.is_busy = false;
                        self.alpha_ai.status_line = None;
                        self.alpha_ai.cancel_flag = None;
                        self.alpha_ai.messages.push(AgentChatMessage {
                            id: format!("ai-{run_id}"),
                            role: "assistant".to_string(),
                            content,
                            thought,
                            calls,
                            timestamp_ms: Utc::now().timestamp_millis(),
                        });
                    }
                }
                CoreEvent::AiAgentFailed { run_id, error } => {
                    if run_id == self.alpha_ai.active_run_id {
                        self.alpha_ai.is_busy = false;
                        self.alpha_ai.status_line = None;
                        self.alpha_ai.cancel_flag = None;
                        let hint = if should_show_agent_settings_hint(&error) {
                            format!(
                                "[Agent Error] {error}\nVerify Base URL, Model ID, API key, and protocol in F7 > Settings."
                            )
                        } else {
                            format!("[Agent Error] {error}")
                        };
                        self.alpha_ai.messages.push(AgentChatMessage {
                            id: format!("ai-err-{run_id}"),
                            role: "assistant".to_string(),
                            content: hint,
                            thought: None,
                            calls: Vec::new(),
                            timestamp_ms: Utc::now().timestamp_millis(),
                        });
                    }
                }
                CoreEvent::ResearchLoaded {
                    request_key,
                    result,
                } => {
                    if let Err(err) = &result {
                        self.push_log("WARN", format!("Private Research failed: {err}"));
                    }
                    self.research_view.on_research_loaded(request_key, result);
                }
                CoreEvent::UpdateChecked { silent, result } => {
                    let mut trigger_startup_download = false;
                    {
                        let upd = &mut self.settings_state.updater;
                        match result {
                            Ok(UpdateCheckResult::UpToDate { latest_version, .. }) => {
                                upd.status = UpdaterStatus::UpToDate;
                                upd.available_version = latest_version;
                                upd.error = None;
                                if matches!(
                                    self.startup_update_gate,
                                    StartupUpdateGate::Checking { .. }
                                        | StartupUpdateGate::Updating
                                ) {
                                    self.startup_update_gate = StartupUpdateGate::Done;
                                }
                                if !silent {
                                    self.set_cmd_hint("ORCA Enterprise is up to date".to_string());
                                }
                            }
                            Ok(UpdateCheckResult::Available(info)) => {
                                let ver = info.version.clone();
                                upd.status = UpdaterStatus::Available;
                                upd.available_version = Some(ver.clone());
                                upd.release_notes = info.notes;
                                upd.download_url = Some(info.download_url);
                                upd.signature = Some(info.signature);
                                upd.pub_date = info.pub_date;
                                upd.downloaded_path = None;
                                upd.error = None;
                                upd.dismissed = false;
                                if matches!(
                                    self.startup_update_gate,
                                    StartupUpdateGate::Checking { .. }
                                ) {
                                    self.startup_update_gate = StartupUpdateGate::Updating;
                                    trigger_startup_download = true;
                                }
                                self.push_log("INFO", format!("Update available: v{ver}"));
                                if !silent {
                                    self.set_cmd_hint(format!("Update available: v{ver}"));
                                }
                            }
                            Err(err) => {
                                if silent {
                                    if upd.status == UpdaterStatus::Checking {
                                        upd.status = UpdaterStatus::Idle;
                                    }
                                    if matches!(
                                        self.startup_update_gate,
                                        StartupUpdateGate::Checking { .. }
                                    ) {
                                        self.startup_update_gate = StartupUpdateGate::Done;
                                    }
                                } else {
                                    upd.status = UpdaterStatus::Error;
                                    upd.error = Some(err.clone());
                                    if matches!(
                                        self.startup_update_gate,
                                        StartupUpdateGate::Checking { .. }
                                    ) {
                                        self.startup_update_gate = StartupUpdateGate::Updating;
                                    }
                                    self.push_log("WARN", format!("Update check failed: {err}"));
                                }
                            }
                        }
                    }
                    if trigger_startup_download {
                        self.spawn_update_download();
                    }
                }
                CoreEvent::UpdateDownloadProgress { downloaded, total } => {
                    let upd = &mut self.settings_state.updater;
                    upd.status = UpdaterStatus::Downloading;
                    upd.downloaded_bytes = downloaded;
                    upd.total_bytes = total;
                }
                CoreEvent::UpdateDownloadFinished(result) => {
                    let upd = &mut self.settings_state.updater;
                    match result {
                        Ok(path) => {
                            let msg = format!("Verified update saved to {}", path.display());
                            upd.status = UpdaterStatus::ReadyToInstall;
                            if let Some(total) = upd.total_bytes {
                                upd.downloaded_bytes = total;
                            }
                            upd.downloaded_path = Some(path);
                            upd.error = None;
                            self.set_cmd_hint(msg.clone());
                            self.push_log("INFO", msg);
                        }
                        Err(err) => {
                            upd.status = UpdaterStatus::Error;
                            upd.error = Some(err.clone());
                            self.set_cmd_hint(format!("Update failed: {err}"));
                            self.push_log("ERROR", format!("Update verification failed: {err}"));
                        }
                    }
                }
                CoreEvent::AlertDeliveryFinished { summary, ok } => {
                    self.settings_state.testing_alert_delivery = false;
                    self.settings_state.alert_test_status = Some((summary.clone(), ok));
                    self.push_log(
                        if ok { "INFO" } else { "WARN" },
                        format!("Alert delivery: {summary}"),
                    );
                }
            }
        }

        if let StartupUpdateGate::Checking { started_at } = self.startup_update_gate {
            if started_at.elapsed() >= STARTUP_UPDATE_CHECK_TIMEOUT {
                self.startup_update_gate = StartupUpdateGate::Done;
            }
        }

        if let Some(until) = self.cmd_hint_until {
            if Instant::now() >= until {
                self.cmd_hint = None;
                self.cmd_hint_until = None;
            }
        }

        let drained_ticks = self.core.ticks().drain();
        let drained_active = self.core.ticks().drain_active();
        let had_new_ticks = !drained_ticks.is_empty() || !drained_active.is_empty();
        let active_stream_handled = !drained_active.is_empty();

        if !drained_active.is_empty() {
            for tick in drained_active {
                self.monitor.on_active_tick(&tick, &self.active_symbol);
                if !self.alpha_replay.is_active()
                    && !self.chart_panel.is_sample_data()
                    && !self.chart_panel.has_feed()
                    && !tick.s.trim().is_empty()
                    && tick.s.trim().eq_ignore_ascii_case(&self.active_symbol)
                {
                    self.chart_panel.apply_tick(&tick);
                }
                let tick_sym = tick.s.trim();
                if !tick_sym.is_empty() {
                    self.alpha_split.apply_tick(&tick);
                    for win in &mut self.detached_charts {
                        if win.symbol.eq_ignore_ascii_case(tick_sym) {
                            win.last_price = Some(tick.p);
                            if !win.chart_panel.is_sample_data() {
                                win.chart_panel.apply_tick(&tick);
                            }
                        }
                    }
                }
                self.ticks.insert(tick.s.clone(), tick);
                self.tick_msg_count = self.tick_msg_count.saturating_add(1);
            }
        }

        if !drained_ticks.is_empty() {
            for tick in drained_ticks {
                let tick_sym = tick.s.trim();
                let matches_active =
                    !tick_sym.is_empty() && tick_sym.eq_ignore_ascii_case(&self.active_symbol);
                if active_stream_handled && matches_active {
                    self.monitor.on_tick_watchlist_only(&tick);
                } else {
                    self.monitor.on_tick(&tick, &self.active_symbol);
                    if !self.alpha_replay.is_active()
                        && !self.chart_panel.is_sample_data()
                        && !self.chart_panel.has_feed()
                        && matches_active
                    {
                        self.chart_panel.apply_tick(&tick);
                    }
                    if !tick_sym.is_empty() {
                        self.alpha_split.apply_tick(&tick);
                        for win in &mut self.detached_charts {
                            if win.symbol.eq_ignore_ascii_case(tick_sym) {
                                win.last_price = Some(tick.p);
                                if !win.chart_panel.is_sample_data() {
                                    win.chart_panel.apply_tick(&tick);
                                }
                            }
                        }
                    }
                    self.tick_msg_count = self.tick_msg_count.saturating_add(1);
                }
                self.ticks.insert(tick.s.clone(), tick);
            }
        }

        if had_new_ticks && !self.ticks.is_empty() {
            let closed = self.alpha_paper.update_marks(&self.ticks);
            if !closed.is_empty() {
                for trade in &closed {
                    self.alpha_journal
                        .record_closed_trade(trade, &self.active_tf, None);
                    self.push_log(
                        "INFO",
                        format!(
                            "Paper position {} closed at {} ({})",
                            trade.symbol,
                            crate::shell::format_price(trade.exit_price),
                            trade.exit_reason
                        ),
                    );
                }
                self.save_paper_account();
                self.save_trade_journal();
            }
            let now_ms = Utc::now().timestamp_millis();
            let triggered = self.alpha_alerts.evaluate_ticks(&self.ticks, now_ms);
            for alert in &triggered {
                self.persist_triggered_alert(alert);
            }
            if !triggered.is_empty() {
                let _ = self.alpha_alerts.save_meta_to_db(self.core.db());
                self.alpha_alerts.alerts = self
                    .core
                    .db()
                    .list_alerts()
                    .unwrap_or_else(|_| self.alpha_alerts.alerts.clone());
            }
            if !closed.is_empty() || !triggered.is_empty() {
                self.sync_alpha_chart_overlays();
            }
        }
    }

    fn push_alert_toast(&mut self, symbol: &str, title: String, detail: String) {
        self.alert_toasts.push_front(AlertToastBanner {
            id: uuid::Uuid::new_v4().to_string(),
            symbol: symbol.to_string(),
            title,
            detail,
            expires_at: Instant::now() + Duration::from_secs(10),
        });
        while self.alert_toasts.len() > 4 {
            self.alert_toasts.pop_back();
        }
    }

    fn persist_triggered_alert(&mut self, triggered: &TriggeredAlert) {
        if triggered.recurring {
            if let Some(existing) = self
                .alpha_alerts
                .alerts
                .iter()
                .find(|a| a.id == triggered.id)
                .cloned()
            {
                if let Err(err) = self.core.db().upsert_alert(&existing) {
                    self.push_log("WARN", format!("Failed to persist recurring alert: {err}"));
                }
            }
        } else if let Err(err) = self
            .core
            .db()
            .mark_alert_triggered(&triggered.id, Utc::now().timestamp_millis())
        {
            self.push_log("WARN", format!("Failed to persist triggered alert: {err}"));
        }

        let dir_lbl = triggered.direction.short_label();
        let price_str = crate::shell::format_price(triggered.triggered_price);
        let log_msg = format!(
            "PRICE ALERT {} {} {} @ {}",
            triggered.symbol, dir_lbl, triggered.target_desc, price_str
        );
        self.push_log("WARN", &log_msg);

        let title = format!("ALERT · {} {dir_lbl}", triggered.symbol);
        let detail = match &triggered.note {
            Some(note) if !note.trim().is_empty() => {
                format!("{} @ {price_str} · {}", triggered.target_desc, note.trim())
            }
            _ => format!("Target {} @ {price_str}", triggered.target_desc),
        };
        self.push_alert_toast(&triggered.symbol, title.clone(), detail);

        if !cfg!(test) && !self.core.is_cancelled() {
            let cfg = self.settings_state.alert_delivery.clone();
            let volume = if self.settings_state.audio.enabled && self.settings_state.audio.alerts {
                self.settings_state.audio.volume
            } else {
                0.0
            };
            let payload = AlertNotificationPayload {
                title,
                symbol: triggered.symbol.clone(),
                direction_label: dir_lbl.to_string(),
                target_desc: triggered.target_desc.clone(),
                triggered_price: triggered.triggered_price,
                note: triggered.note.clone(),
                timestamp_iso: Utc::now().to_rfc3339(),
            };
            let events = self.core.event_sink();
            let has_remote = cfg.has_remote_channels();
            self.core.spawn(async move {
                let report = deliver_alert(&cfg, volume, &payload).await;
                let (summary, ok) = report.summary();
                if has_remote || !ok {
                    events.emit(CoreEvent::AlertDeliveryFinished { summary, ok });
                }
            });
        }
    }

    fn excluded_alpha_series(&self) -> Vec<SeriesId> {
        let mut excluded = self.alpha_script_series.clone();
        if let Some(cvd_id) = self.alpha_cvd_series {
            excluded.push(cvd_id);
        }
        excluded
    }

    fn sync_alpha_cvd_study(&mut self) {
        if let Some(id) = self.alpha_cvd_series.take() {
            self.chart_panel.remove_study(id);
        }
        if self.alpha_show_cvd {
            let id = self
                .chart_panel
                .add_custom_indicator(build_cvd_indicator(&self.theme));
            self.alpha_cvd_series = Some(id);
        }
    }

    fn toggle_alpha_session_vp(&mut self) {
        self.alpha_show_session_vp = !self.alpha_show_session_vp;
        self.sync_alpha_chart_overlays();
        self.set_cmd_hint(if self.alpha_show_session_vp {
            "Session Volume Profile (POC/VAH/VAL) enabled"
        } else {
            "Session Volume Profile hidden"
        });
    }

    fn toggle_alpha_cvd(&mut self) {
        self.alpha_show_cvd = !self.alpha_show_cvd;
        self.sync_alpha_cvd_study();
        self.set_cmd_hint(if self.alpha_show_cvd {
            "Cumulative Volume Delta (CVD) pane enabled"
        } else {
            "Cumulative Volume Delta (CVD) pane hidden"
        });
    }

    fn sync_alpha_chart_overlays(&mut self) {
        let symbol = self.active_symbol.clone();
        let theme = self.theme.clone();
        let mut lines: Vec<PriceLine> = self.alpha_alerts.build_alert_price_lines(&symbol, &theme);
        lines.extend(self.alpha_paper.build_chart_price_lines(&symbol, &theme));
        if self.alpha_show_session_vp {
            if let Some(profile) = compute_session_volume_profile(self.chart_panel.bars(), 24) {
                lines.extend(build_session_vp_price_lines(&profile, &theme));
            }
        }
        self.chart_panel.set_price_lines(lines);
    }

    fn focus_alpha_symbol(&mut self, symbol: String) {
        self.select_symbol(symbol);
    }

    fn save_paper_account(&mut self) {
        match self.alpha_paper.to_json() {
            Ok(payload) => {
                if let Err(err) = self.core.db().save_paper_account("default", &payload) {
                    self.push_log("WARN", format!("Failed to save paper account: {err}"));
                }
            }
            Err(err) => self.push_log("WARN", err),
        }
    }

    fn save_trade_journal(&mut self) {
        if let Err(err) = self.alpha_journal.save_to_db(self.core.db()) {
            self.push_log("WARN", err);
        }
    }

    fn capture_journal_snapshot(
        &self,
        ctx: &egui::Context,
        pos_id: &str,
        stage: &str,
    ) -> Option<String> {
        if cfg!(test) {
            return None;
        }
        let dir = self
            .core
            .paths()
            .app_data_dir()
            .join("screenshots")
            .join("journal");
        let path = self.chart_panel.export_snapshot_png(ctx, &dir).ok()?;
        let clean_sym: String = self
            .active_symbol
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let clean_id: String = pos_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(12)
            .collect();
        let target = dir.join(format!("{clean_sym}_{clean_id}_{stage}.png"));
        if std::fs::rename(&path, &target).is_ok() {
            Some(target.display().to_string())
        } else {
            Some(path.display().to_string())
        }
    }

    fn export_journal_file(&mut self, ext: &str, contents: String) {
        if cfg!(test) {
            self.alpha_journal.last_status = Some(format!("Exported {ext} in memory."));
            return;
        }
        let dir = self.core.paths().app_data_dir().join("exports");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.alpha_journal.last_status = Some(format!("Export failed: {err}"));
            return;
        }
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let path = dir.join(format!("orca_journal_{ts}.{ext}"));
        match std::fs::write(&path, contents) {
            Ok(()) => {
                let msg = format!("Exported {}", path.display());
                self.alpha_journal.last_status = Some(msg.clone());
                self.set_cmd_hint(msg);
            }
            Err(err) => {
                self.alpha_journal.last_status = Some(format!("Export failed: {err}"));
            }
        }
    }

    fn handle_alert_action(&mut self, action: AlertsPanelAction) {
        match action {
            AlertsPanelAction::Upsert(alert) => {
                if let Err(err) = self.core.db().upsert_alert(&alert) {
                    self.push_log("WARN", format!("Failed to save alert: {err}"));
                }
                if let Err(err) = self.alpha_alerts.save_meta_to_db(self.core.db()) {
                    self.push_log("WARN", err);
                }
            }
            AlertsPanelAction::Delete(id) => {
                if let Err(err) = self.core.db().delete_alert(&id) {
                    self.push_log("WARN", format!("Failed to delete alert: {err}"));
                }
                let _ = self.alpha_alerts.save_meta_to_db(self.core.db());
            }
            AlertsPanelAction::Reset(id) => {
                if let Some(alert) = self.alpha_alerts.alerts.iter().find(|a| a.id == id).cloned() {
                    if let Err(err) = self.core.db().upsert_alert(&alert) {
                        self.push_log("WARN", format!("Failed to re-arm alert: {err}"));
                    }
                }
                let _ = self.alpha_alerts.save_meta_to_db(self.core.db());
            }
            AlertsPanelAction::MetaChanged => {
                if let Err(err) = self.alpha_alerts.save_meta_to_db(self.core.db()) {
                    self.push_log("WARN", err);
                }
            }
            AlertsPanelAction::FocusSymbol(symbol) => self.focus_alpha_symbol(symbol),
        }
        self.sync_alpha_chart_overlays();
    }

    fn run_piascript(&mut self, script: String, initial_capital: f64) {
        self.alpha_piascript.running = false;
        let candles = bars_to_pia_candles(self.chart_panel.bars());
        let result = PiaScriptEngine::new(&candles).execute(&script, Some(initial_capital));
        for id in std::mem::take(&mut self.alpha_script_series) {
            self.chart_panel.remove_study(id);
        }
        self.chart_panel.set_markers(Vec::<Marker>::new());
        self.alpha_piascript.overlay_error = result.error.clone();
        if result.success {
            let times = self
                .chart_panel
                .bars()
                .iter()
                .map(|bar| bar.time)
                .collect::<Vec<_>>();
            self.alpha_script_series = result
                .plots
                .iter()
                .map(|plot| {
                    self.chart_panel.add_custom_indicator(pia_plot_to_indicator(
                        plot,
                        &times,
                        self.theme.accent(),
                    ))
                })
                .collect();
            self.chart_panel
                .set_markers(pia_signals_to_markers(&result.signals, &self.theme));
        }
        self.alpha_piascript.last_result = Some(result);
        self.alpha_piascript.script = script;
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.is_startup_update_splash_active() {
            return;
        }
        if self.is_login_only_mode() {
            let mut escape_pressed = false;
            ctx.input(|input| {
                if input.key_pressed(Key::Escape) {
                    escape_pressed = true;
                }
            });
            if escape_pressed && self.auth_busy {
                self.cancel_google_login();
            }
            return;
        }

        let mut target_view = None;
        let mut escape_pressed = false;
        let mut focus_cmd = false;
        let mut open_symbol_picker = false;
        let mut open_command_palette = false;
        let mut toggle_fullscreen = None;

        let any_modal_open = self.social_lightbox.is_some()
            || self.news_reader.is_some()
            || self.show_help_modal
            || self.symbol_search.is_open()
            || self.command_palette.open
            || self.show_auth_modal;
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

            if target_view.is_none()
                && !typing_active
                && !any_modal_open
                && input.modifiers.command
                && !input.modifiers.alt
            {
                for (key, view) in [
                    (Key::Num1, ViewId::Monitor),
                    (Key::Num2, ViewId::Alpha),
                    (Key::Num3, ViewId::Heatmap),
                    (Key::Num4, ViewId::GlobalMap),
                    (Key::Num5, ViewId::News),
                    (Key::Num6, ViewId::SystemLog),
                    (Key::Num7, ViewId::Settings),
                    (Key::Comma, ViewId::Settings),
                ] {
                    if input.key_pressed(key) {
                        target_view = Some(view);
                        break;
                    }
                }
            }

            if input.key_pressed(Key::F11) {
                toggle_fullscreen = Some(!input.viewport().fullscreen.unwrap_or(false));
            }

            if input.key_pressed(Key::Escape) {
                escape_pressed = true;
            }

            if !typing_active
                && !any_modal_open
                && input.modifiers.command
                && input.key_pressed(Key::K)
            {
                open_symbol_picker = true;
            }

            if !typing_active
                && !any_modal_open
                && input.modifiers.command
                && input.modifiers.shift
                && input.key_pressed(Key::P)
            {
                open_command_palette = true;
            }

            if !typing_active
                && !any_modal_open
                && (input.key_pressed(Key::Slash) || input.key_pressed(Key::Backtick))
            {
                focus_cmd = true;
            }
        });

        if let Some(next_fs) = toggle_fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(next_fs));
        }

        if open_symbol_picker {
            self.open_symbol_search();
        }

        if open_command_palette {
            self.command_palette.open();
        }

        if let Some(view) = target_view {
            self.set_active_view(view);
        }

        if escape_pressed {
            if self.command_palette.open {
                self.command_palette.close();
            } else if self.social_lightbox.is_some() {
                self.social_lightbox = None;
            } else if self.news_reader.is_some() {
                self.news_reader = None;
            } else if self.symbol_search.is_open() {
                self.symbol_search.close();
            } else if self.show_auth_modal {
                self.show_auth_modal = false;
            } else if self.show_help_modal {
                self.show_help_modal = false;
            } else {
                self.show_inspector = false;
                if self.alpha_date_open {
                    self.alpha_date_open = false;
                } else if !any_modal_open && self.active_view == ViewId::Alpha {
                    self.alpha_sidebar = None;
                    self.alpha_bottom_panel = None;
                }
            }
        }

        if let Some(lightbox) = self.social_lightbox.as_mut() {
            if lightbox.urls.len() > 1 {
                let (prev, next) = ctx.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft),
                        i.consume_key(egui::Modifiers::NONE, Key::ArrowRight),
                    )
                });
                if prev {
                    lightbox.index =
                        (lightbox.index + lightbox.urls.len() - 1) % lightbox.urls.len();
                } else if next {
                    lightbox.index = (lightbox.index + 1) % lightbox.urls.len();
                }
            }
        }

        if focus_cmd {
            self.focus_cmd_requested = true;
            ctx.memory_mut(|mem| mem.request_focus(command_bar_id()));
            ctx.input_mut(|input| {
                input.events.retain(
                    |ev| !matches!(ev, egui::Event::Text(text) if text == "/" || text == "`"),
                );
            });
        }
    }

    fn set_active_view(&mut self, view: ViewId) {
        if self.active_view != view {
            if self.active_view == ViewId::Alpha {
                self.flush_alpha_state();
                self.stop_alpha_replay();
                self.chart_panel.set_alpha_workspace(false);
            }
            self.active_view = view;
            if view == ViewId::News && self.auth.is_some() {
                if self.monitor.news.is_empty() && !self.monitor.news_syncing {
                    self.monitor.news_syncing = true;
                    self.monitor.poll_timers.mark_news_dispatched(Instant::now());
                    self.spawn_news_fetch();
                }
                if self.monitor.social_posts.is_empty() && !self.monitor.social_syncing {
                    self.monitor.social_syncing = true;
                    self.monitor.poll_timers.mark_social_dispatched(Instant::now());
                    self.spawn_social_posts_fetch();
                }
            }
            if view == ViewId::GlobalMap && !self.offline_preview {
                if self.global_map.flights.is_empty() && !self.global_map.flights_syncing {
                    self.spawn_flights_fetch();
                }
                if self.auth.is_some() {
                    if self.global_map.maritime.is_none() && !self.global_map.maritime_syncing {
                        self.spawn_maritime_fetch();
                    }
                } else {
                    self.global_map.ais_status = AisFeedStatus::Disabled;
                }
            }
            if view == ViewId::Research
                && !self.offline_preview
                && !cfg!(test)
                && self.auth.is_some()
                && self.research_enabled
                && self.research_view.report.is_none()
                && !self.research_view.syncing
            {
                let symbols = self.research_view.request_symbols(&self.symbols);
                self.spawn_research_run(symbols);
            }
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
        self.sync_alpha_cvd_study();
        let excluded = self.excluded_alpha_series();
        self.alpha_last_ind_fingerprint = self.chart_panel.indicators_fingerprint(&excluded);
    }

    fn persist_alpha_chart_prefs(&self) {
        let prefs = AlphaChartPrefs {
            chart_type: OrcaChartPanel::chart_type_name(self.chart_panel.chart_type()).to_string(),
            alpha_preset: self.chart_panel.alpha_preset(),
            dismissed_preset_studies: self.chart_panel.dismissed_alpha_preset_studies(),
        };
        if let Ok(json) = serde_json::to_string(&prefs) {
            if let Err(err) = self.core.db().set_setting(ALPHA_CHART_PREFS_KEY, &json) {
                self.push_log_warn(&format!("Failed saving chart prefs: {err}"));
            }
        }
    }

    fn persist_alpha_indicators(&mut self) -> Result<(), String> {
        let excluded = self.excluded_alpha_series();
        let mut studies = self.chart_panel.stored_user_indicators(&excluded);
        let db = self.core.db();
        let previously_stored = db.load_symbol_indicators(&self.active_symbol)?;
        // Preserve studies hidden on F1 or created by older schema versions if F2 hasn't deleted them explicitly.
        for row in previously_stored {
            let known = self
                .alpha_study_catalog
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&row.name));
            if !known && !studies.iter().any(|study| study.id == row.id) {
                studies.push(row);
            }
        }
        db.save_symbol_indicators(&self.active_symbol, &studies)?;
        self.alpha_last_ind_fingerprint = self.chart_panel.indicators_fingerprint(&excluded);
        Ok(())
    }

    fn persist_alpha_drawings(&self) -> Result<(), String> {
        let json = self.chart_panel.export_drawings_json()?;
        self.core
            .db()
            .save_egui_drawings_json(&self.active_symbol, &json)
    }

    fn flush_alpha_state(&mut self) {
        self.persist_alpha_chart_prefs();
        if self.alpha_loaded_drawings.contains(&self.active_symbol) {
            let _ = self.persist_alpha_drawings();
        }
        let _ = self.persist_alpha_indicators();
    }

    fn push_log_warn(&self, msg: &str) {
        eprintln!("[ORCA WARN] {msg}");
    }

    fn select_symbol(&mut self, symbol: String) {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return;
        }
        if self.active_symbol != clean {
            self.flush_alpha_state();
            let _ = self.chart_panel.clear_chart_drawings();
            self.alpha_loaded_drawings.remove(&clean);
        }
        self.stop_alpha_replay();
        self.alpha_range = None;
        self.active_symbol = clean.clone();
        self.record_recent_symbol(&clean);
        self.monitor.on_symbol_changed(&clean);
        self.clear_cmd_hint();
        self.push_log("INFO", format!("Active instrument -> {clean}"));
        self.persist_last_chart_async();
        self.sync_chart_indicators_from_db();
        self.fetch_active_candles();
        if self.alpha_footprint_active {
            self.alpha_footprint_snapshot = None;
            self.alpha_footprint_last_poll = None;
            if !cfg!(test) && !self.offline_preview {
                self.spawn_footprint_fetch();
            }
        }

        let source_bars = self.chart_panel.bars().to_vec();
        let source_sample = self.chart_panel.is_sample_data();
        let mut linked_fetches = Vec::new();
        let (next_last, next_pct_24h) = self.symbol_quote(&clean);
        for win in &mut self.detached_charts {
            if win.linked && !win.symbol.eq_ignore_ascii_case(&clean) {
                win.symbol = clean.clone();
                win.chart_panel
                    .set_symbol_and_timeframe(&clean, &win.timeframe);
                win.last_price = next_last;
                win.pct_24h = next_pct_24h;
                if win.timeframe == self.active_tf && !source_bars.is_empty() {
                    win.chart_panel.set_bars_direct(&source_bars, source_sample);
                    win.status = Some(if source_sample {
                        "SAMPLE".to_string()
                    } else {
                        "SYNCED".to_string()
                    });
                } else {
                    win.chart_panel.load_sample_bars();
                    win.status = Some("SYNCING…".to_string());
                    linked_fetches.push((clean.clone(), win.timeframe.clone()));
                }
            }
        }
        if self.auth.is_some() && !cfg!(test) && !self.offline_preview {
            for (sym, tf) in linked_fetches {
                self.spawn_candles_fetch_for(sym, tf);
            }
        }
        let split_fetches = self.alpha_split.sync_primary_symbol(&clean);
        self.spawn_split_fetches(split_fetches);

        if self.auth.is_some() {
            let pia = Arc::clone(self.core.pia());
            self.core.spawn(async move {
                let _ = pia.subscribe_symbols(vec![clean], None, Some(true)).await;
            });
            self.enqueue_daily_change_targets();
        }
    }

    fn enqueue_daily_change_targets(&mut self) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        let targets = self.monitor.collect_daily_change_targets(&self.active_symbol);
        self.enqueue_daily_change_symbols(targets);
    }

    fn enqueue_daily_change_symbols(&mut self, symbols: impl IntoIterator<Item = String>) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        for raw in symbols {
            if self.daily_change_queue.len() >= MAX_DAILY_CHANGE_QUEUE {
                break;
            }
            let sym = raw.trim().to_ascii_uppercase();
            if sym.is_empty()
                || self.daily_change_in_flight.contains(&sym)
                || self.daily_change_queue.iter().any(|queued| queued == &sym)
            {
                continue;
            }
            self.daily_change_queue.push_back(sym);
        }
        self.pump_daily_change_queue();
    }

    fn resolve_catalog_symbol(&self, raw: &str) -> String {
        let up = raw.trim().to_ascii_uppercase();
        if let Some(exact) = self.symbols.iter().find(|s| s.eq_ignore_ascii_case(&up)) {
            return exact.clone();
        }
        for suffix in ["_PERP", "_SPOT"] {
            let candidate = format!("{up}{suffix}");
            if let Some(found) = self
                .symbols
                .iter()
                .find(|s| s.eq_ignore_ascii_case(&candidate))
            {
                return found.clone();
            }
        }
        if let CommandAction::SelectSymbol(resolved) =
            parse_command_with_symbols(&up, &self.symbols)
        {
            resolved
        } else {
            up
        }
    }

    fn pump_daily_change_queue(&mut self) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        while self.daily_change_in_flight.len() < MAX_CONCURRENT_DAILY_CHANGE {
            let Some(symbol) = self.daily_change_queue.pop_front() else {
                break;
            };
            if !self.daily_change_in_flight.insert(symbol.clone()) {
                continue;
            }
            let pia = Arc::clone(self.core.pia());
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            let req_sym = symbol.clone();
            let spawned = self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let result = pia
                    .get_candles_with_fallback(&req_sym, "60", Some(48), None)
                    .await;
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                match result {
                    Ok(payload) => {
                        let now_ms = Utc::now().timestamp_millis();
                        let computed = orca_core::daily_change::compute_daily_change_from_payload(
                            &req_sym,
                            &payload,
                            now_ms,
                        );
                        let ok = computed.baseline_close.is_some()
                            || computed.spark_closes.len() >= 2;
                        events.emit(CoreEvent::DailyChangeLoaded {
                            symbol: req_sym,
                            baseline_close: computed.baseline_close,
                            spark_closes: computed.spark_closes,
                            ok,
                        });
                    }
                    Err(_) => {
                        events.emit(CoreEvent::DailyChangeLoaded {
                            symbol: req_sym,
                            baseline_close: None,
                            spark_closes: Vec::new(),
                            ok: false,
                        });
                    }
                }
            });
            if spawned.is_none() {
                self.daily_change_in_flight.remove(&symbol);
                break;
            }
        }
    }

    fn select_timeframe(&mut self, tf: String) {
        self.stop_alpha_replay();
        self.alpha_range = None;
        self.active_tf = tf.clone();
        self.set_cmd_hint(format!("TF: {tf}"));
        self.push_log("INFO", format!("Timeframe -> {tf}"));
        self.persist_last_chart_async();
        self.fetch_active_candles();
        if self.alpha_footprint_active {
            self.alpha_footprint_snapshot = None;
            self.alpha_footprint_last_poll = None;
            if !cfg!(test) && !self.offline_preview {
                self.spawn_footprint_fetch();
            }
        }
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

    fn spawn_candles_fetch_for(&self, symbol: String, tf: String) {
        if self.auth.is_none() || self.core.is_cancelled() {
            return;
        }
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        let sub_sym = symbol.clone();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let _ = pia.subscribe_symbols(vec![sub_sym], None, Some(true)).await;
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
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::CandlesLoaded {
                            symbol,
                            timeframe: tf,
                            bars: rows,
                            source,
                        });
                    }
                }
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        events.emit(CoreEvent::Error(format!(
                            "Detached chart load failed for {symbol} ({tf}): {err}"
                        )));
                    }
                }
            }
        });
    }

    fn open_detached_chart(&mut self, symbol: String, timeframe: String) {
        if self.detached_charts.len() >= MAX_DETACHED_CHARTS {
            self.set_cmd_hint(format!(
                "Maximum {MAX_DETACHED_CHARTS} detached chart windows open"
            ));
            return;
        }
        let clean_sym = symbol.trim().to_ascii_uppercase();
        let clean_sym = if clean_sym.is_empty() {
            self.active_symbol.clone()
        } else {
            clean_sym
        };
        let clean_tf = if timeframe.trim().is_empty() {
            self.active_tf.clone()
        } else {
            timeframe.trim().to_string()
        };

        self.detached_chart_seq = self.detached_chart_seq.saturating_add(1);
        let id = format!("orca-detached-{}-{clean_sym}", self.detached_chart_seq);
        let (last_price, pct_24h) = self.symbol_quote(&clean_sym);
        let mut win = DetachedChartWindow::new(
            id,
            clean_sym.clone(),
            clean_tf.clone(),
            &self.theme,
            last_price,
            pct_24h,
        );
        if clean_sym.eq_ignore_ascii_case(&self.active_symbol) && clean_tf == self.active_tf {
            let active_bars = self.chart_panel.bars();
            if !active_bars.is_empty() {
                win.chart_panel
                    .set_bars_direct(active_bars, self.chart_panel.is_sample_data());
            }
            win.status = Some(if self.chart_panel.is_sample_data() {
                "SAMPLE".to_string()
            } else {
                "LIVE".to_string()
            });
        } else if self.auth.is_some() && !cfg!(test) && !self.offline_preview {
            win.status = Some("LOADING…".to_string());
            self.spawn_candles_fetch_for(clean_sym.clone(), clean_tf.clone());
        } else {
            win.status = Some("SAMPLE".to_string());
        }
        self.detached_charts.push(win);
        self.set_cmd_hint(format!("Detached chart: {clean_sym} ({clean_tf})"));
        self.push_log("INFO", format!("Opened detached chart {clean_sym} tf={clean_tf}"));
    }

    fn symbol_quote(&self, symbol: &str) -> (Option<f64>, Option<f64>) {
        let row = self
            .monitor
            .watchlist_rows
            .iter()
            .find(|r| r.symbol.eq_ignore_ascii_case(symbol));
        let last = self
            .ticks
            .get(symbol)
            .map(|t| t.p)
            .or_else(|| row.map(|r| r.last));
        let pct_24h = self
            .ticks
            .get(symbol)
            .and_then(|t| t.chg24)
            .or_else(|| row.and_then(|r| r.pct_24h));
        (last, pct_24h)
    }

    fn persist_alpha_split_prefs(&self) {
        if let Err(err) = self.alpha_split.to_prefs().save_to_db(self.core.db()) {
            self.push_log_warn(&format!("Failed saving split layout prefs: {err}"));
        }
    }

    fn spawn_split_fetches(&self, fetches: Vec<(String, String)>) {
        if self.auth.is_none() || cfg!(test) || self.offline_preview || fetches.is_empty() {
            return;
        }
        let mut unique_syms = Vec::new();
        for (sym, tf) in fetches {
            if !unique_syms
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&sym))
            {
                unique_syms.push(sym.clone());
            }
            self.spawn_candles_fetch_for(sym, tf);
        }
        if !unique_syms.is_empty() && !self.core.is_cancelled() {
            let pia = Arc::clone(self.core.pia());
            self.core.spawn(async move {
                let _ = pia
                    .subscribe_symbols(unique_syms, None, Some(true))
                    .await;
            });
        }
    }

    fn set_alpha_split_mode(&mut self, mode: SplitGridMode) {
        let fetches = self
            .alpha_split
            .set_mode(mode, &self.active_symbol, &self.theme, None);
        self.persist_alpha_split_prefs();
        self.spawn_split_fetches(fetches);
        self.set_cmd_hint(format!("Alpha layout: {}", mode.menu_label()));
    }

    fn apply_theme_and_persist(&mut self, ctx: &egui::Context) {
        sync_theme_to_egui(ctx, &self.theme);
        self.chart_panel.set_theme(&self.theme);
        if self.alpha_show_cvd {
            self.sync_alpha_cvd_study();
        }
        self.alpha_split.apply_theme(&self.theme);
        for win in &mut self.detached_charts {
            win.chart_panel.set_theme(&self.theme);
        }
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
            CommandAction::OpenAuth => {
                if self.auth.is_some() {
                    self.show_auth_modal = true;
                } else {
                    self.offline_preview = false;
                    self.show_auth_modal = false;
                }
            }
            CommandAction::OpenHelp => self.show_help_modal = true,
            CommandAction::OpenUniverse => self.open_symbol_search(),
            CommandAction::OpenCommandPalette => self.command_palette.open(),
            CommandAction::ToggleInspector => self.show_inspector = !self.show_inspector,
            CommandAction::CreateAlert {
                symbol,
                target_price,
                direction,
                note,
            } => {
                let dir = direction
                    .as_deref()
                    .map(AlertDirection::parse)
                    .unwrap_or(AlertDirection::Above);
                let baseline = self.ticks.get(&symbol).map(|t| t.p);
                let now_ms = Utc::now().timestamp_millis();
                match self.alpha_alerts.add_alert_with_meta(
                    &symbol,
                    target_price,
                    dir,
                    note,
                    now_ms,
                    false,
                    300,
                    baseline,
                ) {
                    Ok(created) => {
                        self.handle_alert_action(AlertsPanelAction::Upsert(created));
                        self.set_cmd_hint(format!(
                            "Alert armed: {symbol} {} {}",
                            dir.short_label(),
                            crate::shell::format_price(target_price)
                        ));
                    }
                    Err(err) => self.set_cmd_hint(err),
                }
            }
            CommandAction::SetAlphaLayout(mode) => {
                if let Some(grid) = SplitGridMode::parse_mode(&mode) {
                    self.set_active_view(ViewId::Alpha);
                    self.set_alpha_split_mode(grid);
                } else {
                    self.set_cmd_hint(format!(
                        "Unknown layout \"{mode}\" (use 1x1, 2x1, 1x2, 2x2)"
                    ));
                }
            }
            CommandAction::AddStudy(query) => {
                let q = query.trim().to_ascii_lowercase();
                if matches!(q.as_str(), "vp" | "svp" | "volume profile" | "session vp") {
                    self.set_active_view(ViewId::Alpha);
                    self.toggle_alpha_session_vp();
                } else if matches!(q.as_str(), "cvd" | "orderflow" | "delta") {
                    self.set_active_view(ViewId::Alpha);
                    self.toggle_alpha_cvd();
                } else {
                    let found = self
                        .alpha_study_catalog
                        .iter()
                        .find(|n| n.eq_ignore_ascii_case(query.trim()))
                        .or_else(|| {
                            self.alpha_study_catalog
                                .iter()
                                .find(|n| n.to_ascii_lowercase().contains(&q))
                        })
                        .cloned();
                    if let Some(study_name) = found {
                        self.set_active_view(ViewId::Alpha);
                        if self.chart_panel.add_study_by_name(&study_name).is_some() {
                            let _ = self.persist_alpha_indicators();
                            self.persist_alpha_chart_prefs();
                            self.set_cmd_hint(format!("Added study: {study_name}"));
                        }
                    } else {
                        self.set_cmd_hint(format!("Study \"{query}\" not found"));
                    }
                }
            }
            CommandAction::AskAi(prompt) => {
                self.set_active_view(ViewId::Alpha);
                self.alpha_sidebar = Some(SidebarTab::AiAgent);
                self.refresh_committee_risk();
                self.start_ai_agent_run(prompt);
            }
            CommandAction::OpenAlphaTool(tool) => {
                self.set_active_view(ViewId::Alpha);
                match tool.as_str() {
                    "alerts" => self.alpha_sidebar = Some(SidebarTab::Alerts),
                    "dom" => self.alpha_sidebar = Some(SidebarTab::Dom),
                    "paper" => self.alpha_bottom_panel = Some(BottomTab::Paper),
                    "journal" => self.alpha_bottom_panel = Some(BottomTab::Journal),
                    "screener" => self.alpha_bottom_panel = Some(BottomTab::Screener),
                    "piascript" => self.alpha_bottom_panel = Some(BottomTab::PiaScript),
                    _ => self.set_cmd_hint(format!("Alpha tool -> {}", tool.to_ascii_uppercase())),
                }
            }
            CommandAction::SelectWatchlistGroup(query) => {
                if self
                    .monitor
                    .watchlist_groups
                    .select_group_by_name_or_id(&query)
                {
                    let _ = self.monitor.watchlist_groups.save_to_db(self.core.db());
                    self.set_cmd_hint(format!(
                        "Watchlist -> {}",
                        self.monitor.watchlist_groups.active_group_label()
                    ));
                } else {
                    self.set_cmd_hint(format!("Watchlist group \"{query}\" not found"));
                }
            }
            CommandAction::Unknown(cmd) => {
                let msg = format!("UNKNOWN COMMAND \"{cmd}\" · TYPE HELP");
                self.set_cmd_hint(msg.clone());
                self.push_log("WARN", msg);
            }
        }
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

    fn spawn_social_posts_fetch(&self) {
        let pia = Arc::clone(self.core.pia());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload = match tokio::time::timeout(
                Duration::from_secs(12),
                pia.get_social_posts(),
            )
            .await
            {
                Ok(Ok(val)) => val,
                Ok(Err(err)) => serde_json::json!({ "error": err }),
                Err(_) => serde_json::json!({ "error": "X / Twitter feed fetch timed out" }),
            };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::SocialPostsLoaded(payload));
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
            self.enqueue_daily_change_targets();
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

        if due.social {
            self.monitor.social_syncing = true;
            self.spawn_social_posts_fetch();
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

    fn spawn_maritime_fetch(&mut self) {
        if self.global_map.maritime_syncing || self.core.is_cancelled() {
            return;
        }
        self.global_map.maritime_syncing = true;
        self.global_map.last_maritime_poll = Some(Instant::now());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = orca_core::maritime::maritime_preview_snapshot().await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::MaritimeLoaded(res));
            }
        });
    }

    fn spawn_flights_fetch(&mut self) {
        if self.global_map.flights_syncing || self.core.is_cancelled() {
            return;
        }
        self.global_map.flights_syncing = true;
        self.global_map.last_flights_poll = Some(Instant::now());
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = orca_core::flights::get_flights_snapshot().await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::FlightsLoaded(res));
            }
        });
    }

    fn spawn_footprint_fetch(&mut self) {
        if self.alpha_footprint_fetching || self.core.is_cancelled() {
            return;
        }
        let Some(fp_symbol) = resolve_footprint_symbol(&self.active_symbol) else {
            self.alpha_footprint_snapshot = None;
            self.alpha_footprint_status = Some(format!(
                "Footprint preview supports BTC / ETH / SOL feeds (active: {})",
                self.active_symbol
            ));
            self.alpha_footprint_last_poll = Some(Instant::now());
            return;
        };
        let resolution =
            crate::charts::footprint::normalize_footprint_resolution(&self.active_tf).to_string();
        self.alpha_footprint_fetching = true;
        self.alpha_footprint_last_poll = Some(Instant::now());
        if self.alpha_footprint_snapshot.is_none() {
            self.alpha_footprint_status =
                Some(format!("Loading Footprint {fp_symbol} ({resolution})…"));
        }

        let symbol_req = fp_symbol.to_string();
        let res_req = resolution.clone();
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let payload =
                match orca_core::footprint::footprint_preview_snapshot(Some(symbol_req.clone()), res_req.clone()).await {
                    Ok(v) => v,
                    Err(err) => serde_json::json!({ "error": err }),
                };
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::FootprintLoaded {
                    symbol: symbol_req,
                    resolution: res_req,
                    payload,
                });
            }
        });
    }

    fn poll_alpha_footprint(&mut self) {
        if self.active_view != ViewId::Alpha
            || !self.alpha_footprint_active
            || self.offline_preview
            || self.core.is_cancelled()
            || self.alpha_footprint_fetching
        {
            return;
        }
        let due = self
            .alpha_footprint_last_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        if due {
            self.spawn_footprint_fetch();
        }
    }

    fn poll_global_map_feeds(&mut self) {
        if self.active_view != ViewId::GlobalMap
            || self.offline_preview
            || self.core.is_cancelled()
        {
            return;
        }
        let flights_due = self
            .global_map
            .last_flights_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(12));
        if flights_due && !self.global_map.flights_syncing {
            self.spawn_flights_fetch();
        }
        if self.auth.is_some() {
            let ais_due = self
                .global_map
                .last_maritime_poll
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(6));
            if ais_due && !self.global_map.maritime_syncing {
                self.spawn_maritime_fetch();
            }
        } else {
            self.global_map.ais_status = AisFeedStatus::Disabled;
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
                    self.monitor
                        .poll_timers
                        .mark_news_dispatched(Instant::now());
                    self.spawn_news_fetch();
                }
                MonitorAction::RefreshCalendar => {
                    self.monitor
                        .poll_timers
                        .mark_calendar_dispatched(Instant::now());
                    self.spawn_calendar_fetch();
                }
                MonitorAction::OpenArticle(item) => {
                    self.open_news_reader(item);
                }
                MonitorAction::DetachChart { symbol, timeframe } => {
                    self.open_detached_chart(symbol, timeframe);
                }
                MonitorAction::OpenUniverse => {
                    self.open_symbol_search();
                }
                MonitorAction::OpenHeatmap => {
                    self.set_active_view(ViewId::Heatmap);
                }
                MonitorAction::WatchlistGroupsChanged => {
                    if let Err(err) = self.monitor.watchlist_groups.save_to_db(self.core.db()) {
                        self.push_log("WARN", err);
                    }
                }
                MonitorAction::FetchNewsThumbnails(urls) => {
                    self.spawn_news_thumbnail_fetches(urls);
                }
                MonitorAction::FetchSymbolLogos(symbols) => {
                    self.spawn_symbol_logo_fetches(symbols);
                }
            }
        }
    }

    fn spawn_symbol_logo_fetches(&mut self, symbols: Vec<String>) {
        let app_data_dir = self.core.paths().app_data_dir().to_path_buf();
        let offline_preview = self.offline_preview;
        for symbol in symbols {
            let tx = self.monitor.symbol_logos.sender();
            let cancel = self.core.cancel_flag();
            let repaint = Arc::clone(&self.repaint);
            let data_dir = app_data_dir.clone();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let sym_local = symbol.clone();
                let dir_local = data_dir.clone();
                let local_outcome = tokio::task::spawn_blocking(move || {
                    crate::views::monitor::logos::load_local_logo_bytes(
                        &sym_local,
                        Some(&dir_local),
                    )
                    .map(|bytes| {
                        crate::views::monitor::logos::decode_circular_logo(
                            &bytes,
                            crate::views::monitor::logos::LOGO_DECODE_SIZE,
                        )
                    })
                })
                .await
                .ok()
                .flatten();

                let outcome = if let Some(res) = local_outcome {
                    res
                } else if offline_preview {
                    Err("Offline preview: no local logo".to_string())
                } else {
                    let mut final_res = Err("No logo found".to_string());
                    for url in crate::views::monitor::logos::cdn_logo_candidates(&symbol) {
                        if cancel.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Ok(bytes) = orca_core::news_reader::fetch_image_bytes(&url).await {
                            if cancel.load(Ordering::SeqCst) {
                                return;
                            }
                            let sym_save = symbol.clone();
                            let dir_save = data_dir.clone();
                            let decoded = tokio::task::spawn_blocking(move || {
                                let img = crate::views::monitor::logos::decode_circular_logo(
                                    &bytes,
                                    crate::views::monitor::logos::LOGO_DECODE_SIZE,
                                )?;
                                crate::views::monitor::logos::save_cached_logo_bytes(
                                    &sym_save,
                                    &dir_save,
                                    &bytes,
                                );
                                Ok::<_, String>(img)
                            })
                            .await;
                            if let Ok(Ok(img)) = decoded {
                                final_res = Ok(img);
                                break;
                            }
                        }
                    }
                    final_res
                };

                if !cancel.load(Ordering::SeqCst) {
                    let _ = tx.send((symbol, outcome));
                    repaint();
                }
            });
        }
    }

    fn render_alpha_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.chart_panel.set_alpha_workspace(true);
        if self
            .alpha_loaded_drawings
            .insert(self.active_symbol.clone())
        {
            let stored = self.core.db().load_egui_drawings_json(&self.active_symbol);
            if let Err(err) = stored.and_then(|json| {
                json.map(|json| self.chart_panel.import_drawings_json(&json))
                    .transpose()
            }) {
                self.set_cmd_hint(format!("Could not restore drawings: {err}"));
            }
        }
        self.sync_alpha_chart_overlays();
        let theme = self.theme.clone();
        let mut actions = Vec::new();
        Panel::top("alpha_toolbar")
            .exact_size(workspace::TOOLBAR_HEIGHT)
            .show_separator_line(true)
            .frame(Frame::NONE.fill(theme.bar()))
            .show(ui, |ui| {
                let excluded = self.excluded_alpha_series();
                let active_studies = self.chart_panel.removable_studies(&excluded);
                let (last_price, pct_24h) = self.symbol_quote(&self.active_symbol);
                actions.extend(workspace::toolbar(
                    ui,
                    &theme,
                    workspace::Toolbar {
                        symbol: &self.active_symbol,
                        timeframe: &self.active_tf,
                        last_price,
                        pct_24h,
                        chart_type: self.chart_panel.chart_type(),
                        active_studies: &active_studies,
                        available_studies: &self.alpha_study_catalog,
                        study_filter: &mut self.alpha_study_filter,
                        preset: self.chart_panel.alpha_preset(),
                        replay: self.alpha_replay.is_active(),
                        footprint_active: self.alpha_footprint_active,
                        footprint_supported: resolve_footprint_symbol(&self.active_symbol).is_some(),
                        show_session_vp: self.alpha_show_session_vp,
                        show_cvd: self.alpha_show_cvd,
                        split_mode: self.alpha_split.mode,
                        split_sync: self.alpha_split.sync.clone(),
                    },
                ));
            });
        let rail_frame = Frame::NONE.fill(theme.panel());
        let bar_frame = Frame::NONE.fill(theme.bar());
        Panel::left("alpha_drawing_rail")
            .exact_size(workspace::DRAWING_RAIL_WIDTH)
            .frame(rail_frame)
            .show_separator_line(true)
            .show(ui, |ui| {
                let (tool, magnet, locked, hidden) = self.chart_panel.drawing_toolbar_state();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        actions.extend(workspace::drawing_rail(
                            ui, &theme, tool, magnet, locked, hidden,
                        ));
                    });
            });
        Panel::right("alpha_tools_rail")
            .exact_size(workspace::TOOLS_RAIL_WIDTH)
            .frame(rail_frame)
            .show_separator_line(true)
            .show(ui, |ui| {
                actions.extend(workspace::tools_rail(
                    ui,
                    &theme,
                    self.alpha_sidebar,
                    self.alpha_ai.is_busy,
                ));
            });
        if let Some(tab) = self.alpha_sidebar {
            Panel::right("alpha_right_sidebar")
                .resizable(true)
                .default_size(310.0)
                .size_range(240.0..=480.0)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(theme.panel()))
                .show(ui, |ui| self.render_alpha_right_sidebar(ui, tab));
        }
        if let Some(bottom_tab) = self.alpha_bottom_panel {
            let dock_height = (ui.available_height() * 0.34).clamp(150.0, 290.0);
            Panel::bottom("alpha_bottom_dock")
                .resizable(true)
                .default_size(dock_height)
                .size_range(130.0..=360.0)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(theme.panel()))
                .show(ui, |ui| {
                    actions.extend(workspace::bottom_dock_strip(ui, &theme, Some(bottom_tab)));
                    self.render_alpha_bottom_dock(ui, ctx, bottom_tab);
                });
        } else {
            Panel::bottom("alpha_bottom_strip")
                .exact_size(workspace::BOTTOM_STRIP_HEIGHT)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(theme.bar_2()))
                .show(ui, |ui| {
                    actions.extend(workspace::bottom_dock_strip(ui, &theme, None));
                });
        }
        Panel::bottom("alpha_range_bar")
            .exact_size(workspace::RANGE_HEIGHT)
            .show_separator_line(true)
            .frame(bar_frame)
            .show(ui, |ui| {
                let bars = self.chart_panel.bars();
                let span = bars
                    .first()
                    .zip(bars.last())
                    .map_or(0, |(first, last)| (last.time - first.time).num_seconds());
                let status = if self.alpha_replay.is_active() {
                    "REPLAY"
                } else if self.chart_panel.is_sample_data() {
                    "SAMPLE"
                } else if self.ws_connected {
                    "LIVE"
                } else {
                    "HISTORY"
                };
                actions.extend(workspace::range_bar(
                    ui,
                    &theme,
                    self.alpha_range,
                    span,
                    status,
                    self.cmd_hint.as_deref(),
                ));
            });
        if self.alpha_replay.is_active() {
            Panel::bottom("alpha_replay_controls")
                .exact_size(28.0)
                .show_separator_line(true)
                .frame(bar_frame)
                .show(ui, |ui| self.render_alpha_replay(ui, ctx));
        }
        let mut chart_flags = crate::charts::ChartMutationFlags::default();
        let mut split_actions = Vec::new();
        if self.alpha_footprint_active {
            CentralPanel::default()
                .frame(Frame::NONE.fill(theme.bg()))
                .show(ui, |ui| {
                    let mapped_sym = resolve_footprint_symbol(&self.active_symbol);
                    let active_res =
                        crate::charts::footprint::normalize_footprint_resolution(&self.active_tf);
                    let mut next_tf: Option<&'static str> = None;
                    let mut do_refresh = false;
                    let mut exit_fp = false;

                    Frame::NONE
                        .fill(theme.panel())
                        .stroke(Stroke::new(1.0, theme.line()))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                workspace::render_code_badge(
                                    ui,
                                    &theme,
                                    "FOOTPRINT",
                                    20.0,
                                    theme.accent(),
                                );
                                ui.label(
                                    RichText::new(
                                        mapped_sym.unwrap_or("UNSUPPORTED INSTRUMENT"),
                                    )
                                    .size(11.0)
                                    .strong()
                                    .monospace()
                                    .color(if mapped_sym.is_some() {
                                        theme.text()
                                    } else {
                                        theme.warn()
                                    }),
                                );
                                for (res_label, tf_code) in
                                    [("1m", "1"), ("5m", "5"), ("15m", "15")]
                                {
                                    let active = active_res == res_label;
                                    if ui
                                        .add(workspace::terminal_button(&theme, res_label, active))
                                        .clicked()
                                    {
                                        next_tf = Some(tf_code);
                                    }
                                }
                                if ui
                                    .add(workspace::terminal_button(
                                        &theme,
                                        "PROFILE",
                                        self.alpha_footprint_show_profile,
                                    ))
                                    .on_hover_text("Toggle aggregate volume profile pane")
                                    .clicked()
                                {
                                    self.alpha_footprint_show_profile =
                                        !self.alpha_footprint_show_profile;
                                }
                                if ui
                                    .add_enabled(
                                        !self.alpha_footprint_fetching,
                                        workspace::terminal_button(
                                            &theme,
                                            if self.alpha_footprint_fetching {
                                                "SYNC…"
                                            } else {
                                                "REFRESH"
                                            },
                                            false,
                                        ),
                                    )
                                    .clicked()
                                {
                                    do_refresh = true;
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(workspace::terminal_button(&theme, "EXIT FP", false))
                                        .clicked()
                                    {
                                        exit_fp = true;
                                    }
                                    if let Some(note) = self.alpha_footprint_status.as_deref() {
                                        ui.label(
                                            RichText::new(note)
                                                .size(10.0)
                                                .monospace()
                                                .color(theme.muted()),
                                        );
                                    }
                                });
                            });
                        });

                    if exit_fp {
                        self.alpha_footprint_active = false;
                    } else {
                        if let Some(tf_code) = next_tf {
                            self.select_timeframe(tf_code.to_string());
                        } else if do_refresh && !cfg!(test) && !self.offline_preview {
                            self.spawn_footprint_fetch();
                        }
                        crate::charts::footprint::render_footprint_canvas(
                            ui,
                            &theme,
                            self.alpha_footprint_snapshot.as_ref(),
                            self.alpha_footprint_status.as_deref(),
                            self.alpha_footprint_show_profile,
                        );
                    }
                });
        } else {
            CentralPanel::default()
                .frame(Frame::NONE.fill(theme.bg()))
                .show(ui, |ui| {
                    let (flags, pane_actions) = render_split_grid(
                        ui,
                        &theme,
                        &mut self.chart_panel,
                        &mut self.alpha_split,
                        &self.ticks,
                    );
                    chart_flags = flags;
                    split_actions = pane_actions;
                });
        }
        for pane_action in split_actions {
            match pane_action {
                SplitPaneAction::ActivateSlot(slot) => {
                    self.alpha_split.active_slot = slot;
                }
                SplitPaneAction::OpenSymbolPickerForSlot(slot) => {
                    self.alpha_split_target_slot = if slot == 0 { None } else { Some(slot) };
                    self.open_symbol_search();
                }
                SplitPaneAction::ChangeSlotTimeframe { slot, timeframe } => {
                    if slot == 0 {
                        self.select_timeframe(timeframe);
                    } else if let Some(req) =
                        self.alpha_split
                            .set_slot_symbol_and_tf(slot, None, Some(timeframe))
                    {
                        self.persist_alpha_split_prefs();
                        self.spawn_split_fetches(vec![req]);
                    }
                }
                SplitPaneAction::MaximizeSlot(slot) => {
                    if slot > 0 {
                        if let Some(sec) = self.alpha_split.secondary_slots.get(slot - 1) {
                            let sym = sec.symbol.clone();
                            let tf = sec.timeframe.clone();
                            if !self.active_symbol.eq_ignore_ascii_case(&sym) {
                                self.select_symbol(sym);
                            }
                            if self.active_tf != tf {
                                self.select_timeframe(tf);
                            }
                        }
                    }
                    self.set_alpha_split_mode(SplitGridMode::Single);
                }
            }
        }
        if chart_flags.studies_changed {
            let _ = self.persist_alpha_indicators();
            self.persist_alpha_chart_prefs();
        }
        if chart_flags.drawings_changed {
            let _ = self.persist_alpha_drawings();
        }
        if self.alpha_last_ind_check.elapsed() >= Duration::from_millis(1200) {
            self.alpha_last_ind_check = Instant::now();
            let excluded = self.excluded_alpha_series();
            let current_fp = self.chart_panel.indicators_fingerprint(&excluded);
            if current_fp != self.alpha_last_ind_fingerprint {
                let _ = self.persist_alpha_indicators();
            }
        }
        for action in actions {
            self.handle_alpha_action(ctx, action);
        }
        self.render_alpha_date_picker(ctx);
    }

    fn render_alpha_right_sidebar(&mut self, ui: &mut egui::Ui, tab: SidebarTab) {
        let theme = self.theme.clone();
        let hdr_h = 24.0;
        let hdr_w = ui.available_width().max(1.0);
        let (hdr_rect, _) = ui.allocate_exact_size(egui::vec2(hdr_w, hdr_h), egui::Sense::hover());
        ui.painter()
            .rect_filled(hdr_rect, CornerRadius::ZERO, theme.bar_2());
        ui.painter().line_segment(
            [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
            Stroke::new(1.0, theme.line()),
        );

        let tabs_rect = egui::Rect::from_min_max(
            hdr_rect.min,
            egui::Pos2::new((hdr_rect.right() - 28.0).max(hdr_rect.left()), hdr_rect.bottom()),
        );
        let mut hdr_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("alpha_sidebar_hdr")
                .max_rect(tabs_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        hdr_ui.set_clip_rect(tabs_rect.intersect(ui.clip_rect()));
        hdr_ui.spacing_mut().item_spacing.x = 4.0;
        hdr_ui.add_space(6.0);
        for (entry, lbl) in SidebarTab::ALL {
            let active = entry == tab;
            let mut text = RichText::new(lbl).size(10.0).monospace();
            text = if active {
                text.strong().color(theme.accent())
            } else {
                text.color(theme.muted())
            };
            let btn = egui::Button::new(text)
                .frame_when_inactive(false)
                .corner_radius(CornerRadius::ZERO)
                .min_size(egui::vec2(28.0, hdr_h - 1.0));
            if hdr_ui.add(btn).clicked() {
                self.alpha_sidebar = Some(entry);
            }
        }
        let close_rect = egui::Rect::from_min_max(
            egui::Pos2::new((hdr_rect.right() - 28.0).max(hdr_rect.left()), hdr_rect.top()),
            hdr_rect.max,
        );
        let mut close_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("alpha_sidebar_hdr_close")
                .max_rect(close_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        close_ui.add_space(4.0);
        if workspace::icon_button(
            &mut close_ui,
            &theme,
            icons::CLOSE,
            "Close sidebar",
            false,
            egui::vec2(20.0, 18.0),
        )
        .clicked()
        {
            self.alpha_sidebar = None;
        }

        Frame::NONE
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| match tab {
                SidebarTab::AiAgent => {
                    if self.alpha_ai.committee_mode && self.alpha_ai.latest_risk.is_none() {
                        self.refresh_committee_risk();
                    }
                    let cfg = self.settings_state.ai_config.clone();
                    if let Some(action) = render_ai_agent_panel(
                        ui,
                        &self.theme,
                        &mut self.alpha_ai,
                        &cfg,
                        &self.active_symbol,
                        &self.active_tf,
                    ) {
                        match action {
                            AiAgentPanelAction::SendPrompt(prompt) => {
                                self.refresh_committee_risk();
                                self.start_ai_agent_run(prompt);
                            }
                            AiAgentPanelAction::Stop => {
                                if let Some(flag) = self.alpha_ai.cancel_flag.take() {
                                    flag.store(true, Ordering::SeqCst);
                                }
                                self.alpha_ai.is_busy = false;
                                self.alpha_ai.status_line = None;
                            }
                            AiAgentPanelAction::ClearChat => {
                                if let Some(flag) = self.alpha_ai.cancel_flag.take() {
                                    flag.store(true, Ordering::SeqCst);
                                }
                                let keep_committee = self.alpha_ai.committee_mode;
                                let keep_sentinel_cfg = self.alpha_ai.sentinel_config.clone();
                                let keep_sentinel_alerts = self.alpha_ai.sentinel_alerts.clone();
                                let keep_sentinel_map = self.alpha_ai.sentinel_last_alert_ms.clone();
                                let keep_risk = self.alpha_ai.latest_risk.clone();
                                self.alpha_ai = AiAgentPanelState {
                                    committee_mode: keep_committee,
                                    sentinel_config: keep_sentinel_cfg,
                                    sentinel_alerts: keep_sentinel_alerts,
                                    sentinel_last_alert_ms: keep_sentinel_map,
                                    latest_risk: keep_risk,
                                    ..AiAgentPanelState::default()
                                };
                            }
                            AiAgentPanelAction::ClearAiDrawings => {
                                let removed = self.chart_panel.clear_ai_drawings();
                                let _ = self.persist_alpha_drawings();
                                self.set_cmd_hint(format!("Cleared {removed} AI overlays"));
                            }
                            AiAgentPanelAction::OpenSettings => {
                                self.set_active_view(ViewId::Settings);
                            }
                            AiAgentPanelAction::RunSentinelNow => {
                                self.run_sentinel_scan(true);
                            }
                        }
                    }
                }
                SidebarTab::Watchlist => {
                    let mut groups_changed = false;
                    egui::ScrollArea::horizontal()
                        .id_salt("alpha_sidebar_wl_groups")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let mut pill = |lbl: &str, selected: bool| {
                                ui.add(crate::views::alpha::workspace::terminal_button(
                                    &theme, lbl, selected,
                                ))
                                .clicked()
                            };
                            if pill("ALL", self.monitor.watchlist_groups.active_group_id == GROUP_ALL_ID) {
                                self.monitor.watchlist_groups.active_group_id = GROUP_ALL_ID.to_string();
                                groups_changed = true;
                            }
                            if pill(
                                &format!("★{}", self.monitor.watchlist_groups.favorites.len()),
                                self.monitor.watchlist_groups.active_group_id == GROUP_FAVORITES_ID,
                            ) {
                                self.monitor.watchlist_groups.active_group_id = GROUP_FAVORITES_ID.to_string();
                                groups_changed = true;
                            }
                            let group_list: Vec<(String, String)> = self
                                .monitor
                                .watchlist_groups
                                .groups
                                .iter()
                                .map(|g| (g.id.clone(), g.name.clone()))
                                .collect();
                            for (gid, gname) in group_list {
                                if pill(
                                    &gname,
                                    self.monitor.watchlist_groups.active_group_id == gid,
                                ) {
                                    self.monitor.watchlist_groups.active_group_id = gid;
                                    groups_changed = true;
                                }
                            }
                        });
                    if let Some(cid) = self
                        .monitor
                        .watchlist_groups
                        .active_custom_group_id()
                        .map(str::to_string)
                    {
                        if ui
                            .small_button(format!("+ Add {} to group", self.active_symbol))
                            .clicked()
                            && self
                                .monitor
                                .watchlist_groups
                                .add_symbol_to_group(&cid, &self.active_symbol)
                        {
                            groups_changed = true;
                        }
                    }
                    ui.add_space(3.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.alpha_watchlist_filter)
                            .desired_width(f32::INFINITY)
                            .hint_text("Filter watchlist…")
                            .font(egui::FontId::monospace(10.5)),
                    );
                    ui.add_space(4.0);
                    let q = self.alpha_watchlist_filter.trim().to_ascii_lowercase();
                    let mut focus_sym = None;
                    let mut fav_toggle_sym: Option<String> = None;
                    let filtered_rows = self
                        .monitor
                        .watchlist_groups
                        .filter_rows(&self.monitor.watchlist_rows);
                    egui::ScrollArea::vertical()
                        .id_salt("alpha_sidebar_wl")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for row in filtered_rows {
                                if !q.is_empty()
                                    && !row.symbol.to_ascii_lowercase().contains(&q)
                                    && !row.name.to_ascii_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let active = row.symbol.eq_ignore_ascii_case(&self.active_symbol);
                                let is_fav = self.monitor.watchlist_groups.is_favorite(&row.symbol);
                                let resp = Frame::NONE
                                    .fill(if active { theme.sel() } else { theme.bg() })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if active { theme.accent_dim() } else { theme.line_2() },
                                    ))
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(Margin::symmetric(6, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if is_fav { "★" } else { "☆" })
                                                            .size(10.0)
                                                            .color(if is_fav {
                                                                theme.warn()
                                                            } else {
                                                                theme.muted()
                                                            }),
                                                    )
                                                    .frame_when_inactive(false),
                                                )
                                                .clicked()
                                            {
                                                fav_toggle_sym = Some(row.symbol.clone());
                                            }
                                            ui.label(
                                                RichText::new(&row.symbol)
                                                    .size(10.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(if active {
                                                        theme.accent()
                                                    } else {
                                                        theme.text()
                                                    }),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if let Some(pct) = row.pct_24h {
                                                        let col = if pct >= 0.0 {
                                                            theme.up()
                                                        } else {
                                                            theme.down()
                                                        };
                                                        ui.label(
                                                            RichText::new(format!("{pct:+.2}%"))
                                                                .size(10.0)
                                                                .monospace()
                                                                .color(col),
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(crate::shell::format_price(
                                                            row.last,
                                                        ))
                                                        .size(10.5)
                                                        .monospace()
                                                        .color(theme.text()),
                                                    );
                                                },
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    focus_sym = Some(row.symbol.clone());
                                }
                            }
                        });
                    if let Some(sym) = fav_toggle_sym {
                        self.monitor.watchlist_groups.toggle_favorite(&sym);
                        groups_changed = true;
                    }
                    if groups_changed {
                        let _ = self.monitor.watchlist_groups.save_to_db(self.core.db());
                    }
                    if let Some(sym) = focus_sym {
                        self.focus_alpha_symbol(sym);
                    }
                }
                SidebarTab::News => {
                    let mut open_article: Option<NewsWireItem> = None;
                    let mut open_ext: Option<String> = None;
                    let mut open_lightbox: Option<SocialLightboxState> = None;
                    let mut refresh_social = false;

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let wire_lbl = format!("WIRE ({})", self.monitor.news.len());
                        let x_lbl = format!("X POSTS ({})", self.monitor.social_posts.len());
                        if ui
                            .selectable_label(!self.alpha_news_show_social, wire_lbl)
                            .clicked()
                        {
                            self.alpha_news_show_social = false;
                        }
                        if ui
                            .selectable_label(self.alpha_news_show_social, x_lbl)
                            .clicked()
                        {
                            self.alpha_news_show_social = true;
                            if self.auth.is_some()
                                && self.monitor.social_posts.is_empty()
                                && !self.monitor.social_syncing
                            {
                                refresh_social = true;
                            }
                        }
                        if self.alpha_news_show_social {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        !self.monitor.social_syncing,
                                        egui::Button::new("↻").small(),
                                    )
                                    .on_hover_text("Refresh X posts")
                                    .clicked()
                                {
                                    refresh_social = true;
                                }
                            });
                        }
                    });
                    ui.separator();

                    if refresh_social {
                        self.monitor.social_syncing = true;
                        self.monitor.social_media.clear_failed();
                        self.monitor.poll_timers.mark_social_dispatched(Instant::now());
                        self.spawn_social_posts_fetch();
                    }

                    if !self.alpha_news_show_social {
                        egui::ScrollArea::vertical()
                            .id_salt("alpha_sidebar_news")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                if self.monitor.news.is_empty() {
                                    ui.label(
                                        RichText::new("No live headlines loaded yet.")
                                            .size(10.5)
                                            .color(theme.muted()),
                                    );
                                }
                                for item in self.monitor.news.iter().take(40) {
                                    let resp = Frame::NONE
                                        .fill(theme.bg())
                                        .stroke(Stroke::new(1.0, theme.line_2()))
                                        .corner_radius(CornerRadius::same(2))
                                        .inner_margin(Margin::symmetric(6, 5))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&item.source)
                                                        .size(9.5)
                                                        .strong()
                                                        .monospace()
                                                        .color(theme.accent()),
                                                );
                                                if !item.url.trim().is_empty() {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if ui
                                                                .small_button("↗")
                                                                .on_hover_text("Open external source")
                                                                .clicked()
                                                            {
                                                                open_ext = Some(item.url.clone());
                                                            }
                                                        },
                                                    );
                                                }
                                            });
                                            ui.label(
                                                RichText::new(&item.title)
                                                    .size(10.5)
                                                    .color(theme.text()),
                                            );
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if resp.clicked() {
                                        open_article = Some(item.clone());
                                    }
                                }
                            });
                    } else {
                        self.monitor.social_media.poll_uploads(ui.ctx());
                        let queued_media = self.monitor.social_media.request_missing(
                            self.monitor
                                .social_posts
                                .iter()
                                .take(25)
                                .flat_map(|p| p.media_urls.iter().take(4).map(String::as_str)),
                        );
                        if !queued_media.is_empty() {
                            self.spawn_social_media_fetches(queued_media);
                        }
                        let social_posts = &self.monitor.social_posts;
                        let social_syncing = self.monitor.social_syncing;
                        let social_error = self.monitor.social_error.as_deref();
                        let social_media = &mut self.monitor.social_media;

                        egui::ScrollArea::vertical()
                            .id_salt("alpha_sidebar_social")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                if social_syncing && social_posts.is_empty() {
                                    ui.label(
                                        RichText::new("Loading X / Twitter posts…")
                                            .size(10.5)
                                            .color(theme.muted()),
                                    );
                                } else if let Some(err) =
                                    social_error.filter(|_| social_posts.is_empty())
                                {
                                    ui.label(
                                        RichText::new(format!("X feed unavailable: {err}"))
                                            .size(10.0)
                                            .color(theme.warn()),
                                    );
                                } else if social_posts.is_empty() {
                                    ui.label(
                                        RichText::new("No X posts loaded yet.")
                                            .size(10.5)
                                            .color(theme.muted()),
                                    );
                                }
                                for post in social_posts.iter().take(25) {
                                    Frame::NONE
                                        .fill(theme.bg())
                                        .stroke(Stroke::new(1.0, theme.line_2()))
                                        .corner_radius(CornerRadius::same(2))
                                        .inner_margin(Margin::symmetric(6, 5))
                                        .show(ui, |ui| {
                                            let card_w = ui.available_width().max(120.0);
                                            ui.set_width(card_w);
                                            ui.set_max_width(card_w);
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&post.author_display_name)
                                                        .size(10.0)
                                                        .strong()
                                                        .color(theme.text()),
                                                );
                                                if !post.author_username.is_empty() {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "@{}",
                                                            post.author_username
                                                        ))
                                                        .size(9.0)
                                                        .monospace()
                                                        .color(theme.accent()),
                                                    );
                                                }
                                                if let Some(url) = &post.url {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if ui
                                                                .small_button("VIEW ON X ↗")
                                                                .clicked()
                                                            {
                                                                open_ext = Some(url.clone());
                                                            }
                                                        },
                                                    );
                                                }
                                            });
                                            let body_txt = if post.text.trim().is_empty() {
                                                "Post text unavailable"
                                            } else {
                                                post.text.as_str()
                                            };
                                            ui.label(
                                                RichText::new(body_txt)
                                                    .size(10.0)
                                                    .color(theme.text_2()),
                                            );
                                            if let Some(img_url) = render_social_media_gallery(
                                                ui,
                                                &theme,
                                                &post.media_urls,
                                                social_media,
                                                card_w,
                                                175.0,
                                            ) {
                                                let idx = post
                                                    .media_urls
                                                    .iter()
                                                    .position(|u| u == &img_url)
                                                    .unwrap_or(0);
                                                let author = if post.author_username.is_empty() {
                                                    post.author_display_name.clone()
                                                } else {
                                                    format!(
                                                        "{} (@{})",
                                                        post.author_display_name,
                                                        post.author_username
                                                    )
                                                };
                                                open_lightbox = Some(SocialLightboxState {
                                                    urls: post.media_urls.clone(),
                                                    index: idx,
                                                    author,
                                                    caption: post.text.clone(),
                                                    post_url: post.url.clone(),
                                                });
                                            }
                                        });
                                }
                            });
                    }
                    if let Some(lightbox) = open_lightbox {
                        self.social_lightbox = Some(lightbox);
                    } else if let Some(url) = open_ext {
                        self.open_external_url(&url);
                    } else if let Some(article) = open_article {
                        self.open_news_reader(article);
                    }
                }
                SidebarTab::Alerts => {
                    egui::ScrollArea::vertical()
                        .id_salt("alpha_sidebar_alerts")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let price = self.ticks.get(&self.active_symbol).map(|tick| tick.p);
                            if let Some(action) = render_alerts_panel(
                                ui,
                                &self.theme,
                                &mut self.alpha_alerts,
                                &self.active_symbol,
                                price,
                            ) {
                                self.handle_alert_action(action);
                            }
                        });
                }
                SidebarTab::Dom => {
                    let dom_ctx = ui.ctx().clone();
                    let live_book = self
                        .monitor
                        .orderbook
                        .as_ref()
                        .filter(|book| book.symbol.eq_ignore_ascii_case(&self.active_symbol));
                    let last_price = self
                        .ticks
                        .get(&self.active_symbol)
                        .map(|tick| tick.p)
                        .or_else(|| self.chart_panel.bars().last().map(|b| b.close));
                    let session_vp =
                        compute_session_volume_profile(self.chart_panel.bars(), 24);
                    let latest_cvd =
                        compute_cvd_series(self.chart_panel.bars()).last().copied();
                    if let Some(action) = render_dom_ladder_panel(
                        ui,
                        &self.theme,
                        &mut self.alpha_dom,
                        &self.active_symbol,
                        live_book,
                        last_price,
                        &self.alpha_paper,
                        session_vp.as_ref(),
                        latest_cvd,
                    ) {
                        self.handle_dom_panel_action(&dom_ctx, action);
                    }
                }
            });
    }

    fn handle_dom_panel_action(&mut self, ctx: &egui::Context, action: DomPanelAction) {
        match action {
            DomPanelAction::PlaceOrder {
                symbol,
                side,
                quantity,
                price,
                stop_loss,
                take_profit,
                label,
            } => {
                match self.alpha_paper.open_market_order(
                    &symbol,
                    side,
                    quantity,
                    price,
                    stop_loss,
                    take_profit,
                ) {
                    Ok(pos_id) => {
                        self.save_paper_account();
                        if let Some(png) = self.capture_journal_snapshot(ctx, &pos_id, "entry") {
                            self.alpha_journal.record_entry_snapshot(&pos_id, png);
                        }
                        self.sync_alpha_chart_overlays();
                        let summary = format!(
                            "{label}: {} {:.2} {symbol} @ {}",
                            side.label(),
                            quantity,
                            crate::shell::format_price(price)
                        );
                        self.alpha_dom.last_status = Some(summary.clone());
                        self.set_cmd_hint(summary);
                    }
                    Err(err) => {
                        self.alpha_dom.last_status = Some(err.clone());
                        self.set_cmd_hint(err);
                    }
                }
            }
            DomPanelAction::ClosePosition {
                position_id,
                exit_price,
            } => {
                if let Some(closed) = self
                    .alpha_paper
                    .close_position(&position_id, exit_price, "DOM")
                {
                    self.save_paper_account();
                    let exit_png = self.capture_journal_snapshot(ctx, &closed.id, "exit");
                    self.alpha_journal
                        .record_closed_trade(&closed, &self.active_tf, exit_png);
                    self.save_trade_journal();
                    self.sync_alpha_chart_overlays();
                    let msg = format!("Closed {} ({:+.2})", closed.symbol, closed.realized_pnl);
                    self.alpha_dom.last_status = Some(msg.clone());
                    self.set_cmd_hint(msg);
                }
            }
            DomPanelAction::CloseAllForSymbol { symbol, exit_price } => {
                let ids: Vec<String> = self
                    .alpha_paper
                    .account
                    .positions
                    .iter()
                    .filter(|p| p.symbol.eq_ignore_ascii_case(&symbol))
                    .map(|p| p.id.clone())
                    .collect();
                let mut closed_count = 0_usize;
                for id in ids {
                    if let Some(closed) = self.alpha_paper.close_position(&id, exit_price, "DOM FLAT")
                    {
                        let exit_png = self.capture_journal_snapshot(ctx, &closed.id, "exit");
                        self.alpha_journal
                            .record_closed_trade(&closed, &self.active_tf, exit_png);
                        closed_count += 1;
                    }
                }
                if closed_count > 0 {
                    self.save_paper_account();
                    self.save_trade_journal();
                    self.sync_alpha_chart_overlays();
                    let msg = format!("Flattened {closed_count} position(s) on {symbol}");
                    self.alpha_dom.last_status = Some(msg.clone());
                    self.set_cmd_hint(msg);
                }
            }
        }
    }

    fn render_alpha_bottom_dock(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, tab: BottomTab) {
        Frame::NONE
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("alpha_bottom", tab as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match tab {
                        BottomTab::PiaScript => {
                            if let Some(action) =
                                render_piascript_panel(ui, &self.theme, &mut self.alpha_piascript)
                            {
                                match action {
                                    PiaScriptPanelAction::Run {
                                        script,
                                        initial_capital,
                                    } => {
                                        self.run_piascript(script, initial_capital);
                                    }
                                    PiaScriptPanelAction::ClearOverlays => {
                                        for id in std::mem::take(&mut self.alpha_script_series) {
                                            self.chart_panel.remove_study(id);
                                        }
                                        self.chart_panel.set_markers(Vec::new());
                                        self.alpha_piascript.last_result = None;
                                        self.alpha_piascript.overlay_error = None;
                                    }
                                }
                            }
                        }
                        BottomTab::Screener => {
                            if let Some(symbol) = render_screener_panel(
                                ui,
                                &self.theme,
                                &self.monitor.watchlist_rows,
                                &mut self.alpha_screener,
                                &self.active_symbol,
                            ) {
                                self.focus_alpha_symbol(symbol);
                            }
                        }
                        BottomTab::Paper => {
                            let price = self.ticks.get(&self.active_symbol).map(|tick| tick.p);
                            if let Some(action) = render_paper_trading_panel(
                                ui,
                                &self.theme,
                                &mut self.alpha_paper,
                                &self.active_symbol,
                                price,
                            ) {
                                match action {
                                    PaperPanelAction::Changed => self.save_paper_account(),
                                    PaperPanelAction::Opened(pos_id) => {
                                        self.save_paper_account();
                                        if let Some(png) =
                                            self.capture_journal_snapshot(ctx, &pos_id, "entry")
                                        {
                                            self.alpha_journal.record_entry_snapshot(&pos_id, png);
                                        }
                                        self.sync_alpha_chart_overlays();
                                    }
                                    PaperPanelAction::Closed(closed) => {
                                        self.save_paper_account();
                                        let exit_png = self
                                            .capture_journal_snapshot(ctx, &closed.id, "exit");
                                        self.alpha_journal.record_closed_trade(
                                            &closed,
                                            &self.active_tf,
                                            exit_png,
                                        );
                                        self.save_trade_journal();
                                        self.sync_alpha_chart_overlays();
                                    }
                                    PaperPanelAction::FocusSymbol(symbol) => {
                                        self.focus_alpha_symbol(symbol)
                                    }
                                }
                            }
                            if render_import_export_modal(ctx, &self.theme, &mut self.alpha_paper) {
                                self.save_paper_account();
                            }
                        }
                        BottomTab::Journal => {
                            if let Some(action) = render_journal_panel(
                                ui,
                                &self.theme,
                                &mut self.alpha_journal,
                            ) {
                                match action {
                                    JournalPanelAction::Changed => self.save_trade_journal(),
                                    JournalPanelAction::ExportCsv => {
                                        let csv = self.alpha_journal.export_csv();
                                        self.export_journal_file("csv", csv);
                                    }
                                    JournalPanelAction::ExportMarkdown => {
                                        let md = self.alpha_journal.export_markdown();
                                        self.export_journal_file("md", md);
                                    }
                                    JournalPanelAction::ReviewWithAi(prompt) => {
                                        self.alpha_sidebar = Some(SidebarTab::AiAgent);
                                        self.refresh_committee_risk();
                                        self.start_ai_agent_run(prompt);
                                    }
                                    JournalPanelAction::FocusSymbol(symbol) => {
                                        self.focus_alpha_symbol(symbol);
                                    }
                                    JournalPanelAction::OpenSnapshot(path) => {
                                        if !cfg!(test) {
                                            let _ = open::that_detached(&path);
                                        }
                                    }
                                }
                            }
                        }
                    });
            });
    }

    fn handle_alpha_action(&mut self, ctx: &egui::Context, action: AlphaAction) {
        match action {
            AlphaAction::Symbols => self.open_symbol_search(),
            AlphaAction::Help => self.show_help_modal = true,
            AlphaAction::OpenSettings => self.set_active_view(ViewId::Settings),
            AlphaAction::Timeframe(tf) => self.select_timeframe(tf.to_owned()),
            AlphaAction::ChartType(kind) => {
                self.chart_panel.set_chart_type(kind);
                self.persist_alpha_chart_prefs();
            }
            AlphaAction::AddStudy(name) => {
                self.chart_panel.add_study_by_name(&name);
                let _ = self.persist_alpha_indicators();
            }
            AlphaAction::RemoveStudy(id) => {
                self.chart_panel.remove_study(id);
                self.persist_alpha_chart_prefs();
                let _ = self.persist_alpha_indicators();
            }
            AlphaAction::RemoveAllStudies => {
                let excluded = self.excluded_alpha_series();
                self.chart_panel.remove_all_studies(&excluded);
                self.persist_alpha_chart_prefs();
                let _ = self.persist_alpha_indicators();
            }
            AlphaAction::Preset(enabled) => {
                self.chart_panel.set_alpha_preset(enabled);
                self.persist_alpha_chart_prefs();
            }
            AlphaAction::ToggleSidebar(tab) => {
                self.alpha_sidebar = (self.alpha_sidebar != Some(tab)).then_some(tab);
            }
            AlphaAction::ToggleBottom(tab) => {
                self.alpha_bottom_panel = (self.alpha_bottom_panel != Some(tab)).then_some(tab);
            }
            AlphaAction::CloseBottom => {
                self.alpha_bottom_panel = None;
            }
            AlphaAction::Drawing(tool) => self.chart_panel.set_drawing_tool(tool),
            AlphaAction::Erase => {
                let tool = (self.chart_panel.active_drawing_tool()
                    != Some(DrawingToolType::Eraser))
                .then_some(DrawingToolType::Eraser);
                self.chart_panel.set_drawing_tool(tool);
            }
            AlphaAction::RemoveDrawing => {
                self.chart_panel.delete_selected_drawings();
                let _ = self.persist_alpha_drawings();
            }
            AlphaAction::Magnet => self.chart_panel.toggle_drawing_magnet(),
            AlphaAction::LockDrawings => {
                self.chart_panel.toggle_drawings_lock();
                let _ = self.persist_alpha_drawings();
            }
            AlphaAction::HideDrawings => {
                self.chart_panel.toggle_drawings_hidden();
                let _ = self.persist_alpha_drawings();
            }
            AlphaAction::Undo => {
                self.chart_panel.undo();
                let _ = self.persist_alpha_drawings();
                let _ = self.persist_alpha_indicators();
            }
            AlphaAction::Redo => {
                self.chart_panel.redo();
                let _ = self.persist_alpha_drawings();
                let _ = self.persist_alpha_indicators();
            }
            AlphaAction::Replay if self.alpha_replay.is_active() => self.stop_alpha_replay(),
            AlphaAction::Replay => {
                let bars = self.chart_panel.bars().to_vec();
                let start = (bars.len() / 2).max(1);
                if let Some(slice) = self.alpha_replay.start(bars, start) {
                    self.chart_panel.set_replay_slice(slice);
                    self.alpha_range = None;
                } else {
                    self.set_cmd_hint("Load at least two candles to replay");
                }
            }
            AlphaAction::Save => self.save_alpha_chart(),
            AlphaAction::Snapshot => {
                let directory = self.core.paths().app_data_dir().join("screenshots");
                match self.chart_panel.export_snapshot_png(ctx, &directory) {
                    Ok(path) => self.set_cmd_hint(format!("Saved {}", path.display())),
                    Err(err) => self.set_cmd_hint(err),
                }
            }
            AlphaAction::Fullscreen => {
                let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
            }
            AlphaAction::ToggleFootprint => {
                self.alpha_footprint_active = !self.alpha_footprint_active;
                if self.alpha_footprint_active {
                    self.alpha_footprint_last_poll = None;
                    if resolve_footprint_symbol(&self.active_symbol).is_none() {
                        self.alpha_footprint_snapshot = None;
                        self.alpha_footprint_status = Some(format!(
                            "Footprint preview supports BTC / ETH / SOL feeds (active: {})",
                            self.active_symbol
                        ));
                    } else if !cfg!(test) && !self.offline_preview {
                        self.spawn_footprint_fetch();
                    }
                }
            }
            AlphaAction::ToggleSessionVp => self.toggle_alpha_session_vp(),
            AlphaAction::ToggleCvd => self.toggle_alpha_cvd(),
            AlphaAction::DetachChart => {
                self.open_detached_chart(self.active_symbol.clone(), self.active_tf.clone());
            }
            AlphaAction::SetSplitMode(mode) => self.set_alpha_split_mode(mode),
            AlphaAction::ToggleSplitSync(field) => {
                match field {
                    SplitSyncField::Symbol => {
                        self.alpha_split.sync.sync_symbol = !self.alpha_split.sync.sync_symbol;
                    }
                    SplitSyncField::Crosshair => {
                        self.alpha_split.sync.sync_crosshair =
                            !self.alpha_split.sync.sync_crosshair;
                    }
                    SplitSyncField::TimeRange => {
                        self.alpha_split.sync.sync_time_range =
                            !self.alpha_split.sync.sync_time_range;
                    }
                }
                self.persist_alpha_split_prefs();
                if field == SplitSyncField::Symbol && self.alpha_split.sync.sync_symbol {
                    let fetches = self.alpha_split.sync_primary_symbol(&self.active_symbol);
                    self.spawn_split_fetches(fetches);
                }
            }
            AlphaAction::Range(range) => self.select_alpha_range(range),
            AlphaAction::GoToDate => self.alpha_date_open = true,
            AlphaAction::Latest => {
                self.chart_panel.reset_time_scale();
                self.alpha_range = None;
            }
            AlphaAction::Zoom => {
                self.chart_panel.zoom_chart(1);
                self.alpha_range = None;
            }
        }
    }

    fn save_alpha_chart(&mut self) {
        self.persist_alpha_chart_prefs();
        let result = self
            .persist_alpha_drawings()
            .and_then(|()| self.persist_alpha_indicators());
        match result {
            Ok(()) => self.set_cmd_hint(format!("Saved chart for {}", self.active_symbol)),
            Err(err) => self.set_cmd_hint(format!("Could not save chart: {err}")),
        }
    }

    fn start_ai_agent_run(&mut self, prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Some(flag) = self.alpha_ai.cancel_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }

        self.alpha_ai.active_run_id = self.alpha_ai.active_run_id.saturating_add(1);
        let run_id = self.alpha_ai.active_run_id;
        let cancel = Arc::new(AtomicBool::new(false));
        self.alpha_ai.cancel_flag = Some(Arc::clone(&cancel));
        self.alpha_ai.is_busy = true;
        self.alpha_ai.status_line = Some(format!(
            "Connecting to {}…",
            self.settings_state.ai_config.model
        ));

        let history: Vec<(String, String)> = self
            .alpha_ai
            .messages
            .iter()
            .filter(|m| {
                m.id != "welcome"
                    && !m.content.starts_with("[Agent Error]")
                    && (m.role == "user" || m.role == "assistant")
            })
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect();

        self.alpha_ai.messages.push(AgentChatMessage {
            id: format!("user-{run_id}"),
            role: "user".to_string(),
            content: trimmed.clone(),
            thought: None,
            calls: Vec::new(),
            timestamp_ms: Utc::now().timestamp_millis(),
        });

        let bars = self.bars_snapshot();
        let tick = self.ticks.get(&self.active_symbol);
        let turn_ctx = AgentTurnContext {
            symbol: self.active_symbol.clone(),
            timeframe: self.active_tf.clone(),
            bars,
            tick_price: tick.map(|t| t.p),
            bid_ask: tick.and_then(|t| t.bid.zip(t.ask)),
            orderbook_summary: self.monitor.orderbook.as_ref().map(|ob| {
                let bid_total: f64 = ob.bids.iter().take(10).map(|l| l.size).sum();
                let ask_total: f64 = ob.asks.iter().take(10).map(|l| l.size).sum();
                serde_json::json!({
                    "bestBid": ob.best_bid,
                    "bestAsk": ob.best_ask,
                    "spreadBps": ob.spread_bps,
                    "bidTotal": bid_total,
                    "askTotal": ask_total,
                })
            }),
            news_headlines: self
                .monitor
                .news
                .iter()
                .take(8)
                .map(|n| format!("[{}] {}", n.source, n.title))
                .collect(),
            fear_greed: self
                .monitor
                .fear_greed
                .as_ref()
                .map(|fg| (fg.score, fg.label.clone())),
            us_liquidity: self.monitor.us_liquidity.as_ref().map(|l| {
                serde_json::json!({
                    "score": l.score,
                    "label": l.label,
                    "netLiquidityTrillions": l.net,
                    "trend": l.trend,
                })
            }),
            active_indicators: {
                let excluded = self.excluded_alpha_series();
                self.chart_panel
                    .removable_studies(&excluded)
                    .into_iter()
                    .map(|(_, name, _)| name)
                    .collect()
            },
            available_indicators: self.alpha_study_catalog.clone(),
            drawings_summary: self.chart_panel.list_drawings_summary(),
            symbols_sample: self.symbols.iter().take(120).cloned().collect(),
        };

        let config = self.settings_state.ai_config.clone();
        let committee = self.alpha_ai.committee_mode;
        let events = self.core.event_sink();
        self.core.spawn(async move {
            run_agent_turn(
                run_id, config, history, trimmed, turn_ctx, committee, events, cancel,
            )
            .await;
        });
    }

    fn apply_ai_chart_command(&mut self, cmd: AiChartCommand) {
        let bars = self.chart_panel.bars();
        let first_ts = bars.first().map(|b| b.time.timestamp()).unwrap_or(0);
        let last_ts = bars
            .last()
            .map(|b| b.time.timestamp())
            .unwrap_or_else(|| Utc::now().timestamp());
        let to_dt = |secs: i64| -> DateTime<Utc> {
            DateTime::from_timestamp(secs, 0).unwrap_or_else(Utc::now)
        };
        let parse_color = |hex: Option<&str>, fallback: [u8; 4]| -> [u8; 4] {
            let Some(raw) = hex.and_then(|h| h.trim().strip_prefix('#')) else {
                return fallback;
            };
            if raw.len() == 6 {
                if let (Ok(r), Ok(g), Ok(b)) = (
                    u8::from_str_radix(&raw[0..2], 16),
                    u8::from_str_radix(&raw[2..4], 16),
                    u8::from_str_radix(&raw[4..6], 16),
                ) {
                    return [r, g, b, 255];
                }
            }
            fallback
        };
        let parse_style = |raw: Option<&str>| -> Option<LineStyle> {
            match raw?.trim().to_ascii_lowercase().as_str() {
                "dashed" => Some(LineStyle::Dashed),
                "dotted" => Some(LineStyle::Dotted),
                "solid" => Some(LineStyle::Solid),
                _ => None,
            }
        };
        let ai_group = Some(AI_DRAWING_GROUP.to_string());

        match cmd {
            AiChartCommand::ClearAiDrawings => {
                self.chart_panel.clear_ai_drawings();
                let _ = self.persist_alpha_drawings();
            }
            AiChartCommand::HorizontalLevel {
                price,
                kind,
                label,
                timestamp_secs,
                ray,
                color_hex,
                line_style,
            } => {
                let default_col = match kind.as_str() {
                    "support" => [34, 197, 94, 255],
                    "resistance" => [239, 68, 68, 255],
                    "liquidity" => [56, 189, 248, 255],
                    _ => [255, 158, 50, 255],
                };
                let col = parse_color(color_hex.as_deref(), default_col);
                let tool = if ray {
                    DrawingToolType::HorizontalRay
                } else {
                    DrawingToolType::HorizontalLine
                };
                let ts = timestamp_secs.unwrap_or(first_ts.max(last_ts - 3600));
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &[(to_dt(ts), price)],
                    Some(col),
                    None,
                    parse_style(line_style.as_deref()).or(Some(LineStyle::Dashed)),
                    Some(1.5),
                    label.clone(),
                    label,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI HorizontalLevel skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::Trendline {
                ts1,
                price1,
                ts2,
                price2,
                mode,
                label,
                color_hex,
                line_style,
            } => {
                let col = parse_color(color_hex.as_deref(), [56, 189, 248, 255]);
                let tool = match mode.as_str() {
                    "ray" => DrawingToolType::Ray,
                    "extended" => DrawingToolType::ExtendedLine,
                    _ => DrawingToolType::TrendLine,
                };
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &[(to_dt(ts1), price1), (to_dt(ts2), price2)],
                    Some(col),
                    None,
                    parse_style(line_style.as_deref()),
                    Some(1.75),
                    label.clone(),
                    label,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI Trendline skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::Zone {
                ts1,
                price1,
                ts2,
                price2,
                kind,
                label,
                color_hex,
            } => {
                let default_col = if kind.contains("bull") || kind == "demand" {
                    [34, 197, 94, 220]
                } else if kind.contains("bear") || kind == "supply" {
                    [239, 68, 68, 220]
                } else if kind == "breaker" {
                    [255, 158, 50, 220]
                } else {
                    [56, 189, 248, 220]
                };
                let col = parse_color(color_hex.as_deref(), default_col);
                let fill = [col[0], col[1], col[2], 42];
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    DrawingToolType::Rect,
                    &[(to_dt(ts1), price1), (to_dt(ts2), price2)],
                    Some(col),
                    Some(fill),
                    Some(LineStyle::Solid),
                    Some(1.0),
                    label.clone(),
                    label,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI Zone skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::Fibonacci {
                kind,
                ts1,
                price1,
                ts2,
                price2,
                ts3,
                price3,
                label,
                color_hex,
            } => {
                let col = parse_color(color_hex.as_deref(), [255, 158, 50, 255]);
                let (tool, pts) = if kind == "extension" {
                    if let (Some(t3), Some(p3)) = (ts3, price3) {
                        (
                            DrawingToolType::FibonacciExtension,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2), (to_dt(t3), p3)],
                        )
                    } else {
                        (
                            DrawingToolType::FibonacciRetracement,
                            vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                        )
                    }
                } else {
                    (
                        DrawingToolType::FibonacciRetracement,
                        vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                    )
                };
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &pts,
                    Some(col),
                    None,
                    None,
                    Some(1.25),
                    label,
                    None,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI Fibonacci skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::Channel {
                kind,
                ts1,
                price1,
                ts2,
                price2,
                ts3,
                price3,
                label,
                color_hex,
            } => {
                let col = parse_color(color_hex.as_deref(), [56, 189, 248, 255]);
                let (tool, pts) = match kind.as_str() {
                    "regression" => (
                        DrawingToolType::RegressionTrend,
                        vec![(to_dt(ts1), price1), (to_dt(ts2), price2)],
                    ),
                    "pitchfork" => (
                        DrawingToolType::Pitchfork,
                        vec![(to_dt(ts1), price1), (to_dt(ts2), price2), (to_dt(ts3), price3)],
                    ),
                    _ => (
                        DrawingToolType::ParallelChannel,
                        vec![(to_dt(ts1), price1), (to_dt(ts2), price2), (to_dt(ts3), price3)],
                    ),
                };
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &pts,
                    Some(col),
                    Some([col[0], col[1], col[2], 24]),
                    None,
                    Some(1.25),
                    label,
                    None,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI Channel skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::PositionRR {
                side,
                entry_ts,
                end_ts,
                entry_price,
                stop_loss,
                take_profit,
                label,
            } => {
                let tool = if side.eq_ignore_ascii_case("short") {
                    DrawingToolType::ShortPos
                } else {
                    DrawingToolType::LongPos
                };
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &[
                        (to_dt(entry_ts), entry_price),
                        (to_dt(end_ts), take_profit),
                        (to_dt(end_ts), stop_loss),
                    ],
                    None,
                    None,
                    None,
                    None,
                    label,
                    None,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI PositionRR skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::Pattern {
                pattern,
                points,
                label,
                color_hex,
            } => {
                let col = parse_color(color_hex.as_deref(), [255, 158, 50, 255]);
                let tool = match pattern.as_str() {
                    "abcd" => DrawingToolType::ABCDPattern,
                    "xabcd" => DrawingToolType::XABCDPattern,
                    "elliott_correction" => DrawingToolType::ElliottCorrection,
                    "elliott_impulse" => DrawingToolType::ElliottImpulse,
                    "head_and_shoulders" => DrawingToolType::HeadAndShoulders,
                    _ => DrawingToolType::TrianglePattern,
                };
                let pts: Vec<(DateTime<Utc>, f64)> =
                    points.into_iter().map(|(ts, p)| (to_dt(ts), p)).collect();
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &pts,
                    Some(col),
                    Some([col[0], col[1], col[2], 26]),
                    None,
                    Some(1.5),
                    label,
                    None,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI Pattern skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::VolumeAnchor {
                kind,
                ts1,
                price1,
                ts2,
                price2,
                label,
            } => {
                let (tool, pts) = if kind == "fixed_range_vp" {
                    let t2 = ts2.unwrap_or(last_ts);
                    let p2 = price2.unwrap_or(price1);
                    (
                        DrawingToolType::FixedRangeVolumeProfile,
                        vec![(to_dt(ts1), price1), (to_dt(t2), p2)],
                    )
                } else {
                    (DrawingToolType::AnchoredVWAP, vec![(to_dt(ts1), price1)])
                };
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &pts,
                    Some([56, 189, 248, 255]),
                    None,
                    None,
                    Some(1.5),
                    label,
                    None,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI VolumeAnchor skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::Annotation {
                kind,
                ts,
                price,
                text,
                target_ts,
                target_price,
                color_hex,
            } => {
                let default_col = match kind.as_str() {
                    "arrow_up" => [34, 197, 94, 255],
                    "arrow_down" => [239, 68, 68, 255],
                    _ => [255, 158, 50, 255],
                };
                let col = parse_color(color_hex.as_deref(), default_col);
                let (tool, pts) = match kind.as_str() {
                    "callout" => (
                        DrawingToolType::Callout,
                        vec![
                            (to_dt(ts), price),
                            (to_dt(target_ts.unwrap_or(ts)), target_price.unwrap_or(price)),
                        ],
                    ),
                    "arrow" => (
                        DrawingToolType::Arrow,
                        vec![
                            (to_dt(ts), price),
                            (to_dt(target_ts.unwrap_or(ts)), target_price.unwrap_or(price)),
                        ],
                    ),
                    "arrow_up" => (DrawingToolType::ArrowMarkUp, vec![(to_dt(ts), price)]),
                    "arrow_down" => (DrawingToolType::ArrowMarkDown, vec![(to_dt(ts), price)]),
                    "vertical_line" => (DrawingToolType::VerticalLine, vec![(to_dt(ts), price)]),
                    _ => (DrawingToolType::TextLabel, vec![(to_dt(ts), price)]),
                };
                if let Err(err) = self.chart_panel.create_styled_drawing(
                    tool,
                    &pts,
                    Some(col),
                    None,
                    None,
                    Some(1.5),
                    text.clone(),
                    text,
                    ai_group,
                ) {
                    self.push_log("WARN", format!("AI Annotation skipped: {err}"));
                } else {
                    let _ = self.persist_alpha_drawings();
                }
            }
            AiChartCommand::ManageIndicator { action, name } => {
                if action.eq_ignore_ascii_case("remove") {
                    let excluded = self.excluded_alpha_series();
                    let matches: Vec<SeriesId> = self
                        .chart_panel
                        .removable_studies(&excluded)
                        .into_iter()
                        .filter(|(_, sname, _)| sname.eq_ignore_ascii_case(&name))
                        .map(|(id, _, _)| id)
                        .collect();
                    for id in matches {
                        self.chart_panel.remove_study(id);
                    }
                    self.persist_alpha_chart_prefs();
                    let _ = self.persist_alpha_indicators();
                } else if self.chart_panel.add_study_by_name(&name).is_some() {
                    let _ = self.persist_alpha_indicators();
                }
            }
            AiChartCommand::RunPiaScript {
                script,
                initial_capital,
            } => {
                self.run_piascript(script, initial_capital);
            }
        }
    }

    fn select_alpha_range(&mut self, range: AlphaRange) {
        use chrono::Datelike;
        let bars = self.chart_panel.bars();
        let Some((first, last)) = bars.first().zip(bars.last()) else {
            return;
        };
        let to = last.time;
        let from = match range {
            AlphaRange::Days(days) => to - chrono::TimeDelta::days(days),
            AlphaRange::YearToDate => first.time.max(
                chrono::NaiveDate::from_ymd_opt(to.year(), 1, 1)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc(),
            ),
            AlphaRange::All => first.time,
        };
        if from >= first.time && self.chart_panel.set_visible_time_range(from, to) {
            self.alpha_range = Some(range);
        }
    }

    fn render_alpha_date_picker(&mut self, ctx: &egui::Context) {
        if !self.alpha_date_open {
            return;
        }
        let mut open = true;
        let mut jump = false;
        egui::Window::new("Go to date")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.alpha_date_input).hint_text("YYYY-MM-DD"),
                );
                jump = ui.button("Go to date (UTC)").clicked()
                    || (response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            });
        if jump {
            let date = chrono::NaiveDate::parse_from_str(self.alpha_date_input.trim(), "%Y-%m-%d");
            if let Ok(date) = date {
                let bars = self.chart_panel.bars();
                let start = bars.partition_point(|bar| bar.time.date_naive() < date);
                if let Some(bar) = bars.get(start).filter(|bar| bar.time.date_naive() == date) {
                    let before = bars[start.saturating_sub(35)].time;
                    let after = bars[(start + 35).min(bars.len() - 1)].time;
                    if self
                        .chart_panel
                        .set_visible_time_range(before.min(bar.time), after)
                    {
                        self.alpha_range = None;
                        open = false;
                    }
                }
                if open {
                    self.set_cmd_hint("No candles loaded for that date");
                }
            } else {
                self.set_cmd_hint("Enter a date as YYYY-MM-DD");
            }
        }
        self.alpha_date_open = open;
    }

    fn stop_alpha_replay(&mut self) {
        if self.alpha_replay.is_active() {
            let bars = self.alpha_replay.stop();
            self.chart_panel.restore_after_replay(bars);
            self.alpha_range = None;
        }
    }

    fn render_alpha_replay(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let theme = self.theme.clone();
        let mut recall = false;
        let btn_size = egui::vec2(24.0, 22.0);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            workspace::render_code_badge(ui, &theme, "REPLAY", 27.0, theme.warn());
            ui.add_space(2.0);
            if workspace::icon_button(
                ui,
                &theme,
                icons::MEDIA_SKIP_BACK,
                "Previous candle",
                false,
                btn_size,
            )
            .clicked()
            {
                if let Some(slice) = self.alpha_replay.step_back() {
                    self.chart_panel.set_replay_slice(slice);
                }
            }
            let playing = self.alpha_replay.is_playing();
            let (icon, label) = if playing {
                (icons::MEDIA_PAUSE, "Pause replay")
            } else {
                (icons::MEDIA_PLAY, "Play replay")
            };
            if workspace::icon_button(ui, &theme, icon, label, playing, btn_size).clicked() {
                self.alpha_replay.set_playing(!playing);
            }
            if workspace::icon_button(
                ui,
                &theme,
                icons::MEDIA_SKIP_FORWARD,
                "Next candle",
                false,
                btn_size,
            )
            .clicked()
            {
                if let Some(slice) = self.alpha_replay.step_forward() {
                    self.chart_panel.set_replay_slice(slice);
                }
            }
            recall = workspace::icon_button(
                ui,
                &theme,
                icons::MEDIA_STOP,
                "Exit replay",
                false,
                btn_size,
            )
            .clicked();
            let (mut cursor, total) = self.alpha_replay.progress();
            if ui
                .add(egui::Slider::new(&mut cursor, 1..=total).show_value(false))
                .changed()
            {
                if let Some(slice) = self.alpha_replay.seek(cursor) {
                    self.chart_panel.set_replay_slice(slice);
                }
            }
            ui.label(
                RichText::new(format!("{cursor} / {total}"))
                    .size(10.5)
                    .monospace()
                    .color(theme.text_2()),
            );
        });
        if recall {
            self.stop_alpha_replay();
        }
        if let Some(slice) = self.alpha_replay.tick(Instant::now()) {
            self.chart_panel.set_replay_slice(slice);
        }
        if self.alpha_replay.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(35));
        }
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
                            .color(self.theme.accent()),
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
                                        RichText::new(line).size(11.0).monospace().color(color),
                                    );
                                }
                            });
                    });
            });
    }

    fn render_settings_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let chart_type_label = OrcaChartPanel::chart_type_name(self.chart_panel.chart_type());
        let excluded = self.excluded_alpha_series();
        let ind_count = self.chart_panel.removable_studies(&excluded).len();
        let draw_count = self.chart_panel.drawing_count();
        let telemetry = SettingsTelemetry {
            active_symbol: &self.active_symbol,
            active_tf: &self.active_tf,
            auth: self.auth.as_ref(),
            auth_busy: self.auth_busy,
            ws_connected: self.ws_connected,
            tick_msg_count: self.tick_msg_count,
            chart_type_label,
            alpha_preset: self.chart_panel.alpha_preset(),
            active_indicator_count: ind_count,
            active_drawing_count: draw_count,
        };
        let actions =
            render_legacy_settings_matrix(ui, &self.theme, &mut self.settings_state, telemetry);
        for action in actions {
            match action {
                SettingsAction::SaveAiConfig(cfg) => {
                    if let Err(err) = serialize_config_without_secret(&cfg)
                        .and_then(|json| self.core.db().set_setting(AI_AGENT_CONFIG_KEY, &json))
                    {
                        self.settings_state.ai_status = Some((err, true));
                    } else if let Err(err) = persist_keyring_credentials(&cfg.base_url, &cfg.api_key)
                    {
                        self.settings_state.ai_config = cfg;
                        self.settings_state.credential_error = Some(err);
                        self.settings_state.ai_status = Some((
                            "Settings saved to DB (active for session; keyring write failed)."
                                .to_string(),
                            true,
                        ));
                    } else {
                        self.settings_state.ai_config = cfg;
                        self.settings_state.credential_error = None;
                        self.settings_state.ai_status =
                            Some(("Configuration applied & saved.".to_string(), false));
                    }
                }
                SettingsAction::TestAiConnection(cfg) => {
                    let events = self.core.event_sink();
                    self.core.spawn(async move {
                        match test_ai_connection(cfg).await {
                            Ok(ms) => events.emit(CoreEvent::AiConnectionTested {
                                ok: true,
                                latency_ms: ms,
                                message: format!("Connection & tool calling verified ({ms} ms)."),
                            }),
                            Err(err) => events.emit(CoreEvent::AiConnectionTested {
                                ok: false,
                                latency_ms: 0,
                                message: err,
                            }),
                        }
                    });
                }
                SettingsAction::RetryKeyring => {
                    match ai_credentials::load_ai_provider_credentials() {
                        Ok(Some(raw)) => {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                                if let Some(k) = v.get("apiKey").and_then(|x| x.as_str()) {
                                    self.settings_state.ai_config.api_key = k.to_string();
                                    self.settings_state.ai_draft.api_key = k.to_string();
                                }
                            }
                            self.settings_state.credential_error = None;
                            self.settings_state.ai_status =
                                Some(("Keyring credentials restored.".to_string(), false));
                        }
                        Ok(None) => {
                            self.settings_state.credential_error = None;
                        }
                        Err(err) => {
                            self.settings_state.credential_error = Some(err);
                        }
                    }
                }
                SettingsAction::AudioChanged => {
                    if let Ok(json) = serde_json::to_string(&self.settings_state.audio) {
                        let _ = self.core.db().set_setting(AUDIO_CONFIG_KEY, &json);
                    }
                }
                SettingsAction::SetTheme(pref) => {
                    self.theme.set_preference(pref);
                    self.apply_theme_and_persist(ctx);
                }
                SettingsAction::SetDarkSurface(surface) => {
                    self.theme.set_dark_surface(surface);
                    self.apply_theme_and_persist(ctx);
                }
                SettingsAction::SetTimeframe(tf) => {
                    self.select_timeframe(tf);
                }
                SettingsAction::SetAlphaPreset(enabled) => {
                    self.chart_panel.set_alpha_preset(enabled);
                    self.persist_alpha_chart_prefs();
                }
                SettingsAction::RestoreAlphaPresets => {
                    self.chart_panel.restore_alpha_preset_studies();
                    self.persist_alpha_chart_prefs();
                    let _ = self.persist_alpha_indicators();
                }
                SettingsAction::ResetActiveIndicators => {
                    let excluded = self.excluded_alpha_series();
                    self.chart_panel.remove_all_studies(&excluded);
                    self.persist_alpha_chart_prefs();
                    let _ = self.persist_alpha_indicators();
                }
                SettingsAction::ResetActiveDrawings => {
                    self.chart_panel.clear_chart_drawings();
                    let _ = self.persist_alpha_drawings();
                }
                SettingsAction::OpenUniverse => self.open_symbol_search(),
                SettingsAction::SignIn => self.trigger_google_login(),
                SettingsAction::SignOut => self.trigger_sign_out(),
                SettingsAction::DetectIpLocale => {
                    self.spawn_detect_ip_locale(true);
                }
                SettingsAction::NewsLocaleChanged => {
                    self.persist_news_locale();
                }
                SettingsAction::DiscordPrefsChanged | SettingsAction::RefreshDiscordRpc => {
                    if let Ok(json) = serde_json::to_string(&self.settings_state.discord_prefs) {
                        let _ = self.core.db().set_setting(DISCORD_RPC_KEY, &json);
                    }
                    let discord = Arc::clone(self.core.discord());
                    let events = self.core.event_sink();
                    let prefs = self.settings_state.discord_prefs.clone();
                    let tick = self.ticks.get(&self.active_symbol);
                    let details = if !prefs.enabled {
                        None
                    } else if prefs.hide_symbol {
                        Some(format!("ORCA Enterprise · {}", self.active_view.title()))
                    } else if let Some(t) = tick {
                        Some(format!(
                            "{} ({}) · {}",
                            self.active_symbol,
                            self.active_tf,
                            crate::shell::format_price(t.p)
                        ))
                    } else {
                        Some(format!("{} ({})", self.active_symbol, self.active_tf))
                    };
                    let state = prefs.enabled.then(|| {
                        if self.ws_connected {
                            "LIVE STREAM".to_string()
                        } else {
                            "WORKSPACE READY".to_string()
                        }
                    });
                    let update = DiscordPresenceUpdate {
                        enabled: prefs.enabled,
                        details,
                        state,
                        small_image: None,
                        small_text: None,
                        force: true,
                    };
                    self.core.spawn_blocking(move || {
                        let status = discord.update(update);
                        events.emit(CoreEvent::DiscordStatusUpdated(status));
                    });
                }
                SettingsAction::AlertDeliveryChanged => {
                    if let Err(err) = self.settings_state.alert_delivery.save_to_db(self.core.db()) {
                        self.push_log("WARN", err);
                    }
                }
                SettingsAction::TestAlertDelivery => {
                    let cfg = self.settings_state.alert_delivery.clone();
                    let volume = if self.settings_state.audio.enabled && self.settings_state.audio.alerts {
                        self.settings_state.audio.volume
                    } else {
                        0.0
                    };
                    let sym = self.active_symbol.clone();
                    let price = self.ticks.get(&sym).map(|t| t.p).unwrap_or(0.0);
                    let title = format!("ORCA Test Alert · {sym}");
                    let detail = format!("Test delivery @ {}", crate::shell::format_price(price));
                    self.push_alert_toast(&sym, title.clone(), detail);

                    if cfg!(test) {
                        self.settings_state.testing_alert_delivery = false;
                        self.settings_state.alert_test_status =
                            Some(("Test alert simulated cleanly.".to_string(), true));
                    } else {
                        let payload = AlertNotificationPayload {
                            title,
                            symbol: sym,
                            direction_label: "TEST".to_string(),
                            target_desc: "Channel verification".to_string(),
                            triggered_price: price,
                            note: Some("Sent from F7 Settings Diagnostics".to_string()),
                            timestamp_iso: Utc::now().to_rfc3339(),
                        };
                        let events = self.core.event_sink();
                        self.core.spawn(async move {
                            let report = deliver_alert(&cfg, volume, &payload).await;
                            let (summary, ok) = report.summary();
                            events.emit(CoreEvent::AlertDeliveryFinished { summary, ok });
                        });
                    }
                }
                SettingsAction::CheckForUpdates => self.spawn_update_check(false),
                SettingsAction::DownloadUpdate => self.spawn_update_download(),
                SettingsAction::OpenDownloadedInstaller => {
                    self.launch_verified_installer(ctx);
                }
            }
        }
    }

    fn bars_snapshot(&self) -> Vec<BarSnapshot> {
        self.chart_panel
            .bars()
            .iter()
            .map(|b| BarSnapshot {
                timestamp_secs: b.time.timestamp(),
                open: b.open,
                high: b.high,
                low: b.low,
                close: b.close,
                volume: b.volume,
            })
            .collect()
    }

    fn refresh_committee_risk(&mut self) {
        let bars = self.bars_snapshot();
        let ta = compute_technical_analysis(&bars, &self.active_symbol, &self.active_tf, 120);
        let price = ta
            .get("currentPrice")
            .and_then(serde_json::Value::as_f64)
            .or_else(|| bars.last().map(|b| b.close))
            .unwrap_or(100.0);
        let atr = ta
            .get("indicators")
            .and_then(|i| i.get("atr14"))
            .and_then(serde_json::Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or((price * 0.01).max(1e-4));
        let stop = (price - 1.5 * atr).max(price * 0.25);
        let tp = price + 3.0 * atr;
        let acct = &self.alpha_paper.account;
        self.alpha_ai.latest_risk = Some(compute_committee_risk_assessment(
            acct.equity,
            acct.balance,
            price,
            stop,
            tp,
        ));
    }

    fn run_sentinel_scan(&mut self, bypass_cooldown: bool) {
        self.alpha_ai.sentinel_last_scan = Some(Instant::now());
        self.refresh_committee_risk();
        let bars = self.bars_snapshot();
        let now_ms = Utc::now().timestamp_millis();
        let last_ms = if bypass_cooldown {
            None
        } else {
            self.alpha_ai
                .sentinel_last_alert_ms
                .get(&self.active_symbol)
                .copied()
        };
        if let Some(alert) = evaluate_sentinel_confluence(
            &bars,
            &self.active_symbol,
            &self.active_tf,
            &self.alpha_ai.sentinel_config,
            last_ms,
            now_ms,
        ) {
            self.alpha_ai
                .sentinel_last_alert_ms
                .insert(self.active_symbol.clone(), now_ms);
            let msg = format!(
                "Sentinel {}: {} [{}]",
                alert.symbol, alert.direction, alert.score
            );
            self.push_log("INFO", format!("SENTINEL: {}", alert.summary));
            self.set_cmd_hint(msg);
            self.alpha_ai.sentinel_alerts.insert(0, alert);
            self.alpha_ai.sentinel_alerts.truncate(20);
        }
    }

    fn poll_alpha_sentinel(&mut self) {
        if !self.alpha_ai.sentinel_config.enabled
            || self.offline_preview
            || cfg!(test)
            || self.core.is_cancelled()
        {
            return;
        }
        let due = self
            .alpha_ai
            .sentinel_last_scan
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
        if due {
            self.run_sentinel_scan(false);
        }
    }

    fn spawn_update_check(&mut self, silent: bool) {
        if self.settings_state.updater.status == UpdaterStatus::Checking || self.core.is_cancelled()
        {
            return;
        }
        self.settings_state.updater.status = UpdaterStatus::Checking;
        if !silent {
            self.settings_state.updater.error = None;
        }
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = check_for_updates(env!("CARGO_PKG_VERSION")).await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::UpdateChecked {
                    silent,
                    result: res,
                });
            }
        });
    }

    fn spawn_update_download(&mut self) {
        let upd = &mut self.settings_state.updater;
        let (Some(version), Some(url), Some(signature)) = (
            upd.available_version.clone(),
            upd.download_url.clone(),
            upd.signature.clone(),
        ) else {
            return;
        };
        if upd.status == UpdaterStatus::Downloading || self.core.is_cancelled() {
            return;
        }
        upd.status = UpdaterStatus::Downloading;
        upd.downloaded_bytes = 0;
        upd.total_bytes = None;
        upd.error = None;

        let info = UpdateInfo {
            version,
            notes: upd.release_notes.clone(),
            pub_date: upd.pub_date.clone(),
            download_url: url,
            signature,
        };
        let dest_dir = self.core.paths().app_data_dir().join("updates");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let progress_events = events.clone();
            let progress_cancel = Arc::clone(&cancel);
            let res = download_and_verify_update_with_progress(
                &info,
                &dest_dir,
                move |downloaded, total| {
                    if !progress_cancel.load(Ordering::SeqCst) {
                        progress_events.emit(CoreEvent::UpdateDownloadProgress { downloaded, total });
                    }
                },
            )
            .await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::UpdateDownloadFinished(res));
            }
        });
    }

    fn launch_verified_installer(&mut self, ctx: &egui::Context) {
        let Some(path) = self.settings_state.updater.downloaded_path.clone() else {
            return;
        };
        if !path.is_file() {
            self.set_cmd_hint(format!("Installer not found at {}", path.display()));
            return;
        }
        match open::that(&path) {
            Ok(()) => {
                self.persist_terminal_geometry_if_needed();
                self.flush_alpha_state();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => {
                self.set_cmd_hint(format!("Could not launch installer: {err}"));
            }
        }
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
        match self.active_view {
            ViewId::Monitor => self.render_monitor_view(ui),
            ViewId::Alpha => self.render_alpha_view(ui, ctx),
            ViewId::Heatmap => self.render_heatmap_view(ui, ctx),
            ViewId::GlobalMap => self.render_global_map_view(ui, ctx),
            ViewId::News => self.render_news_view(ui, ctx),
            ViewId::SystemLog => self.render_log_view(ui),
            ViewId::Settings => self.render_settings_view(ui, ctx),
            ViewId::Research => self.render_research_view(ui),
        }
    }

    fn spawn_research_run(&mut self, symbols: Vec<String>) {
        if self.core.is_cancelled() || symbols.len() < 2 {
            return;
        }
        self.research_req_seq = self.research_req_seq.saturating_add(1);
        let request_key = format!("research-{}", self.research_req_seq);
        self.research_view.syncing = true;
        self.research_view.error = None;
        self.research_view.last_request_key = Some(request_key.clone());

        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let res = private_analytics::private_analytics_run("research".to_string(), symbols).await;
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::ResearchLoaded {
                    request_key,
                    result: res,
                });
            }
        });
    }

    fn render_research_view(&mut self, ui: &mut egui::Ui) {
        let actions = render_research_view(
            ui,
            &self.theme,
            &mut self.research_view,
            &self.symbols,
            self.research_enabled,
        );
        for action in actions {
            match action {
                ResearchAction::RunResearch { benchmark, symbols } => {
                    self.research_view.benchmark = benchmark;
                    self.spawn_research_run(symbols);
                }
                ResearchAction::OpenSymbol(sym) => {
                    self.select_symbol(sym);
                    self.set_active_view(ViewId::Alpha);
                }
            }
        }
    }

    fn spawn_map_tile_fetches(&mut self) {
        if self.core.is_cancelled() {
            return;
        }
        let batch = self.global_map.tile_cache.drain_pending_requests(10);
        if batch.is_empty() {
            return;
        }
        let tiles_root = self.core.paths().app_data_dir().join("map-tiles");
        for key in batch {
            let cache_path = tiles_root.join(key.cache_rel_path());
            let tx = self.map_tile_tx.clone();
            let repaint = Arc::clone(&self.repaint);
            let cancel = self.core.cancel_flag();
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let cached = tokio::fs::read(&cache_path)
                    .await
                    .ok()
                    .filter(|b| !b.is_empty());
                let tile_bytes = match cached {
                    Some(b) => Some(b),
                    None => match orca_core::news_reader::fetch_image_bytes(&key.tile_url()).await {
                        Ok(bytes) => {
                            if let Some(parent) = cache_path.parent() {
                                let _ = tokio::fs::create_dir_all(parent).await;
                            }
                            let _ = tokio::fs::write(&cache_path, &bytes).await;
                            Some(bytes)
                        }
                        Err(_) => None,
                    },
                };
                let decoded = if let Some(bytes) = tile_bytes {
                    tokio::task::spawn_blocking(move || {
                        crate::views::monitor::thumbs::decode_fit_image(&bytes, 512, 512).ok()
                    })
                    .await
                    .ok()
                    .flatten()
                } else {
                    None
                };
                let _ = tx.send((key, decoded));
                repaint();
            });
        }
    }

    fn render_global_map_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        while let Ok((key, decoded)) = self.map_tile_rx.try_recv() {
            if let Some(img) = decoded {
                self.global_map.tile_cache.insert_decoded(ctx, key, img);
            } else {
                self.global_map.tile_cache.mark_failed(key);
            }
        }
        if let Some(action) = render_global_map_view(ui, &self.theme, &mut self.global_map) {
            match action {
                GlobalMapAction::RefreshAll => {
                    self.spawn_flights_fetch();
                    if self.auth.is_some() {
                        self.spawn_maritime_fetch();
                    } else {
                        self.global_map.ais_status = AisFeedStatus::Disabled;
                    }
                }
            }
        }
        if !cfg!(test) && !self.offline_preview {
            self.spawn_map_tile_fetches();
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
        if self.show_help_modal && render_help_modal(ctx, &self.theme) {
            self.show_help_modal = false;
        }

        if self.symbol_search.is_open() {
            if let Some(selected) = self.symbol_search.show(ctx, &self.symbol_instruments) {
                self.symbol_search.record_symbol(&selected);
                if let Some(slot) = self.alpha_split_target_slot.take() {
                    if let Some(req) = self.alpha_split.set_slot_symbol_and_tf(
                        slot,
                        Some(selected.symbol),
                        None,
                    ) {
                        self.persist_alpha_split_prefs();
                        self.spawn_split_fetches(vec![req]);
                    }
                } else {
                    self.select_symbol(selected.symbol);
                }
            }
        }
        if !self.symbol_search.is_open() {
            self.alpha_split_target_slot = None;
        }

        if self.show_auth_modal {
            if let Some(profile) = self.auth.clone() {
                if let Some(action) = render_account_modal(
                    ctx,
                    &self.theme,
                    &profile,
                    self.auth_avatar_tex.as_ref(),
                    self.ws_connected,
                    self.auth_busy,
                ) {
                    match action {
                        AuthScreenAction::SignOut => self.trigger_sign_out(),
                        AuthScreenAction::OpenSettings => {
                            self.show_auth_modal = false;
                            self.set_active_view(ViewId::Settings);
                        }
                        AuthScreenAction::CloseModal => {
                            self.show_auth_modal = false;
                        }
                        _ => {}
                    }
                }
            } else {
                self.show_auth_modal = false;
            }
        }

        if self.social_lightbox.is_some() {
            self.monitor.social_media.poll_uploads(ctx);
            if let Some(active_url) = self
                .social_lightbox
                .as_ref()
                .and_then(|lb| lb.urls.get(lb.index))
            {
                let queued = self
                    .monitor
                    .social_media
                    .request_missing([active_url.as_str()]);
                if !queued.is_empty() {
                    self.spawn_social_media_fetches(queued);
                }
            }
            let action = if let Some(lightbox) = self.social_lightbox.as_mut() {
                render_social_lightbox_modal(
                    ctx,
                    &self.theme,
                    lightbox,
                    &mut self.monitor.social_media,
                )
            } else {
                None
            };
            match action {
                Some(SocialLightboxAction::Close) => self.social_lightbox = None,
                Some(SocialLightboxAction::OpenExternalUrl(url)) => self.open_external_url(&url),
                None => {}
            }
        }

        if self.news_reader.is_some() {
            self.monitor.news_thumbs.poll_uploads(ctx);
            self.render_news_reader_modal(ctx);
        }

        if self.command_palette.open {
            if let Some(action) = render_command_palette(
                ctx,
                &self.theme,
                &mut self.command_palette,
                &self.symbols,
                &self.monitor.watchlist_groups,
                &self.active_symbol,
            ) {
                match action {
                    CommandPaletteAction::ExecuteCommand(cmd) => self.execute_command(ctx, &cmd),
                    CommandPaletteAction::SelectSymbol(sym) => self.select_symbol(sym),
                    CommandPaletteAction::OpenSettings => self.set_active_view(ViewId::Settings),
                    CommandPaletteAction::ExportSnapshot => {
                        let directory = self.core.paths().app_data_dir().join("screenshots");
                        match self.chart_panel.export_snapshot_png(ctx, &directory) {
                            Ok(path) => self.set_cmd_hint(format!("Saved {}", path.display())),
                            Err(err) => self.set_cmd_hint(err),
                        }
                    }
                    CommandPaletteAction::ToggleCvd => {
                        self.set_active_view(ViewId::Alpha);
                        self.toggle_alpha_cvd();
                    }
                    CommandPaletteAction::ToggleSessionVp => {
                        self.set_active_view(ViewId::Alpha);
                        self.toggle_alpha_session_vp();
                    }
                }
            }
        }

        self.render_alert_toasts(ctx);
        self.render_update_banner(ctx);
    }

    fn render_alert_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.alert_toasts.retain(|t| t.expires_at > now);
        if self.alert_toasts.is_empty() {
            return;
        }
        let mut dismiss_id: Option<String> = None;
        let mut focus_sym: Option<String> = None;
        let items: Vec<AlertToastBanner> = self.alert_toasts.iter().cloned().collect();
        egui::Area::new(egui::Id::unique("orca_alert_toast_stack"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 66.0))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for toast in &items {
                    Frame::NONE
                        .fill(self.theme.panel())
                        .stroke(Stroke::new(1.0, self.theme.warn()))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_max_width(310.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(&toast.title)
                                                .size(10.5)
                                                .strong()
                                                .monospace()
                                                .color(self.theme.warn()),
                                        )
                                        .frame_when_inactive(false),
                                    )
                                    .clicked()
                                {
                                    focus_sym = Some(toast.symbol.clone());
                                    dismiss_id = Some(toast.id.clone());
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
                                        dismiss_id = Some(toast.id.clone());
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(&toast.detail)
                                    .size(10.0)
                                    .monospace()
                                    .color(self.theme.text_2()),
                            );
                        });
                }
            });
        if let Some(id) = dismiss_id {
            self.alert_toasts.retain(|t| t.id != id);
        }
        if let Some(sym) = focus_sym {
            self.select_symbol(sym);
            self.set_active_view(ViewId::Alpha);
        }
    }

    fn render_update_banner(&mut self, ctx: &egui::Context) {
        let show_banner = !self.is_startup_update_splash_active()
            && !self.settings_state.updater.dismissed
            && matches!(
                self.settings_state.updater.status,
                UpdaterStatus::Available | UpdaterStatus::Downloading | UpdaterStatus::ReadyToInstall
            );
        if show_banner {
            let mut trig_download = false;
            let mut trig_open = false;
            let mut trig_dismiss = false;
            let upd = &self.settings_state.updater;
            let version_lbl = upd.available_version.as_deref().unwrap_or("next");
            let notes_preview = format_notes_preview(&upd.release_notes, 3);
            let status = upd.status;
            let downloaded_bytes = upd.downloaded_bytes;
            let total_bytes = upd.total_bytes;

            egui::Area::new(egui::Id::unique("orca_update_banner"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-14.0, -34.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    Frame::NONE
                        .fill(self.theme.bar())
                        .stroke(Stroke::new(1.0, self.theme.accent()))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_max_width(340.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("ORCA UPDATE v{version_lbl}"))
                                        .size(11.0)
                                        .strong()
                                        .monospace()
                                        .color(self.theme.accent()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(crate::views::alpha::workspace::terminal_button(
                                            &self.theme,
                                            "DISMISS",
                                            false,
                                        ))
                                        .clicked()
                                    {
                                        trig_dismiss = true;
                                    }
                                });
                            });
                            if !notes_preview.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(notes_preview)
                                        .size(10.0)
                                        .color(self.theme.text_2()),
                                );
                            }
                            ui.add_space(6.0);
                            match status {
                                UpdaterStatus::Available => {
                                    if ui
                                        .add(crate::views::alpha::workspace::terminal_button(
                                            &self.theme,
                                            "DOWNLOAD & VERIFY",
                                            true,
                                        ))
                                        .clicked()
                                    {
                                        trig_download = true;
                                    }
                                }
                                UpdaterStatus::Downloading => {
                                    let (fraction, progress_label) =
                                        format_download_progress(downloaded_bytes, total_bytes);
                                    render_progress_bar(
                                        ui,
                                        &self.theme,
                                        fraction,
                                        &progress_label,
                                    );
                                }
                                UpdaterStatus::ReadyToInstall => {
                                    if ui
                                        .add(crate::views::alpha::workspace::terminal_button(
                                            &self.theme,
                                            "INSTALL & RESTART",
                                            true,
                                        ))
                                        .clicked()
                                    {
                                        trig_open = true;
                                    }
                                }
                                _ => {}
                            }
                        });
                });

            if trig_dismiss {
                self.settings_state.updater.dismissed = true;
            }
            if trig_download {
                self.spawn_update_download();
            }
            if trig_open {
                self.launch_verified_installer(ctx);
            }
        }
    }

    fn spawn_detect_ip_locale(&mut self, force: bool) {
        if self.settings_state.detecting_ip && !force {
            return;
        }
        self.settings_state.detecting_ip = true;
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(loc) = orca_core::news_reader::news_detect_locale(Some(force)).await {
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::LocaleDetected(loc));
                }
            }
        });
    }

    fn open_external_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            if let Err(err) = open::that(trimmed) {
                self.push_log("WARN", format!("Failed to open URL: {err}"));
            }
        } else {
            self.push_log("WARN", "Ignored non-HTTP URL");
        }
    }

    fn spawn_image_fetches<F>(
        &self,
        urls: Vec<String>,
        tx: tokio::sync::mpsc::UnboundedSender<crate::views::monitor::thumbs::ThumbFetchOutcome>,
        decode_fn: F,
    ) where
        F: Fn(&[u8]) -> Result<egui::ColorImage, String> + Send + Sync + 'static,
    {
        let decode_fn = Arc::new(decode_fn);
        for url in urls {
            let tx = tx.clone();
            let cancel = self.core.cancel_flag();
            let repaint = Arc::clone(&self.repaint);
            let decode_fn = Arc::clone(&decode_fn);
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let outcome = match orca_core::news_reader::fetch_image_bytes(&url).await {
                    Ok(bytes) => {
                        if cancel.load(Ordering::SeqCst) {
                            return;
                        }
                        match tokio::task::spawn_blocking(move || decode_fn(&bytes)).await {
                            Ok(res) => res,
                            Err(err) => Err(format!("Image decode task failed: {err}")),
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

    fn spawn_news_thumbnail_fetches(&mut self, urls: Vec<String>) {
        let tx = self.monitor.news_thumbs.sender();
        self.spawn_image_fetches(urls, tx, |bytes| {
            crate::views::monitor::thumbs::decode_cover_thumbnail(
                bytes,
                crate::views::monitor::thumbs::THUMB_DECODE_W,
                crate::views::monitor::thumbs::THUMB_DECODE_H,
            )
        });
    }

    fn spawn_social_media_fetches(&mut self, urls: Vec<String>) {
        let tx = self.monitor.social_media.sender();
        self.spawn_image_fetches(urls, tx, |bytes| {
            crate::views::monitor::thumbs::decode_fit_image(
                bytes,
                crate::views::monitor::thumbs::SOCIAL_MEDIA_MAX_W,
                crate::views::monitor::thumbs::SOCIAL_MEDIA_MAX_H,
            )
        });
    }

    fn persist_news_locale(&self) {
        if let Ok(json) = serde_json::to_string(&self.settings_state.news_locale) {
            let _ = self.core.db().set_setting(NEWS_LOCALE_KEY, &json);
        }
    }

    fn open_news_reader(&mut self, item: NewsWireItem) {
        if self.settings_state.detected_locale.is_none() && !self.settings_state.detecting_ip {
            self.spawn_detect_ip_locale(false);
        }
        let mut reader = NewsReaderState::new(item.clone());
        let needs_fetch = item.content.trim().chars().count() < 260
            && (item.url.trim().starts_with("https://") || item.url.trim().starts_with("http://"));
        if needs_fetch {
            reader.resolving = true;
            let article_id = item.id.clone();
            let url = item.url.trim().to_string();
            let events = self.core.event_sink();
            let cancel = self.core.cancel_flag();
            self.news_reader = Some(reader);
            self.core.spawn(async move {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let result = orca_core::news_reader::news_fetch_article(url).await;
                if !cancel.load(Ordering::SeqCst) {
                    events.emit(CoreEvent::NewsArticleFetched { article_id, result });
                }
            });
        } else {
            self.news_reader = Some(reader);
            if self.settings_state.news_locale.auto_translate {
                self.trigger_news_reader_translate(None);
            }
        }
    }

    fn trigger_news_reader_translate(&mut self, target_lang_override: Option<String>) {
        let Some(reader) = self.news_reader.as_mut() else {
            return;
        };
        let target_lang = target_lang_override.unwrap_or_else(|| {
            effective_news_target_lang(
                &self.settings_state.news_locale.locale_pref,
                self.settings_state.detected_locale.as_ref(),
            )
        });
        if reader.translations.contains_key(&target_lang) {
            reader.active_target_lang = Some(target_lang);
            reader.show_translated = true;
            reader.translation_error = None;
            return;
        }
        reader.translating = true;
        reader.translation_error = None;
        let article_id = reader.article.id.clone();
        let title = reader.article.title.clone();
        let body = reader.paragraphs().join("\n\n");
        let events = self.core.event_sink();
        let cancel = self.core.cancel_flag();
        self.core.spawn(async move {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let lang_for_title = target_lang.clone();
            let lang_for_body = target_lang.clone();
            let (title_res, body_res) = tokio::join!(
                orca_core::news_reader::news_translate_text(title, lang_for_title, None),
                orca_core::news_reader::news_translate_text(body, lang_for_body, None),
            );
            if !cancel.load(Ordering::SeqCst) {
                events.emit(CoreEvent::NewsArticleTranslated {
                    article_id,
                    target_lang,
                    title: title_res,
                    body: body_res,
                });
            }
        });
    }

    fn render_heatmap_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.monitor.symbol_logos.poll_uploads(ctx);
        let actions = render_heatmap_view(
            ui,
            &self.theme,
            &mut self.heatmap_view,
            &self.monitor.watchlist_rows,
            &self.monitor.daily_cache,
            &self.ticks,
            &self.symbols,
            &self.active_symbol,
            &mut self.monitor.symbol_logos,
        );
        for action in actions {
            match action {
                HeatmapViewAction::SelectSymbol(sym) => {
                    let resolved = self.resolve_catalog_symbol(&sym);
                    self.select_symbol(resolved);
                    self.set_active_view(ViewId::Alpha);
                }
                HeatmapViewAction::FetchSymbolLogos(syms) => {
                    self.spawn_symbol_logo_fetches(syms);
                }
                HeatmapViewAction::EnqueueDailyChanges(syms) => {
                    self.enqueue_daily_change_symbols(syms);
                }
            }
        }
    }

    fn render_news_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.monitor.news_thumbs.poll_uploads(ctx);
        self.monitor.social_media.poll_uploads(ctx);
        let actions = render_news_view(
            ui,
            &self.theme,
            &mut self.news_view,
            &self.settings_state,
            &self.monitor.news,
            &self.monitor.social_posts,
            &mut self.monitor.news_thumbs,
            &mut self.monitor.social_media,
            &self.active_symbol,
            self.monitor.news_syncing,
            self.monitor.social_syncing,
            self.monitor.social_error.as_deref(),
        );
        for action in actions {
            match action {
                NewsViewAction::Sync => {
                    let now = Instant::now();
                    self.monitor.news_syncing = true;
                    self.monitor.news_thumbs.clear_failed();
                    self.monitor.poll_timers.mark_news_dispatched(now);
                    self.spawn_news_fetch();

                    self.monitor.social_syncing = true;
                    self.monitor.social_media.clear_failed();
                    self.monitor.poll_timers.mark_social_dispatched(now);
                    self.spawn_social_posts_fetch();
                }
                NewsViewAction::SyncSocial => {
                    self.monitor.social_syncing = true;
                    self.monitor.social_media.clear_failed();
                    self.monitor
                        .poll_timers
                        .mark_social_dispatched(Instant::now());
                    self.spawn_social_posts_fetch();
                }
                NewsViewAction::OpenArticle(item) => self.open_news_reader(item),
                NewsViewAction::OpenExternalUrl(url) => self.open_external_url(&url),
                NewsViewAction::OpenMediaLightbox {
                    urls,
                    index,
                    author,
                    caption,
                    post_url,
                } => {
                    self.social_lightbox = Some(SocialLightboxState {
                        urls,
                        index,
                        author,
                        caption,
                        post_url,
                    });
                }
                NewsViewAction::FetchThumbnails(urls) => self.spawn_news_thumbnail_fetches(urls),
                NewsViewAction::FetchSocialMedia(urls) => self.spawn_social_media_fetches(urls),
                NewsViewAction::SelectSymbol(sym) => {
                    let resolved = self.resolve_catalog_symbol(&sym);
                    self.select_symbol(resolved);
                }
                NewsViewAction::ChangeLocalePref(code) => {
                    self.settings_state.news_locale.locale_pref = code;
                    self.persist_news_locale();
                }
                NewsViewAction::ToggleAutoTranslate(enabled) => {
                    self.settings_state.news_locale.auto_translate = enabled;
                    self.persist_news_locale();
                }
            }
        }
    }

    fn render_news_reader_modal(&mut self, ctx: &egui::Context) {
        let actions = {
            let Some(reader) = self.news_reader.as_mut() else {
                return;
            };
            render_news_reader_modal(
                ctx,
                &self.theme,
                reader,
                &self.settings_state,
                &mut self.monitor.news_thumbs,
                Instant::now(),
            )
        };
        for action in actions {
            match action {
                NewsReaderAction::Close => {
                    self.news_reader = None;
                }
                NewsReaderAction::RequestTranslate { target_lang, .. } => {
                    self.trigger_news_reader_translate(Some(target_lang));
                }
                NewsReaderAction::ChangeLocalePref(code) => {
                    self.settings_state.news_locale.locale_pref = code;
                    self.persist_news_locale();
                    let keep_translated =
                        self.news_reader.as_ref().is_some_and(|r| r.show_translated);
                    if keep_translated {
                        self.trigger_news_reader_translate(None);
                    }
                }
                NewsReaderAction::ToggleAutoTranslate(enabled) => {
                    self.settings_state.news_locale.auto_translate = enabled;
                    self.persist_news_locale();
                    if enabled {
                        let should_tr = self
                            .news_reader
                            .as_ref()
                            .is_some_and(|r| !r.show_translated && !r.translating && !r.resolving);
                        if should_tr {
                            self.trigger_news_reader_translate(None);
                        }
                    }
                }
                NewsReaderAction::DetectIpLocale => {
                    self.spawn_detect_ip_locale(true);
                }
                NewsReaderAction::OpenExternalUrl(url) => self.open_external_url(&url),
                NewsReaderAction::SelectSymbol(sym) => {
                    self.news_reader = None;
                    if let CommandAction::SelectSymbol(resolved) =
                        parse_command_with_symbols(&sym, &self.symbols)
                    {
                        self.select_symbol(resolved);
                    } else {
                        self.select_symbol(sym);
                    }
                }
            }
        }
    }
    fn sync_viewport_window_mode(&mut self, ctx: &egui::Context) {
        if !self.is_startup_update_splash_active() && !self.auth_checked && !self.offline_preview {
            return;
        }
        let compact_mode = self.is_compact_window_mode();
        if self.window_login_mode == Some(compact_mode) {
            return;
        }
        self.window_login_mode = Some(compact_mode);
        if cfg!(test) {
            return;
        }

        let monitor_size = ctx.input(|i| i.viewport().monitor_size);
        if compact_mode {
            let size = egui::vec2(LOGIN_WINDOW_SIZE[0], LOGIN_WINDOW_SIZE[1]);
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            if let Some(mon) = monitor_size {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                    ((mon.x - size.x) * 0.5).max(16.0),
                    ((mon.y - size.y) * 0.5).max(16.0),
                )));
            }
        } else if !self.offline_preview {
            if let Some(saved) = self.terminal_geometry.clone().map(|g| g.sanitized()) {
                let (target_w, target_h) = match monitor_size {
                    Some(mon) => (
                        saved.width.min((mon.x - 40.0).max(TERMINAL_MIN_SIZE[0])),
                        saved.height.min((mon.y - 60.0).max(TERMINAL_MIN_SIZE[1])),
                    ),
                    None => (saved.width, saved.height),
                };
                let target = egui::vec2(target_w, target_h);
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                    TERMINAL_MIN_SIZE[0],
                    TERMINAL_MIN_SIZE[1],
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                if let (Some(x), Some(y)) = (saved.x, saved.y) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                        x, y,
                    )));
                } else if let Some(mon) = monitor_size {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                        ((mon.x - target_w) * 0.5).max(16.0),
                        ((mon.y - target_h) * 0.5).max(16.0),
                    )));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(saved.maximized));
            } else {
                let (target_w, target_h) = match monitor_size {
                    Some(mon) => (
                        TERMINAL_WINDOW_SIZE[0].min((mon.x - 40.0).max(TERMINAL_MIN_SIZE[0])),
                        TERMINAL_WINDOW_SIZE[1].min((mon.y - 60.0).max(TERMINAL_MIN_SIZE[1])),
                    ),
                    None => (TERMINAL_WINDOW_SIZE[0], TERMINAL_WINDOW_SIZE[1]),
                };
                let target = egui::vec2(target_w, target_h);
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                    TERMINAL_MIN_SIZE[0],
                    TERMINAL_MIN_SIZE[1],
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                if let Some(mon) = monitor_size {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                        ((mon.x - target_w) * 0.5).max(16.0),
                        ((mon.y - target_h) * 0.5).max(16.0),
                    )));
                }
            }
        } else {
            let base = OFFLINE_WINDOW_SIZE;
            let (target_w, target_h) = match monitor_size {
                Some(mon) => (
                    base[0].min((mon.x - 40.0).max(TERMINAL_MIN_SIZE[0])),
                    base[1].min((mon.y - 60.0).max(TERMINAL_MIN_SIZE[1])),
                ),
                None => (base[0], base[1]),
            };
            let target = egui::vec2(target_w, target_h);
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                TERMINAL_MIN_SIZE[0],
                TERMINAL_MIN_SIZE[1],
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
            if let Some(mon) = monitor_size {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::new(
                    ((mon.x - target_w) * 0.5).max(16.0),
                    ((mon.y - target_h) * 0.5).max(16.0),
                )));
            }
        }
    }

    fn record_recent_symbol(&mut self, symbol: &str) {
        let clean = symbol.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return;
        }
        self.recent_symbols.retain(|s| s != &clean);
        self.recent_symbols.insert(0, clean);
        self.recent_symbols.truncate(MAX_RECENT_SYMBOLS);
        self.symbol_search.set_recent_symbols(self.recent_symbols.clone());
        if let Ok(json) = serde_json::to_string(&self.recent_symbols) {
            let _ = self.core.db().set_setting(RECENT_SYMBOLS_KEY, &json);
        }
    }

    fn sync_auth_avatar(&mut self, next_url: Option<String>) {
        if self.auth_avatar_url == next_url {
            return;
        }
        self.auth_avatar_url = next_url.clone();
        self.auth_avatar_tex = None;
        if let Some(url) = next_url {
            let tx = self.auth_avatar_tx.clone();
            self.spawn_image_fetches(vec![url], tx, |bytes| decode_circular_avatar(bytes, 88));
        }
    }

    fn poll_auth_avatar(&mut self, ctx: &egui::Context) {
        while let Ok((url, outcome)) = self.auth_avatar_rx.try_recv() {
            if self.auth_avatar_url.as_deref() != Some(url.as_str()) {
                continue;
            }
            if let Ok(img) = outcome {
                let tex = ctx.load_texture(
                    format!("orca_auth_avatar_{url}"),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.auth_avatar_tex = Some(tex);
            }
        }
    }

    fn capture_terminal_geometry(&mut self, ctx: &egui::Context) {
        if cfg!(test) || self.is_compact_window_mode() || self.offline_preview {
            return;
        }
        let (minimized, fullscreen, maximized, inner_rect, outer_rect) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.minimized.unwrap_or(false),
                vp.fullscreen.unwrap_or(false),
                vp.maximized.unwrap_or(false),
                vp.inner_rect,
                vp.outer_rect,
            )
        });
        if minimized || fullscreen {
            return;
        }
        let mut next = self.terminal_geometry.clone().unwrap_or(WindowGeometryPrefs {
            width: TERMINAL_WINDOW_SIZE[0],
            height: TERMINAL_WINDOW_SIZE[1],
            x: None,
            y: None,
            maximized: false,
        });
        next.maximized = maximized;
        if !maximized {
            if let Some(inner) = inner_rect {
                if inner.width() >= TERMINAL_MIN_SIZE[0] && inner.height() >= TERMINAL_MIN_SIZE[1] {
                    next.width = inner.width().round();
                    next.height = inner.height().round();
                }
            }
            if let Some(outer) = outer_rect {
                next.x = Some(outer.min.x.round());
                next.y = Some(outer.min.y.round());
            }
        }
        let next = next.sanitized();
        if self.terminal_geometry.as_ref() != Some(&next) {
            self.terminal_geometry = Some(next);
            self.terminal_geometry_dirty = true;
        }
        if self.terminal_geometry_dirty && self.last_geometry_sync.elapsed() >= Duration::from_secs(2)
        {
            self.persist_terminal_geometry_if_needed();
        }
    }

    fn persist_terminal_geometry_if_needed(&mut self) {
        if cfg!(test) || !self.terminal_geometry_dirty {
            return;
        }
        if let Some(geom) = &self.terminal_geometry {
            let _ = geom.save_to_db(self.core.db());
            self.terminal_geometry_dirty = false;
            self.last_geometry_sync = Instant::now();
        }
    }

    fn render_shell(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.sync_viewport_window_mode(ctx);

        if self.is_startup_update_splash_active() {
            if self.login_bg_tex.is_none() {
                self.login_bg_tex = load_login_bg_texture(ctx);
            }
            paint_login_wallpaper(
                ui.painter(),
                ctx.content_rect(),
                &self.theme,
                self.login_bg_tex.as_ref(),
            );

            let mut update_action = None;
            CentralPanel::default()
                .frame(Frame::NONE.fill(egui::Color32::TRANSPARENT))
                .show(ui, |ui| {
                    update_action = render_startup_update_screen(
                        ui,
                        &self.theme,
                        &self.settings_state.updater,
                        env!("CARGO_PKG_VERSION"),
                    );
                    render_login_overlay_chrome(ui, ctx, &self.theme);
                });

            match update_action {
                Some(StartupUpdateAction::InstallAndRestart) => {
                    self.launch_verified_installer(ctx);
                }
                Some(StartupUpdateAction::RetryCheckOrDownload) => {
                    let has_download = self.settings_state.updater.available_version.is_some()
                        && self.settings_state.updater.download_url.is_some()
                        && self.settings_state.updater.signature.is_some();
                    if has_download {
                        self.startup_update_gate = StartupUpdateGate::Updating;
                        self.spawn_update_download();
                    } else {
                        self.settings_state.updater.status = UpdaterStatus::Idle;
                        self.startup_update_gate = StartupUpdateGate::Checking {
                            started_at: Instant::now(),
                        };
                        self.spawn_update_check(false);
                    }
                }
                Some(StartupUpdateAction::Skip) => {
                    self.startup_update_gate = StartupUpdateGate::Done;
                    self.settings_state.updater.dismissed = true;
                }
                None => {}
            }

            paint_frameless_window_border(ctx, &self.theme);
            return;
        }

        if self.is_login_only_mode() {
            if self.login_bg_tex.is_none() {
                self.login_bg_tex = load_login_bg_texture(ctx);
            }
            paint_login_wallpaper(
                ui.painter(),
                ctx.content_rect(),
                &self.theme,
                self.login_bg_tex.as_ref(),
            );

            let mut login_action = None;
            CentralPanel::default()
                .frame(Frame::NONE.fill(egui::Color32::TRANSPARENT))
                .show(ui, |ui| {
                    login_action = render_login_window(
                        ui,
                        &self.theme,
                        self.auth_checked,
                        self.auth_busy,
                        self.auth_error.as_deref(),
                        env!("CARGO_PKG_VERSION"),
                    );
                    render_login_overlay_chrome(ui, ctx, &self.theme);
                });

            match login_action {
                Some(AuthScreenAction::SignInGoogle) => self.trigger_google_login(),
                Some(AuthScreenAction::CancelSignIn) => self.cancel_google_login(),
                _ => {}
            }

            self.render_update_banner(ctx);
            paint_frameless_window_border(ctx, &self.theme);
            return;
        }
        self.login_bg_tex = None;
        self.poll_auth_avatar(ctx);
        self.capture_terminal_geometry(ctx);

        Panel::top("orca_custom_titlebar_panel")
            .show_separator_line(false)
            .frame(Frame::NONE.fill(self.theme.bg()))
            .show(ui, |ui| {
                render_custom_titlebar(
                    ui,
                    ctx,
                    &self.theme,
                    &self.active_symbol,
                    self.active_view,
                );
            });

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
                    self.auth_avatar_tex.as_ref(),
                    &mut self.focus_cmd_requested,
                );
            });

        if let Some(topbar_action) = pending_topbar_action {
            match topbar_action {
                TopBarAction::SubmitCommand(cmd) => self.execute_command(ctx, &cmd),
                TopBarAction::OpenUniverse => self.open_symbol_search(),
                TopBarAction::OpenCommandPalette => self.command_palette.open(),
                TopBarAction::OpenAuth => {
                    if self.auth.is_some() {
                        self.show_auth_modal = true;
                    } else {
                        self.offline_preview = false;
                        self.show_auth_modal = false;
                    }
                }
            }
        }

        let mut fkeys_action = None;
        Panel::top("orca_fkeys_panel")
            .show_separator_line(true)
            .frame(Frame::NONE.fill(self.theme.bg()))
            .show(ui, |ui| {
                fkeys_action = render_fkeys(
                    ui,
                    &self.theme,
                    self.active_view,
                    &self.active_symbol,
                    self.auth.is_some() || self.offline_preview,
                    self.research_enabled,
                    self.show_inspector,
                );
            });
        match fkeys_action {
            Some(FKeysAction::SelectView(view)) => self.set_active_view(view),
            Some(FKeysAction::ToggleInspector) => self.show_inspector = !self.show_inspector,
            None => {}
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
                    self.apply_theme_and_persist(ctx);
                }
                StatusAction::ToggleSurface => {
                    let next = match self.theme.dark_surface() {
                        DarkSurface::Obsidian => DarkSurface::PitchBlack,
                        DarkSurface::PitchBlack => DarkSurface::Obsidian,
                    };
                    self.theme.set_dark_surface(next);
                    self.apply_theme_and_persist(ctx);
                }
            }
        }

        if self.show_inspector && (self.auth.is_some() || self.offline_preview) {
            let mut inspector_actions = Vec::new();
            let (last_price, pct_24h) = self.symbol_quote(&self.active_symbol);
            let tick = self.ticks.get(&self.active_symbol).cloned();
            Panel::right("orca_instrument_inspector_panel")
                .exact_size(300.0)
                .show_separator_line(true)
                .frame(Frame::NONE.fill(self.theme.panel()))
                .show(ui, |ui| {
                    inspector_actions = render_instrument_inspector(
                        ui,
                        &self.theme,
                        &mut self.inspector_state,
                        &self.active_symbol,
                        tick.as_ref(),
                        last_price,
                        pct_24h,
                        &self.monitor.news,
                        &self.alpha_alerts.alerts,
                    );
                });
            for action in inspector_actions {
                match action {
                    InspectorAction::Close => self.show_inspector = false,
                    InspectorAction::OpenAlpha(sym) => {
                        self.select_symbol(sym);
                        self.set_active_view(ViewId::Alpha);
                    }
                    InspectorAction::OpenSymbolNews(sym) => {
                        self.select_symbol(sym);
                        self.news_view.symbol_only = true;
                        self.set_active_view(ViewId::News);
                    }
                    InspectorAction::OpenArticle(item) => {
                        self.open_news_reader(item);
                    }
                    InspectorAction::CreateAlert {
                        symbol,
                        price,
                        direction,
                    } => {
                        let now_ms = Utc::now().timestamp_millis();
                        if let Ok(alert) =
                            self.alpha_alerts
                                .add_alert(&symbol, price, direction, None, now_ms)
                        {
                            self.handle_alert_action(AlertsPanelAction::Upsert(alert));
                            self.set_cmd_hint(format!(
                                "Alert added: {symbol} {} {}",
                                direction.as_str().to_ascii_uppercase(),
                                crate::shell::format_price(price)
                            ));
                        }
                    }
                    InspectorAction::DeleteAlert(id) => {
                        if self.alpha_alerts.delete_alert(&id) {
                            self.handle_alert_action(AlertsPanelAction::Delete(id));
                        }
                    }
                }
            }
        }

        if self.active_view == ViewId::Alpha && (self.auth.is_some() || self.offline_preview) {
            self.render_alpha_view(ui, ctx);
        } else {
            CentralPanel::default()
                .frame(
                    Frame::NONE
                        .fill(self.theme.bg())
                        .inner_margin(Margin::symmetric(10, 6)),
                )
                .show(ui, |ui| {
                    self.render_active_view(ui, ctx);
                });
        }

        self.render_modals(ctx);
        if !self.detached_charts.is_empty() {
            let actions = render_detached_chart_windows(
                ctx,
                &self.theme,
                &mut self.detached_charts,
                &self.ticks,
            );
            for action in actions {
                match action {
                    DetachedChartAction::ChangeTimeframe { id, timeframe } => {
                        let mut target_sym = None;
                        if let Some(win) = self.detached_charts.iter_mut().find(|w| w.id == id) {
                            win.chart_panel
                                .set_symbol_and_timeframe(&win.symbol, &timeframe);
                            win.chart_panel.load_sample_bars();
                            if self.auth.is_some() && !cfg!(test) && !self.offline_preview {
                                win.status = Some("LOADING…".to_string());
                                target_sym = Some(win.symbol.clone());
                            } else {
                                win.status = Some("SAMPLE".to_string());
                            }
                        }
                        if let Some(sym) = target_sym {
                            self.spawn_candles_fetch_for(sym, timeframe);
                        }
                    }
                    DetachedChartAction::FocusInMain { symbol, timeframe } => {
                        self.select_symbol(symbol);
                        self.select_timeframe(timeframe);
                        self.set_active_view(ViewId::Alpha);
                    }
                    DetachedChartAction::Close { .. } => {}
                }
            }
            self.detached_charts.retain(|w| !w.close_requested);
        }
        handle_frameless_window_chrome(ctx, &self.theme);
    }
}

impl eframe::App for OrcaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_backend();
        self.poll_f1_feeds();
        self.poll_global_map_feeds();
        self.poll_alpha_footprint();
        self.poll_alpha_sentinel();
        if self.theme.preference() == ThemePreference::System
            && self.theme.sync_system_theme(ctx.system_theme())
        {
            sync_theme_to_egui(ctx, &self.theme);
            self.chart_panel.set_theme(&self.theme);
            if self.alpha_show_cvd {
                self.sync_alpha_cvd_study();
            }
            self.alpha_split.apply_theme(&self.theme);
            for win in &mut self.detached_charts {
                win.chart_panel.set_theme(&self.theme);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_backend();
        self.poll_f1_feeds();
        self.poll_global_map_feeds();
        self.poll_alpha_footprint();
        self.poll_alpha_sentinel();
        self.handle_global_shortcuts(&ctx);
        self.render_shell(ui, &ctx);
        let has_live_alerts = self.settings_state.alert_delivery.background_keep_alive
            && self.alpha_alerts.alerts.iter().any(|a| !a.triggered);
        if self.ws_connected && matches!(self.active_view, ViewId::Monitor | ViewId::Alpha) {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if self.ws_connected && has_live_alerts {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.bg().to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        if let Some(flag) = &self.auth_login_cancel {
            flag.store(true, Ordering::SeqCst);
        }
        self.persist_terminal_geometry_if_needed();
        self.flush_alpha_state();
        self.monitor.live_tv.shutdown();
        self.core.shutdown();
    }
}

fn load_recent_symbols_from_db(db: &orca_core::Database, initial_symbol: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(Some(raw)) = db.get_setting(RECENT_SYMBOLS_KEY) {
        if let Ok(items) = serde_json::from_str::<Vec<String>>(&raw) {
            for item in items {
                let clean = item.trim().to_ascii_uppercase();
                if !clean.is_empty() && !out.contains(&clean) {
                    out.push(clean);
                    if out.len() >= MAX_RECENT_SYMBOLS {
                        break;
                    }
                }
            }
        }
    }
    let init = initial_symbol.trim().to_ascii_uppercase();
    if out.is_empty() && !init.is_empty() {
        out.push(init);
    }
    out
}

fn should_show_agent_settings_hint(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    [
        "http ",
        "provider",
        "model id",
        "base url",
        "https",
        "protocol",
        "api key",
        "empty reply",
        "invalid responses",
    ]
    .iter()
    .any(|pat| lower.contains(pat))
}

/// Synchronizes ORCA's palette onto both `egui_charts` (`ThemeExt`) and ORCA's compact `egui::Style`.
fn sync_theme_to_egui(ctx: &egui::Context, theme: &OrcaTheme) {
    let prev_dark = ctx.style_of(egui::Theme::Dark);
    let prev_light = ctx.style_of(egui::Theme::Light);
    egui_charts::theme::apply_to_egui(ctx, &crate::charts::to_egui_charts_theme(theme));
    ctx.set_style_of(egui::Theme::Dark, prev_dark);
    ctx.set_style_of(egui::Theme::Light, prev_light);
    theme.apply_to_egui(ctx);
}

fn resolve_footprint_symbol(symbol: &str) -> Option<&'static str> {
    let up = symbol.trim().to_ascii_uppercase();
    if up.starts_with("BTC") {
        Some("BTCUSDT_SPOT")
    } else if up.starts_with("ETH") {
        Some("ETHUSDT_SPOT")
    } else if up.starts_with("SOL") {
        Some("SOLUSDT_SPOT")
    } else {
        None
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
    fn alpha_workspace_renders_each_integrated_panel() {
        let (mut app, dir, ctx) = test_app();
        app.active_view = ViewId::Alpha;

        let mut draw = |size: egui::Vec2, sidebar: Option<SidebarTab>, bottom: Option<BottomTab>| {
            app.alpha_sidebar = sidebar;
            app.alpha_bottom_panel = bottom;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.render_alpha_view(ui, &ctx))
                .drop_without_applying_deltas();
            app.chart_panel.chart().get_rendered_price_rect()
        };
        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
            let full = draw(size, None, None);
            assert!(
                (full.left() - workspace::DRAWING_RAIL_WIDTH).abs() < 4.0,
                "{full:?}"
            );
            assert!(
                (full.top() - workspace::TOOLBAR_HEIGHT).abs() < 4.0,
                "{full:?}"
            );
            assert!(full.width() > size.x - 220.0, "{full:?}");
            assert!(full.height() > 410.0, "{full:?}");
            for tab in SidebarTab::ALL.map(|(tab, _)| tab) {
                let side = draw(size, Some(tab), None);
                assert!(
                    side.width() < full.width() && side.width() > 300.0,
                    "right sidebar {tab:?} should shrink chart width cleanly: {side:?}"
                );
                assert!(
                    (side.height() - full.height()).abs() < 8.0,
                    "right sidebar {tab:?} must not shrink chart height: {side:?} vs {full:?}"
                );
            }
            for tab in BottomTab::ALL.map(|(tab, _)| tab) {
                let docked = draw(size, None, Some(tab));
                assert!(
                    docked.height() < full.height() && docked.height() > 140.0,
                    "bottom dock {tab:?} should shrink chart height: {docked:?}"
                );
            }
        }

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn alpha_view_keeps_orca_shell_chrome_and_healthy_chart_rect() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.set_active_view(ViewId::Alpha);

        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
                .drop_without_applying_deltas();
            let full = app.chart_panel.chart().get_rendered_price_rect();
            assert!(
                full.top() > workspace::TOOLBAR_HEIGHT + 40.0,
                "chart should sit below shell chrome and alpha toolbar: {full:?}"
            );
            assert!(full.width() > size.x - 200.0, "{full:?}");
            // Screen rect includes the 28px custom frameless titlebar inside the 680px min viewport height.
            assert!(full.height() > 310.0, "{full:?}");
            assert_eq!(
                app.chart_panel.chart().config().background_color,
                app.theme.bg()
            );
        }

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn alpha_actions_open_tools_save_only_user_studies_and_restore_sample_after_replay() {
        let (mut app, dir, ctx) = test_app();
        app.set_active_view(ViewId::Alpha);
        app.chart_panel.set_alpha_workspace(true);
        app.handle_alpha_action(&ctx, AlphaAction::ToggleSidebar(SidebarTab::AiAgent));
        assert_eq!(app.alpha_sidebar, Some(SidebarTab::AiAgent));
        app.handle_alpha_action(&ctx, AlphaAction::ToggleSidebar(SidebarTab::AiAgent));
        assert_eq!(app.alpha_sidebar, None);

        app.handle_alpha_action(&ctx, AlphaAction::ToggleBottom(BottomTab::PiaScript));
        assert_eq!(app.alpha_bottom_panel, Some(BottomTab::PiaScript));
        app.handle_alpha_action(&ctx, AlphaAction::CloseBottom);
        assert_eq!(app.alpha_bottom_panel, None);

        let before = app.chart_panel.bars().to_vec();
        app.handle_alpha_action(&ctx, AlphaAction::Range(AlphaRange::All));
        assert_eq!(app.alpha_range, Some(AlphaRange::All));
        app.handle_alpha_action(&ctx, AlphaAction::Replay);
        assert!(app.alpha_replay.is_active());
        assert!(app.chart_panel.bars().len() < before.len());
        app.handle_alpha_action(&ctx, AlphaAction::Replay);
        assert!(app.chart_panel.is_sample_data());
        assert_eq!(app.chart_panel.bars(), before);

        app.handle_alpha_action(&ctx, AlphaAction::AddStudy("SMA".to_owned()));
        app.run_piascript("plot(close, title=\"Close\")".to_owned(), 10_000.0);
        app.handle_alpha_action(&ctx, AlphaAction::Save);
        let stored = app
            .core
            .db()
            .load_symbol_indicators(&app.active_symbol)
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].name, "SMA");

        app.set_active_view(ViewId::Monitor);
        assert_eq!(
            app.chart_panel.user_studies(&app.alpha_script_series).len(),
            1
        );
        assert!(!app
            .chart_panel
            .active_studies()
            .iter()
            .any(|(_, name)| name == "MA Ribbon"));
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn piascript_run_updates_chart_indicators_and_markers() {
        let (mut app, dir, _ctx) = test_app();
        let script = "plot(close, title=\"Close\", color=\"#ff9e32\")".to_string();
        app.run_piascript(script, 10_000.0);

        let result = app
            .alpha_piascript
            .last_result
            .as_ref()
            .expect("script result");
        assert!(result.success, "PiaScript failed: {:?}", result.error);
        assert_eq!(result.plots.len(), 1);
        assert_eq!(app.alpha_script_series.len(), 1);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_resolved_dark_surface_matches_clear_color() {
        let mut theme = OrcaTheme::default();
        assert_eq!(
            theme.bg().to_normalized_gamma_f32(),
            Color32::from_gray(0x0a).to_normalized_gamma_f32()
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
        assert_eq!(app.ticks.get("BTCUSDT_PERP").map(|t| t.p), Some(98_500.0));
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
            .set_setting(LAST_CHART_KEY, r#"{"symbol":"XAUUSD","tf":"60"}"#)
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
        assert_eq!(app.ticks.get(&active_symbol).map(|t| t.p), Some(199_999.5));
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
            .block_on(
                app.core
                    .pia()
                    .start_realtime(vec!["BTCUSDT_PERP".to_string()]),
            )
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
            .block_on(
                app.core
                    .pia()
                    .start_realtime(vec!["BTCUSDT_PERP".to_string()]),
            )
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
        app.core
            .emit(CoreEvent::UsLiquidityLoaded(serde_json::json!({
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

    #[test]
    fn daily_change_enriches_watchlist_rows_and_survives_price_refresh_and_ticks() {
        let (mut app, dir, _ctx) = test_app();

        // Snapshot without spark or change_24h_pct (matching live PIA /prices payload).
        app.core.emit(CoreEvent::PricesLoaded(serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "name": "Bitcoin Perp",
                    "category": "Crypto",
                    "price": 105.0,
                    "received_at_ms": 1_700_000_000_000_i64
                }
            ]
        })));
        app.core.emit(CoreEvent::DailyChangeLoaded {
            symbol: "BTCUSDT_PERP".to_string(),
            baseline_close: Some(100.0),
            spark_closes: vec![98.0, 100.0, 102.0, 105.0],
            ok: true,
        });
        app.drain_backend();

        assert_eq!(app.monitor.watchlist_rows.len(), 1);
        let row = &app.monitor.watchlist_rows[0];
        assert_eq!(row.spark, vec![98.0, 100.0, 102.0, 105.0]);
        assert!((row.pct_24h.unwrap() - 5.0).abs() < 1e-9);

        // Subsequent PricesLoaded refresh without 24h/spark still preserves cached spark & 24h.
        app.core.emit(CoreEvent::PricesLoaded(serde_json::json!({
            "items": [
                {
                    "symbol": "BTCUSDT_PERP",
                    "name": "Bitcoin Perp",
                    "category": "Crypto",
                    "price": 110.0,
                    "received_at_ms": 1_700_000_030_000_i64
                }
            ]
        })));
        app.drain_backend();
        let row_after_refresh = &app.monitor.watchlist_rows[0];
        assert_eq!(row_after_refresh.spark, vec![98.0, 100.0, 102.0, 105.0]);
        assert!((row_after_refresh.pct_24h.unwrap() - 10.0).abs() < 1e-9);

        // Live tick without chg24 recomputes pct_24h from cached baseline.
        app.core.ticks().push(MarketTick {
            s: "BTCUSDT_PERP".to_string(),
            p: 112.0,
            t: 1_700_000_040_000,
            v: 1.0,
            d: 1,
            chg24: None,
            ..Default::default()
        });
        app.drain_backend();
        let row_after_tick = &app.monitor.watchlist_rows[0];
        assert!((row_after_tick.pct_24h.unwrap() - 12.0).abs() < 1e-9);

        app.monitor.live_tv.shutdown();
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn media_runtime_ready_updates_live_tv_paths_and_logs() {
        let (mut app, dir, _ctx) = test_app();
        let bin_dir = dir.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let ffmpeg = bin_dir.join("ffmpeg.exe");
        let ffplay = bin_dir.join("ffplay.exe");
        let ytdlp = bin_dir.join("yt-dlp.exe");

        app.core.emit(CoreEvent::MediaRuntimeReady {
            ffmpeg: Some(ffmpeg),
            ffplay: Some(ffplay),
            ytdlp: Some(ytdlp),
            error: None,
        });
        app.drain_backend();
        assert!(app
            .log_lines
            .iter()
            .any(|line| line.contains("LiveTV media runtime ready")));

        app.core.emit(CoreEvent::MediaRuntimeReady {
            ffmpeg: None,
            ffplay: None,
            ytdlp: None,
            error: Some("offline".to_string()),
        });
        app.drain_backend();
        assert!(app
            .log_lines
            .iter()
            .any(|line| line.contains("Background media runtime setup partial: offline")));

        app.monitor.live_tv.shutdown();
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn alpha_indicator_and_chart_prefs_auto_persist_across_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "orca-alpha-persist-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let paths = AppPaths::from_data_dir(dir.clone());
        let ctx = egui::Context::default();
        let core = Arc::new(CoreServices::new(paths.clone(), Arc::new(|| {})).unwrap());
        {
            let mut app = OrcaApp::with_core(Arc::clone(&core), &ctx);
            app.set_active_view(ViewId::Alpha);
            app.chart_panel.set_alpha_workspace(true);
            app.handle_alpha_action(
                &ctx,
                AlphaAction::ChartType(egui_charts::model::ChartType::Heikin),
            );
            app.handle_alpha_action(&ctx, AlphaAction::AddStudy("MACD".to_string()));
            let rsi_id = app
                .chart_panel
                .removable_studies(&app.alpha_script_series)
                .into_iter()
                .find(|(_, name, is_preset)| name == "RSI" && *is_preset)
                .map(|(id, _, _)| id)
                .expect("RSI preset present");
            app.handle_alpha_action(&ctx, AlphaAction::RemoveStudy(rsi_id));
            app.flush_alpha_state();
        }
        core.shutdown();

        let core2 = Arc::new(CoreServices::new(paths, Arc::new(|| {})).unwrap());
        let mut app2 = OrcaApp::with_core(Arc::clone(&core2), &ctx);
        app2.set_active_view(ViewId::Alpha);
        app2.chart_panel.set_alpha_workspace(true);
        assert_eq!(
            app2.chart_panel.chart_type(),
            egui_charts::model::ChartType::Heikin
        );
        let studies2 = app2.chart_panel.removable_studies(&app2.alpha_script_series);
        assert!(studies2.iter().any(|(_, n, p)| n == "MACD" && !*p));
        assert!(!studies2.iter().any(|(_, n, p)| n == "RSI" && *p));

        core2.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ai_chart_commands_plot_full_technical_drawings_and_auto_save() {
        let (mut app, dir, _ctx) = test_app();
        app.set_active_view(ViewId::Alpha);
        app.chart_panel.set_alpha_workspace(true);
        let bars = app.chart_panel.bars().to_vec();
        let t1 = bars[bars.len() - 25].time.timestamp();
        let t2 = bars[bars.len() - 5].time.timestamp();
        let mid = bars[bars.len() - 10].close;

        app.apply_ai_chart_command(AiChartCommand::HorizontalLevel {
            price: mid * 1.03,
            kind: "resistance".to_string(),
            label: Some("BSL / R1".to_string()),
            timestamp_secs: Some(t1),
            ray: false,
            color_hex: None,
            line_style: Some("dashed".to_string()),
        });
        app.apply_ai_chart_command(AiChartCommand::Trendline {
            ts1: t1,
            price1: mid * 0.97,
            ts2: t2,
            price2: mid,
            mode: "ray".to_string(),
            label: Some("Rising Trend".to_string()),
            color_hex: None,
            line_style: None,
        });
        app.apply_ai_chart_command(AiChartCommand::Zone {
            ts1: t1,
            price1: mid * 0.985,
            ts2: t2 + 3600,
            price2: mid * 0.975,
            kind: "order_block_bull".to_string(),
            label: Some("1H Bull OB".to_string()),
            color_hex: None,
        });
        app.apply_ai_chart_command(AiChartCommand::Fibonacci {
            kind: "retracement".to_string(),
            ts1: t1,
            price1: mid * 0.95,
            ts2: t2,
            price2: mid * 1.05,
            ts3: None,
            price3: None,
            label: None,
            color_hex: None,
        });
        app.apply_ai_chart_command(AiChartCommand::PositionRR {
            side: "long".to_string(),
            entry_ts: t2,
            end_ts: t2 + 3600,
            entry_price: mid,
            stop_loss: mid * 0.98,
            take_profit: mid * 1.04,
            label: Some("Long 1:2".to_string()),
        });
        assert_eq!(app.chart_panel.drawing_count(), 5);
        let saved = app
            .core
            .db()
            .load_egui_drawings_json(&app.active_symbol)
            .unwrap();
        assert!(saved.is_some());

        app.apply_ai_chart_command(AiChartCommand::ClearAiDrawings);
        assert_eq!(app.chart_panel.drawing_count(), 0);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_view_renders_legacy_two_column_matrix_without_panic() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.set_active_view(ViewId::Settings);
        for size in [egui::vec2(1280.0, 820.0), egui::vec2(900.0, 720.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
                .drop_without_applying_deltas();
        }
        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn news_view_and_reader_modal_fetch_translate_and_escape_work() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.monitor.news.push(NewsWireItem {
            id: "n-1".to_string(),
            title: "Bitcoin ETFs see strong institutional inflow".to_string(),
            source: "Reuters".to_string(),
            url: "https://example.com/btc-etf".to_string(),
            media_url: None,
            published_at: Some(1_700_000_000),
            impact: Some("High".to_string()),
            sentiment: Some("Bullish".to_string()),
            summary: "Institutional demand expanded during US hours.".to_string(),
            content: String::new(),
            symbols: vec!["BTCUSDT_PERP".to_string()],
            category: Some("Crypto".to_string()),
        });
        app.set_active_view(ViewId::News);

        let item = app.monitor.news[0].clone();
        app.open_news_reader(item);
        assert!(app.news_reader.as_ref().is_some_and(|r| r.resolving));

        app.core.emit(CoreEvent::NewsArticleFetched {
            article_id: "n-1".to_string(),
            result: Ok(orca_core::news_reader::FetchedArticle {
                ok: true,
                blocked: false,
                reason: None,
                title: None,
                content: Some(
                    "First full paragraph from publisher wire.\n\nSecond detailed paragraph."
                        .to_string(),
                ),
                description: None,
            }),
        });
        app.core.emit(CoreEvent::NewsArticleTranslated {
            article_id: "n-1".to_string(),
            target_lang: "id".to_string(),
            title: Ok(orca_core::news_reader::TranslateResponse {
                translated_text: "ETF Bitcoin mencatat arus masuk institusional kuat".to_string(),
                detected_source_lang: Some("en".to_string()),
                target_lang: "id".to_string(),
                provider: "google".to_string(),
            }),
            body: Ok(orca_core::news_reader::TranslateResponse {
                translated_text: "Paragraf penuh pertama.\n\nParagraf detail kedua.".to_string(),
                detected_source_lang: Some("en".to_string()),
                target_lang: "id".to_string(),
                provider: "google".to_string(),
            }),
        });
        app.drain_backend();

        let reader = app.news_reader.as_ref().expect("reader stays open");
        assert!(!reader.resolving);
        assert!(reader.show_translated);
        assert_eq!(reader.paragraphs().len(), 2);
        assert_eq!(
            reader.active_translation().map(|t| t.paragraphs.len()),
            Some(2)
        );

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();

        // Escape closes News Reader modal cleanly
        let esc_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(app.news_reader.is_none());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn social_posts_event_populates_news_view_and_alpha_sidebar() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.core.emit(CoreEvent::SocialPostsLoaded(serde_json::json!({
            "items": [
                {
                    "id": "p-1",
                    "platform": "x",
                    "author_display_name": "Watcher",
                    "author_username": "WatcherGuru",
                    "text": "BTC liquidity expanding",
                    "url": "https://x.com/WatcherGuru/status/1",
                    "media_urls": ["https://pbs.twimg.com/media/sample_btc.png"],
                    "created_at": 1_700_000_000
                },
                {
                    "id": "p-2",
                    "platform": "reddit",
                    "text": "ignored"
                }
            ]
        })));
        app.drain_backend();
        assert_eq!(app.monitor.social_posts.len(), 1);
        assert_eq!(app.monitor.social_posts[0].author_username, "WatcherGuru");
        assert_eq!(
            app.monitor.social_posts[0].media_urls,
            vec!["https://pbs.twimg.com/media/sample_btc.png".to_string()]
        );

        app.set_active_view(ViewId::News);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();
        assert!(app
            .monitor
            .social_media
            .is_in_flight("https://pbs.twimg.com/media/sample_btc.png"));

        let tex_img = egui::ColorImage::new([640, 320], vec![egui::Color32::LIGHT_GREEN; 640 * 320]);
        app.monitor
            .social_media
            .sender()
            .send((
                "https://pbs.twimg.com/media/sample_btc.png".to_string(),
                Ok(tex_img),
            ))
            .unwrap();

        app.set_active_view(ViewId::Alpha);
        app.alpha_sidebar = Some(SidebarTab::News);
        app.alpha_news_show_social = true;
        let alpha_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        let alpha_out = ctx.run_ui(alpha_input, |ui| app.render_shell(ui, &ctx));
        let alpha_shapes = format!("{:?}", alpha_out.shapes);
        alpha_out.drop_without_applying_deltas();
        assert!(alpha_shapes.contains("texture_id"));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn heatmap_view_renders_in_shell_and_symbol_resolution_navigates_to_alpha() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.set_active_view(ViewId::Heatmap);

        for size in [egui::vec2(1280.0, 820.0), egui::vec2(900.0, 720.0)] {
            let mut shapes_dbg = String::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
                shapes_dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
            }
            assert!(shapes_dbg.contains("MARKET HEATMAP"));
            assert!(!shapes_dbg.contains("GLOBAL MARKET HEATMAP (M4)"));
        }

        let resolved = app.resolve_catalog_symbol("BTCUSDT");
        assert_eq!(resolved, "BTCUSDT_PERP");
        app.select_symbol(resolved);
        app.set_active_view(ViewId::Alpha);
        assert_eq!(app.active_symbol, "BTCUSDT_PERP");
        assert_eq!(app.active_view, ViewId::Alpha);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn global_map_view_renders_in_shell_and_receives_maritime_and_flight_events() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.core.emit(CoreEvent::MaritimeLoaded(Ok(serde_json::json!({
            "version": 1,
            "source": "AIS Stream",
            "status": "connected",
            "generated_at_ms": 1_700_000_000_000_i64,
            "stale_after_ms": 300_000_i64,
            "expires_after_ms": 600_000_i64,
            "coverage": [[-180.0, -85.0, 180.0, 85.0]],
            "vessels": [{
                "mmsi": 525001234,
                "lat": 1.25,
                "lon": 103.8,
                "position_at_ms": 1_699_999_990_000_i64,
                "position_time_source": "provider",
                "name": "ORCA VESSEL",
                "sog": 12.5,
                "type_code": 70
            }]
        }))));
        app.core.emit(CoreEvent::FlightsLoaded(Ok(serde_json::json!({
            "flights": [{
                "icao24": "8a04c1",
                "callsign": "GIA820",
                "country": "B773",
                "lon": 104.5,
                "lat": 1.8,
                "altitudeM": 9753.0,
                "velocityKnots": 430.0,
                "heading": 340.0,
                "onGround": false
            }]
        }))));
        app.drain_backend();

        assert_eq!(app.global_map.ais_status, AisFeedStatus::Polling);
        assert_eq!(app.global_map.flights.len(), 1);
        assert_eq!(app.global_map.filtered_vessels().len(), 1);

        app.set_active_view(ViewId::GlobalMap);
        for size in [egui::vec2(1280.0, 820.0), egui::vec2(900.0, 720.0)] {
            let mut shapes_dbg = String::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
                shapes_dbg = format!("{:?}", out.shapes);
                out.drop_without_applying_deltas();
            }
            assert!(shapes_dbg.contains("GLOBAL GEOPOLITICAL & LOGISTICS RADAR"));
            assert!(!shapes_dbg.contains("UNIFIED GLOBAL GEOINT MAP (M4)"));
        }

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn alpha_footprint_mode_toggles_and_renders_cluster_view() {
        assert_eq!(resolve_footprint_symbol("BTCUSDT_PERP"), Some("BTCUSDT_SPOT"));
        assert_eq!(resolve_footprint_symbol("ethusd"), Some("ETHUSDT_SPOT"));
        assert_eq!(resolve_footprint_symbol("SOLUSDT_SPOT"), Some("SOLUSDT_SPOT"));
        assert_eq!(resolve_footprint_symbol("XAUUSD"), None);

        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.active_symbol = "BTCUSDT_PERP".to_owned();
        app.active_tf = "5".to_owned();
        app.set_active_view(ViewId::Alpha);
        app.handle_alpha_action(&ctx, AlphaAction::ToggleFootprint);
        assert!(app.alpha_footprint_active);

        app.core.emit(CoreEvent::FootprintLoaded {
            symbol: "BTCUSDT_SPOT".to_owned(),
            resolution: "5m".to_owned(),
            payload: serde_json::json!({
                "symbol": "BTCUSDT_SPOT",
                "resolution": "5m",
                "price_scale": 2,
                "quantity_scale": 8,
                "ticks_per_level": 1000,
                "status": "Live",
                "last_trade_ms": 1_700_000_400_000_i64,
                "candles": [{
                    "start_ms": 1_700_000_100_000_i64,
                    "status": "Complete",
                    "levels": [[6_000_000, "100000000", "400000000"]],
                    "poc": 6_000_000,
                    "ohlc": [6_000_000, 6_000_000, 6_000_000, 6_000_000],
                    "delta": "300000000",
                    "volume": "500000000",
                    "cumulative_delta": "300000000"
                }]
            }),
        });
        app.drain_backend();
        assert!(app.alpha_footprint_snapshot.is_some());

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 680.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("FOOTPRINT"));
        assert!(shapes_dbg.contains("BTCUSDT_SPOT"));

        app.handle_alpha_action(&ctx, AlphaAction::ToggleFootprint);
        assert!(!app.alpha_footprint_active);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn detached_chart_windows_open_sync_linked_symbol_and_close() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.active_symbol = "BTCUSDT_PERP".to_owned();
        app.active_tf = "5".to_owned();

        app.handle_alpha_action(&ctx, AlphaAction::DetachChart);
        assert_eq!(app.detached_charts.len(), 1);
        assert_eq!(app.detached_charts[0].symbol, "BTCUSDT_PERP");
        assert!(!app.detached_charts[0].chart_panel.bars().is_empty());

        app.detached_charts[0].linked = true;
        app.select_symbol("ETHUSDT_PERP".to_owned());
        assert_eq!(app.detached_charts[0].symbol, "ETHUSDT_PERP");

        app.detached_charts[0].close_requested = true;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 680.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();
        assert!(app.detached_charts.is_empty());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn research_view_renders_in_shell_and_decodes_events() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.research_enabled = true;
        app.set_active_view(ViewId::Research);

        app.research_view.last_request_key = Some("r-test".to_owned());
        app.core.emit(CoreEvent::ResearchLoaded {
            request_key: "r-test".to_owned(),
            result: Ok(serde_json::json!({
                "kind": "research",
                "source": "PIA",
                "asOfMs": 1_700_000_000_000_u64,
                "benchmark": "BTCUSDT_PERP",
                "windowDays": 30,
                "benchmarkSamples": 21,
                "benchmarkReturnPct": 4.2,
                "scan": [{
                    "symbol": "SOLUSDT_PERP",
                    "samples": 21,
                    "coverage": "available",
                    "returnPct": 11.5,
                    "relativeVolume": 1.8,
                    "breakout": true
                }],
                "strength": [{
                    "symbol": "SOLUSDT_PERP",
                    "samples": 21,
                    "matchedCloses": 21,
                    "returnPct": 11.5,
                    "excessPctPoints": 7.3,
                    "reason": "Comparable"
                }],
                "pairs": [{
                    "left": "BTCUSDT_PERP",
                    "right": "SOLUSDT_PERP",
                    "correlation": 0.78,
                    "samples": 20,
                    "windowDays": 30
                }]
            })),
        });
        app.drain_backend();
        assert!(app.research_view.report.is_some());

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 680.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("PRIVATE RESEARCH & RELATIVE STRENGTH"));
        assert!(!shapes_dbg.contains("PRIVATE RESEARCH WORKSPACE (M5)"));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn instrument_inspector_drawer_toggles_and_renders_cleanly() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.active_symbol = "BTCUSDT_PERP".to_owned();
        app.execute_command(&ctx, "inspect");
        assert!(app.show_inspector);

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("LIVE QUOTE"));
        assert!(shapes_dbg.contains("INSTRUMENT PROFILE"));

        app.execute_command(&ctx, "inspect");
        assert!(!app.show_inspector);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn updater_events_and_sentinel_risk_drive_ui_state() {
        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.active_symbol = "BTCUSDT_PERP".to_owned();
        app.alpha_ai.sentinel_config.min_score = 40;
        app.alpha_ai.committee_mode = true;
        app.run_sentinel_scan(true);
        assert!(app.alpha_ai.latest_risk.is_some());

        app.core.emit(CoreEvent::UpdateChecked {
            silent: false,
            result: Ok(UpdateCheckResult::Available(UpdateInfo {
                version: "9.9.9".to_owned(),
                notes: "- Native updater banner\n- Signed NSIS package".to_owned(),
                pub_date: None,
                download_url: "https://github.com/wignn/orca/releases/download/v9.9.9/orca.exe".to_owned(),
                signature: "sig".to_owned(),
            })),
        });
        app.drain_backend();
        assert_eq!(
            app.settings_state.updater.status,
            UpdaterStatus::Available
        );
        assert_eq!(
            app.settings_state.updater.available_version.as_deref(),
            Some("9.9.9")
        );

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
        let shapes_dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert!(shapes_dbg.contains("ORCA UPDATE v9.9.9"));
        assert!(shapes_dbg.contains("DOWNLOAD & VERIFY"));

        app.core.emit(CoreEvent::UpdateDownloadProgress {
            downloaded: 5_242_880,
            total: Some(10_485_760),
        });
        app.drain_backend();
        assert_eq!(
            app.settings_state.updater.status,
            UpdaterStatus::Downloading
        );
        assert_eq!(app.settings_state.updater.downloaded_bytes, 5_242_880);
        let prog_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let prog_out = ctx.run_ui(prog_input, |ui| app.render_shell(ui, &ctx));
        let prog_shapes = format!("{:?}", prog_out.shapes);
        prog_out.drop_without_applying_deltas();
        assert!(prog_shapes.contains("50%"));

        let fake_pkg = dir.join("orca-setup.exe");
        app.core.emit(CoreEvent::UpdateDownloadFinished(Ok(fake_pkg.clone())));
        app.drain_backend();
        assert_eq!(
            app.settings_state.updater.status,
            UpdaterStatus::ReadyToInstall
        );
        assert_eq!(
            app.settings_state.updater.downloaded_path.as_deref(),
            Some(fake_pkg.as_path())
        );
        let ready_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let ready_out = ctx.run_ui(ready_input, |ui| app.render_shell(ui, &ctx));
        let ready_shapes = format!("{:?}", ready_out.shapes);
        ready_out.drop_without_applying_deltas();
        assert!(ready_shapes.contains("INSTALL & RESTART"));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn signed_out_renders_discord_style_login_only_window_without_terminal_chrome() {
        let (mut app, dir, ctx) = test_app();
        app.auth = None;
        app.offline_preview = false;
        app.auth_checked = true;
        assert!(app.is_login_only_mode());

        // Renders cleanly inside the compact standalone LOGIN_WINDOW_SIZE (960x540) in idle state.
        let login_size = egui::vec2(LOGIN_WINDOW_SIZE[0], LOGIN_WINDOW_SIZE[1]);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        });
        let shapes_dbg = format!("{:?}", out.shapes);
        let tex_id = app
            .login_bg_tex
            .as_ref()
            .expect("login_bg_tex should load")
            .id();
        let tex_needle = format!("{tex_id:?}");
        let wallpaper_idx = out
            .shapes
            .iter()
            .position(|s| format!("{s:?}").contains(&tex_needle))
            .expect("wallpaper texture shape missing");
        let title_idx = out
            .shapes
            .iter()
            .position(|s| format!("{s:?}").contains("ORCA Enterprise"))
            .expect("brand title shape missing");
        let cta_idx = out
            .shapes
            .iter()
            .position(|s| format!("{s:?}").contains("Continue with Google"))
            .expect("CTA button shape missing");
        assert!(
            wallpaper_idx < title_idx && wallpaper_idx < cta_idx,
            "wallpaper (idx {wallpaper_idx}) must draw before title ({title_idx}) and cta ({cta_idx})"
        );
        out.drop_without_applying_deltas();
        assert_eq!(app.window_login_mode, Some(true));
        assert!(app.login_bg_tex.is_some());
        assert!(shapes_dbg.contains("ORCA Enterprise"));
        assert!(shapes_dbg.contains("Sign in to continue"));
        assert!(shapes_dbg.contains("Continue with Google"));
        assert!(!shapes_dbg.contains("Continue offline"));
        assert!(!shapes_dbg.contains("AUTHENTICATION"));
        assert!(!shapes_dbg.contains("READY"));
        assert!(!shapes_dbg.contains("ENTERPRISE · SIGN IN"));
        assert!(!shapes_dbg.contains("HEATMAP"));
        assert!(!shapes_dbg.contains("WS GATEWAY"));

        // Busy + inline error state also renders inside 960x540 with clear cancel link.
        app.auth_busy = true;
        app.auth_error = Some("Browser closed before callback".to_string());
        let busy_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            ..Default::default()
        };
        let busy_out = ctx.run_ui(busy_input, |ui| {
            app.render_shell(ui, &ctx);
        });
        let busy_dbg = format!("{:?}", busy_out.shapes);
        busy_out.drop_without_applying_deltas();
        assert!(busy_dbg.contains("Waiting for browser…"));
        assert!(busy_dbg.contains("Cancel"));
        assert!(busy_dbg.contains("Browser closed before callback"));
        app.auth_busy = false;
        app.auth_error = None;

        // Function-key terminal navigation must remain blocked in login-only mode.
        let initial_view = app.active_view;
        let f2_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            events: vec![egui::Event::Key {
                key: Key::F2,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(f2_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.active_view, initial_view);
        assert!(!app.show_auth_modal);

        // Switching to offline preview transitions window_login_mode -> Some(false) and drops login wallpaper.
        app.offline_preview = true;
        let preview_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(preview_input, |ui| {
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.window_login_mode, Some(false));
        assert!(app.login_bg_tex.is_none());

        app.offline_preview = false;
        let back_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, login_size)),
            ..Default::default()
        };
        ctx.run_ui(back_input, |ui| {
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.window_login_mode, Some(true));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn symbol_search_dialog_opens_filters_and_closes_cleanly() {
        use egui_charts::model::SymbolType;

        let (mut app, dir, ctx) = test_app();
        app.offline_preview = true;
        app.auth_checked = true;
        app.core.emit(CoreEvent::SymbolsLoaded(vec![
            "AAPL".to_string(),
            "EURUSD".to_string(),
            "BTCUSDT_PERP".to_string(),
            "XAUUSD".to_string(),
            "FH_NAS100".to_string(),
            "US10Y".to_string(),
        ]));
        app.drain_backend();

        assert_eq!(app.symbol_instruments[0].symbol, "BTCUSDT_PERP");
        for kind in [
            SymbolType::Crypto,
            SymbolType::Forex,
            SymbolType::Index,
            SymbolType::Commodity,
            SymbolType::Bond,
            SymbolType::Stock,
        ] {
            assert!(
                app.symbol_instruments
                    .iter()
                    .any(|inst| inst.symbol_type == Some(kind)),
                "missing classified SymbolType {kind:?}"
            );
        }

        // First frame ensures Monitor chart initializes egui-charts icon loader.
        let warmup = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(warmup, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();

        app.open_symbol_search();
        assert!(app.symbol_search.is_open());

        // Settle egui::Modal's first-frame invisible centering sizing pass.
        let settle = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(settle, |ui| app.render_shell(ui, &ctx))
            .drop_without_applying_deltas();

        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
            let shapes_dbg = format!("{:?}", out.shapes);
            out.drop_without_applying_deltas();
            assert!(app.symbol_search.is_open());
            assert!(shapes_dbg.contains("Navigate"));
            assert!(shapes_dbg.contains("BTCUSDT_PERP"));
        }

        let esc_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(!app.symbol_search.is_open());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn signed_in_account_modal_renders_centered_and_closes_on_escape() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Othinus".to_string()),
            email: Some("othinus@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.show_auth_modal = true;
        assert!(!app.is_login_only_mode());

        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1080.0, 680.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            });
            let shapes_dbg = format!("{:?}", out.shapes);
            out.drop_without_applying_deltas();
            assert!(app.show_auth_modal);
            assert!(shapes_dbg.contains("Othinus"));
            assert!(shapes_dbg.contains("othinus@example.com"));
            assert!(shapes_dbg.contains("Feed standby"));
            assert!(shapes_dbg.contains("Settings"));
            assert!(shapes_dbg.contains("Sign Out"));
            assert!(!shapes_dbg.contains("OS KEYRING"));
            assert!(!shapes_dbg.contains("ORCA ACCOUNT"));
        }

        let esc_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(!app.show_auth_modal);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn laptop_shortcuts_and_recent_symbols_persist_to_sqlite() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;

        for (key, expected_view) in [
            (Key::Num2, ViewId::Alpha),
            (Key::Num4, ViewId::GlobalMap),
            (Key::Comma, ViewId::Settings),
            (Key::Num1, ViewId::Monitor),
        ] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                events: vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                ],
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            })
            .drop_without_applying_deltas();
            assert_eq!(app.active_view, expected_view);

            let release = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                events: vec![
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                ],
                ..Default::default()
            };
            ctx.run_ui(release, |ui| app.render_shell(ui, &ctx))
                .drop_without_applying_deltas();
        }

        app.select_symbol("ETHUSDT_PERP".to_string());
        app.select_symbol("XAUUSD".to_string());
        assert_eq!(app.recent_symbols[0], "XAUUSD");
        assert_eq!(app.recent_symbols[1], "ETHUSDT_PERP");

        app.core.shutdown();
        drop(app);

        let paths2 = AppPaths::from_data_dir(dir.clone());
        let ctx2 = egui::Context::default();
        let ctx2_repaint = ctx2.clone();
        let core2 = Arc::new(
            CoreServices::new(paths2, Arc::new(move || ctx2_repaint.request_repaint()))
                .expect("CoreServices::new should reopen test directory"),
        );
        let app2 = OrcaApp::with_core(core2, &ctx2);
        assert_eq!(app2.recent_symbols[0], "XAUUSD");
        assert_eq!(app2.recent_symbols[1], "ETHUSDT_PERP");

        app2.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn help_modal_and_social_lightbox_render_centered_and_close_on_escape() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.show_help_modal = true;

        let help_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            ..Default::default()
        };
        let help_out = ctx.run_ui(help_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        });
        let help_shapes = format!("{:?}", help_out.shapes);
        help_out.drop_without_applying_deltas();
        assert!(help_shapes.contains("Shortcuts & Commands"));
        assert!(help_shapes.contains("Ctrl+K"));

        let esc_help = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_help, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(!app.show_help_modal);

        app.social_lightbox = Some(SocialLightboxState {
            urls: vec![
                "https://example.com/a.jpg".to_string(),
                "https://example.com/b.jpg".to_string(),
            ],
            index: 0,
            author: "Analyst (@macro)".to_string(),
            caption: "Liquidity sweep".to_string(),
            post_url: Some("https://x.com/macro/status/1".to_string()),
        });

        let lb_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(lb_input.clone(), |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        let lb_out = ctx.run_ui(lb_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        });
        let lb_shapes = format!("{:?}", lb_out.shapes);
        lb_out.drop_without_applying_deltas();
        assert!(lb_shapes.contains("Analyst (@macro)"));
        assert!(lb_shapes.contains("1 / 2"));
        assert!(lb_shapes.contains("Open"));

        let right_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(right_input, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert_eq!(app.social_lightbox.as_ref().map(|lb| lb.index), Some(1));

        let esc_lb = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1080.0, 680.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(esc_lb, |ui| {
            app.handle_global_shortcuts(&ctx);
            app.render_shell(ui, &ctx);
        })
        .drop_without_applying_deltas();
        assert!(app.social_lightbox.is_none());

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn light_mode_renders_all_primary_views_at_compact_viewport() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.theme.set_preference(ThemePreference::Light);
        sync_theme_to_egui(&ctx, &app.theme);
        app.chart_panel.set_theme(&app.theme);

        for view in [
            ViewId::Monitor,
            ViewId::Alpha,
            ViewId::Heatmap,
            ViewId::GlobalMap,
            ViewId::News,
            ViewId::Settings,
        ] {
            app.active_view = view;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 680.0),
                )),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| app.render_shell(ui, &ctx));
            assert!(
                !out.shapes.is_empty(),
                "expected non-empty rendered shapes for {view:?} in light mode"
            );
            out.drop_without_applying_deltas();
        }

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn startup_update_gate_auto_downloads_on_available_and_clears_on_up_to_date_or_skip() {
        let (mut app, dir, ctx) = test_app();
        app.auth = Some(AuthProfile {
            name: Some("Tester".to_string()),
            email: Some("tester@example.com".to_string()),
            avatar_url: None,
        });
        app.auth_checked = true;
        app.offline_preview = false;
        app.startup_update_gate = StartupUpdateGate::Checking {
            started_at: Instant::now(),
        };
        app.settings_state.updater.status = UpdaterStatus::Checking;
        assert!(app.is_startup_update_splash_active());
        assert!(app.is_compact_window_mode());

        // Renders startup update splash over login-bg.jpg without terminal bars, and F2 stays blocked.
        let compact = egui::vec2(LOGIN_WINDOW_SIZE[0], LOGIN_WINDOW_SIZE[1]);
        let initial_view = app.active_view;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, compact)),
                events: vec![egui::Event::Key {
                    key: Key::F2,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                app.handle_global_shortcuts(&ctx);
                app.render_shell(ui, &ctx);
            },
        );
        let dbg = format!("{:?}", out.shapes);
        out.drop_without_applying_deltas();
        assert_eq!(app.active_view, initial_view);
        assert!(app.login_bg_tex.is_some());
        assert!(dbg.contains("Checking for updates"));
        assert!(!dbg.contains("WS GATEWAY"));

        // Available update immediately enters Updating and triggers download.
        app.core.emit(CoreEvent::UpdateChecked {
            silent: true,
            result: Ok(UpdateCheckResult::Available(UpdateInfo {
                version: "9.9.9".to_owned(),
                notes: "Release note".to_owned(),
                pub_date: None,
                download_url: "invalid://no-host/orca-setup.exe".to_owned(),
                signature: "sig".to_owned(),
            })),
        });
        app.drain_backend();
        assert_eq!(app.startup_update_gate, StartupUpdateGate::Updating);
        assert_eq!(app.settings_state.updater.status, UpdaterStatus::Downloading);
        assert!(app.is_startup_update_splash_active());

        // UpToDate clears the startup gate and exits compact splash mode for signed-in users.
        app.core.emit(CoreEvent::UpdateChecked {
            silent: true,
            result: Ok(UpdateCheckResult::UpToDate {
                current_version: "3.0.4".to_owned(),
                latest_version: Some("3.0.4".to_owned()),
            }),
        });
        app.drain_backend();
        assert_eq!(app.startup_update_gate, StartupUpdateGate::Done);
        assert!(!app.is_startup_update_splash_active());
        assert!(!app.is_compact_window_mode());

        // Timed-out initial check also clears startup gate automatically.
        app.startup_update_gate = StartupUpdateGate::Checking {
            started_at: Instant::now() - Duration::from_secs(10),
        };
        app.drain_backend();
        assert_eq!(app.startup_update_gate, StartupUpdateGate::Done);

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drain_backend_drains_active_tick_stream_without_duplicates() {
        let (mut app, dir, _ctx) = test_app();
        app.active_symbol = "BTCUSDT_PERP".to_string();

        app.core.ticks().push_batch_with_active(
            vec![MarketTick {
                s: "BTCUSDT_PERP".to_string(),
                p: 95_200.0,
                t: 1_700_000_000_200,
                v: 0.4,
                d: 1,
                live: Some(true),
                ..Default::default()
            }],
            vec![
                MarketTick {
                    s: "BTCUSDT_PERP".to_string(),
                    p: 95_100.0,
                    t: 1_700_000_000_100,
                    v: 0.3,
                    d: -1,
                    live: Some(true),
                    ..Default::default()
                },
                MarketTick {
                    s: "BTCUSDT_PERP".to_string(),
                    p: 95_200.0,
                    t: 1_700_000_000_200,
                    v: 0.4,
                    d: 1,
                    live: Some(true),
                    ..Default::default()
                },
            ],
        );

        app.drain_backend();
        // Two active ticks -> counted once (no duplicate count from latest map).
        assert_eq!(app.tick_msg_count, 2);
        assert_eq!(app.monitor.trade_tape.len(), 2);
        assert_eq!(app.monitor.trade_tape[0].price, 95_200.0);
        assert_eq!(app.monitor.trade_tape[1].price, 95_100.0);
        assert_eq!(app.ticks.get("BTCUSDT_PERP").map(|t| t.p), Some(95_200.0));

        app.core.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }
}
