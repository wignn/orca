# M0 Audit: `userFRM/egui-charts` Public API & M1/M2/M3 Readiness

**Date:** 2026-12-16  
**Scope:** Task 8 integration verification and technical audit of `egui-charts` for ORCA Enterprise native milestones M1–M3 (`OrcaChartPanel`, `OrcaDatafeed`, PiaScript plots, Kronos Candle forecasts, Paper Trading SL/TP overlays, and AI Agent drawing CRUD + SQLite persistence).

---

## 1. Locked Crate Version & Git Revision

Verified directly in `/home/wign/Projects/orca-enterprise/Cargo.lock` (lines 1348–1352) and Cargo's checked-out source at `/home/wign/.cargo/git/checkouts/egui-charts-7e9f8979606fedc2/5ae0b60/Cargo.toml` (lines 1–5):

| Property | Verified Value |
|---|---|
| Crate name | `egui-charts` |
| Version | `0.3.0-alpha.2` |
| Git source | `git+https://github.com/userFRM/egui-charts?branch=main#5ae0b6071e41fe3ff8e507e9dbfbaa498aa36593` |
| Short revision | `#5ae0b607` |
| Rust edition / MSRV | `edition = "2024"`, `rust-version = "1.95"` |
| `egui` compatibility | `0.37` (matched with workspace `egui = "0.37"` / `eframe = "0.37"`) |
| Enabled features (`crates/orca-app/Cargo.toml`) | `default` features (`ui`, `locales`, `timezones`, `csv`, `png-export`, transitively enabling `widget`, `drawings`, `studies`, `icons`) |

---

## 2. Historical Pagination & Live Bar Streaming (`Datafeed` vs Direct `BarData` / `Chart` Mutation)

> **Naming note:** `egui-charts 0.3.0-alpha.2` (`#5ae0b607`) exposes **`egui_charts::data::Datafeed`** (`src/data/mod.rs:176-260`), not a trait named `DataSource`.

### Option A: `egui_charts::data::Datafeed` + Chart-Managed Pump (Recommended for M1+)
- **`egui_charts::data::Datafeed`** (`src/data/mod.rs:176`):
  - `capabilities(&self, reply: Reply<FeedCapabilities>)` (`:182`)
  - `resolve(&self, symbol: &str, reply: Reply<Instrument>)` (`:194`)
  - `history(&self, request: HistoryRequest, reply: Reply<HistoryPage>)` (`:212`) — serves bounded `[request.since, request.before)` windows up to `request.count`.
  - `subscribe(&self, subscription: Subscription)` (`:217`) / `unsubscribe(&self, id: SubscriptionId)` (`:238`) — pushes live updates asynchronously through `subscription.sink` (`Sink::push_bar`, `Sink::push_tick`, etc.) and wakes egui on push.
  - `trades(&self, request: TradeRequest, reply: Reply<TradePage>)` (`:252`), plus footprint and depth history methods (`src/data/mod.rs`).
- **Chart orchestration (`src/widget/builder.rs:936`, `src/widget/feed/mod.rs`, `src/widget/feed/pump.rs`):**
  - Attaching `ChartBuilder::new().with_feed(Arc<dyn Datafeed>)` lets `Chart::show` pump scroll-back pagination (`SCROLL_BACK_MARGIN = 150`, `MIN_SCROLL_BACK_PAGE = 600` in `src/widget/feed/mod.rs:36-39`), handle retries/backoff, trigger reloads automatically on `Chart::set_symbol` (`src/widget/feed/mod.rs:805`) and `Chart::set_timeframe` (`src/widget/feed/mod.rs:944`), and merge bars using `BarClock` (`src/model/clock.rs:27, 143`) and `merge()` (`src/data/merge.rs`).

