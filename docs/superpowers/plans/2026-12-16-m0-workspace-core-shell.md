# Milestone M0: Cargo Workspace, `orca-core` Extraction & `egui` Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Establish the 2-crate side-by-side Rust workspace (`crates/orca-core` + `crates/orca-app`), extract all non-Tauri backend services (including the zero-Python port of `python/orca_market`), set up compatible local SQLite persistence and cross-OS Google OAuth/keyring, and ship a runnable `eframe 0.37` desktop shell with Bloomberg theme tokens, live PIA ticks, and an `egui-charts` integration smoke widget + API audit.

**Architecture:** A root Cargo workspace (`members = ["crates/orca-core", "crates/orca-app"]`, `exclude = ["src-tauri"]`) keeps legacy Tauri/React untouched as a live reference during M0–M5. `orca-core` owns a multi-threaded Tokio runtime, all domain/network/persistence modules behind a `CoreServices` facade, and emits coalesced `CoreEvent` batches over channels to `orca-app`, which renders on `eframe`/`egui 0.37` without ever blocking the UI thread.

**Tech Stack:** Rust (`>= 1.95`, verified `1.100.1`), `egui 0.37`, `eframe 0.37`, `egui-charts` (`https://github.com/userFRM/egui-charts`), `tokio 1`, `reqwest 0.12` (`rustls-tls`), `rusqlite` (`bundled`), `keyring 3` (`windows-native` + `sync-secret-service`/`crypto-rust`), `pia-sdk 0.1.1`, `tradingview-rs`, `directories`, `open`.

