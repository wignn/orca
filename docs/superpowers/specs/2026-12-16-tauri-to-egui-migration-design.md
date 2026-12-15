# Design Document: Migrasi ORCA Enterprise Terminal dari Tauri + React ke Pure Rust `egui`

**Tanggal:** 2026-12-16  
**Status:** Approved  
**Target Stack:** Rust (`>= 1.95`, lokal `1.100.1`), `eframe` / `egui 0.37`, `userFRM/egui-charts`, `walkers >= 0.65`, `candle-core`/`candle-nn` (`safetensors`), `rusqlite`, `tokio`, `reqwest`  
**Target OS:** Linux & Windows (x86_64)

---

## 1. Intent & Context

ORCA Enterprise Terminal saat ini berjalan di atas **Tauri v2** + **React 19** (~57.600 baris TypeScript/CSS di `src/`) dengan backend Rust (~8.500 baris di `src-tauri/src/`). Hampir seluruh logika domain inti—koneksi PIA Production Engine, fallback TradingView, auth OAuth + OS keyring, Kronos ML sidecar, PiaScript parser/backtester, Treasury, US Liquidity, News Reader/Translator, Discord RPC, Footprint, Maritime AIS, Flights ADS-B, dan Private Analytics—**sudah pure Rust**. Layer Tauri hanya membungkus fungsi-fungsi tersebut sebagai IPC commands untuk WebView.

