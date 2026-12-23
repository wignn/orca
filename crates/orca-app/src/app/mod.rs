mod ai;
mod alpha_actions;
mod alpha_view;
mod auth;
mod backend_events;
mod chart_state;
mod commands;
mod feeds;
mod shell;
#[cfg(test)]
mod tests;
mod views;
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
        AgentTurnContext, AiChartCommand, BarSnapshot, ChartPaneContext,
    },
    ai_credentials,
    alert_delivery::{deliver_alert, AlertDeliveryConfig, AlertNotificationPayload},
    auth::{self as core_auth, AuthProfile},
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
    ChartViewLayout, OrcaChartPanel, AI_DRAWING_GROUP,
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
        AiAgentPanelAction, AiAgentPanelState, AiVisibleChartSummary,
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
    sidebar_news::{render_alpha_news_sidebar, SidebarNewsAction},
    sidebar_watchlist::{render_alpha_watchlist_sidebar, SidebarWatchlistAction},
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
use crate::views::macro_desk::{
    render_macro_desk_view, MacroDeskAction, MacroDeskInputs, MacroDeskState,
};
use crate::views::monitor::{
    logos::OrcaSymbolLogoLoader, models::NewsWireItem, MonitorAction, MonitorState,
};
use crate::views::news::{
    render_news_reader_modal, render_news_view, render_social_lightbox_modal, CachedTranslation,
    NewsReaderAction, NewsReaderState, NewsViewAction, NewsViewState, SocialLightboxAction,
    SocialLightboxState,
};
use crate::views::research::{render_research_view, ResearchAction, ResearchViewState};
use crate::views::settings::{
    effective_news_target_lang, format_download_progress, format_notes_preview,
    render_progress_bar, render_settings_view as render_legacy_settings_matrix, AudioConfig,
    DiscordRpcPrefs, NewsLocalePrefs, SettingsAction, SettingsTelemetry, SettingsViewState,
    UpdaterStatus, AI_AGENT_CONFIG_KEY, AUDIO_CONFIG_KEY, DISCORD_RPC_KEY, NEWS_LOCALE_KEY,
};
use crate::views::symbol_picker::build_instruments;
use crate::views::watchlist_groups::WatchlistGroupsState;
use egui_charts::model::Instrument;
use egui_charts::ui::top_toolbar::components::{SymbolSearchConfig, SymbolSearchDialog};
use egui_charts::widget::SeriesId;
use egui_charts::{
    config::DrawingToolType,
    icons::icons,
    model::{LineStyle, Marker, PriceLine},
    ui::drawing_toolbar::{
        utilities::RemoveMenu, DrawingToolbar, DrawingToolbarAction, MagnetType,
    },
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
    pane_stretches: Vec<f32>,
    bar_spacing: Option<f32>,
    right_offset: Option<f32>,
    show_volume: Option<bool>,
    volume_height_fraction: Option<f32>,
    price_scale_mode: Option<String>,
}