**Spec:** [2026-12-16-tauri-to-egui-migration-design.md](file:///home/wign/Projects/orca-enterprise/docs/superpowers/specs/2026-12-16-tauri-to-egui-migration-design.md)

**Scope Note (Phased Plans):** This plan covers **Milestone M0** only and ends with a working, testable desktop binary + pure-Rust backend crate. Subsequent milestones (M1 `F1` Monitor + LiveTV, M2 `F2` Alpha + Pure-Rust Candle Kronos + Footprint + Paper Trading, M3 AI Agent + Sentinel/Committee, M4 `F3` Heatmap + `F4` `walkers` Map, M5 `F5`–`F7` + Minisign Updater, M6 Cutover) will each get their own dedicated plan after M0 completes and locks in the verified `egui-charts` API surface.

## Global Constraints

- Rust toolchain `>= 1.95`; `egui 0.37` and `eframe 0.37` MUST match across the entire workspace to align with `userFRM/egui-charts`.
- Zero `tauri::*` imports or dependencies inside `crates/orca-core` or `crates/orca-app`; legacy `src-tauri/` and `src/` remain untouched and excluded from the workspace.
- Zero Python runtime or subprocesses for market/macro fallback (`python/orca_market` is ported to pure Rust in `orca-core`).
- OS keyring service MUST stay `dev.wign.orca.enterprise` (with read fallback to `dev.wign.pia`), and Google OAuth desktop loopback MUST stay `http://127.0.0.1:43827/oauth/callback`.
- Local SQLite MUST preserve the exact 10-table schema (`schema_version` v1–v5) of `pia-terminal.db`, but during M0–M5 `orca-app` MUST open an isolated dev copy (`pia-terminal-egui.db`) so SQLite WAL files never corrupt Tauri's `sql.js` database.
- Cross-OS first-class support: `cargo test --workspace` and `cargo check --workspace` MUST pass cleanly on Linux and Windows.
- Window chrome uses native OS decorations (`decorations: true`); `eframe::App::update` MUST never call `block_on` or perform synchronous network/disk I/O.

## Review Focus

1. **Invalid or non-SQLite legacy `pia-terminal.db` on first-run copy:** If an existing `pia-terminal.db` is truncated or lacks the 16-byte `SQLite format 3\0` header, `Database::open_isolated` must NOT overwrite/corrupt the legacy file and must return a structured error or initialize a clean `pia-terminal-egui.db` without panicking. (Pinned in Task 2)
2. **Headless Linux / unavailable OS keyring daemon:** When `keyring` fails with `NoStorageAccess` or `PlatformFailure` (common in CI or minimal Linux desktops), credential lookup must degrade cleanly to signed-out (`Ok(None)`) rather than crashing startup or panicking. (Pinned in Task 3)
3. **Malformed HTTP/JSON/NaN responses in pure-Rust `market_fallback`:** Non-200 HTTP responses, malformed JSON, missing fields, or unknown country codes in Binance/Yahoo/Stooq/Macro helpers must return clean `Err(String)` or structured fallback without panicking. (Pinned in Task 5)
4. **WebSocket tick bursts & slow UI consumer backpressure:** `RealtimeHub` must coalesce/bound queued ticks per symbol so rapid tick bursts cannot cause unbounded memory growth or stall the WS reader task. (Pinned in Task 4)
5. **`egui-charts` `0.3` pre-release API surface for custom overlays:** Before M2 planning, M0 must verify and record exact `egui-charts` crate APIs (coordinate transforms, programmatic drawing CRUD, future-timestamp projection capability) against the real resolved dependency. (Pinned in Task 8)

---

## File Structure

- `Cargo.toml` — Root workspace manifest (`members = ["crates/orca-core", "crates/orca-app"]`, `exclude = ["src-tauri"]`, shared workspace dependencies).
- `crates/orca-core/Cargo.toml` — Pure-Rust core dependencies (`tokio`, `reqwest`, `rusqlite`, `keyring`, `pia-sdk`, `tradingview-rs`, `directories`, `open`, `chrono`, `uuid`, `url`, `rustls`, `serde`, `serde_json`, `time`).
- `crates/orca-core/src/paths.rs` — Cross-OS `AppPaths` (`app_data_dir`, `legacy_db_path`, `dev_db_path`, `resource_dir`) matching Windows `%APPDATA%/dev.wign.orca.enterprise` and Linux `$XDG_DATA_HOME/dev.wign.orca.enterprise`.
- `crates/orca-core/src/tls.rs` — One-time `rustls` AWS-LC crypto provider initialization (ported from `src-tauri/src/tls.rs`).
- `crates/orca-core/src/db.rs` — `Database` backed by `rusqlite` (`bundled`), safe isolated copy of `pia-terminal.db` → `pia-terminal-egui.db`, idempotent 10-table v1–v5 migrations, typed CRUD for settings/watchlists/drawings/indicators/alerts/paper_accounts/chart_layouts/user_profile/market_memory_episodes.
- `crates/orca-core/src/auth.rs` — `StoredCredentials`, `AuthProfile`, cross-OS keyring read/write/clear with legacy `dev.wign.pia` fallback, credential cache, and `google_login` loopback OAuth using `open::that`.
- `crates/orca-core/src/ai_credentials.rs` — OS keyring storage for AI provider credentials (ported from `src-tauri/src/ai_credentials.rs`).
- `crates/orca-core/src/market_ipc.rs` — `MarketTick`, `market_tick_from_json`, `pack_candles_binary`, and bounded/coalescing `TickHub` replacing Tauri `Channel`.
- `crates/orca-core/src/chart_history.rs` — Canonical symbol mapping & `tradingview-rs` candle history fallback (ported from `src-tauri/src/chart_history.rs`).
- `crates/orca-core/src/pia.rs` — `PiaService` wrapping `pia_sdk::PiaClient`, all REST methods (`prices`, `candles`, `news`, `orderbook`, `symbols`, `fear_greed`, `calendar`, `social_posts`), `SubscriptionTracker`, and realtime WebSocket runner feeding `TickHub` + `CoreEvent` channel.
- `crates/orca-core/src/market_fallback/mod.rs`, `macro_data.rs`, `providers.rs` — Pure-Rust port of `python/orca_market/macro.py` and `python/orca_market/runtime.py` (G20/ASEAN macro baseline + Binance/Yahoo/Stooq/Fear&Greed HTTP fetchers).
- `crates/orca-core/src/piascript.rs`, `treasury.rs`, `us_liquidity.rs`, `sentiment.rs`, `news_reader.rs`, `footprint.rs`, `maritime.rs`, `flights.rs`, `private_analytics.rs`, `discord_rpc.rs` — Extracted pure-Rust domain modules decoupled from `tauri::*`.
- `crates/orca-core/src/lib.rs` — `CoreEvent`, `CoreServices` struct owning Tokio runtime + all services + graceful `shutdown()`.
- `crates/orca-app/Cargo.toml` — `eframe 0.37`, `egui 0.37`, `egui-charts`, `orca-core`, `chrono`, `serde_json`.
- `crates/orca-app/src/theme.rs` — `ThemePreference`, `DarkSurface`, `OrcaTheme` (Bloomberg Black-Glass Obsidian / Pitch-Black / Light palettes) + `apply_to_egui(&egui::Context)` + `to_chart_theme()`.
- `crates/orca-app/src/shell/mod.rs` — `ViewId` (`F1`–`F7`, `Research`), `CommandAction`, `parse_command`, `find_symbol` (exact aliases from `TopBar.tsx`), `WorldClock` formatter, top command bar & F-key navigation bar renderer.
- `crates/orca-app/src/charts/mod.rs` — `OrcaChartPanel` wrapping `userFRM/egui-charts`, live tick ingestion, timeframe/symbol switching, and theme synchronization.
- `crates/orca-app/src/app.rs` — `OrcaApp` implementing `eframe::App` with non-blocking `CoreEvent` drain, `F1`–`F7` / `/` keyboard shortcuts, Google Sign-In screen, live tick ticker strip, and active view router.
- `crates/orca-app/src/main.rs` — Native `eframe::run_native` entrypoint (`decorations: true`, 1440×900 default, 1080×680 min, title `"Orca Enterprise"`).
- `docs/superpowers/plans/m0-egui-charts-api-audit.md` — Verified `egui-charts` API audit report informing M1 & M2 plans.

---

### Task 1: Cargo Workspace Scaffold, `AppPaths` & TLS Initialization

**Files:**
- Create: `Cargo.toml`
- Create: `crates/orca-core/Cargo.toml`
- Create: `crates/orca-core/src/lib.rs`
- Create: `crates/orca-core/src/paths.rs`
- Create: `crates/orca-core/src/tls.rs`
- Create: `crates/orca-app/Cargo.toml`
- Create: `crates/orca-app/src/main.rs`
- Test: `crates/orca-core/src/paths.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: none
- Produces:
  - `orca_core::paths::AppPaths { pub fn resolve() -> Result<Self, String>; pub fn from_data_dir(dir: PathBuf) -> Self; pub fn app_data_dir(&self) -> &Path; pub fn legacy_db_path(&self) -> PathBuf; pub fn dev_db_path(&self) -> PathBuf; pub fn ensure_dirs(&self) -> Result<(), String>; }`
  - `orca_core::tls::initialize()`

- [ ] **Step 1: Create root workspace `Cargo.toml` and minimal crate manifests**

Create `Cargo.toml` with:
- `[workspace]` `resolver = "2"`, `members = ["crates/orca-core", "crates/orca-app"]`, `exclude = ["src-tauri"]`
- `[workspace.package]` `version = "3.0.2"`, `edition = "2021"`, `rust-version = "1.95"`
- `[workspace.dependencies]` declaring shared versions (`serde`, `serde_json`, `tokio`, `reqwest`, `chrono`, `uuid`, `url`, `time`, `rustls`, `rusqlite = { version = "0.32", features = ["bundled"] }`, `directories = "5"`, `open = "5"`, `pia-sdk = "0.1.1"`, `tradingview-rs = { git = "https://github.com/vnquants/tradingview-rs.git", rev = "5794fe4a6f0cfc94383d588f59a389b2ab193389", default-features = false, features = ["rustls-tls"] }`, `egui = "0.37"`, `eframe = "0.37"`, `egui-charts = { git = "https://github.com/userFRM/egui-charts", branch = "main" }`)
- In `crates/orca-core/Cargo.toml`, add target-specific `keyring` dependencies:
  - `[target.'cfg(windows)'.dependencies]`: `keyring = { version = "3", features = ["windows-native"] }`
  - `[target.'cfg(target_os = "linux")'.dependencies]`: `keyring = { version = "3", features = ["sync-secret-service", "crypto-rust"] }`
  - `[target.'cfg(target_os = "macos")'.dependencies]`: `keyring = { version = "3", features = ["apple-native"] }`

- [ ] **Step 2: Write failing unit tests for `AppPaths` in `crates/orca-core/src/paths.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_legacy_and_isolated_dev_db_paths() {
        let base = PathBuf::from("/tmp/orca-test-data");
        let paths = AppPaths::from_data_dir(base.clone());
        assert_eq!(paths.app_data_dir(), base.as_path());
        assert_eq!(paths.legacy_db_path(), base.join("pia-terminal.db"));
        assert_eq!(paths.dev_db_path(), base.join("pia-terminal-egui.db"));
    }

    #[test]
    fn resolve_uses_orca_enterprise_identifier() {
        let paths = AppPaths::resolve().expect("should resolve app paths");
        let dir_str = paths.app_data_dir().to_string_lossy();
        assert!(
            dir_str.contains("dev.wign.orca.enterprise") || dir_str.contains("orca-enterprise"),
            "unexpected app data dir: {dir_str}"
        );
    }
}
```

- [ ] **Step 3: Run test to verify it fails before implementation**

Run: `cargo test -p orca-core paths::tests`
Expected: FAIL because `AppPaths` methods are not implemented yet.

- [ ] **Step 4: Implement `AppPaths` in `crates/orca-core/src/paths.rs` and `tls::initialize()` in `crates/orca-core/src/tls.rs`**

- `AppPaths::resolve()` honors optional env override `ORCA_DATA_DIR`, otherwise constructs `<data_dir>/dev.wign.orca.enterprise` via `directories::BaseDirs::new().data_dir()` (preserving exact Tauri Windows `%APPDATA%\dev.wign.orca.enterprise` and Linux `$XDG_DATA_HOME/dev.wign.orca.enterprise` compatibility).
- `tls::initialize()` copies `src-tauri/src/tls.rs` verbatim (installs `rustls::crypto::aws_lc_rs::default_provider()` once via `Once`).
- Put a minimal stub `crates/orca-app/src/main.rs` (`fn main() {}`) so `--workspace` compiles cleanly.

- [ ] **Step 5: Run tests and workspace check**

Run: `cargo test -p orca-core paths::tests && cargo check --workspace`
Expected: PASS (`2 passed`) and clean compile (verifying `egui 0.37` + `eframe 0.37` + `egui-charts` resolve together!).

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock crates/orca-core crates/orca-app
git commit -m "chore: scaffold Cargo workspace with orca-core paths and egui 0.37 deps"
```

