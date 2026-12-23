use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub mod ai_agent;
pub mod ai_credentials;
pub mod alert_delivery;
pub mod audio;
pub mod auth;
pub mod chart_history;
pub mod daily_change;
pub mod db;
pub mod discord_rpc;
pub mod econ;
pub mod econ_store;
pub mod ffmpeg;
pub mod flights;
pub mod footprint;
pub mod maritime;
pub mod market_fallback;
pub mod market_ipc;
pub mod news_reader;
pub mod paths;
pub mod pia;
pub mod piascript;
pub mod private_analytics;
pub mod sentiment;
pub mod tls;
pub mod treasury;
pub mod updater;
pub mod us_liquidity;
pub mod ytdlp;

pub use auth::AuthProfile;
pub use db::Database;
pub use market_fallback::MarketFallback;
pub use market_ipc::TickHub;
pub use paths::AppPaths;
pub use pia::PiaService;

/// Repaint hook invoked whenever background core state changes require a UI frame.
pub type RepaintHook = Arc<dyn Fn() + Send + Sync>;

/// High-level events pushed from [`CoreServices`] to the frontend shell.
#[derive(Debug, Clone, PartialEq)]
pub enum CoreEvent {
    AuthChanged(Option<AuthProfile>),
    RealtimeConnected(bool),
    TicksUpdated,
    CandlesLoaded {
        symbol: String,
        timeframe: String,
        bars: Vec<serde_json::Value>,
        source: String,
    },
    SymbolsLoaded(Vec<String>),
    PricesLoaded(serde_json::Value),
    OrderbookLoaded {
        symbol: String,
        payload: serde_json::Value,
    },
    NewsLoaded(serde_json::Value),
    SocialPostsLoaded(serde_json::Value),
    CalendarLoaded(serde_json::Value),
    UsLiquidityLoaded(serde_json::Value),
    FearGreedLoaded(serde_json::Value),
    TreasuryLoaded(crate::treasury::TreasuryQuote),
    MaritimeLoaded(Result<serde_json::Value, String>),
    FlightsLoaded(Result<serde_json::Value, String>),
    FootprintLoaded {
        symbol: String,
        resolution: String,
        payload: serde_json::Value,
    },
    DailyChangeLoaded {
        symbol: String,
        baseline_close: Option<f64>,
        spark_closes: Vec<f64>,
        ok: bool,
    },
    MediaRuntimeReady {
        ffmpeg: Option<std::path::PathBuf>,
        ffplay: Option<std::path::PathBuf>,
        ytdlp: Option<std::path::PathBuf>,
        error: Option<String>,
    },
    LocaleDetected(crate::news_reader::DetectedLocale),
    NewsArticleFetched {
        article_id: String,
        result: Result<crate::news_reader::FetchedArticle, String>,
    },
    NewsArticleTranslated {
        article_id: String,
        target_lang: String,
        title: Result<crate::news_reader::TranslateResponse, String>,
        body: Result<crate::news_reader::TranslateResponse, String>,
    },
    DiscordStatusUpdated(crate::discord_rpc::DiscordRpcStatus),
    AiConnectionTested {
        ok: bool,
        latency_ms: u64,
        message: String,
    },
    AiAgentProgress {
        run_id: u64,
        status: String,
        calls: Vec<crate::ai_agent::AgentToolCallTrace>,
    },
    AiAgentChartCommand {
        run_id: u64,
        slot: Option<usize>,
        command: crate::ai_agent::AiChartCommand,
    },
    AiAgentCompleted {
        run_id: u64,
        content: String,
        thought: Option<String>,
        calls: Vec<crate::ai_agent::AgentToolCallTrace>,
    },
    AiAgentFailed {
        run_id: u64,
        error: String,
    },
    ResearchLoaded {
        request_key: String,
        result: Result<serde_json::Value, String>,
    },
    UpdateChecked {
        silent: bool,
        result: Result<crate::updater::UpdateCheckResult, String>,
    },
    UpdateDownloadProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    UpdateDownloadFinished(Result<std::path::PathBuf, String>),
    AlertDeliveryFinished {
        summary: String,
        ok: bool,
    },
    EconUpdated(econ::EconEvent),
    EconSeriesUpdated {
        request: u64,
        event: econ::EconEvent,
    },
    Error(String),
}

fn push_event(
    events: &Mutex<Vec<CoreEvent>>,
    repaint: &(dyn Fn() + Send + Sync),
    event: CoreEvent,
) {
    {
        let mut guard = match events.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.push(event);
    }
    repaint();
}

