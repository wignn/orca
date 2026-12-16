# Milestone M1: `F1` Monitor, `OrcaDatafeed` Quick Chart & Native HLS LiveTV Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the complete native `F1` Monitor workspace in `orca-app`: `egui-charts` backed by an async `OrcaDatafeed` (historical pagination + live ticks + EMA20/EMA50 + Volume), Watchlist/Cross-Asset/Market Movers, L2 Orderbook + Depth Chart + Trade Tape, Institutional News Wire, Macro Calendar, US Liquidity, Fear & Greed, and the native in-app HLS LiveTV `ffmpeg` video/audio pipeline.

**Architecture:** `orca-core` extends `CoreEvent` and exposes normalized feed snapshots (prices, orderbook, news, calendar, US liquidity, fear & greed, treasury US10Y) without blocking the UI thread. `orca-app` wires an `OrcaDatafeed` (`egui_charts::data::Datafeed`) directly into `PiaService`, renders all `F1` Monitor panels under `crates/orca-app/src/views/monitor/`, and manages `ffmpeg` (plus optional `yt-dlp`) child-process lifecycles under `crates/orca-app/src/media/live_tv.rs` with strict shutdown cleanup.

**Tech Stack:** Rust (`>= 1.95`), `egui 0.37`, `eframe 0.37`, `egui-charts 0.3.0-alpha.2` (`#5ae0b607`, unmodified upstream), `orca-core`, `tokio`, `serde_json`, `chrono`, `open`, `ffmpeg` CLI sidecar/PATH (`yt-dlp` optional on PATH).

