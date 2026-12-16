//! Native, lazy TradingView quote feed. No Python process or symbol aliasing.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::watch;
use tradingview::live::handler::Handler;
use tradingview::websocket::WebSocketClient;
use tradingview::{DataServer, TradingViewDataEvent};

const SYMBOL: &str = "TVC:US10Y";
const SESSION: &str = "qs_orca_us10y";
const FIRST_QUOTE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TreasuryQuote {
    pub symbol: &'static str,
    pub last: f64,
    pub pct: Option<f64>,
    pub source: &'static str,
    pub provider_symbol: &'static str,
    pub update_mode: Option<String>,
    pub delayed: Option<bool>,
    pub received_at: String,
    pub exchange_at: Option<String>,
    pub stale: bool,
    pub error: Option<String>,
    #[serde(skip)]
    received_ms: i64,
    #[serde(skip)]
    exchange_ms: Option<i64>,
}

impl Default for TreasuryQuote {
    fn default() -> Self {
        Self {
            symbol: "US10Y",
            last: 0.0,
            pct: None,
            source: "TradingView",
            provider_symbol: SYMBOL,
            update_mode: None,
            delayed: None,
            received_at: String::new(),
            exchange_at: None,
            stale: false,
            error: None,
            received_ms: 0,
            exchange_ms: None,
        }
    }
}

#[derive(Clone, Default)]
struct Snapshot {
    quote: Option<TreasuryQuote>,
    error: Option<String>,
    connected: bool,
}

impl Snapshot {
    fn quote_at(&self, now: i64) -> Option<TreasuryQuote> {
        self.quote.clone().map(|mut quote| {
            let age = now.saturating_sub(quote.exchange_ms.unwrap_or(quote.received_ms));
            quote.stale =
                !self.connected || self.error.is_some() || !(-60_000..=120_000).contains(&age);
            quote.error = self.error.clone();
            quote
        })
    }
}

#[derive(Default)]
struct PartialQuote {
    last: Option<f64>,
    pct: Option<f64>,
    update_mode: Option<String>,
    received_ms: Option<i64>,
    exchange_ms: Option<i64>,
}

fn timestamp_ms(value: &Value) -> Option<i64> {
    let seconds = value.as_f64()?;
    let ms = seconds * 1000.0;
    if !ms.is_finite() || ms <= 0.0 || ms > i64::MAX as f64 {
        return None;
    }
    let ms = ms as i64;
    DateTime::<Utc>::from_timestamp_millis(ms).map(|_| ms)
}

fn iso(ms: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(ms).map(|time| time.to_rfc3339())
}

impl PartialQuote {
    fn merge(&mut self, values: &Value, now: i64) -> Option<TreasuryQuote> {
        if !values.is_object() {
            return None;
        }
        // Metadata-only messages must not make an old price look newly received.
        if let Some(value) = values.get("lp") {
            self.last = value.as_f64().filter(|n| n.is_finite());
            self.received_ms = self.last.map(|_| now);
            // An older trade timestamp must not be attached to a new untimed price.
            self.exchange_ms = values.get("lp_time").and_then(timestamp_ms);
        } else if let Some(value) = values.get("lp_time") {
            self.exchange_ms = timestamp_ms(value);
        }
        if let Some(value) = values.get("chp") {
            self.pct = value.as_f64().filter(|n| n.is_finite());
        }
        if let Some(value) = values.get("update_mode") {
            self.update_mode = value.as_str().map(str::to_owned);
        }
        let delayed = self.update_mode.as_deref().and_then(|mode| {
            if mode.starts_with("delayed") {
                Some(true)
            } else if mode == "streaming" {
                Some(false)
            } else {
                None
            }
        });
        let received_ms = self.received_ms?;
        Some(TreasuryQuote {
            symbol: "US10Y",
            last: self.last?,
            pct: self.pct,
            source: "TradingView",
            provider_symbol: SYMBOL,
            update_mode: self.update_mode.clone(),
            delayed,
            received_at: iso(received_ms)?,
            exchange_at: self.exchange_ms.and_then(iso),
            stale: false,
            error: None,
            received_ms,
            exchange_ms: self.exchange_ms,
        })
    }
}

struct QuoteHandler {
    partial: Mutex<PartialQuote>,
    updates: watch::Sender<Snapshot>,
    failed: watch::Sender<bool>,
}