/// Cloneable handle for pushing [`CoreEvent`] items without owning [`CoreServices`] or its Tokio runtime.
#[derive(Clone)]
pub struct EventSink {
    events: Arc<Mutex<Vec<CoreEvent>>>,
    repaint: RepaintHook,
}

impl EventSink {
    fn new(repaint: RepaintHook) -> Self {
        Self {
            events: Arc::new(Mutex::new(Vec::new())),
            repaint,
        }
    }

    /// Enqueues a [`CoreEvent`] and notifies the UI repaint hook.
    pub fn emit(&self, event: CoreEvent) {
        push_event(&self.events, &*self.repaint, event);
    }

    /// Drains all queued [`CoreEvent`] items in FIFO order.
    pub fn drain(&self) -> Vec<CoreEvent> {
        let mut guard = match self.events.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        std::mem::take(&mut *guard)
    }
}

fn map_realtime_event(event: &pia::RealtimeEvent) -> Option<CoreEvent> {
    match event {
        pia::RealtimeEvent::Connected => Some(CoreEvent::RealtimeConnected(true)),
        pia::RealtimeEvent::Disconnected(_) => Some(CoreEvent::RealtimeConnected(false)),
        pia::RealtimeEvent::TickBatch { ticks, .. } if !ticks.is_empty() => {
            Some(CoreEvent::TicksUpdated)
        }
        pia::RealtimeEvent::Orderbook(payload) => {
            let symbol = payload
                .get("symbol")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)?;
            Some(CoreEvent::OrderbookLoaded {
                symbol,
                payload: payload.clone(),
            })
        }
        pia::RealtimeEvent::TickBatch { .. } | pia::RealtimeEvent::Status(_) => None,
    }
}

/// Unified pure-Rust backend services facade shared by UI shells.
pub struct CoreServices {
    paths: AppPaths,
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
    runtime_handle: tokio::runtime::Handle,
    cancel: Arc<AtomicBool>,
    db: Arc<Database>,
    pia: Arc<PiaService>,
    ticks: Arc<TickHub>,
    fallback: Arc<MarketFallback>,
    treasury: Arc<treasury::TreasuryFeed>,
    discord: Arc<discord_rpc::DiscordRpc>,
    econ: Arc<econ::EconService>,
    events: EventSink,
}

impl CoreServices {
    /// Initializes TLS, isolated SQLite storage, the Tokio runtime, and all backend services.
    pub fn new(paths: AppPaths, repaint: RepaintHook) -> Result<Self, String> {
        tls::initialize();

        let db = if std::env::var("ORCA_DB_TAKEOVER").as_deref() == Ok("1") {
            Arc::new(Database::takeover_legacy_with_backup(&paths)?)
        } else {
            Arc::new(Database::open_isolated(&paths)?)
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("orca-core-rt")
            .build()
            .map_err(|e| format!("failed to build tokio runtime: {e}"))?;
        let runtime_handle = runtime.handle().clone();

        let ticks = Arc::new(TickHub::new(Arc::clone(&repaint)));
        let pia = Arc::new(PiaService::new(Arc::clone(&ticks)));
        let events = EventSink::new(repaint);
        let cancel = Arc::new(AtomicBool::new(false));

        let listener_sink = events.clone();
        pia.add_listener(Arc::new(move |realtime_event| {
            if let Some(core_event) = map_realtime_event(realtime_event) {
                listener_sink.emit(core_event);
            }
        }));

        let fallback = Arc::new(MarketFallback::new());
        let treasury = Arc::new(treasury::TreasuryFeed::new());
        let discord = Arc::new(discord_rpc::DiscordRpc::new());
        let econ = Arc::new(econ::EconService::new(Arc::clone(&db), &paths));

        Ok(Self {
            paths,
            runtime: Mutex::new(Some(runtime)),
            runtime_handle,
            cancel,
            db,
            pia,
            ticks,
            fallback,
            treasury,
            discord,
            econ,
            events,
        })
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime_handle.clone()
    }

    pub fn event_sink(&self) -> EventSink {
        self.events.clone()
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Spawns an asynchronous task on the core runtime if it has not been shut down.
    pub fn spawn<F>(&self, future: F) -> Option<tokio::task::JoinHandle<F::Output>>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        if self.is_cancelled() {
            return None;
        }
        let guard = match self.runtime.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.as_ref().map(|rt| rt.spawn(future))
    }

    /// Spawns a blocking task on the core runtime if it has not been shut down.
    pub fn spawn_blocking<F, R>(&self, func: F) -> Option<tokio::task::JoinHandle<R>>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        if self.is_cancelled() {
            return None;
        }
        let guard = match self.runtime.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.as_ref().map(|rt| rt.spawn_blocking(func))
    }