### Option B: Direct Imperative Mutation via `Chart::set_data` & `Chart::update` (Used in M0)
- **`Chart::new(BarData::from_bars(bars))` / `Chart::set_data(SeriesId::MAIN, Vec<Bar>)`** (`src/model/bar/bar_data.rs:40`, `src/widget/series/mod.rs:151`): replaces all main-series bars, sorts, deduplicates, and filters invalid OHLCV rows via `merge::clean` + `merge::valid` (`src/data/merge.rs:190-198`).
- **`Chart::update(SeriesId::MAIN, Bar)`** (`src/widget/series/mod.rs:222`): merges a bar by `self.clock().bar_open(bar.time)`.
- **Verified M0 Pitfall & Workaround:** Without a `Datafeed`, `Chart::clock()` returns `BarClock::exact()` (`src/widget/feed/mod.rs:1483-1488`), where `bar_open(t) == t`. Directly calling `chart.update(..., Bar::new(tick_time, ...))` with raw millisecond `MarketTick` timestamps would insert one mini-bar per tick instead of updating the active candle. M0 `OrcaChartPanel::apply_tick` resolves this by instantiating `BarClock::new(parse_timeframe(&self.timeframe))` (`src/model/clock.rs:41`), aggregating the incoming `MarketTick` into `self.chart.bars(SeriesId::MAIN).last()` while preserving `last.time` inside the same candle bucket, or opening a new `tick_bucket` bar when the bucket advances.
- **Manual scroll-back hook (if keeping Option B):** `Chart::bars_in_logical_range` (`src/widget/series/mod.rs:566`) reports `bars_before`, letting the host invoke `CoreServices::pia().get_candles_with_fallback(..., Some(oldest_ts))`. However, M1 should wrap `CoreServices::pia()` + `TickHub` into an `OrcaDatafeed: Datafeed` so scroll-back pagination, session-aware `BarClock` alignment, and footprint/depth streams work natively.

---

## 3. Programmatic Drawing CRUD & SQLite Serde Persistence (AI Agent & Storage)

### CRUD Surface
- **Create:** `Chart::create_drawing(&mut self, mut drawing: Drawing, points: &[(DateTime<Utc>, f64)]) -> Result<usize, DrawingError>` (`src/widget/drawing_api.rs:56-65`).
  - Supports ~80 tool variants in `DrawingToolType` (`src/config/drawing_tool/mod.rs:53-260`), including `TrendLine`, `Ray`, `InfoLine`, `ExtendedLine`, `HorizontalLine`, `HorizontalRay`, `VerticalLine`, `ParallelChannel`, `RegressionTrend`, `FibonacciRetracement`, `Rect`, `TextLabel`, `AnchoredText`, `LongPos`, `ShortPos`, and `Forecast`.
  - Accepts UTC timestamps + prices directly (including timestamps before loaded history or in right-side whitespace) and validates anchors via `DrawingError::{UnknownDrawing, Locked, NonFinitePrice, Invalid}` (`src/widget/drawing_api.rs:11-24`).
- **Read / Update:**
  - `Chart::drawing_points(&self, id: usize) -> Option<Vec<(DateTime<Utc>, f64)>>` (`src/widget/drawing_api.rs:72`)
  - `Chart::set_drawing_points(&mut self, id: usize, points: &[(DateTime<Utc>, f64)]) -> Result<(), DrawingError>` (`src/widget/drawing_api.rs:87`)
  - Tool configurators on `Chart`: `set_line_measurements`, `set_fibonacci_config`, `set_vwap_config`, `set_regression_trend_config`, `set_projection_config`, `set_position_readout`, `set_position_style`, `set_annotation_marker`, `drawing_pane`, and `move_drawing_to_pane` (`src/widget/drawing_api.rs`).
- **Delete & `clear_chart_drawings` Mapping:**
  - `Chart::delete_selected_drawings(&mut self)` (`src/widget/drawing_api.rs:706`) deletes selected unlocked drawings.
  - ID-based deletion lives on `DrawingManager` (`Chart::drawings(&self)` / `Chart::drawings_mut(&mut self)`, `src/widget/mod.rs:1296, 1305`):
    - `DrawingManager::delete_drawing(&mut self, id: usize)` (`src/drawings/manager/edit.rs:25`)
    - `DrawingManager::delete_drawings(&mut self, ids: &[usize])` (`src/drawings/manager/edit.rs:129`)
  - **Gap noted (host-solvable in ~10 LOC, no fork required):** Neither `Chart` nor `DrawingManager` provides a single `clear_chart_drawings()` method, and `delete_drawings` preserves `drawing.locked == true` items. An AI Agent wrapper on `OrcaChartPanel` can implement `clear_chart_drawings()` trivially by collecting IDs (`chart.drawings().drawings.iter().map(|d| d.id).collect()`), optionally clearing `locked` or keeping locked user lines per tool semantics, and calling `chart.drawings_mut().delete_drawings(&ids)` inside `chart.user_action(...)` so `Ctrl+Z` undo still works cleanly. Notice also `Chart::set_symbol` automatically swaps per-symbol `DrawingManager` state (`src/widget/feed/mod.rs:824-860`).