impl Default for AlphaChartPrefs {
    fn default() -> Self {
        Self {
            chart_type: "Candles".to_string(),
            alpha_preset: true,
            dismissed_preset_studies: Vec::new(),
            pane_stretches: Vec::new(),
            bar_spacing: None,
            right_offset: None,
            show_volume: None,
            volume_height_fraction: None,
            price_scale_mode: None,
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
    auth_avatar_tx:
        tokio::sync::mpsc::UnboundedSender<crate::views::monitor::thumbs::ThumbFetchOutcome>,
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
    logo_loader_offline: Arc<AtomicBool>,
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
    alpha_drawing_toolbar: DrawingToolbar,
    alpha_glyph_ui: crate::views::alpha::drawing_rail::GlyphPickerUiState,
    alpha_sidebar: Option<SidebarTab>,
    alpha_bottom_panel: Option<BottomTab>,
    alpha_watchlist_filter: String,
    alpha_study_catalog: Vec<String>,
    alpha_study_filter: String,
    alpha_loaded_drawings: std::collections::HashSet<String>,
    alpha_last_ind_fingerprint: String,
    alpha_last_layout_fingerprint: String,
    alpha_last_ind_check: Instant,
    alpha_last_candle_cache_save: Instant,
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
    macro_desk: MacroDeskState,
    econ_desk: crate::views::econ::EconDeskState,
    global_map: GlobalMapState,
    map_tile_tx: std::sync::mpsc::Sender<(MapTileKey, Option<egui::ColorImage>)>,
    map_tile_rx: std::sync::mpsc::Receiver<(MapTileKey, Option<egui::ColorImage>)>,
    research_view: ResearchViewState,
    research_req_seq: u64,
    show_inspector: bool,
    inspector_state: InspectorState,
    alpha_news_show_social: bool,
    alpha_news_symbol_only: bool,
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
        let logo_loader_offline = Arc::new(AtomicBool::new(false));
        ctx.loaders()
            .texture
            .lock()
            .retain(|loader| loader.id() != OrcaSymbolLogoLoader::LOADER_ID);
        ctx.add_texture_loader(Arc::new(OrcaSymbolLogoLoader::new(
            core.paths().app_data_dir().to_path_buf(),
            Some(Arc::clone(&core)),
            Some(Arc::clone(&repaint)),
            Arc::clone(&logo_loader_offline),
        )));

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
        let initial_summary = match core.db().load_candle_cache(&initial_symbol, &initial_tf) {
            Ok(Some(cached)) if !cached.bars.is_empty() => {
                chart_panel.set_bars(&cached.bars);
                format!(
                    "{initial_symbol} ({initial_tf}) · {} bars [CACHED]",
                    chart_panel.bars().len()
                )
            }
            _ => {
                chart_panel.load_sample_bars();
                format!(
                    "{initial_symbol} ({initial_tf}) · {} bars [SAMPLE]",
                    chart_panel.bars().len()
                )
            }
        };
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
        let alpha_prefs = core
            .db()
            .get_setting(ALPHA_CHART_PREFS_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<AlphaChartPrefs>(&s).ok())
            .unwrap_or_default();
        let initial_stored_indicators = core
            .db()
            .load_symbol_indicators(&initial_symbol)
            .unwrap_or_default();
        let primary_layout_template = ChartViewLayout {
            chart_type: alpha_prefs.chart_type.clone(),
            alpha_preset: alpha_prefs.alpha_preset,
            dismissed_preset_studies: alpha_prefs.dismissed_preset_studies.clone(),
            studies: initial_stored_indicators,
            pane_stretches: alpha_prefs.pane_stretches.clone(),
            bar_spacing: alpha_prefs.bar_spacing,
            right_offset: alpha_prefs.right_offset,
            show_volume: alpha_prefs.show_volume,
            volume_height_fraction: alpha_prefs.volume_height_fraction,
            price_scale_mode: alpha_prefs.price_scale_mode.clone(),
        };
        let split_prefs = SplitLayoutPrefs::load_from_db(core.db());
        let mut alpha_split = AlphaSplitState::from_prefs(
            split_prefs,
            &initial_symbol,
            &theme,
            None,
            Some(&primary_layout_template),
        );
        alpha_split.hydrate_from_candle_cache(core.db(), false);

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

        chart_panel.apply_view_layout(&primary_layout_template, false);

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
            logo_loader_offline,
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
            alpha_drawing_toolbar: build_alpha_drawing_toolbar(),
            alpha_glyph_ui: crate::views::alpha::drawing_rail::GlyphPickerUiState::default(),
            alpha_sidebar: None,
            alpha_bottom_panel: None,
            alpha_watchlist_filter: String::new(),
            alpha_study_catalog: OrcaChartPanel::available_studies(),
            alpha_study_filter: String::new(),
            alpha_loaded_drawings: std::collections::HashSet::new(),
            alpha_last_ind_fingerprint: String::new(),
            alpha_last_layout_fingerprint: String::new(),
            alpha_last_ind_check: Instant::now(),
            alpha_last_candle_cache_save: Instant::now(),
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
            macro_desk: MacroDeskState::default(),
            econ_desk: Default::default(),
            global_map: GlobalMapState::default(),
            map_tile_tx,
            map_tile_rx,
            research_view: ResearchViewState::default(),
            research_req_seq: 0,
            show_inspector: false,
            inspector_state: InspectorState::default(),
            alpha_news_show_social: false,
            alpha_news_symbol_only: false,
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
        app.macro_desk.hydrate_from_db(app.core.db(), &app.symbols);
        app.chart_panel
            .apply_view_layout(&primary_layout_template, false);
        app.alpha_last_ind_fingerprint = app
            .chart_panel
            .indicators_fingerprint(&app.alpha_script_series);
        app.alpha_last_layout_fingerprint = app.current_alpha_layout_fingerprint();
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

    pub(super) fn set_active_view(&mut self, view: ViewId) {
        if self.active_view != view {
            self.play_click_sound();
            if self.active_view == ViewId::Alpha {
                self.flush_alpha_state();
                self.stop_alpha_replay();
                self.chart_panel.set_alpha_workspace(false);
            }
            self.active_view = view;
            if view == ViewId::Alpha && self.auth.is_some() && !self.offline_preview {
                let pending = self.alpha_split.visible_unloaded_fetch_requests();
                if !pending.is_empty() {
                    self.spawn_split_fetches(pending);
                }
            }
            if view == ViewId::Macro {
                self.macro_desk
                    .hydrate_from_db(self.core.db(), &self.symbols);
                if self.auth.is_some() && !self.offline_preview && !cfg!(test) {
                    self.spawn_macro_desk_fetches(false);
                    if self.monitor.calendar.is_empty() {
                        self.monitor
                            .poll_timers
                            .mark_calendar_dispatched(Instant::now());
                        self.spawn_calendar_fetch();
                    }
                }
            }
            if view == ViewId::News && self.auth.is_some() {
                if self.monitor.news.is_empty() && !self.monitor.news_syncing {
                    self.monitor.news_syncing = true;
                    self.monitor
                        .poll_timers
                        .mark_news_dispatched(Instant::now());
                    self.spawn_news_fetch();
                }
                if self.monitor.social_posts.is_empty() && !self.monitor.social_syncing {
                    self.monitor.social_syncing = true;
                    self.monitor
                        .poll_timers
                        .mark_social_dispatched(Instant::now());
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

    pub(super) fn set_cmd_hint(&mut self, hint: impl Into<String>) {
        self.cmd_hint = Some(hint.into());
        self.cmd_hint_until = Some(Instant::now() + Duration::from_millis(2500));
    }

    pub(super) fn clear_cmd_hint(&mut self) {
        self.cmd_hint = None;
        self.cmd_hint_until = None;
    }

    pub(super) fn push_log_warn(&self, msg: &str) {
        eprintln!("[ORCA WARN] {msg}");
    }

    pub(super) fn apply_theme_and_persist(&mut self, ctx: &egui::Context) {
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
        if self.ws_connected
            && matches!(
                self.active_view,
                ViewId::Monitor | ViewId::Alpha | ViewId::Macro
            )
        {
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

fn build_alpha_drawing_toolbar() -> DrawingToolbar {
    use egui_charts::drawings::ToolAvailability;
    use egui_charts::ui::Control;

    let mut toolbar = DrawingToolbar::new();
    toolbar.set_control_visible(Control::Trading, false);
    toolbar.set_control_visible(Control::Templates, false);
    let mut hidden = ToolAvailability::default();
    hidden.visible = false;
    hidden.enabled = false;
    for tool in [
        DrawingToolType::Tweet,
        DrawingToolType::Idea,
        DrawingToolType::Image,
    ] {
        toolbar.registry.set_availability(tool, hidden);
    }
    toolbar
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
