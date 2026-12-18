use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{broadcast, mpsc, watch, Notify};

use crate::market_ipc::{market_tick_from_json, MarketTick, TickHub};

const MAX_ACTIVE_TICKS_PER_FRAME: usize = 80;
const MAX_OTHER_EVENTS_PER_BATCH: usize = 32;
const REALTIME_COALESCE_INTERVAL: Duration = Duration::from_millis(16);
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(15);
const STREAM_IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(5);
const RECONNECT_MIN_DELAY_MS: u64 = 350;
const RECONNECT_MAX_DELAY_MS: u64 = 5_000;
const DEFAULT_REALTIME_SYMBOLS: [&str; 6] = [
    "BTCUSDT_PERP",
    "ETHUSDT_PERP",
    "SOLUSDT_PERP",
    "XAUUSD",
    "FH_NAS100",
    "EURUSD",
];

type CachedPiaClient = (u64, String, String, String, Arc<pia_sdk::PiaClient>);
static PIA_CLIENT_CACHE: LazyLock<Mutex<Option<CachedPiaClient>>> =
    LazyLock::new(|| Mutex::new(None));
static PIA_OVERRIDE_CLIENT_CACHE: LazyLock<Mutex<Option<CachedPiaClient>>> =
    LazyLock::new(|| Mutex::new(None));

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn build_pia_client(
    token: Option<&str>,
    base_url: &str,
    ws_url: &str,
) -> Result<Arc<pia_sdk::PiaClient>, String> {
    crate::tls::initialize();
    let mut builder = pia_sdk::PiaClient::builder()
        .base_url(base_url.to_string())
        .ws_url(ws_url.to_string());
    if let Some(key) = token.filter(|s| !s.is_empty()) {
        builder = builder.api_key(key.to_string());
    }
    Ok(Arc::new(builder.build().map_err(|e| e.to_string())?))
}

/// Returns the cached `pia-sdk` client for the currently stored credentials, refreshing whenever
/// [`crate::auth::credentials_epoch`] advances.
pub fn get_pia_client() -> Result<Arc<pia_sdk::PiaClient>, String> {
    crate::tls::initialize();
    let epoch = crate::auth::credentials_epoch();
    let (token, base_url, ws_url) = crate::auth::resolve_credentials();
    if token.is_empty() {
        return Err("Sign in to ORCA Enterprise first".into());
    }
    {
        let guard = lock_or_recover(&PIA_CLIENT_CACHE);
        if let Some((cached_epoch, cached_token, cached_base, cached_ws, client)) = guard.as_ref()
        {
            if *cached_epoch == epoch
                && cached_token == &token
                && cached_base == &base_url
                && cached_ws == &ws_url
            {
                return Ok(client.clone());
            }
        }
    }
    let client = build_pia_client(Some(&token), &base_url, &ws_url)?;
    *lock_or_recover(&PIA_CLIENT_CACHE) = Some((epoch, token, base_url, ws_url, client.clone()));
    Ok(client)
}

/// Returns a cached `pia-sdk` client applying optional token and base URL overrides, invalidated
/// whenever [`crate::auth::credentials_epoch`] advances.
pub fn get_pia_client_with_overrides(
    token_override: Option<&str>,
    base_url_override: Option<&str>,
) -> Result<Arc<pia_sdk::PiaClient>, String> {
    crate::tls::initialize();
    let clean_key = token_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let clean_url = base_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if clean_key.is_none() && clean_url.is_none() {
        return get_pia_client();
    }

    let epoch = crate::auth::credentials_epoch();
    let (default_token, default_base, default_ws) = crate::auth::resolve_credentials();
    let effective_key = clean_key.unwrap_or(default_token);
    let effective_url = clean_url.unwrap_or(default_base);

    {
        let guard = lock_or_recover(&PIA_CLIENT_CACHE);
        if let Some((cached_epoch, cached_token, cached_base, cached_ws, client)) = guard.as_ref()
        {
            if *cached_epoch == epoch
                && cached_token == &effective_key
                && cached_base == &effective_url
                && cached_ws == &default_ws
            {
                return Ok(client.clone());
            }
        }
    }
    {
        let guard = lock_or_recover(&PIA_OVERRIDE_CLIENT_CACHE);
        if let Some((cached_epoch, cached_key, cached_url, cached_ws, client)) = guard.as_ref() {
            if *cached_epoch == epoch
                && cached_key == &effective_key
                && cached_url == &effective_url
                && cached_ws == &default_ws
            {
                return Ok(client.clone());
            }
        }
    }

    let client = build_pia_client(
        (!effective_key.is_empty()).then_some(effective_key.as_str()),
        &effective_url,
        &default_ws,
    )?;
    *lock_or_recover(&PIA_OVERRIDE_CLIENT_CACHE) = Some((
        epoch,
        effective_key,
        effective_url,
        default_ws,
        client.clone(),
    ));
    Ok(client)
}

/// Events emitted by [`PiaService`]'s realtime WebSocket worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RealtimeEvent {
    Connected,
    Disconnected(Option<String>),
    TickBatch {
        ticks: Vec<MarketTick>,
        active_ticks: Vec<serde_json::Value>,
        other_events: Vec<serde_json::Value>,
    },
    Orderbook(serde_json::Value),
    Status(serde_json::Value),
}

/// Callback invoked on every [`RealtimeEvent`] emitted by [`PiaService`].
pub type RealtimeListener = Arc<dyn Fn(&RealtimeEvent) + Send + Sync>;

#[derive(Debug, Clone)]
enum SubCommand {
    Subscribe {
        symbols: Vec<String>,
        scope: Option<String>,
        set_active: Option<bool>,
    },
    Unsubscribe {
        symbols: Vec<String>,
        scope: Option<String>,
    },
}