---

### Task 2: Local SQLite Persistence (`rusqlite`) with 10-Table Schema & Safe Dev-DB Isolation

**Files:**
- Create: `crates/orca-core/src/db.rs`
- Modify: `crates/orca-core/src/lib.rs`
- Test: `crates/orca-core/src/db.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `crate::paths::AppPaths`
- Produces:
  - `orca_core::db::Database { pub fn open_isolated(paths: &AppPaths) -> Result<Self, String>; pub fn open_at(path: &Path) -> Result<Self, String>; pub fn schema_version(&self) -> Result<i64, String>; pub fn get_setting(&self, key: &str) -> Result<Option<String>, String>; pub fn set_setting(&self, key: &str, value_json: &str) -> Result<(), String>; pub fn list_tables(&self) -> Result<Vec<String>, String>; }`
  - `orca_core::db::SQLITE_MAGIC: &[u8; 16]` (`b"SQLite format 3\0"`)

- [ ] **Step 1: Write failing tests in `crates/orca-core/src/db.rs`**

Include tests covering:
1. `fresh_db_creates_all_10_tables_and_reaches_schema_version_5`: asserts all 10 tables exist (`schema_version`, `drawings`, `indicators`, `watchlists`, `chart_settings`, `alerts`, `paper_accounts`, `chart_layouts`, `user_profile`, `market_memory_episodes`), `schema_version() == 5`, default `'default'` watchlist & `'layout_live_main'` layout are seeded.
2. `open_isolated_copies_valid_legacy_db_without_modifying_legacy`: creates a valid SQLite `pia-terminal.db` with a custom `chart_settings` row, calls `Database::open_isolated`, verifies the setting is readable from `pia-terminal-egui.db`, writes a new setting to `pia-terminal-egui.db`, and verifies `pia-terminal.db` is untouched and has no `-wal` sidecar next to `pia-terminal.db`.
3. `open_isolated_handles_corrupted_legacy_db_safely` (Review Focus #1): writes invalid bytes `b"NOT A SQLITE DB"` to `pia-terminal.db`, calls `Database::open_isolated`, verifies it does NOT panic or overwrite `pia-terminal.db`, and initializes a clean `pia-terminal-egui.db` with `schema_version() == 5`.
4. `settings_roundtrip_persists_across_reopen`: writes `orca_theme` and reopens the DB to verify persistence.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-core db::tests`
Expected: FAIL (`db` module not implemented).

