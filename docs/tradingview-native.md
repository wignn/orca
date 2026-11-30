# Native TradingView migration

## Scope

Desktop TradingView acquisition consisted of the persistent Python `TreasuryFeed` for
exact provider symbol `TVC:US10Y`. It now lives in `src-tauri/src/treasury.rs` and uses
`vnquants/tradingview-rs`, pinned to revision
`5794fe4a6f0cfc94383d588f59a389b2ab193389` (upstream manifest version 0.5.0).
Default features are disabled; only `rustls-tls` is enabled. Browser-emulation/login
dependencies are not needed. The dependency uses Rust edition 2024; validation host
has Rust 1.97.1. Upstream source, not its older 0.4 README snippets, defines the API.

No other providers, Python data runtime methods, website APIs, account enforcement,
quotas, historical storage, cTrader subscriptions, or production configuration change.
No additional symbols, aliases, calendar feeds, or trading/order functions are added.

## Interface and provenance

- UI calls `get_treasury_us10y`; old `market_python_request/treasury_us10y` requests
  are routed natively for compatibility with already-open webviews.
- `symbol: US10Y` is a display key; `provider_symbol: TVC:US10Y` is the exact subscription.
  It remains separate from the PIA catalog and linked instrument navigation.
- Retains `last`, nullable `pct`, source, provider symbol, update mode, price receipt,
  nullable exchange timestamp, delayed and stale. Unknown delayed status is null,
  not a claim that the observation is real-time. Provider `chp` is not relabelled 24h.
- Raw quote patches preserve fields omitted by partial updates. Explicit null clears
  the corresponding metric. Metadata-only patches do not refresh price receipt time.
  A new price without `lp_time` clears the previous event time rather than attaching
  an old timestamp to the new price. Missing data is not replaced with synthetic prices.
- Frontend uses native receipt/event timestamps; polling the cache does not reset them.
- Stale after 120 seconds using exchange time when available, otherwise price receipt;
  disconnected/error and materially future-dated observations are also stale.
  Delayed is reported independently and conservatively marked in the existing UI.

## Lifecycle

One lazy native thread/runtime per application owns the connection. No Python process
is started for Treasury, and concurrent reads share a cache and eight-second initial
wait limit. Network setup has separate bounded timeouts. Disconnects retry with bounded
1–30 second backoff and fresh quote session/subscription; fields never merge across
connections. Cached data survives disconnects with explicit stale/error status.

The pinned library's low-level close does not immediately cancel its detached health
monitor. The feed owns a dedicated Tokio runtime so shutdown/main-window destruction
or state drop can cancel the entire runtime, including library tasks. Errors exposed
to the frontend are generic; raw provider context/token values are not forwarded.
Do not enable transport TRACE logging: upstream warns raw WebSocket frames can contain
the auth token. `TV_AUTH_TOKEN` is optional; anonymous fallback is unchanged.

Python Treasury implementation and optional `tvscraper` dependency are removed, and the
sidecar build no longer installs the treasury extra. Existing installed sidecar binaries
are not rebuilt by this source edit; Rust no longer dispatches Treasury to them.

## Validation

Deterministic Rust tests cover partial patches, exact session/symbol matching, missing
metrics/delay/timestamps, stale rules, cached receipt retention, generic errors and
shutdown signalling. A live endpoint test is ignored by default and must be invoked
explicitly. Frontend tests cover identity, zero/negative yields, nullable event time,
delay/stale flags and timestamp preservation. Live availability depends on provider
access, market schedule and network; stale weekend observations are not a migration bug.

All changes remain local. No installer build, publication or deployment is implied.

### Local checks

- `cargo check --lib --locked`: passed.
- `cargo test --lib --locked`: 25 passed, 2 live-endpoint tests ignored.
- Explicit `live_native_us10y` test: passed using native TradingView acquisition.
  Observed yield 4.936%, provider `chp` 1.48%, update mode `streaming`, delayed false;
  received `2026-11-29T14:54:26.355+00:00`, exchange event
  `2026-11-27T22:25:00+00:00`. Correctly marked stale despite a fresh local receipt.
  This validates one live quote path, not long-duration reconnection acceptance or GUI acceptance.
- `bun test scripts`: 70 passed, 405 assertions, 18 files.
- `bun run build`: passed; existing annotation, mixed-import and chunk-size warnings remain.
- Python worker syntax/package metadata and isolated dispatch checks passed: ping and
  macro retained, Python Treasury method rejected, invalid params rejected.

### Process TLS startup correction

The first migration selected the Rustls crypto provider only inside the lazy
Treasury task. Other HTTP/WebSocket tasks could build TLS configuration first and
panic because Cargo enables both ring (reqwest 0.12/updater) and aws-lc-rs
(tradingview-rs/reqwest 0.13). Provider selection now occurs at the first line of
application `run()`, before constructing Tauri, plugins, managed runtimes or clients.
The Treasury-only path calls the same idempotent initializer for isolated tests.
A fresh child-process regression test verifies provider installation and TLS/client
construction without relying on another test having started Treasury first.
Certificate verification and HTTPS/WSS remain enabled and unchanged.

Validation: the isolated `startup_provider_is_ready_before_network_clients` test
passed in a fresh child process, including repeated initialization, Rustls config
construction and reqwest client construction. This is not a live desktop restart
acceptance test. Rebuild and restart the native application to apply the fix;
frontend hot reload alone does not replace the running Rust executable.

The subsequent `cargo check --lib --locked` passed. The full native unit suite
passed 26 tests with no failures; the two external live-endpoint tests remained
ignored. Desktop restart acceptance remains separate from these checks.