Migrasi ini memindahkan seluruh antarmuka desktop dari Tauri/WebView/React ke aplikasi desktop native **pure Rust `egui` (`eframe 0.37`)** menggunakan **`https://github.com/userFRM/egui-charts`** sebagai mesin charting finansial utama, sambil mempertahankan paritas fungsional penuh seluruh 7 view (`F1`–`F7`) serta jendela chart terpisah (*detached chart windows*).

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **100% Native Rust Desktop UI & Zero-Python Runtime** tanpa WebView, tanpa Node/Bun/Vite, dan tanpa sidecar Python (`orca-market-worker` maupun `kronos-runtime`) di runtime maupun build produk akhir.
- **Reusabilitas penuh backend Rust:** Seluruh 18 modul di `src-tauri/src/` diekstrak menjadi crate `orca-core` yang bebas dependensi `tauri::*` dan teruji independen.
- **Charting kelas institusional dengan `userFRM/egui-charts`:** Menggantikan baik `lightweight-charts` (`F1` Monitor) maupun `klinecharts` (`F2` ORCA Alpha & Detached Chart) dengan satu engine charting Rust.
- **Paritas penuh fitur inti secara bertahap:** `F1` Monitor (termasuk native in-app LiveTV), `F2` ORCA Alpha (multi-tab chart, drawings, 130+ indicators, PiaScript editor/backtester, paper trading, alerts, replay, footprint, Kronos overlay, pure-Rust AI Agent), `F3` Heatmap, `F4` Unified Global Map (`walkers`), `F5` News + Reader/Translator, `F6` System Log, `F7` Settings, Command Bar (`/` / `` ` ``), Instrument Inspector, dan Detached Chart Windows.
- **Kompatibilitas data lokal lintas migrasi:** Membaca kredensial OS keyring (`dev.wign.orca.enterprise`) dan file SQLite `pia-terminal.db` yang sama dengan versi Tauri sehingga user existing tidak kehilangan drawings, watchlists, paper accounts, alerts, atau sesi login.
- **Dukungan Linux + Windows:** Bisa di-build, diuji, dan dijalankan di kedua OS sejak Milestone 0.

### Non-Goals
- **Tidak menulis ulang backend server eksternal:** PIA Production Engine API tetap dipakai melalui protokol HTTP/WebSocket yang sudah ada.
- **Tidak mendukung target web/WASM maupun mobile (Android/iOS):** Fokus penuh pada desktop native Linux & Windows.
- **Tidak mempertahankan plugin updater Tauri secara verbatim:** Auto-updater tetap didukung (cek manifest `latest.json` & download release), tetapi implementasinya native Rust (tidak bergantung pada `tauri-plugin-updater`).
- **Tidak membutuhkan 3D pitch/tilt peta pada `F4`:** Peta `walkers` 2D slippy/vector sudah cukup untuk kebutuhan GEOINT (`MAP <GO>`).

### Anti-Goals
- **Jangan membekukan UI thread (`egui::Context::update`)** untuk I/O jaringan, decoding video LiveTV, kueri SQLite berat, atau komputasi backtest/AI. Semua pekerjaan asinkron wajib berjalan di Tokio runtime / worker thread terpisah.
- **Jangan membuang kode Tauri/React sebelum paritas tercapai** (mengikuti Pendekatan 1 yang dipilih user) agar referensi perilaku & visual tetap tersedia selama pengerjaan.
- **Jangan menyertakan dependensi WebView tersembunyi (`wry`, `webkit2gtk`, WebView2)** hanya demi LiveTV atau peta.
- **Jangan me-link C-ABI `libav`/`gstreamer` secara kaku di `Cargo.toml`** jika hal itu mematahkan build lintas OS; gunakan arsitektur subprocess pipe yang deterministik.

---

## 3. Constraints & Compatibility

| Area | Constraint |
|---|---|
| Toolchain Rust | `rustc >= 1.95` (terverifikasi lokal: `rustc 1.100.1`). |
| GUI & Charting | `egui 0.37` & `eframe 0.37` wajib seragam di seluruh workspace agar tipe cocok dengan `userFRM/egui-charts` dan `walkers >= 0.65`. |
| Kredensial & Auth | Service keyring tetap `dev.wign.orca.enterprise` (fallback baca legacy `dev.wign.pia`), OAuth Google desktop loopback tetap di `http://127.0.0.1:43827/oauth/callback`. `keyring` memakai feature per-target (`windows-native` di Windows, `linux-native` di Linux). |
| Database Lokal | File `pia-terminal.db` di direktori data aplikasi (`%APPDATA%/dev.wign.orca.enterprise/` di Windows, `$XDG_DATA_HOME/dev.wign.orca.enterprise/` di Linux) dengan 10 tabel eksisting (`schema_version`, `drawings`, `indicators`, `watchlists`, `chart_settings`, `alerts`, `paper_accounts`, `chart_layouts`, `user_profile`, `market_memory_episodes`). Selama M0–M5 side-by-side, `orca-app` memakai copy/path terisolasi (`pia-terminal-egui.db`) agar tidak merusak `sql.js` Tauri dengan file WAL; takeover satu arah dengan backup otomatis dilakukan pada M6. |
| Sidecar & Media | **100% Zero-Python:** `orca-market-worker` (`python/orca_market/`) dan `kronos-runtime` (`runtime/kronos/`) di-port ke pure Rust di `orca-core` (`reqwest` + `candle-core`/`candle-nn` memuat bobot `safetensors` ~425 MB secara langsung). Satu-satunya sidecar eksternal yang tersisa hanya **`ffmpeg`** (untuk LiveTV `F1` preset HLS `.m3u8`); `yt-dlp` tetap opsional di `PATH` khusus custom URL YouTube. |

---

## 4. Approaches Considered

Sebelum menulis desain ini, 3 pendekatan struktur migrasi telah dibandingkan:

### Pendekatan 1: Cargo Workspace 2-Crate Side-by-Side (`crates/orca-core` + `crates/orca-app`) — **Dipilih**
- **Struktur:** Cargo workspace di root repository berisi `crates/orca-core` (seluruh backend + DB + AI Agent) dan `crates/orca-app` (`eframe`/`egui 0.37` UI, `egui-charts`, `walkers`, LiveTV pipeline). Kode Tauri (`src-tauri/`) dan React (`src/`) dipertahankan sementara sebagai referensi sampai paritas penuh tercapai, lalu dihapus pada milestone cutover.
- **Trade-off:** Build incremental cepat (dependensi berat di `orca-core` dan crate eksternal ter-cache Cargo), risiko regresi rendah karena versi lama masih bisa dibandingkan langsung, minim boilerplate antar-crate. Kekurangannya hanya repo sementara menampung dua frontend sampai cutover.

### Pendekatan 2: Cutover Langsung In-Place (Hapus Tauri & React di Awal)
- **Struktur:** Menghapus `tauri`, `src/`, dan Bun/Vite sejak hari pertama lalu membangun binary `egui` tunggal di tempat `src-tauri/`.
- **Trade-off:** Repo langsung bersih, tetapi aplikasi tidak bisa dipakai atau dibandingkan langsung dengan 57k baris React eksisting sampai semua view selesai. Ditolak karena terlalu berisiko untuk migrasi sebesar ini.

### Pendekatan 3: Workspace Multi-Crate Modular (`orca-core`, `orca-charts`, `orca-map`, `orca-ai`, `orca-media`, `orca-app`)
- **Struktur:** Memecah setiap subsistem menjadi crate terpisah di dalam workspace.
- **Trade-off:** Isolasi tes sangat ketat, tetapi menambah boilerplate `Cargo.toml` dan konversi tipe lintas crate di awal, sementara Cargo sudah men-cache crate eksternal (`egui-charts`, `walkers`) secara otomatis pada Pendekatan 1.

**Alasan Pemilihan:** User memilih **Pendekatan 1** karena paling seimbang antara kecepatan iterasi, keamanan referensi selama migrasi besar, dan kesederhanaan arsitektur.

---

## 5. Architecture Overview

### 5.1 Workspace Layout (Selama Masa Transisi)
```text
orca-enterprise/
├── Cargo.toml                 # [workspace] members = ["crates/orca-core", "crates/orca-app"]
│                              # exclude = ["src-tauri"] (dihapus pada Milestone Cutover)
├── crates/
│   ├── orca-core/             # Pure Rust domain, network, persistence, sidecars, AI agent
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs         # CoreServices facade + Tokio runtime handle
│   │       ├── paths.rs       # Cross-OS app_data_dir & resource_dir resolver
│   │       ├── auth.rs        # Keyring + Google OAuth loopback (via `open` crate)
│   │       ├── pia.rs         # PIA SDK client, HTTP endpoints, realtime WebSocket hub
│   │       ├── db.rs          # rusqlite (bundled) + 10-table schema & migrations
│   │       ├── chart_history.rs
│   │       ├── market_ipc.rs
│   │       ├── market_fallback.rs  # Pure-Rust port dari python/orca_market (Binance/Yahoo/Stooq/Macro)
│   │       ├── piascript.rs
│   │       ├── kronos/        # Pure-Rust Candle inference (KronosTokenizer + Kronos Transformer + safetensors)
│   │       ├── footprint.rs
│   │       ├── maritime.rs
│   │       ├── flights.rs
│   │       ├── treasury.rs
│   │       ├── us_liquidity.rs
│   │       ├── sentiment.rs
│   │       ├── news_reader.rs
│   │       ├── private_analytics.rs
│   │       ├── discord_rpc.rs
│   │       ├── ai_credentials.rs
│   │       ├── ai_agent/      # OpenAI-compatible HTTP tool-calling runtime + MCP tools
│   │       ├── updater.rs     # Native release manifest checker (latest.json)
│   │       └── tls.rs
│   └── orca-app/              # eframe / egui 0.37 desktop application
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs        # eframe native launcher + icon + viewport setup
│           ├── app.rs         # OrcaApp state, event drain, global hotkeys, viewports
│           ├── theme.rs       # Bloomberg Black-Glass (Obsidian / Pitch-Black / Light) + egui-charts theme sync
│           ├── state/         # UI state stores (market, tabs, layout, paper, alerts, log)
│           ├── shell/         # TopBar, CommandBar, WorldClocks, FKeys, StatusLine, Modals, Inspector
│           ├── charts/        # egui-charts Datafeed adapter, overlays (PiaScript, Kronos, Positions), Footprint canvas
│           ├── views/
│           │   ├── monitor.rs     # F1 Monitor
│           │   ├── alpha.rs       # F2 ORCA Alpha workspace + docks + PiaScript editor + AI chat
│           │   ├── heatmap.rs     # F3 Market Heatmap
│           │   ├── global_map.rs  # F4 Unified GEOINT Map (walkers + 5 plugins + inspector)
│           │   ├── news.rs        # F5 News wire + reader + translator
│           │   ├── system_log.rs  # F6 System Log
│           │   ├── settings.rs    # F7 Settings (Theme, AI Providers, Auth, Discord RPC, Updater)
│           │   └── research.rs    # Private Research & Private Analytics command preview
│           ├── media/         # LiveTV HLS resolver + ffmpeg RGBA frame streamer + audio
│           └── detached.rs    # Detached chart windows via egui deferred viewports
├── src-tauri/                 # Legacy Tauri (referensi; dihapus saat M6 Cutover)
├── src/                       # Legacy React (referensi; dihapus saat M6 Cutover)
├── python/                    # Legacy Python market worker (referensi port; dihapus saat M6 Cutover)
└── runtime/                   # Legacy Python Kronos runtime (referensi parity test; dihapus saat M6 Cutover)
```

### 5.2 Concurrency & UI Update Model
- `OrcaApp` memiliki `Arc<tokio::runtime::Runtime>` (multi-thread) yang dipegang oleh `CoreServices`.
- Komunikasi **UI → Backend** menggunakan `Command` / async task spawning (`rt.spawn(...)`) tanpa pernah memanggil `block_on` di dalam `eframe::App::update`.
- Komunikasi **Backend → UI** menggunakan bounded `crossbeam_channel` atau `tokio::sync::mpsc::UnboundedReceiver` (`CoreEvent`) yang di-drain setiap frame pada awal `update()`, disertai panggilan `egui_ctx.request_repaint()` setiap kali batch tick/candle/news/frame video baru masuk.
- Realtime WebSocket ticks di-coalesce pada interval UI (~30–60 Hz) agar tidak memicu repaint berlebihan saat pasar volatil.

---

## 6. Detailed Subsystem Decisions

### 6.1 `orca-core`: Backend Extraction & Local SQLite
- **Decoupling Tauri:**
  - Semua `#[tauri::command]` di-unwrap menjadi method async/sync biasa pada `CoreServices` atau modulnya.
  - `tauri_plugin_opener::open_url` diganti dengan crate `open` (`open::that`).
  - `app.path().app_data_dir()` dan `resource_dir()` diganti `orca_core::paths::AppPaths` yang mempertahankan lokasi default eksisting (`dev.wign.orca.enterprise/pia-terminal.db` di Windows `%APPDATA%` dan Linux `$XDG_DATA_HOME`).
  - `tauri::WindowEvent::Destroyed` dipindah ke `eframe::App::on_exit` untuk graceful shutdown `TreasuryFeed`, `DiscordRpc`, `KronosRuntime`, `MarketWorker`, dan proses `ffmpeg` LiveTV.
- **Persistence (`rusqlite` dengan feature `bundled`):**
  - **Isolasi M0–M5 & Takeover M6 (Call Arsitek):** Selama masa transisi side-by-side (M0–M5), `orca-app` membuka database dev terisolasi (`pia-terminal-egui.db`, disalin satu kali dari `pia-terminal.db` jika ada) agar journal `WAL` tidak merusak `sql.js` milik Tauri. Pada M6 cutover, `orca-app` mengambil alih `pia-terminal.db` secara langsung dengan membuat backup `.pre-egui.bak` sebelum menaikkan skema.
  - **Migrasi Skema (`schema_version = 6`, Call Arsitek):** Mempertahankan 10 tabel eksisting (`schema_version`, `drawings`, `indicators`, `watchlists`, `chart_settings`, `alerts`, `paper_accounts`, `chart_layouts`, `user_profile`, `market_memory_episodes`). Migrasi data `drawings`, `indicators`, dan `chart_layouts` dari format KlineCharts ke `egui-charts` dilakukan **satu arah secara best-effort** (memetakan tool/indicator inti seperti trendline, horizontal line, fib, rect, EMA/SMA/RSI/MACD/BB), sambil menyimpan payload mentah KlineCharts di kolom arsip/JSON agar tidak ada data hilang.
  - Menyimpan preferensi UI sederhana (theme, pitch-black, active channel LiveTV, Discord RPC prefs, active universe) di tabel `chart_settings` / `user_profile` (menggantikan `localStorage` browser).
- **Native Auto-Updater (`crates/orca-core/src/updater.rs` — Keputusan User):**
  - Polling manifest `latest.json` pada `https://github.com/wignn/orca-enterprise-releases/releases/latest/download/latest.json` dengan verifikasi kriptografi **minisign** memakai `pubkey` eksisting yang kompatibel dengan `TAURI_SIGNING_PRIVATE_KEY`.
  - **Windows:** Mempertahankan kompatibilitas upgrade mulus dari instalasi Tauri v3.x (`dev.wign.orca.enterprise`) via NSIS quiet install + restart otomatis.
  - **Linux:** Cek manifest + verifikasi minisign + download binary/bundle rilis dan tampilkan aksi update/restart.

### 6.2 Charting Engine (`userFRM/egui-charts`) — Keputusan User
- **Dependensi & Kebijakan Fork (Keputusan User):** Memakai `userFRM/egui-charts` (`0.3.x` yang sesuai `egui 0.37`). Utamakan **unmodified upstream crate** ditambah custom overlay painter di atas rect chart; **pinned fork/patch** hanya diizinkan sebagai fallback terakhir jika pada audit M0 ternyata API koordinat/render publik yang dibutuhkan (mis. future-timestamp projection atau draggable SL/TP line) tidak diekspos upstream.
- **Adapter Data (`OrcaDatafeed`):**
  - Mengimplementasikan trait datafeed/source milik `egui-charts` dengan sumber utama **PIA candles** (`pia_get_candles` / binary candles) dan fallback otomatis **TradingView** (`tradingview_chart_candles`), termasuk progressive historical pagination saat user menggeser ke kiri dan live bar update dari WebSocket tick stream.
  - Menyediakan wrapper `CandleAggregator` (port dari `src/alpha/services/candle-engine.ts`) untuk membentuk bar realtime, menjaga precision per simbol (`instruments.rs`), dan menyediakan snapshot bar untuk PiaScript, Kronos, dan AI Agent.
- **Pemakaian di 3 Tempat:**
  1. **`F1` Monitor Quick Chart:** Instance `egui-charts` ringkas (candlestick + EMA20 + EMA50 + Volume + crosshair + timeframe selector + tombol detach).
  2. **`F2` ORCA Alpha Supercharts:** Multi-tab `egui-charts` penuh dengan drawing toolbar, 130+ built-in studies, replay mode, chart type selector, **Chart Snapshot** (rasterisasi chart/viewport ke PNG & clipboard), dan sinkronisasi drawing/indicator ke SQLite (`drawings` & `indicators` tables).
  3. **Detached Chart Windows (Keputusan User):** Untuk M6 cutover, fokus pada **single-chart detached window** native menggunakan `egui::Context::show_viewport_deferred` yang berbagi `CoreServices` dan tick feed secara langsung. Mode multi-layout (`chart-book`, `chart-book-tape`, `chart-quad`) ditunda pasca-cutover.
- **Custom Overlays & Tools di Atas `egui-charts`:**
  - **PiaScript Plots & Buy/Sell Signals:** Memanggil `orca_core::piascript` langsung di Rust dan mem-plot garis/marker hasil evaluasi ke chart.
  - **Kronos ML Forecast:** Memanggil `orca_core::kronos` dan menggambar proyeksi median/band probabilistik (`q10`/`q50`/`q90`) pada 12 bar ke depan di sisi kanan chart.
  - **Paper Trading Position Lines & Position Import/Export:** Garis horizontal Entry / SL / TP + badge unrealized PnL realtime, plus modal **Import/Export Positions** (parser teks/CSV broker & quick lot entry) dan tab **Stock Screener** di bottom dock `F2`.
  - **Footprint Chart Mode:** Untuk `BTCUSDT_SPOT`, `ETHUSDT_SPOT`, `SOLUSDT_SPOT` (`1m`/`5m`/`15m`) saat `footprint_preview_enabled`, tab chart dapat beralih dari `egui-charts` ke custom `egui::Painter` Footprint canvas (bid/ask cluster cells, imbalance highlight, volume profile, candle summary, cumulative delta) agar paritas penuh dengan mode Footprint eksisting.

### 6.3 Pure-Rust AI Agent, Sentinel & Committee Engine — Keputusan User
- Port langsung dari [agent-runtime.ts](file:///home/wign/Projects/orca-enterprise/src/alpha/services/agent-runtime.ts), [ai-mcp-engine.ts](file:///home/wign/Projects/orca-enterprise/src/alpha/services/ai-mcp-engine.ts), dan `useSentinelStore.ts` / `IntelligencePanel.tsx` ke `crates/orca-core/src/ai_agent/`:
  - **Provider Runtime:** HTTP client (`reqwest`) mendukung protokol OpenAI-compatible `chat/completions` dan `responses`, streaming SSE & non-streaming JSON, validasi HTTPS (atau explicit insecure HTTP allowance dari Settings), pembersihan tag `<think>/<thought>`, serta guard izin eksplisit (`assert_tool_permission`) untuk `draw_*`, `clear_chart_drawings`, dan `run_piascript_backtest`.
  - **Kredensial Provider:** Tetap menggunakan `ai_credentials.rs` di OS keyring.
  - **Tool Set:** Analisis teknikal (RSI14, EMA20/50/200, ATR14, pivot S/R), ringkasan orderbook & sentimen berita, pencarian kemiripan rezim pasar (*cosine similarity* atas vektor 7-dimensi dari tabel `market_memory_episodes`), eksekusi PiaScript backtest, permintaan Kronos forecast, serta proyeksi drawing langsung ke instance `egui-charts` aktif via event channel.
  - **Autonomous Sentinel & AI Committee / Risk Verdict (Wajib M6):** Background scanner confluence tiap 30 detik pada watchlist terpilih, engine verdict risiko (`APPROVED` / `CAUTION` / `VETOED`), kartu trade-plan terstruktur di `IntelligencePanel`, serta notifikasi desktop/audio.

### 6.4 Unified Global Geospatial Map (`F4`) — Keputusan User
- Mengimplementasikan seluruh spesifikasi [2026-11-29-unified-geoint-map-design.md](file:///home/wign/Projects/orca-enterprise/docs/superpowers/specs/2026-11-29-unified-geoint-map-design.md) secara native di `crates/orca-app/src/views/global_map.rs`:
  - **Basemap:** Crate **`walkers` (`>= 0.65`, `egui 0.37`)** memakai dark XYZ raster tile source (CartoDB Dark Matter / OSM fallback) dengan disk cache lokal. Jika offline / tile gagal dimuat, otomatis merender coastline/poligon negara dari file `world-countries.json` yang di-embed (`include_str!`).
  - **5 Custom `walkers::Plugin` Layers via `egui::Painter`:**
    1. `Chokepoints`: 9 selat strategis dengan ring marker amber & label kode.
    2. `Shipping Lanes`: garis putus-putus cyan luminous untuk 5 rute pelayaran utama.
    3. `Vessels AIS`: data dari `orca_core::maritime`, warna sesuai kategori (Tanker amber, Cargo cyan, Passenger hijau, lainnya abu-abu), filter kategori & pencarian instan (MMSI/nama/IMO/callsign).
    4. `Flights ADS-B`: data dari `orca_core::flights` (OpenSky + local cache), ikon pesawat terarah sesuai sudut `heading`.
    5. `Macro Choropleth`: poligon negara dari `world-countries.json` + dataset makro (GDP Growth, CPI Inflation, Policy Rate, Unemployment) dengan fill transparan 0.25–0.35.
  - **Interaksi:** Top geopolitical toolbar (toggle 5 layer + filter kapal + dropdown metrik makro), live lat/lon cursor readout, hit-testing klik objek → **Right Contextual Inspector Dock**.

### 6.5 LiveTV In-App Native Video (`F1`) — Keputusan User (Opsi B + Distribusi A)
- Menggantikan YouTube iframe di [LiveTV.tsx](file:///home/wign/Projects/orca-enterprise/src/components/LiveTV.tsx) di `crates/orca-app/src/media/live_tv.rs`:
  - **Preset Direct HLS `.m3u8` & Custom URL (Keputusan User):** Mengganti 4 preset bawaan menjadi **URL publik HLS `.m3u8` langsung** (mis. DW News, Sky/Al Jazeera/Bloomberg/France24/NHK publik HLS) agar langsung berjalan andal hanya dengan **`ffmpeg` yang di-bundle sebagai sidecar** tanpa ketergantungan/kerapuhan extractor YouTube. User tetap dapat memasukkan custom URL (`.m3u8`/HTTP langsung, atau URL YouTube bila `yt-dlp` tersedia di `PATH`).
  - **Stream Resolver:** URL `.m3u8`/HTTP langsung diteruskan ke `ffmpeg`; untuk custom URL YouTube, cek `yt-dlp` di `PATH` (timeout 15 detik) dan tampilkan tombol buka di browser eksternal bila `yt-dlp` tidak terpasang.
  - **Video Decoder (Subprocess Pipe — Call Arsitek):** Menjalankan `ffmpeg` (sidecar ter-bundle atau `PATH`) dengan output raw RGBA ke `stdout` pada resolusi panel terkontrol (`640x360` @ `24 fps`) ke `Arc<Mutex<Option<VideoFrame>>>` (drop-oldest) → upload ke satu `egui::TextureHandle` (`TextureOptions::LINEAR`).
  - **Audio Output (Call Arsitek):** Default muted saat start. Saat di-unmute, audio stream dimainkan lewat output audio native (`rodio`/`cpal` atau pipe PCM terpisah) dengan toggle mute instan tanpa restart video.
  - **Lifecycle & Resilience:** Proses `ffmpeg`/`yt-dlp` otomatis di-`kill` & `wait` saat ganti channel, stop, view tidak aktif (saat muted), atau aplikasi exit.

### 6.6 Terminal Shell, Navigation, Theme & Views Lainnya
- **Window Chrome (Keputusan User):** Menggunakan **native OS titlebar/decorations** standar (`decorations: true`) di Linux & Windows (menggantikan frameless custom `TitleBar.tsx` Tauri) agar integrasi window manager, snap, maximize, dan HiDPI stabil di kedua OS.
- **Shell Global:**
  - `TopBar` + `CommandBar` (shortcut `/` atau `` ` ``, alias simbol seperti `GOLD`→`XAUUSD`, `NAS`→`FH_NAS100`, command navigasi `MON`, `ALPHA`, `HEATMAP`, `MAP`, `NEWS`, `LOG`, `SET`, serta private analytics commands).
  - `WorldClocks` (9 hub finansial: NY, LDN, DXB, BOM, SIN, HK, TYO, SYD, UTC) + `FKeys` bar (`F1`–`F7` + `Research` bila aktif) + `StatusLine` + `UpdateBanner` + `Alert` toast/audio notifications (`rodio`).
  - `InstrumentInspector` side drawer saat simbol diinspeksi.
- **Theme System (Call Arsitek):**
  - Mendukung 3 mode persisten (`Obsidian Dark` default, `Pitch-Black Dark`, `Light`, plus opsi `System` follow OS) dengan palet warna Bloomberg Black-Glass (`#08090b`, `#101215`, accent amber `#ff9e32`, bull/bear hijau/merah) yang disinkronkan antara `egui::Visuals` dan `egui_charts::Theme`.
- **Views Tambahan (`F3`, `F5`, `F6`, `F7`, Research):**
  - `F3` Heatmap: Treemap/grid interaktif multi-asset (`egui::Painter`) dengan warna berbasis perubahan % 24h; klik simbol langsung berpindah ke `F2` Alpha pada simbol tersebut.
  - `F5` News & SocialFeed: Institutional wire dengan filter konteks simbol/pencarian, modal **News Reader** (`orca_core::news_reader` fetch + detect locale + translate), serta panel **SocialFeed** (`pia_get_social_posts`, wajib M6).
  - `F6` System Log: Virtualized log table (ring buffer) dengan filter level & copy.
  - `F7` Settings: Pengaturan Theme, Auth Google Sign-In/Out, AI Provider API keys/endpoint, Discord RPC toggle, Audio alert config, dan App Updater.
  - Private Research & Private Analytics Preview: Tetap di-gate oleh `private_research_enabled()` / `private_analytics_enabled()` di `orca-core`.

### 6.7 Migrasi Python Sidecars ke Native Rust (`Zero-Python`) & Inventaris Sidecar Tersisa — Keputusan User (Opsi A)

1. **`orca-market-worker` → `crates/orca-core/src/market_fallback.rs`:**
   - Mem-port seluruh [python/orca_market/macro.py](file:///home/wign/Projects/orca-enterprise/python/orca_market/macro.py) (243 baris dataset makro G20/ASEAN) dan [python/orca_market/runtime.py](file:///home/wign/Projects/orca-enterprise/python/orca_market/runtime.py) (816 baris client Binance REST, Yahoo Finance, Stooq, Fear & Greed) langsung ke pure Rust (`reqwest` + `serde_json`). Tidak ada lagi proses child Python maupun PyInstaller.
2. **`kronos-runtime` → `crates/orca-core/src/kronos/` (Hugging Face `candle`):**
   - Mem-port forward-pass [runtime/kronos/module.py](file:///home/wign/Projects/orca-enterprise/runtime/kronos/module.py) dan [runtime/kronos/kronos.py](file:///home/wign/Projects/orca-enterprise/runtime/kronos/kronos.py) (~974 baris PyTorch: `KronosTokenizer` + `BSQuantizer` + `TransformerBlock` + `RMSNorm` + `HierarchicalEmbedding` + `DependencyAwareLayer` + `DualHead` + sampling loop 6 trajectories × 12 horizon bars) ke pure Rust memakai `candle-core` + `candle-nn` + `safetensors`.
   - Memuat bobot `NeoQuasar/Kronos-base` (~409 MB) dan `NeoQuasar/Kronos-Tokenizer-base` (~15,8 MB) secara lokal dengan verifikasi SHA-256 sesuai [runtime/model-manifest.json](file:///home/wign/Projects/orca-enterprise/runtime/model-manifest.json) (download otomatis terverifikasi ke cache lokal saat pertama dipakai, atau membaca cache/bundle lokal yang sudah ada).
   - **Verifikasi Numerical Parity (Wajib M2):** Sebelum menghapus `runtime/` di M6, jalankan fixture uji dengan input candle dan seed yang sama untuk membandingkan output tensor/forecast `candle` terhadap referensi PyTorch (toleransi `f32` ketat).
   - Mendukung eksekusi pada thread worker khusus dengan pelepasan model otomatis saat idle (`kronos_release_idle`) seperti perilaku sebelumnya.

| Sidecar Tersisa | Sumber & Protokol | Peran | Packaging Windows (M6) | Packaging Linux (M6) |
|---|---|---|---|---|
| **`ffmpeg`** | Binary CLI `ffmpeg` via stdout raw RGBA pipe | Decoder video/audio in-app untuk 4 preset HLS `.m3u8` LiveTV `F1` | Di-bundle sebagai sidecar release (termasuk notice lisensi FFmpeg) | Di-bundle sebagai sidecar atau fallback ke `/usr/bin/ffmpeg` sistem |
| **`yt-dlp` (Opsional)** | Binary CLI `yt-dlp -g` | Hanya untuk custom URL YouTube di LiveTV `F1` | Tidak di-bundle; deteksi otomatis di `PATH` dengan fallback buka browser | Tidak di-bundle; deteksi otomatis di `PATH` dengan fallback buka browser |

---

## 7. Phased Migration Milestones & Cutover

1. **M0 — Workspace Scaffold, `orca-core` Extraction, Pure-Rust Market Fallback & `egui-charts` API Check:** Setup Cargo workspace (`orca-core` + `orca-app`), ekstrak modul backend bebas `tauri::*`, port `python/orca_market` ke `market_fallback.rs` (zero Python untuk market/macro), `rusqlite` 10-tabel dengan dev DB terisolasi (`pia-terminal-egui.db`), cross-OS keyring, `eframe 0.37` shell dengan native OS titlebar + Google OAuth login & theme tokens, serta audit API `egui-charts` untuk overlay hooks. *Gate: `cargo test --workspace` hijau & app bisa login dan menerima ticks PIA di Linux & Windows.*
2. **M1 — `F1` Monitor + `egui-charts` Quick Chart + LiveTV Native (Direct HLS):** Watchlist/Cross-Asset, Orderbook L2 + Depth Chart, `egui-charts` live candlestick + EMA20/50 + Volume, News wire, Macro Calendar, US Liquidity, Fear & Greed, Market Movers, dan LiveTV native video pipeline (4 preset HLS `.m3u8` + `ffmpeg` pipe + optional `yt-dlp`).
3. **M2 — `F2` ORCA Alpha Supercharts + PiaScript + Pure-Rust Kronos (`candle`) + Footprint + Paper Trading:** Multi-tab `egui-charts` workspace, migrasi satu arah & persistensi drawings/indicators ke SQLite, PiaScript editor & overlay/backtest, **port `kronos-runtime` ke pure Rust `candle` (`safetensors` + numerical parity check)** & Kronos forecast overlay, Footprint canvas mode, Paper Trading + position overlays + **Import/Export Positions modal**, **Stock Screener** bottom dock, **Chart Snapshot PNG/clipboard**, Alerts, Replay, dan single-chart Detached Viewports.
4. **M3 — Pure-Rust AI Agent, MCP Engine, Autonomous Sentinel & Committee:** Port `agent-runtime`, `ai-mcp-engine`, dan `useSentinelStore`/`IntelligencePanel` ke `orca-core` + `orca-app` (chat AI, tool execution ke `egui-charts` drawings/PiaScript/Kronos/market memory, background confluence scanner 30 detik, risk verdict `APPROVED`/`CAUTION`/`VETOED`).
5. **M4 — `F3` Heatmap & `F4` Unified Global Map (`walkers`):** Treemap heatmap `F3` dan peta GEOINT `F4` lengkap 5 layer + offline GeoJSON fallback + Right Contextual Inspector.
6. **M5 — `F5` News Reader + SocialFeed, `F6` System Log, `F7` Settings, Instrument Inspector, Private Research/Analytics, & Minisign Auto-Updater:** Paritas penuh seluruh view, modal, keyboard shortcuts, Discord RPC, dan `updater.rs` (verifikasi minisign `latest.json` + quiet NSIS upgrade untuk Windows Tauri v3.x).
7. **M6 — Verification & Tauri/React/Python Cutover:** Uji lintas OS (Linux & Windows), verifikasi takeover & backup `pia-terminal.db` + keyring eksisting + seamless upgrade dari Tauri v3.x + Kronos parity, lalu hapus `src-tauri/`, `src/`, `python/`, `runtime/`, `package.json`, `bun.lock`, `vite.config.ts`, `tsconfig.json`, `index.html`, dan perbarui CI/release packaging (Windows NSIS + `ffmpeg`; Linux binary + `ffmpeg` — 100% zero-Python).

---

## 8. Decision Attribution & What Is Left to the Builder

### Keputusan User
- Migrasi dari Tauri ke pure Rust `egui` dengan library chart **`https://github.com/userFRM/egui-charts`**.
- **Pendekatan 1:** Cargo workspace 2-crate side-by-side (`crates/orca-core` + `crates/orca-app`), hapus Tauri/React baru setelah paritas tercapai.
- **AI Agent:** Port ke pure Rust (tanpa LangChain/JS), termasuk Autonomous Sentinel & AI Committee/Risk Verdict.
- **Global Map `F4`:** Memakai crate `walkers` (`egui 0.37`) + 5 layer overlay custom.
- **LiveTV `F1`:** Native in-app video (Opsi B) dengan 4 preset diganti ke direct public HLS `.m3u8` + bundle `ffmpeg` sidecar (`yt-dlp` opsional di `PATH` untuk custom YouTube URL).
- **Cakupan M6 & Penyederhanaan:** Paritas penuh 7 view (`F1`–`F7`) + Sentinel/Committee, SocialFeed, Stock Screener, Import/Export Positions, dan Chart Snapshot; titlebar memakai native OS (`decorations: true`) dan Detached Window mulai dari single-chart dulu (multi-layout pasca-cutover).
- **Auto-Updater:** Native Rust `updater.rs` dengan verifikasi `minisign` & upgrade mulus dari Windows Tauri v3.x via `latest.json` + quiet NSIS.
- **Kebijakan `egui-charts`:** Utamakan unmodified upstream + custom overlay painter; izinkan pinned fork hanya sebagai fallback terakhir jika API koordinat/render tidak diekspos.
- **Target OS & Zero-Python Sidecars (Opsi A):** Linux + Windows first-class; kedua sidecar Python (`orca-market-worker` & `kronos-runtime`) di-port ke pure Rust (`reqwest` + Hugging Face `candle` `safetensors`), menyisakan hanya `ffmpeg` sebagai sidecar untuk LiveTV.

### Calls Arsitek (Bisa Dikoreksi User)
- **Coexistence DB M0–M5 & Migrasi Skema:** Selama M0–M5, `orca-app` menggunakan `pia-terminal-egui.db` terisolasi agar WAL tidak mengganggu `sql.js` Tauri; pada M6 melakukan one-way takeover atas `pia-terminal.db` (dengan backup `.pre-egui.bak`) dan migrasi best-effort satu arah `schema_version = 6` dari format KlineCharts ke `egui-charts` sambil menyimpan payload mentah di kolom arsip.
- **LiveTV decoder:** Memakai subprocess `ffmpeg` pipe raw RGBA ke `egui::TextureHandle` (bukan linking C-ABI `libav`/`gstreamer`) + audio playback terpisah.
- **Persistence:** Pengganti `sql.js` memakai `rusqlite` (`bundled`).
- **Detached Chart Windows:** Memakai native `egui::Context::show_viewport_deferred`.
- **Custom Canvas:** Memakai `egui::Painter` khusus untuk mode Footprint (`F2`) dan Heatmap treemap (`F3`).

### Diserahkan ke Builder (Implementation Details)
- Pembagian internal modul & struct state di dalam `crates/orca-app/src/state/`.
- Pilihan detail crate pendukung kecil (mis. `egui_dock` vs custom split-panel layout untuk `F1`/`F2`, `rodio` vs `cpal` untuk audio alert & LiveTV audio, `geojson` parser crate untuk `world-countries.json`).
- Detail exact API binding ke versi terbaru `userFRM/egui-charts` dan `walkers >= 0.65` saat `cargo update` dijalankan di M0 (termasuk fitur Cargo dan trait signatures spesifik versi tersebut).
- Konfigurasi bundling/packaging akhir pada M6 (`cargo-packager` / NSIS script untuk Windows & AppImage/tarball untuk Linux).