- [ ] **Step 3: Implement `Database` in `crates/orca-core/src/db.rs`**

- Wrap `Mutex<rusqlite::Connection>` so `Database` is `Send + Sync`.
- In `open_isolated(paths)`: call `paths.ensure_dirs()?`; if `!dev_path.exists()` and `legacy_path.exists()`, read first 16 bytes of `legacy_path` — only copy `legacy_path` → `dev_path` if it starts with `b"SQLite format 3\0"` and validates via `PRAGMA quick_check` on the copy (delete invalid copy and start fresh otherwise, never touching `legacy_path`).
- Enable `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;` on the opened `dev_path`.
- Run idempotent v1–v5 migrations matching `src/alpha/services/database.ts:166-365` verbatim (exact table/column/index names and default seeds).
- Implement `get_setting`, `set_setting`, `schema_version`, `list_tables`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p orca-core db::tests`
Expected: PASS (`4 passed`).

- [ ] **Step 5: Commit**

```bash
git add crates/orca-core/src/db.rs crates/orca-core/src/lib.rs
git commit -m "feat(core): add rusqlite 10-table persistence with safe dev DB isolation"
```

---

### Task 3: Cross-OS Keyring Auth, Google OAuth Loopback & AI Credentials

**Files:**
- Create: `crates/orca-core/src/auth.rs`
- Create: `crates/orca-core/src/ai_credentials.rs`
- Modify: `crates/orca-core/src/lib.rs`
- Test: `crates/orca-core/src/auth.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `crate::tls`
- Produces:
  - `orca_core::auth::{DEFAULT_BASE_URL, DEFAULT_WS_URL, CREDENTIAL_SERVICE, StoredCredentials, AuthProfile}`
  - `orca_core::auth::{shared_http_client() -> Result<&'static reqwest::Client, String>, resolve_credentials() -> (String, String, String), invalidate_cached_credentials(), auth_status() -> Option<AuthProfile>, load_credentials() -> Result<Option<String>, String>, clear_credentials() -> Result<(), String>, google_login() -> impl Future<Output = Result<AuthProfile, String>>}`
  - `orca_core::ai_credentials::{save_ai_provider_credentials(content: String) -> Result<(), String>, load_ai_provider_credentials() -> Result<Option<String>, String>}`

- [ ] **Step 1: Write failing tests in `crates/orca-core/src/auth.rs`**