impl Handler for QuoteHandler {
    fn handle_events(&self, event: TradingViewDataEvent, _message: &[Value]) {
        if matches!(event, TradingViewDataEvent::OnError(_)) {
            self.notify_error(
                tradingview::Error::Internal("TradingView session error".into()),
                &[],
            );
        }
    }
    fn handle_series_data(&self, _event: TradingViewDataEvent, _message: &[Value]) {}
    fn handle_quote_data(&self, message: &[Value]) {
        if message.first().and_then(Value::as_str) != Some(SESSION) {
            return;
        }
        let Some(row) = message
            .get(1)
            .filter(|row| row["n"].as_str() == Some(SYMBOL))
        else {
            return;
        };
        if row["s"].as_str() != Some("ok") {
            self.failed.send_replace(true);
            if let Ok(mut partial) = self.partial.lock() {
                *partial = PartialQuote::default();
            }
            self.updates.send_modify(|s| {
                s.connected = false;
                s.error = Some("TradingView US10Y quote unavailable".into());
            });
            return;
        }
        if let Ok(mut partial) = self.partial.lock() {
            let quote = partial.merge(&row["v"], Utc::now().timestamp_millis());
            if let Some(quote) = quote {
                self.updates.send_modify(|s| {
                    s.quote = Some(quote);
                    s.connected = true;
                    s.error = None;
                });
            } else if row["v"].get("lp").is_some() {
                self.updates.send_modify(|s| {
                    s.connected = false;
                    s.error = Some("TradingView US10Y price missing".into());
                });
            }
        }
    }
    fn notify_error(&self, _error: tradingview::Error, _message: &[Value]) {
        self.failed.send_replace(true);
        // Do not forward raw provider errors/context: they can contain credentials.
        self.updates.send_modify(|s| {
            s.connected = false;
            s.error = Some("TradingView connection error".into());
        });
    }
}

struct FeedTask {
    stop: watch::Sender<bool>,
    _thread: std::thread::JoinHandle<()>,
}

pub struct TreasuryFeed {
    updates: watch::Sender<Snapshot>,
    task: Mutex<Option<FeedTask>>,
}

impl Default for TreasuryFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl TreasuryFeed {
    pub fn new() -> Self {
        Self {
            updates: watch::channel(Snapshot::default()).0,
            task: Mutex::new(None),
        }
    }

    fn ensure_started(&self) -> Result<(), String> {
        let mut task = self
            .task
            .lock()
            .map_err(|_| "TradingView feed lock failed")?;
        if task.is_some() {
            return Ok(());
        }
        let updates = self.updates.clone();
        let (stop, mut stopped) = watch::channel(false);
        // A dedicated runtime owns all library tasks, including its detached health
        // monitor. Dropping this runtime on shutdown cancels every remaining task.
        let thread = std::thread::Builder::new()
            .name("orca-tradingview".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    updates
                        .send_modify(|s| s.error = Some("TradingView runtime unavailable".into()));
                    return;
                };
                runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = stopped.changed() => {},
                        _ = run_feed(updates.clone()) => {},
                    }
                    updates.send_modify(|s| {
                        s.connected = false;
                        s.error = Some("TradingView feed stopped".into());
                    });
                });
                runtime.shutdown_timeout(Duration::from_secs(1));
            })
            .map_err(|_| "TradingView thread unavailable")?;
        *task = Some(FeedTask {
            stop,
            _thread: thread,
        });
        Ok(())
    }

    pub async fn get(&self) -> Result<TreasuryQuote, String> {
        self.wait_for_quote(FIRST_QUOTE_TIMEOUT).await
    }

    async fn wait_for_quote(&self, limit: Duration) -> Result<TreasuryQuote, String> {
        let mut updates = self.updates.subscribe();
        self.ensure_started()?;
        tokio::time::timeout(limit, async {
            loop {
                let snapshot = updates.borrow_and_update().clone();
                if let Some(quote) = snapshot.quote_at(Utc::now().timestamp_millis()) {
                    return Ok(quote);
                }
                if let Some(error) = snapshot.error {
                    return Err(error);
                }
                updates
                    .changed()
                    .await
                    .map_err(|_| "TradingView feed closed".to_string())?;
            }
        })
        .await
        .map_err(|_| "TradingView US10Y first quote timed out".to_string())?
    }

    pub fn shutdown(&self) {
        if let Ok(task) = self.task.lock() {
            if let Some(task) = task.as_ref() {
                let _ = task.stop.send(true);
            }
        }
    }
}