### Serde Persistence for SQLite
- **Full-chart JSON export/import:**
  - `Chart::save_drawings(&self) -> Result<DrawingStorage, SaveError>` (`src/widget/anchors.rs:134`)
  - `Chart::load_drawings(&mut self, json: &str) -> Result<Vec<SkippedDrawing>, LoadError>` (`src/widget/anchors.rs:198`)
  - `DrawingStorage::to_json(&self) -> Result<String, SaveError>` (`src/drawings/persistence.rs:516`) and `DrawingStorage::from_json(json: &str) -> Result<(Self, Vec<SkippedDrawing>), LoadError>` (`src/drawings/persistence.rs:572`).
- **Coordinate Stability:** Anchors serialize as `StoredCoord { ts_ms: i64, subms_ns: u32, price: f64 }` (`src/drawings/persistence.rs:55-90`), completely decoupled from pixel coordinates and bar indices, so SQLite-restored drawings align accurately across resolution switches, zoom/pan, and prepended history.
- **Incremental Sync Option:** `DrawingManager::pending_sync` emits `DrawingSyncAction::{SaveDrawing, UpdateDrawing, Delete, RestoreDrawings}` (`src/drawings/manager/mod.rs:41-51`) if M2/M3 binds directly to `chart_drawings` rows per edit rather than whole-document snapshots.

---

## 4. Coordinate Transforms, Overlay Hooks & M1/M2 Go/No-Go Verdict

### Verified Screen ↔ Price/Time Coordinate Transforms
- **Combined pane mapping (`Chart::get_chart_mapping` → `ChartMapping`):** `src/widget/mod.rs:1103`, `src/chart/coords/mod.rs:18-242`:
  - `idx_to_x(usize) -> f32`, `index_to_x(f64) -> f32`, `x_to_idx(f32) -> usize`, `x_to_idx_f64(f32) -> f64` (`src/chart/coords/mod.rs:93-146`).
  - `price_to_y(f64) -> f32`, `y_to_price(f32) -> f64` (`src/chart/coords/mod.rs:190-198`), `to_screen` / `from_screen` (`:212-220`).
  - Direct widget wrappers: `Chart::index_to_x` / `Chart::x_to_index` (`src/widget/time_scale.rs:372, 385`).
- **Time ↔ fractional bar index with future extrapolation:**
  - `Chart::index_to_time(f64) -> Option<DateTime<Utc>>` (`src/widget/time_scale.rs:276`) and `Chart::time_to_index(DateTime<Utc>) -> Option<f64>` (`src/widget/time_scale.rs:289`), backed by `crate::model::bar::time::{time_at_with_timeframe, index_at_with_timeframe}` (`src/model/bar/time.rs:159-260`).
  - Both interpolate between loaded bars **and extrapolate into right-side future whitespace** past `bars.last().time` using the active timeframe step (or edge spacing when no timeframe is set).
- **Per-series scale mapping (including Log / Percentage / IndexedTo100):**
  - `Chart::series_price_map(SeriesId) -> Option<PriceMap>` (`src/widget/series/options.rs:915`), exposing `PriceMap::{price_to_y, y_to_price, translate_price, range, transform}` (`src/scales/pricescale.rs:637-919`).

### Feature Fit for M1–M2 Overlays
1. **PiaScript Plots, Bands & Signals (M2):**
   - `studies::CustomIndicator` (`src/studies/custom.rs`, re-exported at `src/studies/mod.rs:110`) + `Chart::add_indicator` (`src/widget/studies.rs:294`) support runtime closure/incremental calculations returning multi-line outputs, histograms, background fills/gradients/zones (`StudyFill`, `StudyGradient`, `StudyZone`), overlay or sub-pane placement, and crosshair value readouts.
   - Trade/strategy shapes (`plotshape` / fills) map onto `Chart::set_markers(SeriesId::MAIN, Vec<Marker>)` (`src/widget/series/mod.rs:611`, `src/model/markers.rs:114-180`) with `MarkerShape`, `MarkerPos`, `MarkerZOrder`, and `PointerTarget::Marker` hover tooltips.