fn normalize_sub_symbol(symbol: &str) -> Option<String> {
    let clean = symbol.trim().to_ascii_uppercase();
    (!clean.is_empty()).then_some(clean)
}

fn same_norm_symbol(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let mut chars_a = a.chars().filter(|c| !matches!(c, '/' | '\\' | '-' | '_'));
    let mut chars_b = b.chars().filter(|c| !matches!(c, '/' | '\\' | '-' | '_'));
    loop {
        match (chars_a.next(), chars_b.next()) {
            (Some(ca), Some(cb)) if ca.eq_ignore_ascii_case(&cb) => continue,
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// Tracks active symbol, scoped watchlists, alpha reference counts, and bounded orderbook channels.
#[derive(Debug, Default)]
pub struct SubscriptionTracker {
    active_symbol: Option<String>,
    core_symbols: HashSet<String>,
    scoped_symbols: HashMap<String, HashSet<String>>,
    ref_counts: HashMap<String, usize>,
    wire_orderbooks: HashSet<String>,
}

impl SubscriptionTracker {
    pub fn new(initial_symbols: Vec<String>) -> Self {
        let mut tracker = Self::default();
        let clean: Vec<String> = initial_symbols
            .iter()
            .filter_map(|s| normalize_sub_symbol(s))
            .collect();
        if let Some(first) = clean.first() {
            tracker.active_symbol = Some(first.clone());
        }
        for sym in clean {
            tracker.core_symbols.insert(sym);
        }
        tracker
    }

    fn orderbook_channel_for(symbol: &str) -> Option<String> {
        if symbol.ends_with("USDT")
            || symbol.ends_with("USDT_SPOT")
            || symbol.ends_with("USDT_PERP")
        {
            Some(format!("orderbook:{symbol}"))
        } else {
            None
        }
    }

    pub fn desired_symbols(&self) -> HashSet<String> {
        let mut desired: HashSet<String> = self.core_symbols.iter().cloned().collect();
        if let Some(active) = &self.active_symbol {
            desired.insert(active.clone());
        }
        for group in self.scoped_symbols.values() {
            for sym in group {
                desired.insert(sym.clone());
            }
        }
        for (sym, count) in &self.ref_counts {
            if *count > 0 {
                desired.insert(sym.clone());
            }
        }
        desired
    }

    fn needs_reset_for(&self, _desired: &HashSet<String>) -> bool {
        self.wire_orderbooks.len() >= 3
    }

    fn is_heatmap_scope(scope: Option<&str>) -> bool {
        matches!(scope, Some("monitor_heatmap" | "alpha_heatmap"))
    }

    pub fn apply_subscribe(
        &mut self,
        symbols: Vec<String>,
        scope: Option<String>,
        set_active: Option<bool>,
    ) -> (Vec<String>, Option<String>, bool) {
        let clean: Vec<String> = symbols
            .iter()
            .filter_map(|s| normalize_sub_symbol(s))
            .collect();
        let make_active = set_active.unwrap_or_else(|| scope.is_none() && clean.len() == 1);
        let skip_symbol_sub = Self::is_heatmap_scope(scope.as_deref());

        if !skip_symbol_sub {
            if let Some(scope_name) = scope {
                if scope_name == "alpha_ref" {
                    let mut seen = HashSet::new();
                    for sym in &clean {
                        if seen.insert(sym.clone()) {
                            *self.ref_counts.entry(sym.clone()).or_insert(0) += 1;
                        }
                    }
                } else if clean.is_empty() {
                    self.scoped_symbols.remove(&scope_name);
                } else {
                    self.scoped_symbols
                        .insert(scope_name, clean.iter().cloned().collect());
                }
                if set_active == Some(true) {
                    if let Some(first) = clean.first() {
                        self.active_symbol = Some(first.clone());
                    }
                }
            } else if make_active {
                if let Some(first) = clean.first() {
                    self.active_symbol = Some(first.clone());
                }
            } else {
                if self.active_symbol.is_none() {
                    if let Some(first) = clean.first() {
                        self.active_symbol = Some(first.clone());
                    }
                }
                for sym in &clean {
                    self.core_symbols.insert(sym.clone());
                }
            }
        }

        let desired = self.desired_symbols();
        // Wildcard `"market_data"` already streams every market tick without
        // hitting per-symbol plan limits (`tv_symbols_max`).
        let delta: Vec<String> = Vec::new();

        let new_ob = self
            .active_symbol
            .as_deref()
            .and_then(Self::orderbook_channel_for)
            .filter(|channel| self.wire_orderbooks.insert(channel.clone()));

        let needs_reset = self.needs_reset_for(&desired);
        (delta, new_ob, needs_reset)
    }

    pub fn apply_unsubscribe(&mut self, symbols: Vec<String>, scope: Option<String>) -> bool {
        let clean: Vec<String> = symbols
            .iter()
            .filter_map(|s| normalize_sub_symbol(s))
            .collect();
        match scope.as_deref() {
            Some("alpha_ref") => {
                let mut seen = HashSet::new();
                for sym in clean {
                    if !seen.insert(sym.clone()) {
                        continue;
                    }
                    if let Some(count) = self.ref_counts.get_mut(&sym) {
                        if *count <= 1 {
                            self.ref_counts.remove(&sym);
                        } else {
                            *count -= 1;
                        }
                    }
                }
            }
            Some(scope_name) => {
                if clean.is_empty() {
                    self.scoped_symbols.remove(scope_name);
                } else if let Some(group) = self.scoped_symbols.get_mut(scope_name) {
                    for sym in clean {
                        group.remove(&sym);
                    }
                    if group.is_empty() {
                        self.scoped_symbols.remove(scope_name);
                    }
                }
            }
            None => {
                for sym in clean {
                    self.core_symbols.remove(&sym);
                }
            }
        }
        let desired = self.desired_symbols();
        self.needs_reset_for(&desired)
    }

    fn apply_command(&mut self, cmd: SubCommand) -> (Vec<String>, Option<String>, bool) {
        match cmd {
            SubCommand::Subscribe {
                symbols,
                scope,
                set_active,
            } => self.apply_subscribe(symbols, scope, set_active),
            SubCommand::Unsubscribe { symbols, scope } => {
                let needs_reset = self.apply_unsubscribe(symbols, scope);
                (Vec::new(), None, needs_reset)
            }
        }
    }

    pub fn reset_wire_state(&mut self) -> (Vec<String>, Option<String>) {
        self.wire_orderbooks.clear();
        let ob = self
            .active_symbol
            .as_deref()
            .and_then(Self::orderbook_channel_for);
        if let Some(ch) = &ob {
            self.wire_orderbooks.insert(ch.clone());
        }
        (vec!["market_data".to_string()], ob)
    }

    pub fn should_emit_orderbook(&self, symbol: &str) -> bool {
        let Some(clean) = normalize_sub_symbol(symbol) else {
            return false;
        };
        self.active_symbol
            .as_deref()
            .is_some_and(|active| same_norm_symbol(active, &clean))
    }

    pub fn is_active_symbol(&self, symbol: &str) -> bool {
        let Some(clean) = normalize_sub_symbol(symbol) else {
            return false;
        };
        self.active_symbol
            .as_deref()
            .is_some_and(|active| same_norm_symbol(active, &clean))
    }
}

#[derive(Default)]
struct StagedRealtime {
    ticks: HashMap<String, MarketTick>,
    active_market_ticks: Vec<MarketTick>,
    active_ticks: Vec<serde_json::Value>,
    orderbook: Option<serde_json::Value>,
    other_events: Vec<serde_json::Value>,
}

struct RealtimeSink {
    tick_hub: Arc<TickHub>,
    listeners: Mutex<Vec<RealtimeListener>>,
    event_tx: broadcast::Sender<RealtimeEvent>,
    latest_status: Mutex<serde_json::Value>,
    staged: Mutex<StagedRealtime>,
    stage_notify: Notify,
}

impl RealtimeSink {
    fn new(tick_hub: Arc<TickHub>) -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self {
            tick_hub,
            listeners: Mutex::new(Vec::new()),
            event_tx,
            latest_status: Mutex::new(json!({ "connected": false, "status": "CONNECTING" })),
            staged: Mutex::new(StagedRealtime::default()),
            stage_notify: Notify::new(),
        }
    }

    fn emit(&self, event: RealtimeEvent) {
        let listeners = lock_or_recover(&self.listeners).clone();
        for listener in &listeners {
            listener(&event);
        }
        let _ = self.event_tx.send(event);
    }

    fn emit_status(&self, status: serde_json::Value) {
        *lock_or_recover(&self.latest_status) = status.clone();
        self.emit(RealtimeEvent::Status(status));
    }

    fn stage_tick(&self, tick: MarketTick, active_raw: Option<serde_json::Value>) {
        let flush_now = {
            let mut staged = lock_or_recover(&self.staged);
            if let Some(raw) = active_raw {
                if staged.active_ticks.len() < MAX_ACTIVE_TICKS_PER_FRAME {
                    staged.active_market_ticks.push(tick.clone());
                    staged.active_ticks.push(raw);
                }
            }
            staged.ticks.insert(tick.s.clone(), tick);
            staged.active_ticks.len() >= MAX_ACTIVE_TICKS_PER_FRAME
        };
        if flush_now {
            self.commit_staged();
        } else {
            self.stage_notify.notify_one();
        }
    }

    fn stage_snapshot_ticks(&self, ticks: Vec<MarketTick>) {
        if ticks.is_empty() {
            return;
        }
        self.commit_staged();
        self.tick_hub.push_snapshot(ticks.clone());
        self.emit(RealtimeEvent::TickBatch {
            ticks,
            active_ticks: Vec::new(),
            other_events: Vec::new(),
        });
    }

    fn stage_orderbook(&self, book: serde_json::Value) {
        {
            let mut staged = lock_or_recover(&self.staged);
            staged.orderbook = Some(book);
        }
        self.stage_notify.notify_one();
    }

    fn stage_other(&self, msg: serde_json::Value) {
        let staged_any = {
            let mut staged = lock_or_recover(&self.staged);
            if staged.other_events.len() < MAX_OTHER_EVENTS_PER_BATCH {
                staged.other_events.push(msg);
                true
            } else {
                false
            }
        };
        if staged_any {
            self.stage_notify.notify_one();
        }
    }

    fn commit_staged(&self) {
        let (ticks, active_market_ticks, active_ticks, orderbook, other_events) = {
            let mut staged = lock_or_recover(&self.staged);
            if staged.ticks.is_empty()
                && staged.active_market_ticks.is_empty()
                && staged.active_ticks.is_empty()
                && staged.orderbook.is_none()
                && staged.other_events.is_empty()
            {
                return;
            }
            let ticks: Vec<MarketTick> = staged.ticks.drain().map(|(_, v)| v).collect();
            let active_market_ticks = std::mem::take(&mut staged.active_market_ticks);
            let active_ticks = std::mem::take(&mut staged.active_ticks);
            let orderbook = staged.orderbook.take();
            let other_events = std::mem::take(&mut staged.other_events);
            (
                ticks,
                active_market_ticks,
                active_ticks,
                orderbook,
                other_events,
            )
        };

        if !ticks.is_empty() || !active_market_ticks.is_empty() {
            self.tick_hub
                .push_batch_with_active(ticks.clone(), active_market_ticks);
        }
        if !ticks.is_empty() || !active_ticks.is_empty() || !other_events.is_empty() {
            self.emit(RealtimeEvent::TickBatch {
                ticks,
                active_ticks,
                other_events,
            });
        }
        if let Some(book) = orderbook {
            self.emit(RealtimeEvent::Orderbook(book));
        }
    }
}

fn process_realtime_message(
    sink: &RealtimeSink,
    tracker: &SubscriptionTracker,
    msg: serde_json::Value,
) {
    if msg.get("error").is_some() {
        return;
    }
    let event_name = msg.get("event").and_then(|v| v.as_str());
    if event_name == Some("connected") || (event_name.is_none() && msg.get("result").is_some()) {
        return;
    }
    if event_name == Some("orderbook.snapshot") {
        let ob_sym = msg
            .get("data")
            .and_then(|d| d.get("book"))
            .and_then(|b| b.get("symbol"))
            .and_then(|s| s.as_str());
        if ob_sym.is_some_and(|s| tracker.should_emit_orderbook(s)) {
            if let Some(book) = msg.get("data").and_then(|d| d.get("book")) {
                sink.stage_orderbook(book.clone());
            }
        }
        return;
    }

    if event_name == Some("market.snapshot") {
        let snapshot_ticks: Vec<MarketTick> = msg
            .get("data")
            .and_then(|d| d.get("items"))
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| market_tick_from_json(item, false))
                    .collect()
            })
            .unwrap_or_default();
        sink.stage_snapshot_ticks(snapshot_ticks);
        return;
    }

    let tick_val = msg.get("data").and_then(|data| {
        data.get("tick").or_else(|| {
            (data.get("symbol").is_some()
                && (data.get("price").is_some() || data.get("last").is_some()))
            .then_some(data)
        })
    });
    if let Some(tick) = tick_val {
        if let Some(native_tick) = market_tick_from_json(tick, true) {
            let active_raw = tracker
                .is_active_symbol(&native_tick.s)
                .then(|| tick.clone());
            // Never filter out non-active symbols: all watchlist & heatmap prices stay live.
            sink.stage_tick(native_tick, active_raw);
        }
        return;
    }

    // Other events (e.g., realtime news or control events)
    sink.stage_other(msg);
}

