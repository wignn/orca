# ORCA Enterprise Terminal

Native Rust institutional desktop trading & macro intelligence terminal built with **egui / eframe** and **egui-charts**, connected to the **ORCA / PIA Production Engine**.

See [Changelog](CHANGELOG.md) for release history.

## Workspaces (`F1`–`F7`)

- **`F1` / `Ctrl+1` — Monitor**: Multi-asset watchlist & cross-asset matrix, quick chart, institutional news wire, Live TV, trade tape, mini heatmap, orderbook depth, Fear & Greed, Tick Pulse, macro calendar, movers/breadth, and US Liquidity.
- **`F2` / `Ctrl+2` — Alpha**: Interactive charting workspace with multi-study indicators, drawing tools, AI Agent (`Sentinel` confluence + `Deep` committee review), PiaScript editor, alerts, paper trading, screener, replay mode, and detached chart windows.
- **`F3` / `Ctrl+3` — Heatmap**: Interactive zoomable multi-market treemap (`US Tech & S&P`, `Crypto 25`, `Forex & Metals`, `Global Indices`, `IDX`, and `Live Feed`).
- **`F4` / `Ctrl+4` — Global Map**: Keyless interactive geopolitical, maritime chokepoint, vessel, and flight intelligence map.
- **`F5` / `Ctrl+5` — News**: Institutional news wire with in-app reader & auto-translation alongside X / Twitter feed with an in-app media lightbox.
- **`F6` / `Ctrl+6` — System Log**: Live terminal event and gateway log viewer.
- **`F7` / `Ctrl+7` / `Ctrl+,` — Settings**: Themes (`Dark`, `Light`, `System`, `Obsidian`, `PitchBlack`), AI provider credentials, Discord Rich Presence, news translation locale, and signed native auto-updates.

## Shortcuts

- `Ctrl+K` — Symbol Search dialog
- `F1`–`F7` / `Ctrl+1`–`7` — Switch workspace view
- `Ctrl+,` — Open Settings
- `/` or `` ` `` — Focus command bar
- `F11` — Toggle fullscreen
- `Esc` — Close active modal or side drawer

## Development & Packaging

```powershell
# Run the desktop terminal
cargo run --bin orca-app

# Run workspace checks & tests
cargo check --workspace --all-targets --locked
cargo test --workspace --locked

# Build Windows portable ZIP & NSIS installer
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/build-native-release.ps1 -OutDir dist-native -Locked -CreateZip -CreateInstaller -GenerateChecksums
```