2. **Kronos Candle Future-Timestamp Forecast Bands (M2):**
   - `Primitive` (`src/chart/primitives.rs:479-602`) attached via `Chart::attach_primitive(SeriesId::MAIN, ...)` (`src/widget/primitives.rs:295`) provides `PrimitivePass::{Below, Series, Above}` painter hooks, `price_axis_labels`, `time_axis_labels`, `hit_test_result`, and crucially **`Primitive::autoscale_info`** (`src/chart/primitives.rs:562`) so future confidence intervals can widen the right price axis automatically without modifying historical bars.
   - **Verified nuance to account for in M2:** Inside `Primitive::draw`, `PrimitiveView::time_to_x(time)` calls `crate::model::index_at(self.bars, time)` (`src/chart/primitives.rs:392-394`), which infers whitespace step from the trailing 16 bars (`timeframe: None`) rather than the chart's explicit `Timeframe` (`src/model/bar/time.rs:205`). For 24/7 crypto this matches identically; for equities/FX with weekend gaps or calendar months, ORCA should convert future timestamps via `Chart::time_to_index(future_ts)` (which *does* apply `timeframe` and `timezone`, `src/widget/time_scale.rs:289`) into cached fractional indices and draw with `view.index_to_x(index)`.
3. **Draggable Paper Trading Entry / SL / TP Lines (M2):**
   - **Built-in upstream engine:** `egui_charts::chart::render_trading_lines` (`src/chart/rendering/trading_lines/mod.rs:477`) together with `ui::trading::Trading` (`src/ui/trading/mod.rs:75`) already renders live position lines, limit/stop orders, and TP/SL brackets over `ChartMapping`, handles line/button dragging + price-axis tags, and emits **`TradingLineAction::{Modify, Exit, Close, Reverse, Cancel, Edit, Protect}`** (`src/chart/rendering/trading_lines/mod.rs:32-53`).
   - **Alternative lightweight path:** If ORCA prefers decoupled Paper Trading visuals without constructing upstream `Order`/`Position` models, an interactive `Primitive` implementing `hit_test_result` (`PrimitiveHit`, `src/chart/primitives.rs:236`) + `ChartMapping::y_to_price` drag handling + `Chart::add_price_line` / `update_price_line` (`src/widget/series/mod.rs:682-730`) accomplishes draggable SL/TP lines entirely inside `orca-app`.
4. **Theme Isolation Caveat (Resolved in M0):**
   - `Chart::set_theme(ctx, &theme)` (`src/widget/mod.rs:1131-1137`) calls `crate::theme::apply_to_egui(ctx, theme)`, overwriting `egui`'s global `Style` and replacing fonts with bundled Roboto.
   - Using `ChartBuilder::with_theme(...)` (`src/widget/builder.rs:964`) and `Chart::set_theme_override(Some(...))` (`src/widget/mod.rs:1145-1151`) scopes colors cleanly per chart so ORCA's `OrcaTheme` Bloomberg Black-Glass typography and global widget spacing remain untouched.

---

## 5. Final Verdict: Go / No-Go for M1 & M2

- **Verdict: GO on unmodified upstream `egui-charts` (`0.3.0-alpha.2`, rev `#5ae0b607`) pinned via `Cargo.lock`.**
- **Rationale:** Every M1 and M2 requirement — paged historical/streaming feeds (`Datafeed`), programmatic AI drawing CRUD and SQLite persistence (`create_drawing` + `DrawingManager` + `DrawingStorage`), PiaScript plots and markers (`CustomIndicator` + `set_markers`), Kronos future-timestamp confidence bands with price-axis autoscaling (`Primitive::autoscale_info` + `Chart::time_to_index` whitespace extrapolation), and interactive Paper Trading SL/TP brackets (`render_trading_lines` / `TradingLineAction` or interactive `Primitive` + `PriceLine`) — is directly supported by public APIs in upstream `#5ae0b607`.
- **Policy Recommendation:** Keep `Cargo.lock` pinned to `#5ae0b607` until M2 overlay development is ready for an intentional bump, and do **not** maintain a fork unless M2 discovers a specific rendering/hit-test customization in `render_trading_lines` or `PrimitiveView` that cannot be handled cleanly in ORCA's wrapper layer.