async fn wait_for_stop(stop_rx: &mut watch::Receiver<bool>) {
    let _ = stop_rx.wait_for(|stopped| *stopped).await;
}

async fn run_coalesce_loop(sink: Arc<RealtimeSink>, mut stop_rx: watch::Receiver<bool>) {
    loop {
        tokio::select! {
            biased;
            _ = wait_for_stop(&mut stop_rx) => {
                sink.commit_staged();
                break;
            }
            _ = sink.stage_notify.notified() => {}
        }
        if sleep_or_stop(REALTIME_COALESCE_INTERVAL, &mut stop_rx).await {
            sink.commit_staged();
            break;
        }
        sink.commit_staged();
    }
}

async fn sleep_or_stop(duration: Duration, stop_rx: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        biased;
        _ = wait_for_stop(stop_rx) => true,
        _ = tokio::time::sleep(duration) => false,
    }
}

fn reconnect_backoff_delay(consecutive_failures: u32) -> Duration {
    let shifted = RECONNECT_MIN_DELAY_MS.saturating_mul(1_u64 << consecutive_failures.min(4));
    Duration::from_millis(shifted.min(RECONNECT_MAX_DELAY_MS))
}

async fn run_realtime_loop(
    sink: Arc<RealtimeSink>,
    initial_symbols: Vec<String>,
    mut sub_rx: mpsc::UnboundedReceiver<SubCommand>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let defaults = if initial_symbols.is_empty() {
        DEFAULT_REALTIME_SYMBOLS
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    } else {
        initial_symbols
    };
    let mut tracker = SubscriptionTracker::new(defaults);
    let mut consecutive_failures: u32 = 0;

    loop {
        if *stop_rx.borrow() {
            break;
        }

        let client = match get_pia_client() {
            Ok(c) => c,
            Err(e) => {
                let err = format!("Client init error: {e}");
                sink.emit_status(json!({ "connected": false, "error": err }));
                sink.emit(RealtimeEvent::Disconnected(Some(err)));
                consecutive_failures = consecutive_failures.saturating_add(1);
                if sleep_or_stop(Duration::from_secs(3), &mut stop_rx).await {
                    break;
                }
                continue;
            }
        };

        sink.emit_status(json!({ "connected": false, "status": "CONNECTING" }));

        let connect_result = tokio::select! {
            biased;
            _ = wait_for_stop(&mut stop_rx) => break,
            res = client.connect_realtime() => res,
        };
        let mut stream = match connect_result {
            Ok(s) => s,
            Err(e) => {
                let err = format!("WebSocket connect error: {e}");
                sink.emit_status(json!({ "connected": false, "error": err }));
                sink.emit(RealtimeEvent::Disconnected(Some(err)));
                consecutive_failures = consecutive_failures.saturating_add(1);
                if sleep_or_stop(reconnect_backoff_delay(consecutive_failures), &mut stop_rx).await
                {
                    break;
                }
                continue;
            }
        };

        sink.emit_status(json!({ "connected": true, "status": "AUTHENTICATED" }));
        sink.emit(RealtimeEvent::Connected);

        // Retain symbol changes made while disconnected and subscribe only to active targets.
        while let Ok(cmd) = sub_rx.try_recv() {
            let _ = tracker.apply_command(cmd);
        }
        let (initial_wire, initial_ob) = tracker.reset_wire_state();
        if !initial_wire.is_empty() {
            let sym_refs: Vec<&str> = initial_wire.iter().map(String::as_str).collect();
            let _ = stream.subscribe(&sym_refs).await;
        }
        if let Some(channel) = initial_ob {
            let _ = stream.subscribe(&[channel.as_str()]).await;
        }

        let mut fast_reconnect = false;
        let mut stopped = false;
        let mut last_activity = tokio::time::Instant::now();
        let mut idle_interval = tokio::time::interval(STREAM_IDLE_CHECK_INTERVAL);
        idle_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Consume the immediate initial interval tick before entering the live select loop.
        idle_interval.tick().await;

        loop {
            tokio::select! {
                biased;
                _ = wait_for_stop(&mut stop_rx) => {
                    sink.commit_staged();
                    stopped = true;
                    break;
                }
                maybe_cmd = sub_rx.recv() => {
                    let Some(first_cmd) = maybe_cmd else {
                        stopped = true;
                        break;
                    };
                    let (mut pending_delta, mut latest_ob, mut any_reset) = tracker.apply_command(first_cmd);
                    while let Ok(extra_cmd) = sub_rx.try_recv() {
                        let (delta, new_ob, needs_reset) = tracker.apply_command(extra_cmd);
                        if !delta.is_empty() {
                            pending_delta.extend(delta);
                        }
                        if new_ob.is_some() {
                            latest_ob = new_ob;
                        }
                        any_reset |= needs_reset;
                    }
                    if any_reset {
                        sink.commit_staged();
                        // Bound upstream orderbook subscriptions by recycling cleanly with only active target.
                        let _ = tokio::time::timeout(Duration::from_secs(2), stream.close()).await;
                        fast_reconnect = true;
                        break;
                    }
                    if !pending_delta.is_empty() {
                        let refs: Vec<&str> = pending_delta.iter().map(String::as_str).collect();
                        let _ = stream.subscribe(&refs).await;
                    }
                    if let Some(channel) = latest_ob {
                        let _ = stream.subscribe(&[channel.as_str()]).await;
                    }
                }
                event = stream.next_event() => {
                    match event {
                        Ok(Some(msg)) => {
                            last_activity = tokio::time::Instant::now();
                            consecutive_failures = 0;
                            process_realtime_message(&sink, &tracker, msg);
                        }
                        Ok(None) => {
                            sink.commit_staged();
                            consecutive_failures = consecutive_failures.saturating_add(1);
                            sink.emit_status(json!({ "connected": false, "status": "DISCONNECTED" }));
                            sink.emit(RealtimeEvent::Disconnected(None));
                            break;
                        }
                        Err(e) => {
                            sink.commit_staged();
                            consecutive_failures = consecutive_failures.saturating_add(1);
                            let err = format!("Stream error: {e}");
                            sink.emit_status(json!({ "connected": false, "error": err }));
                            sink.emit(RealtimeEvent::Disconnected(Some(err)));
                            break;
                        }
                    }
                }
                _ = idle_interval.tick() => {
                    if last_activity.elapsed() >= STREAM_IDLE_TIMEOUT {
                        sink.commit_staged();
                        sink.emit_status(json!({ "connected": false, "status": "RECONNECTING" }));
                        sink.emit(RealtimeEvent::Disconnected(Some(
                            "Realtime stream stalled; reconnecting".to_string(),
                        )));
                        let _ = tokio::time::timeout(Duration::from_secs(2), stream.close()).await;
                        fast_reconnect = true;
                        break;
                    }
                }
            }
        }

        if stopped {
            let _ = tokio::time::timeout(Duration::from_secs(2), stream.close()).await;
            sink.emit_status(json!({ "connected": false, "status": "DISCONNECTED" }));
            sink.emit(RealtimeEvent::Disconnected(None));
            break;
        }

        let delay = if fast_reconnect {
            Duration::from_millis(200)
        } else {
            reconnect_backoff_delay(consecutive_failures)
        };
        if sleep_or_stop(delay, &mut stop_rx).await {
            break;
        }
    }
}