    /// Runs a future to completion on the core runtime if it has not been shut down.
    pub fn block_on<F: Future>(&self, future: F) -> Result<F::Output, String> {
        if self.is_cancelled() {
            return Err("CoreServices is shut down".into());
        }
        {
            let guard = match self.runtime.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if guard.is_none() {
                return Err("CoreServices runtime is shut down".into());
            }
        }
        Ok(self.runtime_handle.block_on(future))
    }

    pub fn db(&self) -> &Arc<Database> {
        &self.db
    }

    pub fn pia(&self) -> &Arc<PiaService> {
        &self.pia
    }

    pub fn ticks(&self) -> &Arc<TickHub> {
        &self.ticks
    }

    pub fn fallback(&self) -> &Arc<MarketFallback> {
        &self.fallback
    }

    pub fn treasury(&self) -> &Arc<treasury::TreasuryFeed> {
        &self.treasury
    }

    pub fn discord(&self) -> &Arc<discord_rpc::DiscordRpc> {
        &self.discord
    }

    pub fn econ(&self) -> &Arc<econ::EconService> {
        &self.econ
    }

    /// Drains all queued [`CoreEvent`] items in FIFO order.
    pub fn drain_events(&self) -> Vec<CoreEvent> {
        self.events.drain()
    }

    /// Enqueues a [`CoreEvent`] and notifies the UI repaint hook.
    pub fn emit(&self, event: CoreEvent) {
        self.events.emit(event);
    }

    /// Signals cancellation to background tasks, stops all services, and tears down the runtime cleanly.
    pub fn shutdown(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.pia.shutdown();
        self.treasury.shutdown();
        self.discord.shutdown();
        self.econ.shutdown();

        let runtime = {
            let mut guard = match self.runtime.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.take()
        };
        if let Some(rt) = runtime {
            if tokio::runtime::Handle::try_current().is_ok() {
                rt.shutdown_background();
            } else {
                rt.shutdown_timeout(Duration::from_millis(500));
            }
        }
    }
}