impl Drop for TreasuryFeed {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn run_feed(updates: watch::Sender<Snapshot>) {
    // Also support isolated feed tests that do not enter the application startup.
    crate::tls::initialize();
    let token = std::env::var("TV_AUTH_TOKEN")
        .ok()
        .filter(|token| !token.trim().is_empty());
    let mut backoff = 1;
    loop {
        let attempt_started = Utc::now().timestamp_millis();
        let (failed, mut failure) = watch::channel(false);
        let handler = QuoteHandler {
            partial: Mutex::new(PartialQuote::default()),
            updates: updates.clone(),
            failed,
        };
        let connection = tokio::time::timeout(
            Duration::from_secs(10),
            WebSocketClient::builder()
                .auth_token(token.as_deref().unwrap_or("unauthorized_user_token"))
                .server(DataServer::Data)
                .handler(handler)
                .build(),
        )
        .await;
        if let Ok(Ok(client)) = connection {
            let setup = tokio::time::timeout(Duration::from_secs(5), async {
                client.create_quote_session(SESSION).await?;
                // Raw fields retain update_mode; the library's typed QuoteValue omits it.
                client
                    .send(
                        "quote_set_fields",
                        &[
                            Value::from(SESSION),
                            Value::from("lp"),
                            Value::from("chp"),
                            Value::from("lp_time"),
                            Value::from("update_mode"),
                        ],
                    )
                    .await?;
                client.add_symbols(SESSION, &[SYMBOL]).await
            })
            .await;
            if matches!(setup, Ok(Ok(()))) {
                // Recreate session/subscription on every connection. No assumption
                // that transport reconnection restores TradingView quote sessions.
                tokio::select! {
                    biased;
                    _ = failure.changed() => {},
                    _ = client.subscribe() => {},
                }
            }
            let _ = tokio::time::timeout(Duration::from_secs(1), client.close()).await;
        }
        if updates
            .borrow()
            .quote
            .as_ref()
            .is_some_and(|quote| quote.received_ms >= attempt_started)
        {
            backoff = 1;
        }
        updates.send_modify(|s| {
            s.connected = false;
            s.error = Some("TradingView disconnected; retrying".into());
        });
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(30);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 1_795_953_600_000;

    #[test]
    fn partial_updates_preserve_price_receipt_and_metadata() {
        let mut partial = PartialQuote::default();
        assert!(partial
            .merge(
                &json!({"chp": 0, "update_mode": "delayed_streaming_900"}),
                NOW
            )
            .is_none());
        let first = partial
            .merge(&json!({"lp": 4.2, "lp_time": NOW / 1000}), NOW)
            .unwrap();
        assert_eq!(first.provider_symbol, SYMBOL);
        assert_eq!(first.symbol, "US10Y");
        assert_eq!(first.pct, Some(0.0));
        assert_eq!(first.delayed, Some(true));
        let next = partial.merge(&json!({"chp": -1.5}), NOW + 60_000).unwrap();
        assert_eq!(next.last, 4.2);
        assert_eq!(next.received_at, first.received_at);
        assert_eq!(next.exchange_at, first.exchange_at);
        assert_eq!(next.pct, Some(-1.5));
        let untimed = partial.merge(&json!({"lp": 4.3}), NOW + 60_000).unwrap();
        assert_eq!(untimed.exchange_at, None);
        assert_eq!(untimed.received_ms, NOW + 60_000);
    }

    #[test]
    fn unknown_delay_and_invalid_fields_are_not_invented() {
        let mut partial = PartialQuote::default();
        let quote = partial.merge(&json!({"lp": 0}), NOW).unwrap();
        assert_eq!(quote.delayed, None);
        assert_eq!(quote.pct, None);
        assert_eq!(quote.exchange_at, None);
        assert_eq!(
            partial
                .merge(&json!({"lp": -0.1, "update_mode": "streaming"}), NOW)
                .unwrap()
                .delayed,
            Some(false)
        );
        assert_eq!(
            partial
                .merge(&json!({"chp": null, "update_mode": "unknown"}), NOW)
                .unwrap()
                .delayed,
            None
        );
        assert!(partial.merge(&json!({"lp": null}), NOW).is_none());
        assert!(partial.merge(&json!({"lp": "4.2"}), NOW).is_none());
        assert!(timestamp_ms(&json!(-1)).is_none());
        assert!(timestamp_ms(&json!(1e100)).is_none());
    }

    #[test]
    fn stale_uses_exchange_time_then_price_receipt_and_connection_status() {
        let quote = PartialQuote::default()
            .merge(&json!({"lp": 4.2, "lp_time": (NOW - 121_000) / 1000}), NOW)
            .unwrap();
        let mut snapshot = Snapshot {
            quote: Some(quote),
            connected: true,
            error: None,
        };
        assert!(snapshot.quote_at(NOW).unwrap().stale);
        snapshot.quote = PartialQuote::default().merge(&json!({"lp": 4.2}), NOW);
        assert!(!snapshot.quote_at(NOW + 120_000).unwrap().stale);
        assert!(snapshot.quote_at(NOW + 120_001).unwrap().stale);
        snapshot.connected = false;
        assert!(snapshot.quote_at(NOW).unwrap().stale);
        snapshot.connected = true;
        snapshot.error = Some("disconnected".into());
        assert_eq!(
            snapshot.quote_at(NOW).unwrap().error.as_deref(),
            Some("disconnected")
        );
        snapshot.error = None;
        snapshot.quote = PartialQuote::default()
            .merge(&json!({"lp": 4.2, "lp_time": (NOW + 61_000) / 1000}), NOW);
        assert!(snapshot.quote_at(NOW).unwrap().stale);
    }

    #[test]
    fn handler_requires_exact_identity_and_session_and_keeps_retained_errors_stale() {
        let (updates, _) = watch::channel(Snapshot::default());
        let (failed, failure) = watch::channel(false);
        let handler = QuoteHandler {
            partial: Mutex::new(PartialQuote::default()),
            updates: updates.clone(),
            failed,
        };
        for (session, symbol) in [("other", SYMBOL), (SESSION, "TVC:US10"), (SESSION, "US10Y")] {
            handler.handle_quote_data(&[
                json!(session),
                json!({"n": symbol, "s": "ok", "v": {"lp": 4.2}}),
            ]);
            assert!(updates.borrow().quote.is_none());
        }
        handler.handle_quote_data(&[
            json!(SESSION),
            json!({"n": SYMBOL, "s": "ok", "v": {"lp": 4.2}}),
        ]);
        assert_eq!(updates.borrow().quote.as_ref().unwrap().last, 4.2);
        handler.notify_error(tradingview::Error::Internal("secret token".into()), &[]);
        assert!(*failure.borrow());
        let cached = updates
            .borrow()
            .quote_at(Utc::now().timestamp_millis())
            .unwrap();
        assert!(cached.stale);
        assert!(!cached.error.unwrap().contains("secret"));
        handler.handle_quote_data(&[json!(SESSION), json!({"n": SYMBOL, "s": "error"})]);
        assert!(handler.partial.lock().unwrap().last.is_none());
    }

    #[tokio::test]
    async fn cached_requests_do_not_start_python_or_change_receipt() {
        let feed = TreasuryFeed::new();
        // Install an inert lifecycle task instead of opening a network connection.
        let (stop, _) = watch::channel(false);
        *feed.task.lock().unwrap() = Some(FeedTask {
            stop,
            _thread: std::thread::spawn(|| {}),
        });
        let quote = PartialQuote::default()
            .merge(&json!({"lp": 4.2}), NOW)
            .unwrap();
        feed.updates.send_replace(Snapshot {
            quote: Some(quote),
            connected: true,
            error: None,
        });
        let (first, second) = tokio::join!(feed.get(), feed.get());
        assert_eq!(first.unwrap().received_at, second.unwrap().received_at);
    }

    #[tokio::test]
    async fn shutdown_signal_and_initial_errors_are_bounded() {
        let feed = TreasuryFeed::new();
        let (stop, receiver) = watch::channel(false);
        *feed.task.lock().unwrap() = Some(FeedTask {
            stop,
            _thread: std::thread::spawn(|| {}),
        });
        feed.updates
            .send_modify(|s| s.error = Some("TradingView connection error".into()));
        assert_eq!(
            feed.get().await.unwrap_err(),
            "TradingView connection error"
        );
        feed.shutdown();
        assert!(*receiver.borrow());
    }

    #[tokio::test]
    async fn initial_wait_times_out_without_killing_the_shared_feed() {
        let feed = TreasuryFeed::new();
        let (stop, receiver) = watch::channel(false);
        *feed.task.lock().unwrap() = Some(FeedTask {
            stop,
            _thread: std::thread::spawn(|| {}),
        });
        assert_eq!(
            feed.wait_for_quote(Duration::from_millis(5))
                .await
                .unwrap_err(),
            "TradingView US10Y first quote timed out"
        );
        assert!(!*receiver.borrow());
        feed.updates.send_modify(|s| {
            s.quote = PartialQuote::default().merge(&json!({"lp": 4.2}), NOW);
            s.connected = true;
        });
        assert_eq!(feed.get().await.unwrap().last, 4.2);
    }

    #[tokio::test]
    async fn dedicated_runtime_exits_after_shutdown() {
        let feed = TreasuryFeed::new();
        feed.ensure_started().unwrap();
        feed.shutdown();
        let task = feed.task.lock().unwrap().take().unwrap();
        tokio::time::timeout(
            Duration::from_secs(3),
            tokio::task::spawn_blocking(move || task._thread.join().unwrap()),
        )
        .await
        .expect("native feed thread stopped")
        .unwrap();
        assert_eq!(
            feed.updates.borrow().error.as_deref(),
            Some("TradingView feed stopped")
        );
    }

    #[tokio::test]
    #[ignore = "contacts the public TradingView quote endpoint"]
    async fn live_native_us10y() {
        let feed = TreasuryFeed::new();
        let result = feed.get().await;
        feed.shutdown();
        let quote = result.expect("native TradingView quote");
        assert_eq!(quote.provider_symbol, SYMBOL);
        assert!(quote.last.is_finite());
        assert!(DateTime::parse_from_rfc3339(&quote.received_at).is_ok());
        eprintln!("{}", serde_json::to_string(&quote).unwrap());
    }
}