**Spec:** [2026-12-16-tauri-to-egui-migration-design.md](file:///home/wign/Projects/orca-enterprise/docs/superpowers/specs/2026-12-16-tauri-to-egui-migration-design.md)  
**M0 API Audit:** [m0-egui-charts-api-audit.md](file:///home/wign/Projects/orca-enterprise/docs/superpowers/plans/m0-egui-charts-api-audit.md)

## Global Constraints

- Stay on unmodified upstream `egui-charts 0.3.0-alpha.2` (`#5ae0b607`) with `egui 0.37` / `eframe 0.37`.
- Zero `tauri::*` imports and zero Python runtime/subprocesses in `crates/`.
- Never block `eframe::App::logic` or `eframe::App::ui` with `block_on`, synchronous HTTP, SQLite, or blocking process reads.
- Never hold `Arc<CoreServices>` inside tasks spawned on `CoreServices` runtime (use `EventSink`, `cancel_flag()`, and individual service `Arc`s).
- LiveTV presets MUST be 4 direct public HLS `.m3u8` URLs (so `ffmpeg` alone works reliably); `yt-dlp` is strictly optional on `PATH` for custom YouTube URLs, with safe fallback UI + external browser launch if binaries are missing.
- Every `ffmpeg` / `yt-dlp` / audio child process MUST be killed & reaped on channel switch, stop, view hide (when muted), `Drop`, and `OrcaApp::on_exit`.
- Maintain Linux + Windows compatibility and zero warnings under `cargo clippy --workspace --all-targets -- -D warnings`.

## Review Focus

1. **Linux debug linking performance (`Cargo.toml`):** Full dependency DWARF debuginfo created a ~778 MB `orca-app` test binary that hung `ld.lld`. Setting `[profile.dev.package."*"] debug = false` must keep workspace tests fast and clean. (Pinned in Task 1)
2. **Zombie `ffmpeg` / `yt-dlp` subprocesses & malformed frame reads:** Partial stdout reads, non-zero `ffmpeg` exits, rapid channel switching, or abrupt `LiveTvPlayer::drop` must terminate child processes cleanly without leaking zombies or panicking on short frame buffers. (Pinned in Task 6)
3. **Scroll-back history & empty/stale feed responses in `OrcaDatafeed`:** Rapid symbol/timeframe switches, empty/NaN candle payloads, or network errors must never stall `egui-charts`'s `Reply<HistoryPage>` or panic `BarClock` aggregation. (Pinned in Task 2)
4. **Malformed/partial F1 feed payloads (Orderbook, News, Calendar, US Liquidity, Fear & Greed):** Missing JSON fields, unsorted bid/ask ladders, inverted spreads, or null metrics must render graceful fallback states without dividing by zero or panicking. (Pinned in Tasks 3, 4, 5)
5. **Hidden-view polling & muted LiveTV pause:** Leaving `F1` Monitor must pause F1-only orderbook/monitor polls and stop muted LiveTV playback so background views waste zero CPU/bandwidth. (Pinned in Task 7)

---

## File Structure

- `Cargo.toml` — Add `[profile.dev.package."*"] debug = false` to eliminate Linux `ld.lld` debuginfo hang.
- `crates/orca-core/src/lib.rs` — Extend `CoreEvent` with `PricesLoaded`, `OrderbookLoaded`, `NewsLoaded`, `CalendarLoaded`, `UsLiquidityLoaded`, `FearGreedLoaded`, `TreasuryLoaded` and forward `RealtimeEvent::Orderbook` from `PiaService`.
- `crates/orca-app/src/charts/datafeed.rs` — `OrcaDatafeed` implementing `egui_charts::data::Datafeed` (`capabilities`, `resolve`, `history`, `subscribe`, `unsubscribe`) backed by `PiaService` + `EventSink` + `cancel_flag`.
- `crates/orca-app/src/charts/mod.rs` — Upgrade `OrcaChartPanel` to support `OrcaDatafeed` attachment, default EMA20 + EMA50 overlay indicators, Volume histogram, timeframe selector, and detach callback hook while keeping offline sample-bar fallback.
- `crates/orca-app/src/views/mod.rs` — Views module root exporting `monitor`.
- `crates/orca-app/src/views/monitor/models.rs` — Typed decoders & pure view models for Watchlist rows, Cross-Asset groups, Market Movers, L2 Orderbook + Depth curve + Tape prints, News items, Macro Calendar rows, US Liquidity, and Fear & Greed.
- `crates/orca-app/src/views/monitor/watchlist.rs` — Watchlist table (sparklines, PERP/SPOT badges, direction flash), Cross-Asset grouped panel (with US10Y Treasury), and Market Movers panel.
- `crates/orca-app/src/views/monitor/orderbook.rs` — L2 Orderbook bid/ask ladder (wall highlight, spread/mid), custom `egui::Painter` cumulative depth chart, and live Trade Tape / `TickPulse`.
- `crates/orca-app/src/views/monitor/feeds.rs` — Institutional News Wire (symbol context filter + search + SYNC), Macro Calendar (country/impact filters), US Liquidity panel, and Fear & Greed gauge panel.
- `crates/orca-app/src/media/mod.rs`, `crates/orca-app/src/media/live_tv.rs` — `LiveTvPlayer` + `LiveTvPanel`: 4 direct HLS `.m3u8` presets + custom URL, `ffmpeg` RGBA pipe decoder → `egui::TextureHandle`, optional `yt-dlp` YouTube resolver, mute/unmute audio control, safe missing-binary fallback, and strict child-process cleanup.
- `crates/orca-app/src/views/monitor/mod.rs` — `MonitorState` + responsive Bloomberg multi-pane `F1` Monitor grid wiring all sub-panels and non-blocking polling cadence.
- `crates/orca-app/src/app.rs` & `crates/orca-app/src/main.rs` — Mount `MonitorState`, `OrcaDatafeed`, `LiveTvPlayer`, periodic F1 refresh scheduler, and `on_exit` LiveTV cleanup.

---

### Task 1: Fast Dev Linking Profile & `CoreEvent` Feed Extensions in `orca-core`

**Files:**
- Modify: `Cargo.toml`
- Modify: `crates/orca-core/src/lib.rs`
- Test: `crates/orca-core/src/lib.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `crate::pia::RealtimeEvent`, `crate::treasury::TreasuryQuote`
- Produces:
  - `CoreEvent` variants: `PricesLoaded(serde_json::Value)`, `OrderbookLoaded { symbol: String, payload: serde_json::Value }`, `NewsLoaded(serde_json::Value)`, `CalendarLoaded(serde_json::Value)`, `UsLiquidityLoaded(serde_json::Value)`, `FearGreedLoaded(serde_json::Value)`, `TreasuryLoaded(crate::treasury::TreasuryQuote)`
  - `map_realtime_event` maps `RealtimeEvent::Orderbook { symbol, payload }` → `Some(CoreEvent::OrderbookLoaded { symbol, payload })`

- [ ] **Step 1: Add `[profile.dev.package."*"] debug = false` to root `Cargo.toml`**

Verify plain `cargo test --workspace` now links fast on Linux without `-C linker-features=-lld`.

- [ ] **Step 2: Write failing test in `crates/orca-core/src/lib.rs`**

Assert `map_realtime_event(&RealtimeEvent::Orderbook { symbol: "BTCUSDT_PERP".into(), payload: json!({"bids": []}) })` returns `Some(CoreEvent::OrderbookLoaded { symbol: "BTCUSDT_PERP".into(), ... })` and `CoreServices::emit`/`drain_events` round-trips all new F1 `CoreEvent` variants.

- [ ] **Step 3: Run test to verify failure**

Run: `cargo test -p orca-core core_services_wires`
Expected: FAIL because new `CoreEvent` variants do not exist.

- [ ] **Step 4: Implement new `CoreEvent` variants and `Orderbook` mapping in `crates/orca-core/src/lib.rs`**

- [ ] **Step 5: Run full workspace tests & clippy**

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS (fast plain `cargo test --workspace` link + all tests green + 0 warnings).

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml crates/orca-core/src/lib.rs
git commit -m "feat(core): add F1 monitor CoreEvent variants and fast dev profile"
```

---

### Task 2: `OrcaDatafeed` (`egui_charts::data::Datafeed`) & Quick Chart EMA20/EMA50 + Volume

**Files:**
- Create: `crates/orca-app/src/charts/datafeed.rs`
- Modify: `crates/orca-app/src/charts/mod.rs`
- Test: `crates/orca-app/src/charts/datafeed.rs`, `crates/orca-app/src/charts/mod.rs`

**Interfaces:**
- Consumes: `orca_core::{pia::PiaService, pia::RealtimeEvent, market_ipc::MarketTick, EventSink}`, `egui_charts::data::{Datafeed, FeedCapabilities, HistoryPage, HistoryRequest, Instrument, Reply, Subscription, SubscriptionId}`
- Produces:
  - `charts::datafeed::OrcaDatafeed { pub fn new(rt: tokio::runtime::Handle, pia: Arc<PiaService>, repaint: Arc<dyn Fn() + Send + Sync>) -> Self; }` implementing `egui_charts::data::Datafeed`
  - `OrcaChartPanel::new_with_feed(symbol: &str, timeframe: &str, theme: &OrcaTheme, feed: Arc<OrcaDatafeed>) -> Self`
  - `OrcaChartPanel::enable_default_monitor_studies(&mut self)` (adds EMA20 amber + EMA50 cyan overlays + Volume histogram)
  - `OrcaChartPanel::set_symbol_and_timeframe(&mut self, symbol: &str, timeframe: &str)`

- [ ] **Step 1: Inspect `egui_charts::data::Datafeed` exact trait & `Chart::add_indicator` EMA signatures from checked-out `#5ae0b607`**

Check `src/data/mod.rs` and `src/studies/` in Cargo's git checkout so every trait method & indicator constructor matches verbatim.

- [ ] **Step 2: Write failing tests in `crates/orca-app/src/charts/datafeed.rs` and `mod.rs`**

1. `datafeed_capabilities_and_resolve_return_expected_instrument_metadata`
2. `datafeed_history_converts_pia_rows_and_handles_empty_or_malformed_safely` (Review Focus #3)
3. `monitor_quick_chart_attaches_ema20_and_ema50_indicators`

- [ ] **Step 3: Run tests to verify failure**

Run: `cargo test -p orca-app charts::`
Expected: FAIL.

- [ ] **Step 4: Implement `OrcaDatafeed` and upgrade `OrcaChartPanel`**

- `OrcaDatafeed::history` spawns on `self.rt` calling `pia.get_candles_with_fallback(...)` with `before` cursor for progressive scroll-back, converts via `parse_pia_bars`, and always completes `reply.ok(...)` / `reply.err(...)` (never dropping `reply` silently).
- `OrcaDatafeed::subscribe` registers a lightweight `PiaService` listener that pushes live `MarketTick`s for the subscribed symbol into `subscription.sink` and wakes egui; `unsubscribe` removes it cleanly.
- `OrcaChartPanel` attaches EMA(20) and EMA(50) indicators via `egui-charts` built-in study registry + keeps Volume enabled and `set_theme_override` synced.

- [ ] **Step 5: Run tests & clippy**

Run: `cargo test -p orca-app charts:: && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/orca-app/src/charts
git commit -m "feat(app): implement OrcaDatafeed for egui-charts with EMA20/EMA50 overlays"
```

---

### Task 3: F1 Monitor Data Models & Decoders (`Watchlist`, `Cross-Asset`, `Movers`, `Orderbook`, `News`, `Calendar`, `Liquidity`, `FearGreed`)

**Files:**
- Create: `crates/orca-app/src/views/mod.rs`
- Create: `crates/orca-app/src/views/monitor/models.rs`
- Modify: `crates/orca-app/src/main.rs` (declare `mod views;`)
- Test: `crates/orca-app/src/views/monitor/models.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `orca_core::{market_ipc::MarketTick, treasury::TreasuryQuote}`
- Produces:
  - `WatchlistRow`, `CrossAssetGroup`, `MarketMoverRow`, `OrderBookView` (`bids`, `asks`, `spread`, `mid`, `wall_threshold`), `TradeTapeEntry`, `NewsWireItem`, `MacroCalendarItem`, `UsLiquidityView`, `FearGreedView`
  - Pure decoder functions (`decode_prices_rows`, `group_cross_assets`, `compute_market_movers`, `decode_orderbook`, `decode_news_items`, `decode_calendar_items`, `decode_us_liquidity`, `decode_fear_greed`)

- [ ] **Step 1: Write failing unit tests in `crates/orca-app/src/views/monitor/models.rs`**

Cover:
1. `decode_orderbook_sorts_levels_computes_spread_mid_and_handles_malformed_json` (Review Focus #4: unsorted bids/asks, negative/NaN sizes, empty book, inverted spread).
2. `decode_us_liquidity_and_fear_greed_handle_partial_and_null_fields` (Review Focus #4).
3. `group_cross_assets_and_market_movers_rank_gainers_and_losers_by_category`.
4. `decode_news_and_calendar_filter_by_symbol_and_impact`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-app views::monitor::models::tests`
Expected: FAIL.

- [ ] **Step 3: Implement all pure typed decoders in `crates/orca-app/src/views/monitor/models.rs`**

Match the exact JSON payload schemas emitted by `orca-core` (`pia_get_prices`, `pia_get_orderbook`, `pia_get_news`, `pia_get_calendar`, `us_liquidity::get_us_liquidity`, `sentiment::get_market_fear_greed`, `treasury::TreasuryQuote`), rejecting non-finite numbers and safely formatting missing fields.

- [ ] **Step 4: Run tests & clippy**

Run: `cargo test -p orca-app views::monitor::models::tests && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-app/src/views crates/orca-app/src/main.rs
git commit -m "feat(app): add typed F1 monitor data decoders and view models"
```

---

### Task 4: F1 Watchlist, Cross-Asset Monitor, Market Movers & L2 Orderbook + Depth + Tape Panels

**Files:**
- Create: `crates/orca-app/src/views/monitor/watchlist.rs`
- Create: `crates/orca-app/src/views/monitor/orderbook.rs`
- Test: `crates/orca-app/src/views/monitor/orderbook.rs`, `crates/orca-app/src/views/monitor/watchlist.rs`

**Interfaces:**
- Consumes: `crate::theme::OrcaTheme`, `super::models::*`, `orca_core::market_ipc::MarketTick`
- Produces:
  - `render_watchlist_panel(...) -> Option<String>` (returns clicked symbol; supports Watchlist / Cross-Asset tab toggle, sparklines via `egui::Painter`, `PERP`/`SPOT` badges, live price flash, `US10Y` bond row)
  - `render_market_movers_panel(...) -> Option<String>` (category tabs + top gainers & losers)
  - `render_orderbook_panel(...)` (L2 bid/ask ladder with depth bars, wall highlight badge, spread/mid header, and custom `egui::Painter` cumulative depth chart)
  - `render_trade_tape_panel(...)` (live trade prints + `TickPulse` activity summary)

- [ ] **Step 1: Write failing helper tests for sparkline normalization, depth-curve point generation, and wall detection**

Test edge cases: flat prices (`min == max`), empty book, zero total volume, single-level wall threshold.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-app views::monitor::`
Expected: FAIL.

- [ ] **Step 3: Implement `watchlist.rs` and `orderbook.rs`**

Use clean `egui::Painter` primitives for sparklines and the cumulative bid/ask depth chart, respecting `OrcaTheme` colors (`up`, `down`, `amber`, `line`, `panel`).

- [ ] **Step 4: Run tests & clippy**

Run: `cargo test -p orca-app views::monitor:: && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-app/src/views/monitor/watchlist.rs crates/orca-app/src/views/monitor/orderbook.rs
git commit -m "feat(app): add F1 watchlist, cross-asset, market movers, L2 orderbook, depth chart, and tape panels"
```

---

### Task 5: F1 News Wire, Macro Calendar, US Liquidity & Fear & Greed Panels

**Files:**
- Create: `crates/orca-app/src/views/monitor/feeds.rs`
- Test: `crates/orca-app/src/views/monitor/feeds.rs`

**Interfaces:**
- Consumes: `crate::theme::OrcaTheme`, `super::models::*`
- Produces:
  - `NewsPanelAction` (`Sync`, `OpenArticle(NewsWireItem)`)
  - `render_news_wire_panel(...) -> Option<NewsPanelAction>` (symbol context toggle, search box, SYNC button, scrollable institutional wire)
  - `render_macro_calendar_panel(...) -> bool` (returns `true` if Refresh clicked; country & impact filters + actual/forecast/previous columns)
  - `render_us_liquidity_panel(...)` (score, classification, Net / Fed B/S / TGA / RRP, 4-week trend)
  - `render_fear_greed_panel(...)` (horizontal gauge bar via `egui::Painter`, score, label, component scores)

- [ ] **Step 1: Write failing unit tests for news symbol/search filtering and calendar country/impact filtering**

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-app views::monitor::feeds::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `feeds.rs`**

- [ ] **Step 4: Run tests & clippy**

Run: `cargo test -p orca-app views::monitor::feeds::tests && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-app/src/views/monitor/feeds.rs
git commit -m "feat(app): add F1 news wire, macro calendar, US liquidity, and fear & greed panels"
```

---

### Task 6: Native In-App HLS LiveTV Video/Audio Pipeline (`ffmpeg` RGBA Pipe + Optional `yt-dlp`)

**Files:**
- Create: `crates/orca-app/src/media/mod.rs`
- Create: `crates/orca-app/src/media/live_tv.rs`
- Modify: `crates/orca-app/src/main.rs` (declare `mod media;`)
- Test: `crates/orca-app/src/media/live_tv.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `crate::theme::OrcaTheme`, `orca_core::RepaintHook`, `open::that`
- Produces:
  - `media::live_tv::{LiveTvPreset, LiveTvStatus, LiveTvPlayer}`
  - `LIVE_TV_PRESETS: &[LiveTvPreset]` (4 direct public HLS `.m3u8` channels: `DW NEWS`, `FRANCE 24`, `AL JAZEERA`, `NHK WORLD`)
  - `LiveTvPlayer { pub fn new(repaint: RepaintHook) -> Self; pub fn play_preset(&mut self, id: &str); pub fn play_custom_url(&mut self, url: &str); pub fn stop(&mut self); pub fn set_muted(&mut self, muted: bool); pub fn set_view_active(&mut self, active: bool); pub fn shutdown(&mut self); pub fn show(&mut self, ui: &mut egui::Ui, theme: &OrcaTheme); }`

- [ ] **Step 1: Write failing unit tests in `crates/orca-app/src/media/live_tv.rs`**

Cover:
1. `all_builtin_presets_use_direct_https_hls_m3u8_urls`: asserts all 4 presets start with `https://` and end with `.m3u8` (no YouTube IDs in defaults).
2. `classify_stream_url_distinguishes_direct_hls_youtube_and_invalid`: asserts `.m3u8` → Direct, `youtube.com`/`youtu.be` → YouTube (requires optional `yt-dlp`), empty/`javascript:`/`file://` → rejected error.
3. `rgba_frame_reader_handles_eof_short_reads_and_drop_oldest` (Review Focus #2): feeds 2 full `4x2` RGBA frames + 1 truncated trailing frame into `read_rgba_frames`, verifying no panic and latest valid frame is retained.
4. `set_view_active_false_stops_playback_when_muted_and_keeps_playing_when_unmuted` (Review Focus #5).
5. `missing_binary_transitions_to_unavailable_status_cleanly` (Review Focus #2).

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-app media::live_tv::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `LiveTvPlayer` in `crates/orca-app/src/media/live_tv.rs`**

- Locate `ffmpeg` by checking sidecar directory next to executable (`ffmpeg` / `ffmpeg.exe`), then `PATH`. Locate optional `yt-dlp` on `PATH` only when user enters a custom YouTube URL.
- Spawn `ffmpeg -loglevel error -reconnect 1 -reconnect_streamed 1 -reconnect_delay_max 5 -i <url> -vf scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2 -r 24 -f rawvideo -pix_fmt rgba pipe:1` on a dedicated worker thread reading exact `640*360*4` frames into `Arc<Mutex<Option<VideoFrame>>>` and calling `repaint()`.
- Upload newest frame into a single reused `egui::TextureHandle` (`TextureOptions::LINEAR`) inside `show()`.
- Audio playback when unmuted: spawn optional `ffplay -nodisp -loglevel quiet -autoexit <url>` (or `mpv --no-video --really-quiet <url>` fallback) tracked alongside `ffmpeg` and killed immediately on mute, stop, channel switch, or `Drop`/`shutdown()`.
- Provide clean fallback UI showing status + "OPEN IN BROWSER" (`open::that`) if `ffmpeg` or `yt-dlp` is missing or the stream fails.
- Implement `Drop for LiveTvPlayer` calling `self.shutdown()` (`kill()` + `wait()` on all child processes).

- [ ] **Step 4: Run tests & clippy**

Run: `cargo test -p orca-app media::live_tv::tests && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-app/src/media crates/orca-app/src/main.rs
git commit -m "feat(app): add native in-app HLS LiveTV ffmpeg video/audio pipeline"
```

---

### Task 7: Assemble Complete `F1` Monitor Workspace, Polling Cadence & `OrcaApp` Wiring

**Files:**
- Create: `crates/orca-app/src/views/monitor/mod.rs`
- Modify: `crates/orca-app/src/app.rs`
- Test: `crates/orca-app/src/views/monitor/mod.rs`, `crates/orca-app/src/app.rs`

**Interfaces:**
- Consumes: Tasks 1–6 (`CoreEvent`, `OrcaDatafeed`, `OrcaChartPanel`, `watchlist`, `orderbook`, `feeds`, `LiveTvPlayer`)
- Produces:
  - `views::monitor::{MonitorState, MonitorAction}` wired cleanly into `OrcaApp`
  - Non-blocking F1 refresh scheduler (`MonitorPollTimers`: prices 5s/30s, orderbook 3s when F1 active, news 60s, calendar 5m, US liquidity 6h/15m retry, fear & greed 5m, treasury US10Y 30s)

- [ ] **Step 1: Write failing integration tests in `crates/orca-app/src/views/monitor/mod.rs` and `app.rs`**

1. `monitor_poll_scheduler_pauses_f1_only_feeds_when_hidden` (Review Focus #5): verifies orderbook & F1-only polls return `false` when `active_view != ViewId::Monitor` and fire when active.
2. `drain_backend_populates_monitor_orderbook_news_calendar_liquidity_and_fear_greed`: emits every new `CoreEvent` variant into `CoreServices`, calls `app.drain_backend()`, and verifies `app.monitor` stores each decoded snapshot cleanly.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-app`
Expected: FAIL.

- [ ] **Step 3: Implement `views/monitor/mod.rs` and wire into `crates/orca-app/src/app.rs`**

- Assemble the Bloomberg `F1` Monitor multi-pane layout:
  - Top row (weighted panels, never clipped at 1080px min width): Left **Watchlist / Cross-Asset**, Center **`OrcaChartPanel` (`OrcaDatafeed` + EMA20/EMA50 + Volume + TF selector + Detach hook)**, Right **News Wire** + **LiveTV**.
  - Bottom row: **L2 Orderbook + Depth Chart**, **Trade Tape / TickPulse**, **Fear & Greed**, **Macro Calendar**, **Market Movers**, **US Liquidity**.
- Wire `MonitorState` into `OrcaApp`:
  - Attach `OrcaDatafeed` to `OrcaChartPanel` once authenticated (retaining sample-bar preview when signed out / `offline_preview`).
  - Handle `MonitorAction::{SelectSymbol, RefreshNews, RefreshCalendar, OpenArticleUrl, DetachChart}`.
  - Notify `self.monitor.live_tv.set_view_active(self.active_view == ViewId::Monitor)` on view switches and call `self.monitor.live_tv.shutdown()` in `OrcaApp::on_exit`.
  - Run `poll_f1_feeds()` in `eframe::App::logic` without ever blocking UI.

- [ ] **Step 4: Run full workspace tests, clippy, and build**

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo build -p orca-app`
Expected: PASS (0 warnings, 0 errors, fast link!).

- [ ] **Step 5: Commit**

```bash
git add crates/orca-app/src/views/monitor crates/orca-app/src/app.rs
git commit -m "feat(app): assemble complete F1 Monitor workspace with OrcaDatafeed and LiveTV"
```