impl Drop for CoreServices {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn core_services_initializes_emits_drains_and_shuts_down_cleanly() {
        let tmp = std::env::temp_dir().join(format!("orca-core-test-{}", uuid::Uuid::new_v4()));
        let paths = paths::AppPaths::from_data_dir(tmp.clone());
        let repaints = Arc::new(AtomicUsize::new(0));
        let r = repaints.clone();
        let services = CoreServices::new(
            paths,
            Arc::new(move || {
                r.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .expect("CoreServices::new should succeed");
        services.emit(CoreEvent::RealtimeConnected(true));
        let events = services.drain_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0], CoreEvent::RealtimeConnected(true));
        assert!(services.drain_events().is_empty());
        assert!(repaints.load(Ordering::SeqCst) >= 1);
        services.shutdown();
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn core_services_wires_tick_hub_db_fallback_and_realtime_event_mapping() {
        let tmp = std::env::temp_dir().join(format!("orca-core-test-{}", uuid::Uuid::new_v4()));
        let paths = paths::AppPaths::from_data_dir(tmp.clone());
        let repaints = Arc::new(AtomicUsize::new(0));
        let r = repaints.clone();
        let services = CoreServices::new(
            paths,
            Arc::new(move || {
                r.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .expect("CoreServices::new should succeed");

        // TickHub shares the repaint callback and is linked to PiaService.
        assert!(Arc::ptr_eq(services.ticks(), services.pia().tick_hub()));
        services.ticks().push(market_ipc::MarketTick {
            s: "BTCUSDT_PERP".into(),
            p: 95_000.0,
            t: 1_700_000_000_000,
            v: 1.0,
            d: 1,
            ..Default::default()
        });
        assert!(repaints.load(Ordering::SeqCst) >= 1);
        let drained_ticks = services.ticks().drain();
        assert_eq!(drained_ticks.len(), 1);
        assert_eq!(drained_ticks[0].s, "BTCUSDT_PERP");

        // Database is initialized with migrations and MarketFallback responds on runtime.
        assert!(services.db().schema_version().unwrap() >= 5);
        let ping = services
            .block_on(services.fallback().request("ping", serde_json::json!({})))
            .expect("core runtime should be active")
            .expect("fallback ping should succeed");
        assert_eq!(ping["status"], "ready");

        // Realtime event mapping covers connect, disconnect, and non-empty tick batches.
        assert_eq!(
            map_realtime_event(&pia::RealtimeEvent::Connected),
            Some(CoreEvent::RealtimeConnected(true))
        );
        assert_eq!(
            map_realtime_event(&pia::RealtimeEvent::Disconnected(Some("closed".into()))),
            Some(CoreEvent::RealtimeConnected(false))
        );
        assert_eq!(
            map_realtime_event(&pia::RealtimeEvent::TickBatch {
                ticks: vec![market_ipc::MarketTick::default()],
                active_ticks: vec![],
                other_events: vec![],
            }),
            Some(CoreEvent::TicksUpdated)
        );
        assert_eq!(
            map_realtime_event(&pia::RealtimeEvent::TickBatch {
                ticks: vec![],
                active_ticks: vec![],
                other_events: vec![serde_json::json!({"event": "news.flash"})],
            }),
            None
        );
        let ob_payload = serde_json::json!({"symbol": "BTCUSDT_PERP", "bids": []});
        assert_eq!(
            map_realtime_event(&pia::RealtimeEvent::Orderbook(ob_payload.clone())),
            Some(CoreEvent::OrderbookLoaded {
                symbol: "BTCUSDT_PERP".into(),
                payload: ob_payload.clone(),
            })
        );
        assert_eq!(
            map_realtime_event(&pia::RealtimeEvent::Orderbook(
                serde_json::json!({"bids": []})
            )),
            None
        );

        let f1_events = vec![
            CoreEvent::PricesLoaded(serde_json::json!({"items": []})),
            CoreEvent::OrderbookLoaded {
                symbol: "BTCUSDT_PERP".into(),
                payload: ob_payload,
            },
            CoreEvent::NewsLoaded(serde_json::json!({"items": []})),
            CoreEvent::CalendarLoaded(serde_json::json!({"items": []})),
            CoreEvent::UsLiquidityLoaded(serde_json::json!({"net_liquidity": 6.1})),
            CoreEvent::FearGreedLoaded(serde_json::json!({"score": 55})),
            CoreEvent::TreasuryLoaded(treasury::TreasuryQuote::default()),
        ];
        for ev in &f1_events {
            services.emit(ev.clone());
        }
        assert_eq!(services.drain_events(), f1_events);

        services.shutdown();
        services.shutdown();
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn core_services_shutdown_cancels_spawned_tasks_and_drops_cleanly_without_deadlock() {
        let tmp = std::env::temp_dir().join(format!("orca-core-test-{}", uuid::Uuid::new_v4()));
        let paths = paths::AppPaths::from_data_dir(tmp.clone());
        let services =
            Arc::new(CoreServices::new(paths, Arc::new(|| {})).expect("CoreServices::new"));

        let sink = services.event_sink();
        let cancel = services.cancel_flag();
        let weak = Arc::downgrade(&services);
        let task_started = Arc::new(AtomicBool::new(false));
        let task_started_bg = Arc::clone(&task_started);

        let blocking_sink = sink.clone();
        let blocking_cancel = Arc::clone(&cancel);
        services
            .spawn_blocking(move || {
                task_started_bg.store(true, Ordering::SeqCst);
                while !blocking_cancel.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                blocking_sink.emit(CoreEvent::Error("blocking task cancelled".into()));
            })
            .expect("blocking task should spawn");

        let async_cancel = Arc::clone(&cancel);
        let async_weak = weak.clone();
        services
            .spawn(async move {
                while !async_cancel.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                // Confirm Weak does not keep strong CoreServices alive inside runtime tasks.
                let _ = async_weak.strong_count();
            })
            .expect("async task should spawn");

        assert_eq!(Arc::strong_count(&services), 1);

        let wait_start = std::time::Instant::now();
        while !task_started.load(Ordering::SeqCst) {
            assert!(
                wait_start.elapsed() < Duration::from_secs(2),
                "blocking task did not start in time"
            );
            std::thread::sleep(Duration::from_millis(5));
        }

        let shutdown_started = std::time::Instant::now();
        services.shutdown();
        let shutdown_elapsed = shutdown_started.elapsed();
        assert!(
            shutdown_elapsed < Duration::from_millis(500),
            "shutdown took {shutdown_elapsed:?}, expected < 500ms"
        );
        assert!(services.is_cancelled());
        assert!(services.spawn(async {}).is_none());
        assert!(services.spawn_blocking(|| {}).is_none());

        let events = sink.drain();
        assert!(events.iter().any(|ev| matches!(
            ev,
            CoreEvent::Error(msg) if msg == "blocking task cancelled"
        )));

        drop(services);
        assert_eq!(weak.strong_count(), 0);
        let _ = std::fs::remove_dir_all(tmp);
    }
}