Include tests covering:
1. `parse_stored_credentials_prefers_desktop_credential_over_api_key`: verifies `desktop_credential` wins over `api_key`, defaults `base_url` to `"https://api-engine.wign.dev"` and `ws_url` to `"wss://api-engine.wign.dev/api/v1/ws"`.
2. `validate_google_auth_url_rejects_wrong_host_or_state`: verifies URL validation enforces `https`, `accounts.google.com`, `/o/oauth2/v2/auth`, matching `state`, and expected desktop callback `redirect_uri`.
3. `keyring_backend_failure_degrades_to_none` (Review Focus #2): tests helper `map_keyring_read_result(Err(keyring::Error::NoStorageAccess(...)))` returns `Ok(None)` and `map_keyring_read_result(Err(keyring::Error::NoEntry))` returns `Ok(None)` without panicking.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-core auth::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `auth.rs` and `ai_credentials.rs`**

- Port credential caching, `StoredCredentials`, `AuthProfile`, `load_credentials` (checking `dev.wign.orca.enterprise` then legacy `dev.wign.pia`), `clear_credentials`, and `google_login` from `src-tauri/src/lib.rs:54-415`.
- Replace `tauri_plugin_opener::open_url` with `open::that(browser_url.as_str())`.
- Keep `http://127.0.0.1:43827/oauth/callback` loopback listener and 180s deadline verbatim.
- Port `src-tauri/src/ai_credentials.rs` without `#[tauri::command]`, applying the same graceful read degradation on unavailable Linux keyring daemon.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p orca-core auth::tests && cargo test -p orca-core ai_credentials`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-core/src/auth.rs crates/orca-core/src/ai_credentials.rs crates/orca-core/src/lib.rs
git commit -m "feat(core): port cross-OS keyring auth, Google OAuth loopback, and AI credentials"
```

---

### Task 4: Pure-Rust PIA Client, Coalescing `TickHub` & TradingView History Fallback

**Files:**
- Create: `crates/orca-core/src/market_ipc.rs`
- Create: `crates/orca-core/src/chart_history.rs`
- Create: `crates/orca-core/src/pia.rs`
- Modify: `crates/orca-core/src/lib.rs`
- Test: `crates/orca-core/src/market_ipc.rs`, `crates/orca-core/src/pia.rs`

**Interfaces:**
- Consumes: `crate::auth::{resolve_credentials, shared_http_client}`
- Produces:
  - `orca_core::market_ipc::{MarketTick, market_tick_from_json, pack_candles_binary, TickHub}`
  - `orca_core::chart_history::{canonical, has_bars, tradingview_chart_candles, with_fallback}`
  - `orca_core::pia::{RealtimeEvent, PiaService}` with async methods `get_prices`, `get_candles`, `get_candles_with_fallback`, `get_news`, `get_news_by_id`, `get_news_sources`, `get_orderbook`, `get_symbols`, `get_fear_greed`, `get_calendar`, `get_social_posts`, `start_realtime`, `subscribe_symbols`, `unsubscribe_symbols`, `stop_realtime`

- [ ] **Step 1: Write failing tests in `market_ipc.rs` and `pia.rs`**

Include tests covering:
1. `tick_hub_coalesces_burst_per_symbol_with_bounded_memory` (Review Focus #4): pushes 10,000 ticks for `"BTCUSDT"` and `"XAUUSD"` into `TickHub` without draining, then drains once and asserts only the latest tick per symbol (2 ticks total, latest prices preserved) is returned and internal map length never exceeds unique symbol count.
2. `pack_candles_binary_matches_f64_little_endian_layout`: verifies existing binary packing parity (6×`f64` = 48 bytes per bar).
3. `subscription_tracker_preserves_orderbook_without_heatmap_bloat`: port existing test from `src-tauri/src/lib.rs:1582`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-core market_ipc::tests && cargo test -p orca-core pia::tests`
Expected: FAIL.

- [ ] **Step 3: Implement `market_ipc.rs`, `chart_history.rs`, and `pia.rs`**

- Port `src-tauri/src/market_ipc.rs` replacing `tauri::ipc::Channel` with `TickHub` (backed by `Mutex<HashMap<String, MarketTick>>` + `Arc<dyn Fn() + Send + Sync>` repaint notifier hook so UI wakes up immediately without unbounded queues).
- Port `src-tauri/src/chart_history.rs` removing `#[tauri::command]`.
- Port PIA client cache, REST endpoints, `SubscriptionTracker`, and WebSocket realtime loop from `src-tauri/src/lib.rs:149-222, 421-1360` into `PiaService`, emitting `RealtimeEvent::{Connected, Disconnected, TickBatch, Orderbook, Status}` to registered listeners + `TickHub`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p orca-core market_ipc::tests && cargo test -p orca-core pia::tests && cargo test -p orca-core chart_history`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-core/src/market_ipc.rs crates/orca-core/src/chart_history.rs crates/orca-core/src/pia.rs crates/orca-core/src/lib.rs
git commit -m "feat(core): port PIA client, coalescing TickHub, and TradingView history fallback"
```

---

### Task 5: Pure-Rust Market & Macro Fallback (Zero-Python Port of `python/orca_market`)

**Files:**
- Create: `crates/orca-core/src/market_fallback/mod.rs`
- Create: `crates/orca-core/src/market_fallback/macro_data.rs`
- Create: `crates/orca-core/src/market_fallback/providers.rs`
- Modify: `crates/orca-core/src/lib.rs`
- Test: `crates/orca-core/src/market_fallback/mod.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `crate::auth::shared_http_client`
- Produces:
  - `orca_core::market_fallback::{PriceQuote, FallbackCandle, OrderBookSnapshot, TradePrint, FearGreedReading, MacroCountrySnapshot, MarketFallback}`
  - `MarketFallback::get_macro_snapshot(country: Option<&str>) -> serde_json::Value`
  - `MarketFallback::request(&self, method: &str, params: serde_json::Value) -> impl Future<Output = Result<serde_json::Value, String>>` (supporting `ping`, `price`, `prices`, `candles`, `orderbook`, `tape`, `fear_greed`, `macro_indicators`)

- [ ] **Step 1: Write failing tests in `crates/orca-core/src/market_fallback/mod.rs`**

Include tests covering:
1. `macro_snapshot_returns_g20_asean_and_filters_by_country`: asserts `get_macro_snapshot(None)` returns all baseline countries including `"US"`, `"ID"`, `"CN"`, `"JP"`, `"DE"`, `"GB"` and `get_macro_snapshot(Some("ID"))` returns Bank Indonesia data with `iso3 == "IDN"`.
2. `macro_snapshot_handles_unknown_country_without_panicking` (Review Focus #3): asserts `get_macro_snapshot(Some("ZZZ"))` returns a structured empty/not-found JSON object instead of panicking.
3. `parsers_reject_malformed_json_and_nan_fields` (Review Focus #3): feeds truncated JSON, missing `lastPrice`, and `"NaN"` strings into `parse_binance_ticker`, `parse_yahoo_chart`, and `parse_stooq_csv`, asserting each returns `Err(String)` cleanly.
4. `dispatch_ping_returns_ready_protocol_1`: calls `MarketFallback::new().request("ping", json!({}))` and asserts `data["status"] == "ready"` and `data["protocol"] == 1`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-core market_fallback::tests`
Expected: FAIL.

- [ ] **Step 3: Port `python/orca_market/macro.py` and `python/orca_market/runtime.py` to Rust**

- `macro_data.rs`: port the complete `BASE_MACRO_DATA` country table and snapshot builder from `python/orca_market/macro.py` verbatim.
- `providers.rs`: port Binance REST (`ticker/24hr`, `klines`, `depth`, `trades`), Yahoo Finance chart API, Stooq CSV parser, and Alternative.me Fear & Greed fetcher from `python/orca_market/runtime.py` using `shared_http_client()` with explicit finite-float checks (`f64::is_finite()`).
- `mod.rs`: implement `MarketFallback::request(method, params)` matching `python/orca_market/worker.py::dispatch`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p orca-core market_fallback::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-core/src/market_fallback crates/orca-core/src/lib.rs
git commit -m "feat(core): port python/orca_market worker to pure Rust market_fallback"
```

---

### Task 6: Extract Remaining Backend Modules & Build `CoreServices` Facade

**Files:**
- Create: `crates/orca-core/src/piascript.rs`
- Create: `crates/orca-core/src/treasury.rs`
- Create: `crates/orca-core/src/us_liquidity.rs`
- Create: `crates/orca-core/src/sentiment.rs`
- Create: `crates/orca-core/src/news_reader.rs`
- Create: `crates/orca-core/src/footprint.rs`
- Create: `crates/orca-core/src/maritime.rs`
- Create: `crates/orca-core/src/flights.rs`
- Create: `crates/orca-core/src/private_analytics.rs`
- Create: `crates/orca-core/src/discord_rpc.rs`
- Modify: `crates/orca-core/src/lib.rs`
- Test: existing unit tests in `piascript.rs`, `news_reader.rs`, `discord_rpc.rs`, `private_analytics.rs`, `treasury.rs`, `us_liquidity.rs`, `sentiment.rs` + `CoreServices` lifecycle test in `lib.rs`

**Interfaces:**
- Consumes: Tasks 1–5 (`AppPaths`, `Database`, `auth`, `PiaService`, `TickHub`, `MarketFallback`)
- Produces:
  - `orca_core::CoreEvent` enum (`AuthChanged(Option<AuthProfile>)`, `RealtimeConnected(bool)`, `TicksUpdated`, `CandlesLoaded { symbol: String, timeframe: String, bars: Vec<serde_json::Value>, source: String }`, `SymbolsLoaded(Vec<String>)`, `Error(String)`)
  - `orca_core::CoreServices { pub fn new(paths: AppPaths, repaint: Arc<dyn Fn() + Send + Sync>) -> Result<Self, String>; pub fn runtime(&self) -> &tokio::runtime::Runtime; pub fn db(&self) -> &Arc<Database>; pub fn pia(&self) -> &Arc<PiaService>; pub fn ticks(&self) -> &Arc<TickHub>; pub fn fallback(&self) -> &Arc<MarketFallback>; pub fn treasury(&self) -> &Arc<treasury::TreasuryFeed>; pub fn discord(&self) -> &Arc<discord_rpc::DiscordRpc>; pub fn drain_events(&self) -> Vec<CoreEvent>; pub fn emit(&self, event: CoreEvent); pub fn shutdown(&self); }`

- [ ] **Step 1: Write failing lifecycle test for `CoreServices` in `crates/orca-core/src/lib.rs`**

```rust
#[test]
fn core_services_initializes_emits_drains_and_shuts_down_cleanly() {
    let tmp = std::env::temp_dir().join(format!("orca-core-test-{}", uuid::Uuid::new_v4()));
    let paths = paths::AppPaths::from_data_dir(tmp.clone());
    let repaints = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let r = repaints.clone();
    let services = CoreServices::new(paths, Arc::new(move || { r.fetch_add(1, std::sync::atomic::Ordering::SeqCst); }))
        .expect("CoreServices::new should succeed");
    services.emit(CoreEvent::RealtimeConnected(true));
    let events = services.drain_events();
    assert_eq!(events.len(), 1);
    assert!(repaints.load(std::sync::atomic::Ordering::SeqCst) >= 1);
    services.shutdown();
    let _ = std::fs::remove_dir_all(tmp);
}
```

- [ ] **Step 2: Run test to verify failure**

Run: `cargo test -p orca-core core_services_initializes`
Expected: FAIL (`CoreServices` not defined).

- [ ] **Step 3: Extract the 10 remaining backend modules from `src-tauri/src/` and implement `CoreServices`**

- Copy `piascript.rs`, `treasury.rs`, `us_liquidity.rs`, `sentiment.rs`, `news_reader.rs`, `footprint.rs`, `maritime.rs`, `flights.rs`, `private_analytics.rs`, `discord_rpc.rs` into `crates/orca-core/src/`.
- Remove all `#[tauri::command]` attributes and `tauri::State` / `tauri::AppHandle` parameters; rewire internal calls to `crate::auth::*` and `crate::pia::*`.
- Preserve every existing `#[cfg(test)]` suite in those modules so we get immediate regression coverage!
- Implement `CoreServices` in `crates/orca-core/src/lib.rs` (initializing `tls::initialize()`, `Database::open_isolated`, `tokio::runtime::Runtime`, `PiaService`, `TickHub`, `MarketFallback`, `TreasuryFeed`, `DiscordRpc`, and `shutdown()`).

- [ ] **Step 4: Run full `orca-core` test suite**

Run: `cargo test -p orca-core`
Expected: PASS (all new tests + all ported tests from `piascript`, `news_reader`, `discord_rpc`, `private_analytics`, `treasury`, `sentiment`, `us_liquidity` green, zero `tauri` references in `crates/orca-core/`).

- [ ] **Step 5: Commit**

```bash
git add crates/orca-core/src
git commit -m "feat(core): extract all backend modules and wire CoreServices facade"
```

---

### Task 7: `orca-app` Shell (`eframe 0.37`), Bloomberg Theme Tokens, Auth & Live Tick Loop

**Files:**
- Create: `crates/orca-app/src/theme.rs`
- Create: `crates/orca-app/src/shell/mod.rs`
- Create: `crates/orca-app/src/app.rs`
- Modify: `crates/orca-app/src/main.rs`
- Test: `crates/orca-app/src/shell/mod.rs`, `crates/orca-app/src/theme.rs`

**Interfaces:**
- Consumes: `orca_core::{CoreServices, CoreEvent, auth, paths::AppPaths, market_ipc::MarketTick}`
- Produces:
  - `theme::{ThemePreference, DarkSurface, OrcaTheme}` with `apply_to_egui(&self, ctx: &egui::Context)`
  - `shell::{ViewId, CommandAction, find_symbol, parse_command}`
  - `app::OrcaApp` implementing `eframe::App` with non-blocking event drain, `F1`–`F7` & `/` hotkeys, Google Sign-In flow, live tick ticker bar, and placeholder panels for views M1–M5

- [ ] **Step 1: Write failing unit tests for theme tokens and command bar parser**

- In `theme.rs`: assert default theme is `Obsidian Dark` with bg `#08090b`, panel `#101215`, amber `#ff9e32`, and `Pitch-Black` switches bg to `#000000`.
- In `shell/mod.rs`: assert `find_symbol("GOLD", &["XAUUSD", "BTCUSDT"]) == Some("XAUUSD")`, `find_symbol("nas", &["FH_NAS100"]) == Some("FH_NAS100")`, `parse_command("MAP")` → `CommandAction::Navigate(ViewId::GlobalMap)`, `parse_command("MON")` → `CommandAction::Navigate(ViewId::Monitor)`, `parse_command("ALPHA")` → `CommandAction::Navigate(ViewId::Alpha)`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p orca-app`
Expected: FAIL.

- [ ] **Step 3: Implement `theme.rs`, `shell/mod.rs`, `app.rs`, and `main.rs`**

- `theme.rs`: define exact Bloomberg Black-Glass color tokens (`Obsidian`, `PitchBlack`, `Light`) and apply them to `egui::Visuals`; persist preference to `CoreServices::db()` (`orca_theme`, `orca_pitch_black`).
- `shell/mod.rs`: port `KNOWN_ALIASES` & `find_symbol` from `src/components/TopBar.tsx:42-98`, `ViewId` (`F1`–`F7` + `Research`), 9 World Clocks (`NY`, `LDN`, `DXB`, `BOM`, `SIN`, `HK`, `TYO`, `SYD`, `UTC`), Command Bar widget (focused by `/` or `` ` `` when no text input is active), F-Key navigation strip, and bottom `StatusLine`.
- `app.rs`: implement `OrcaApp` storing `Arc<CoreServices>`, `auth: Option<AuthProfile>`, `active_view: ViewId`, `active_symbol: String`, `active_tf: String`, `ticks: HashMap<String, MarketTick>`, `theme: OrcaTheme`, `cmd_input: String`, `log_lines: VecDeque<String>`.
  - On startup, asynchronously check `auth::auth_status()`; if signed in, start PIA realtime WebSocket + load symbols.
  - When signed out, render the Sign-In view with **"SIGN IN WITH GOOGLE"** button spawning `auth::google_login()` on `CoreServices::runtime()`.
  - In `eframe::App::update`: drain `CoreServices::drain_events()` and `CoreServices::ticks().drain()`, handle global `F1`–`F7` and `/` / `` ` `` shortcuts, render TopBar + FKeys + active view + StatusLine.
  - In `eframe::App::on_exit`: call `self.core.shutdown()`.
- `main.rs`: launch `eframe::run_native("Orca Enterprise", ...)` with `ViewportBuilder::default().with_inner_size([1440.0, 900.0]).with_min_inner_size([1080.0, 680.0]).with_decorations(true)`.

- [ ] **Step 4: Run tests and check build**

Run: `cargo test -p orca-app && cargo build -p orca-app`
Expected: PASS and native binary builds cleanly.

- [ ] **Step 5: Commit**

```bash
git add crates/orca-app/src
git commit -m "feat(app): add eframe 0.37 shell, Bloomberg theme, auth flow, and live tick loop"
```

---

### Task 8: `userFRM/egui-charts` Integration Smoke Widget & Overlay API Audit

**Files:**
- Create: `crates/orca-app/src/charts/mod.rs`
- Modify: `crates/orca-app/src/app.rs`
- Create: `docs/superpowers/plans/m0-egui-charts-api-audit.md`
- Test: `crates/orca-app/src/charts/mod.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `egui_charts`, `crate::theme::OrcaTheme`, `orca_core::{CoreServices, market_ipc::MarketTick}`
- Produces:
  - `charts::OrcaChartPanel { pub fn new(symbol: &str, timeframe: &str, theme: &OrcaTheme) -> Self; pub fn set_bars(&mut self, bars: &[serde_json::Value]); pub fn apply_tick(&mut self, tick: &MarketTick); pub fn set_theme(&mut self, theme: &OrcaTheme); pub fn show(&mut self, ui: &mut egui::Ui); }`
  - `docs/superpowers/plans/m0-egui-charts-api-audit.md` documenting exact public API capabilities & gaps for M1/M2 overlays

- [ ] **Step 1: Inspect the exact checked-out `egui-charts` crate API in Cargo's git checkout**

Inspect `egui-charts` public exports (`Chart`, `ChartBuilder`, `Bar`/`BarData`, `Timeframe`, `Theme`, `DataSource`/`Datafeed`, drawing storage, coordinate transform methods, custom series/overlay hooks) so every line we write compiles against the exact `0.37`-compatible revision.

- [ ] **Step 2: Write failing unit tests in `crates/orca-app/src/charts/mod.rs`**

Include tests covering:
1. `converts_pia_candle_json_to_egui_charts_bars_and_ignores_non_finite`: feeds 3 valid PIA candle JSON rows plus 1 row containing `NaN`/null close and asserts exactly 3 sorted `egui_charts` bars are produced.
2. `apply_tick_updates_last_bar_high_low_close`: initializes a panel with 2 bars, applies a live `MarketTick` within the current bar bucket, and asserts the latest bar's `high`, `low`, and `close` update accurately.

- [ ] **Step 3: Run tests to verify failure**

Run: `cargo test -p orca-app charts::tests`
Expected: FAIL.

- [ ] **Step 4: Implement `OrcaChartPanel`, wire it into `F1`/`F2` preview in `app.rs`, and write `m0-egui-charts-api-audit.md`**

- Implement `OrcaChartPanel` using `userFRM/egui-charts`, syncing `OrcaTheme` colors to `egui_charts::Theme`, loading candles via `CoreServices::pia().get_candles_with_fallback(...)`, and updating the live candle on incoming `MarketTick`s.
- Wire `OrcaChartPanel` into `OrcaApp` so launching `cargo run -p orca-app` renders a live interactive `egui-charts` chart immediately after login (or sample bars when offline/signed out for quick smoke verification).
- Write `docs/superpowers/plans/m0-egui-charts-api-audit.md` explicitly answering (Review Focus #5):
  1. Exact `egui-charts` git rev / crate version locked in `Cargo.lock`.
  2. Public API for historical pagination & live bar streaming (`DataSource`/`Datafeed` vs direct `BarData` mutation).
  3. Public API for programmatic drawing CRUD (`draw_*` / `clear_chart_drawings` for AI Agent) and serde serialization for SQLite.
  4. Public API for screen↔price/time coordinate transforms (needed for PiaScript plots/markers, Kronos future-timestamp forecast bands, and draggable Paper Trading SL/TP lines) and a clear go/no-go verdict on whether unmodified upstream suffices or a pinned fork is required in M2.

- [ ] **Step 5: Run full workspace verification**

Run: `cargo test --workspace && cargo check --workspace --all-targets`
Expected: PASS (zero failures, zero compile errors; `src-tauri/` completely untouched).

- [ ] **Step 6: Commit**

```bash
git add crates/orca-app/src/charts crates/orca-app/src/app.rs docs/superpowers/plans/m0-egui-charts-api-audit.md
git commit -m "feat(app): integrate userFRM/egui-charts smoke widget and record M0 API audit"
```