/// Pure-Rust PIA REST + realtime WebSocket service.
pub struct PiaService {
    sink: Arc<RealtimeSink>,
    running: AtomicBool,
    sub_sender: Mutex<Option<mpsc::UnboundedSender<SubCommand>>>,
    stop_tx: Mutex<Option<watch::Sender<bool>>>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Default for PiaService {
    fn default() -> Self {
        Self::new(Arc::new(TickHub::default()))
    }
}

impl Drop for PiaService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl PiaService {
    pub fn new(tick_hub: Arc<TickHub>) -> Self {
        Self {
            sink: Arc::new(RealtimeSink::new(tick_hub)),
            running: AtomicBool::new(false),
            sub_sender: Mutex::new(None),
            stop_tx: Mutex::new(None),
            tasks: Mutex::new(Vec::new()),
        }
    }

    pub fn tick_hub(&self) -> &Arc<TickHub> {
        &self.sink.tick_hub
    }

    pub fn add_listener(&self, listener: RealtimeListener) {
        lock_or_recover(&self.sink.listeners).push(listener);
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<RealtimeEvent> {
        self.sink.event_tx.subscribe()
    }

    pub fn latest_status(&self) -> serde_json::Value {
        lock_or_recover(&self.sink.latest_status).clone()
    }

    pub fn is_realtime_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    async fn request_get(
        path: &str,
        query: Option<&[(&str, &str)]>,
    ) -> Result<serde_json::Value, String> {
        get_pia_client()?
            .request(reqwest::Method::GET, path, query, None)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_prices(&self) -> Result<serde_json::Value, String> {
        get_pia_client()?
            .get_prices()
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_candles(
        &self,
        symbol: &str,
        timeframe: &str,
        limit: Option<u32>,
        before: Option<i64>,
    ) -> Result<serde_json::Value, String> {
        let symbol = crate::chart_history::canonical(symbol);
        let client = get_pia_client()?;
        if let Some(cursor) = before {
            let clean = symbol.trim().to_uppercase();
            let limit_value = limit.unwrap_or(180).min(1000).to_string();
            let before_value = cursor.to_string();
            client
                .request(
                    reqwest::Method::GET,
                    &format!("/api/v1/market/history/{clean}"),
                    Some(&[
                        ("resolution", timeframe),
                        ("limit", limit_value.as_str()),
                        ("before", before_value.as_str()),
                    ]),
                    None,
                )
                .await
                .map_err(|e| e.to_string())
        } else {
            client
                .get_candles(&symbol, timeframe, limit)
                .await
                .map_err(|e| e.to_string())
        }
    }

    pub async fn get_candles_with_fallback(
        &self,
        symbol: &str,
        timeframe: &str,
        limit: Option<u32>,
        before: Option<i64>,
    ) -> Result<serde_json::Value, String> {
        let symbol = crate::chart_history::canonical(symbol);
        let primary = self.get_candles(&symbol, timeframe, limit, before).await;
        crate::chart_history::with_fallback(
            primary,
            symbol,
            timeframe.to_string(),
            limit,
            before,
        )
        .await
    }

    pub async fn get_news(
        &self,
        limit: Option<u32>,
        offset: Option<u32>,
        q: Option<&str>,
        source: Option<&str>,
        category: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        let limit_value = limit.unwrap_or(100).clamp(1, 200).to_string();
        let offset_value = offset.unwrap_or(0).to_string();
        let mut owned: Vec<(&'static str, String)> = vec![("limit", limit_value)];
        if offset.unwrap_or(0) > 0 {
            owned.push(("offset", offset_value));
        }
        if let Some(search) = q.map(str::trim).filter(|s| !s.is_empty()) {
            owned.push(("q", search.to_string()));
        }
        if let Some(src) = source
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            owned.push(("source", src.to_string()));
        }
        if let Some(cat) = category
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            owned.push(("category", cat.to_string()));
        }
        let query: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
        Self::request_get("/api/v1/news", Some(&query)).await
    }

    pub async fn get_news_by_id(&self, id: &str) -> Result<serde_json::Value, String> {
        let clean = id.trim();
        if clean.is_empty()
            || clean.len() > 128
            || !clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err("Invalid news article id".to_string());
        }
        Self::request_get(&format!("/api/v1/news/{clean}"), None).await
    }

    pub async fn get_news_sources(&self) -> Result<serde_json::Value, String> {
        Self::request_get("/api/v1/forex/sources/status", None).await
    }

    pub async fn get_orderbook(&self, symbol: &str) -> Result<serde_json::Value, String> {
        let clean = symbol.trim().to_uppercase();
        Self::request_get(&format!("/api/v1/market/orderbook/{clean}"), None).await
    }

    pub async fn get_symbols(
        &self,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> Result<serde_json::Value, String> {
        let limit_value = limit.unwrap_or(500).min(500).to_string();
        let offset_value = offset.unwrap_or(0).to_string();
        Self::request_get(
            "/api/v1/market/symbols",
            Some(&[
                ("limit", limit_value.as_str()),
                ("offset", offset_value.as_str()),
            ]),
        )
        .await
    }

    pub async fn get_fear_greed(&self) -> Result<serde_json::Value, String> {
        get_pia_client()?
            .get_fear_greed()
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_calendar(&self) -> Result<serde_json::Value, String> {
        Self::request_get("/api/v1/economic/calendar", Some(&[("limit", "100")])).await
    }

    pub async fn get_social_posts(&self) -> Result<serde_json::Value, String> {
        Self::request_get(
            "/api/v1/social/posts",
            Some(&[("platform", "twitter"), ("limit", "25")]),
        )
        .await
    }

    pub async fn start_realtime(&self, initial_symbols: Vec<String>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            let latest = self.latest_status();
            self.sink.emit(RealtimeEvent::Status(latest));
            if !initial_symbols.is_empty() {
                if let Some(sender) = lock_or_recover(&self.sub_sender).as_ref() {
                    let _ = sender.send(SubCommand::Subscribe {
                        symbols: initial_symbols,
                        scope: None,
                        set_active: Some(false),
                    });
                }
            }
            return Ok(());
        }

        let (sub_tx, sub_rx) = mpsc::unbounded_channel::<SubCommand>();
        let (stop_tx, stop_rx) = watch::channel(false);

        *lock_or_recover(&self.sub_sender) = Some(sub_tx);
        *lock_or_recover(&self.stop_tx) = Some(stop_tx);

        let coalesce_handle = tokio::spawn(run_coalesce_loop(
            Arc::clone(&self.sink),
            stop_rx.clone(),
        ));
        let ws_handle = tokio::spawn(run_realtime_loop(
            Arc::clone(&self.sink),
            initial_symbols,
            sub_rx,
            stop_rx,
        ));

        *lock_or_recover(&self.tasks) = vec![coalesce_handle, ws_handle];
        Ok(())
    }

    pub async fn subscribe_symbols(
        &self,
        symbols: Vec<String>,
        scope: Option<String>,
        active: Option<bool>,
    ) -> Result<(), String> {
        if let Some(sender) = lock_or_recover(&self.sub_sender).as_ref() {
            let _ = sender.send(SubCommand::Subscribe {
                symbols,
                scope,
                set_active: active,
            });
        }
        Ok(())
    }

    pub async fn unsubscribe_symbols(
        &self,
        symbols: Vec<String>,
        scope: Option<String>,
    ) -> Result<(), String> {
        if let Some(sender) = lock_or_recover(&self.sub_sender).as_ref() {
            let _ = sender.send(SubCommand::Unsubscribe { symbols, scope });
        }
        Ok(())
    }

    pub async fn stop_realtime(&self) {
        self.running.store(false, Ordering::SeqCst);
        *lock_or_recover(&self.sub_sender) = None;
        if let Some(stop_tx) = lock_or_recover(&self.stop_tx).take() {
            let _ = stop_tx.send(true);
        }
        let handles = std::mem::take(&mut *lock_or_recover(&self.tasks));
        for handle in handles {
            let mut handle = handle;
            if tokio::time::timeout(Duration::from_secs(2), &mut handle)
                .await
                .is_err()
            {
                handle.abort();
                let _ = handle.await;
            }
        }
    }

    /// Synchronously stops any active realtime worker tasks (safe to call from [`Drop`] or UI exit).
    pub fn shutdown(&self) {
        self.running.store(false, Ordering::SeqCst);
        *lock_or_recover(&self.sub_sender) = None;
        if let Some(stop_tx) = lock_or_recover(&self.stop_tx).take() {
            let _ = stop_tx.send(true);
        }
        let handles = std::mem::take(&mut *lock_or_recover(&self.tasks));
        for handle in handles {
            handle.abort();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn subscription_tracker_preserves_orderbook_without_heatmap_bloat() {
        let mut tracker = SubscriptionTracker::new(vec!["BTCUSDT_PERP".into(), "EURUSD".into()]);
        let (init, ob) = tracker.reset_wire_state();
        assert_eq!(init, vec!["market_data"]);
        assert_eq!(ob.as_deref(), Some("orderbook:BTCUSDT_PERP"));

        // Heatmap scopes rely on the wildcard stream and must not trigger wire subscribes or resets.
        let (delta, ob1, reset1) = tracker.apply_subscribe(
            vec!["AAPL".into(), "NVDA".into()],
            Some("monitor_heatmap".into()),
            Some(false),
        );
        assert!(delta.is_empty());
        assert!(ob1.is_none());
        assert!(!reset1);
        assert!(tracker.is_active_symbol("BTCUSDT_PERP"));

        // Regular symbol subscribes also rely on the wildcard stream (never bloating wire symbols).
        let (delta2, ob2, reset2) = tracker.apply_subscribe(
            vec!["ETHUSDT_PERP".into()],
            Some("monitor_watchlist".into()),
            Some(false),
        );
        assert!(delta2.is_empty());
        assert!(ob2.is_none());
        assert!(!reset2);
        assert!(tracker.is_active_symbol("BTCUSDT_PERP"));
    }

    #[test]
    fn tracker_filters_stale_orderbook_and_triggers_reset_when_threshold_reached() {
        let mut tracker = SubscriptionTracker::new(vec!["BTCUSDT_PERP".into()]);
        let _ = tracker.reset_wire_state();

        let (_, ob_eth, reset_eth) =
            tracker.apply_subscribe(vec!["ETHUSDT_PERP".into()], None, Some(true));
        assert_eq!(ob_eth.as_deref(), Some("orderbook:ETHUSDT_PERP"));
        assert!(!reset_eth);

        let (_, ob_sol, reset_sol) =
            tracker.apply_subscribe(vec!["SOLUSDT_PERP".into()], None, Some(true));
        assert_eq!(ob_sol.as_deref(), Some("orderbook:SOLUSDT_PERP"));
        // 3rd distinct orderbook channel triggers a clean reset so plan limits are respected.
        assert!(reset_sol);

        assert!(tracker.should_emit_orderbook("SOLUSDT_PERP"));
        assert!(!tracker.should_emit_orderbook("BTCUSDT_PERP"));

        let (reset_syms, reset_ob) = tracker.reset_wire_state();
        assert_eq!(reset_syms, vec!["market_data"]);
        assert_eq!(reset_ob.as_deref(), Some("orderbook:SOLUSDT_PERP"));
    }

    #[test]
    fn tracker_honors_alpha_ref_counting() {
        let mut tracker = SubscriptionTracker::default();
        let (d1, _, _) =
            tracker.apply_subscribe(vec!["TSLA".into()], Some("alpha_ref".into()), Some(false));
        assert!(d1.is_empty());
        assert!(tracker.desired_symbols().contains("TSLA"));

        let (d2, _, _) =
            tracker.apply_subscribe(vec!["TSLA".into()], Some("alpha_ref".into()), Some(false));
        assert!(d2.is_empty());

        tracker.apply_unsubscribe(vec!["TSLA".into()], Some("alpha_ref".into()));
        assert!(tracker.desired_symbols().contains("TSLA"));

        tracker.apply_unsubscribe(vec!["TSLA".into()], Some("alpha_ref".into()));
        assert!(!tracker.desired_symbols().contains("TSLA"));
    }

    #[test]
    fn pia_client_cache_invalidates_when_credentials_epoch_bumps() {
        let _lock = crate::auth::credentials_epoch_test_lock();
        let first = get_pia_client_with_overrides(
            Some("test-token-123"),
            Some("https://api-engine.wign.dev"),
        )
        .expect("override client should build");
        let second = get_pia_client_with_overrides(
            Some("test-token-123"),
            Some("https://api-engine.wign.dev"),
        )
        .expect("cached override client should return");
        assert!(Arc::ptr_eq(&first, &second));

        crate::auth::invalidate_cached_credentials();

        let third = get_pia_client_with_overrides(
            Some("test-token-123"),
            Some("https://api-engine.wign.dev"),
        )
        .expect("client should rebuild after credentials epoch bump");
        assert!(!Arc::ptr_eq(&first, &third));
    }

    #[tokio::test]
    async fn get_news_by_id_rejects_invalid_ids_before_network() {
        let service = PiaService::default();
        assert!(service.get_news_by_id("").await.is_err());
        assert!(service.get_news_by_id("   ").await.is_err());
        assert!(service.get_news_by_id("../secret").await.is_err());
        assert!(service.get_news_by_id(&"a".repeat(129)).await.is_err());
    }

    #[test]
    fn pia_service_routes_messages_to_listeners_and_tick_hub() {
        let repaints = Arc::new(AtomicUsize::new(0));
        let repaints_hook = Arc::clone(&repaints);
        let hub = Arc::new(TickHub::new(Arc::new(move || {
            repaints_hook.fetch_add(1, Ordering::SeqCst);
        })));
        let service = PiaService::new(Arc::clone(&hub));

        let events = Arc::new(Mutex::new(Vec::<RealtimeEvent>::new()));
        let events_sink = Arc::clone(&events);
        service.add_listener(Arc::new(move |ev| {
            lock_or_recover(&events_sink).push(ev.clone());
        }));

        let tracker = SubscriptionTracker::new(vec!["BTCUSDT_PERP".into()]);

        // Live ticks coalesce in stage, then flush to TickHub + TickBatch listener.
        process_realtime_message(
            &service.sink,
            &tracker,
            json!({"data": {"symbol": "BTCUSDT_PERP", "price": 95000.0}}),
        );
        process_realtime_message(
            &service.sink,
            &tracker,
            json!({"data": {"symbol": "BTCUSDT_PERP", "price": 95025.0}}),
        );
        process_realtime_message(
            &service.sink,
            &tracker,
            json!({"event": "orderbook.snapshot", "data": {"book": {"symbol": "BTCUSDT_PERP", "bids": []}}}),
        );
        process_realtime_message(
            &service.sink,
            &tracker,
            json!({"event": "orderbook.snapshot", "data": {"book": {"symbol": "ETHUSDT_PERP", "bids": []}}}),
        );
        process_realtime_message(
            &service.sink,
            &tracker,
            json!({"event": "news.flash", "data": {"title": "CPI print"}}),
        );
        service.sink.commit_staged();

        // Snapshot immediately pushes missing symbols without overwriting newer live ticks.
        process_realtime_message(
            &service.sink,
            &tracker,
            json!({
                "event": "market.snapshot",
                "data": {"items": [
                    {"symbol": "BTCUSDT_PERP", "price": 90000.0},
                    {"symbol": "XAUUSD", "price": 2750.5}
                ]}
            }),
        );

        let drained_active = hub.drain_active();
        assert_eq!(drained_active.len(), 2);
        assert_eq!(drained_active[0].p, 95000.0);
        assert_eq!(drained_active[1].p, 95025.0);

        let drained = hub.drain();
        let by_sym: HashMap<String, f64> = drained.into_iter().map(|t| (t.s, t.p)).collect();
        assert_eq!(by_sym.get("BTCUSDT_PERP"), Some(&95025.0));
        assert_eq!(by_sym.get("XAUUSD"), Some(&2750.5));
        assert!(repaints.load(Ordering::SeqCst) >= 2);

        let captured = lock_or_recover(&events);
        assert!(captured.iter().any(|ev| matches!(
            ev,
            RealtimeEvent::Orderbook(book) if book["symbol"] == "BTCUSDT_PERP"
        )));
        assert!(captured.iter().any(|ev| matches!(
            ev,
            RealtimeEvent::TickBatch { active_ticks, other_events, .. }
            if active_ticks.len() == 2 && other_events.len() == 1
        )));
    }

    #[tokio::test]
    async fn coalesce_loop_flushes_staged_ticks_to_tick_hub_and_stops_cleanly() {
        let repaints = Arc::new(AtomicUsize::new(0));
        let hook = Arc::clone(&repaints);
        let hub = Arc::new(TickHub::new(Arc::new(move || {
            hook.fetch_add(1, Ordering::SeqCst);
        })));
        let service = PiaService::new(Arc::clone(&hub));
        let mut rx = service.subscribe_events();

        let (stop_tx, stop_rx) = watch::channel(false);
        let handle = tokio::spawn(run_coalesce_loop(Arc::clone(&service.sink), stop_rx));

        service.sink.stage_tick(
            MarketTick {
                s: "BTCUSDT".into(),
                p: 94_000.0,
                t: 1_700_000_000_000,
                v: 1.0,
                d: 1,
                live: Some(true),
                ..Default::default()
            },
            None,
        );
        service.sink.stage_tick(
            MarketTick {
                s: "BTCUSDT".into(),
                p: 94_500.0,
                t: 1_700_000_000_100,
                v: 2.0,
                d: 1,
                live: Some(true),
                ..Default::default()
            },
            None,
        );

        let event = tokio::time::timeout(Duration::from_secs(1), rx.recv())
            .await
            .expect("coalesce loop should emit within timeout")
            .expect("broadcast channel should receive TickBatch");
        match event {
            RealtimeEvent::TickBatch { ticks, .. } => {
                assert_eq!(ticks.len(), 1);
                assert_eq!(ticks[0].s, "BTCUSDT");
                assert_eq!(ticks[0].p, 94_500.0);
            }
            other => panic!("expected TickBatch, got {other:?}"),
        }

        let drained = hub.drain();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].p, 94_500.0);
        assert_eq!(repaints.load(Ordering::SeqCst), 1);

        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(1), handle)
            .await
            .expect("coalesce loop should exit promptly")
            .expect("coalesce loop task should not panic");

        service.stop_realtime().await;
        assert!(!service.is_realtime_running());
    }
}
