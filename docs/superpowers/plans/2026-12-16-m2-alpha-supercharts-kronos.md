# Milestone M2: `F2` ORCA Alpha Supercharts, Paper Trading, Footprint, Detached Viewports & Pure-Rust Kronos (`candle`)

> **For agentic workers:** Execute Phase M2A (`F2` ORCA Alpha Supercharts & Persistence) first, followed immediately by Phase M2B (Pure-Rust Kronos `candle` + numerical parity + chart forecast overlay).

**Spec:** [2026-12-16-tauri-to-egui-migration-design.md](file:///home/wign/Projects/orca-enterprise/docs/superpowers/specs/2026-12-16-tauri-to-egui-migration-design.md)  
**API Audit:** [m0-egui-charts-api-audit.md](file:///home/wign/Projects/orca-enterprise/docs/superpowers/plans/m0-egui-charts-api-audit.md)

## Global Constraints
- Stay on unmodified upstream `egui-charts 0.3.0-alpha.2` (`#5ae0b607`) with `egui 0.37` / `eframe 0.37`.
- Zero `tauri::*` imports and zero Python runtime invocations in `crates/`.
- Maintain exactly 10 SQLite tables (`schema_version = 6` via `ALTER TABLE` + one-way best-effort migration preserving raw legacy payloads).
- Never block `eframe::App::logic` or `eframe::App::ui` on network I/O, heavy PiaScript backtests, or Kronos inference.

## Phase M2A: `F2` ORCA Alpha Workspace & Persistence
1. **Task 1 (`orca-core`):** SQLite `schema_version = 6` (`legacy_payload_json` archive columns, KlineCharts → `egui-charts` best-effort drawing/indicator migration, typed CRUD for drawings, indicators, alerts, paper accounts, and chart layouts) + `CoreEvent::FootprintLoaded`.
2. **Task 2 (`orca-app/src/charts/`):** `ReplayController` (`replay.rs`) + `OrcaChartPanel` M2 wrappers (chart types, 130+ study browser, drawing tool activation/persistence/clear, markers, price lines, and PNG snapshot export).
3. **Task 3 (`orca-app/src/views/alpha/piascript.rs`):** PiaScript editor, async `PiaScriptEngine` invocation, backtest summary/trades table, and `CustomIndicator` + `Marker` chart overlay adapters.
4. **Task 4 (`orca-app/src/views/alpha/{paper,alerts}.rs`):** Paper Trading engine, CSV/TSV/shorthand `parse_positions_text` + Import/Export modal, SL/TP auto-close, entry/SL/TP `PriceLine` overlays, and Alerts engine.
5. **Task 5 (`orca-app/src/charts/footprint.rs`, `views/alpha/screener.rs`):** Pure `egui::Painter` Footprint canvas (3x imbalance, POC, profile, delta/cum strip) + Stock Screener bottom dock.
6. **Task 6 (`orca-app/src/detached.rs`, `views/alpha/mod.rs`, `app.rs`):** Single-chart detached OS viewports via `show_viewport_immediate`, multi-tab `AlphaWorkspaceState` (top toolbar, left drawing toolbar, collapsible bottom dock), and full `OrcaApp` + SQLite wiring.

## Phase M2B: Pure-Rust Kronos (`candle`) & Numerical Parity (Next Phase)
7. Port `runtime/kronos/{module,kronos}.py` (`KronosTokenizer`, `BSQuantizer`, `TransformerBlock`, `RMSNorm`, `HierarchicalEmbedding`, `DependencyAwareLayer`, `DualHead`, 6-trajectory × 12-bar forecast sampling) to `crates/orca-core/src/kronos/` using `candle-core`, `candle-nn`, and `safetensors` with SHA-256 verified model loading (`runtime/model-manifest.json`).
8. Verify strict `f32` numerical parity against a PyTorch reference fixture before M6 cutover, and render the `q10`/`q50`/`q90` 12-bar right-whitespace forecast band via `egui_charts::chart::Primitive` (`Primitive::autoscale_info` + `Chart::time_to_index`).
