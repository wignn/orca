use std::sync::{Arc, Mutex};

pub mod ai_credentials;
pub mod auth;
pub mod chart_history;
pub mod db;
pub mod discord_rpc;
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
pub mod us_liquidity;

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
    Error(String),
}

fn push_event(events: &Mutex<Vec<CoreEvent>>, repaint: &(dyn Fn() + Send + Sync), event: CoreEvent) {
    {
        let mut guard = match events.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.push(event);
    }
    repaint();
}

fn map_realtime_event(event: &pia::RealtimeEvent) -> Option<CoreEvent> {
    match event {
        pia::RealtimeEvent::Connected => Some(CoreEvent::RealtimeConnected(true)),
        pia::RealtimeEvent::Disconnected(_) => Some(CoreEvent::RealtimeConnected(false)),
        pia::RealtimeEvent::TickBatch { ticks, .. } if !ticks.is_empty() => {
            Some(CoreEvent::TicksUpdated)
        }
        pia::RealtimeEvent::TickBatch { .. }
        | pia::RealtimeEvent::Orderbook(_)
        | pia::RealtimeEvent::Status(_) => None,
    }
}

/// Unified pure-Rust backend services facade shared by UI shells.
pub struct CoreServices {
    paths: AppPaths,
    runtime: tokio::runtime::Runtime,
    db: Arc<Database>,
    pia: Arc<PiaService>,
    ticks: Arc<TickHub>,
    fallback: Arc<MarketFallback>,
    treasury: Arc<treasury::TreasuryFeed>,
    discord: Arc<discord_rpc::DiscordRpc>,
    events: Arc<Mutex<Vec<CoreEvent>>>,
    repaint: RepaintHook,
}

impl CoreServices {
    /// Initializes TLS, isolated SQLite storage, the Tokio runtime, and all backend services.
    pub fn new(paths: AppPaths, repaint: RepaintHook) -> Result<Self, String> {
        tls::initialize();

        let db = Arc::new(Database::open_isolated(&paths)?);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("orca-core-rt")
            .build()
            .map_err(|e| format!("failed to build tokio runtime: {e}"))?;

        let ticks = Arc::new(TickHub::new(Arc::clone(&repaint)));
        let pia = Arc::new(PiaService::new(Arc::clone(&ticks)));
        let events = Arc::new(Mutex::new(Vec::new()));

        let listener_events = Arc::clone(&events);
        let listener_repaint = Arc::clone(&repaint);
        pia.add_listener(Arc::new(move |realtime_event| {
            if let Some(core_event) = map_realtime_event(realtime_event) {
                push_event(&listener_events, &*listener_repaint, core_event);
            }
        }));

        let fallback = Arc::new(MarketFallback::new());
        let treasury = Arc::new(treasury::TreasuryFeed::new());
        let discord = Arc::new(discord_rpc::DiscordRpc::new());

        Ok(Self {
            paths,
            runtime,
            db,
            pia,
            ticks,
            fallback,
            treasury,
            discord,
            events,
            repaint,
        })
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn runtime(&self) -> &tokio::runtime::Runtime {
        &self.runtime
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

    /// Drains all queued [`CoreEvent`] items in FIFO order.
    pub fn drain_events(&self) -> Vec<CoreEvent> {
        let mut guard = match self.events.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        std::mem::take(&mut *guard)
    }

    /// Enqueues a [`CoreEvent`] and notifies the UI repaint hook.
    pub fn emit(&self, event: CoreEvent) {
        push_event(&self.events, &*self.repaint, event);
    }

    /// Signals all background services (realtime WS, Treasury feed, Discord RPC) to stop cleanly.
    pub fn shutdown(&self) {
        self.pia.shutdown();
        self.treasury.shutdown();
        self.discord.shutdown();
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
            .runtime()
            .block_on(services.fallback().request("ping", serde_json::json!({})))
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

        services.shutdown();
        services.shutdown();
        let _ = std::fs::remove_dir_all(tmp);
    }
}
