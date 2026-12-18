<p align="center">
  <img src="crates/orca-app/assets/login-bg.jpg" alt="ORCA Enterprise Terminal backdrop" width="100%" />
</p>

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="crates/orca-app/assets/icon-light.png" />
    <source media="(prefers-color-scheme: light)" srcset="crates/orca-app/assets/icon.png" />
    <img src="crates/orca-app/assets/icon.png" alt="ORCA Enterprise logo" width="68" height="68" />
  </picture>
  <h1>ORCA Enterprise</h1>
  <p>
    Native Rust desktop trading and macro intelligence terminal built on <code>egui</code>, <code>eframe</code>, and <code>egui-charts</code>, connected to the ORCA / PIA Production Engine.
  </p>
  <p>
    <a href="https://github.com/wignn/orca/releases/latest">
      <img src="https://img.shields.io/github/v/release/wignn/orca?style=flat-square&color=111827&label=release" alt="Latest release" />
    </a>
    <a href="https://github.com/wignn/orca/actions/workflows/ci.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/wignn/orca/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" />
    </a>
    <a href="https://github.com/wignn/orca/actions/workflows/release.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/wignn/orca/release.yml?branch=main&style=flat-square&label=Release" alt="Release workflow status" />
    </a>
    <a href="https://github.com/wignn/orca/releases/latest">
      <img src="https://img.shields.io/badge/Windows%20x64-NSIS%20%26%20Portable-111827?style=flat-square" alt="Windows x64 NSIS and Portable" />
    </a>
  </p>
  <p>
    <a href="https://github.com/wignn/orca/releases/latest">Download Latest Release</a>
    &nbsp;·&nbsp;
    <a href="CHANGELOG.md">Changelog</a>
    &nbsp;·&nbsp;
    <a href="https://github.com/wignn/orca/actions">Build History</a>
  </p>
</div>

## Tech Stack

<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.95%2B-111827?style=for-the-badge&logo=rust&logoColor=F97316" alt="Rust 1.95+" />
  <img src="https://img.shields.io/badge/egui%20%2F%20eframe-0.37-111827?style=for-the-badge&logo=wgpu&logoColor=38BDF8" alt="egui and eframe 0.37" />
  <img src="https://img.shields.io/badge/Tokio-Async%20Runtime-111827?style=for-the-badge&logo=rust&logoColor=E5E7EB" alt="Tokio async runtime" />
  <img src="https://img.shields.io/badge/SQLite-Bundled-111827?style=for-the-badge&logo=sqlite&logoColor=60A5FA" alt="SQLite bundled" />
  <img src="https://img.shields.io/badge/TradingView-Market%20Feed-111827?style=for-the-badge&logo=tradingview&logoColor=FFFFFF" alt="TradingView market feed" />
  <img src="https://img.shields.io/badge/FFmpeg-Live%20TV-111827?style=for-the-badge&logo=ffmpeg&logoColor=4ADE80" alt="FFmpeg Live TV" />
  <img src="https://img.shields.io/badge/Google-OAuth%202.0-111827?style=for-the-badge&logo=google&logoColor=FFFFFF" alt="Google OAuth 2.0" />
  <img src="https://img.shields.io/badge/Discord-Rich%20Presence-111827?style=for-the-badge&logo=discord&logoColor=818CF8" alt="Discord Rich Presence" />
  <img src="https://img.shields.io/badge/GitHub%20Actions-CI%2FCD-111827?style=for-the-badge&logo=githubactions&logoColor=60A5FA" alt="GitHub Actions CI/CD" />
  <img src="https://img.shields.io/badge/Bun-Release%20Scripts-111827?style=for-the-badge&logo=bun&logoColor=FBF0DF" alt="Bun release tooling" />
</p>

ORCA Enterprise compiles to a standalone native desktop binary (`orca-app`) with no Electron shell, no WebView, and no Python runtime. Networking uses `reqwest` with `rustls` and `aws-lc-rs`, local state lives in a bundled `rusqlite` database, and session credentials stay in the OS keyring.

| Layer | Location | Responsibility |
| --- | --- | --- |
| Desktop UI | `crates/orca-app` | `egui` / `eframe` 0.37 shell, `egui-charts` supercharts, borderless window chrome, detached chart windows, themes |
| Core Engine | `crates/orca-core` | `pia-sdk` gateway, `tradingview-rs` feeds, AI agent loop, SQLite storage, OS keyring auth, Discord RPC, Minisign updater |
| Media Sidecars | `scripts/bundle-media-bins.ps1` | SHA-256 verified bundling for optional `ffmpeg.exe`, `ffplay.exe`, and `yt-dlp.exe` Live TV playback |
| Packaging & CI | `scripts/`, `.github/workflows/` | NSIS user-mode installer, portable ZIP, Minisign artifact signing, `latest.json` updater manifest generation |

## Workspaces (`F1` to `F7`)

| Shortcut | Workspace | What it includes |
| --- | --- | --- |
| `F1` / `Ctrl+1` | **Monitor** | Multi-asset watchlist and cross-asset matrix, quick chart, institutional news wire, Live TV player, trade tape, mini heatmap, orderbook depth, Fear & Greed, Tick Pulse, macro calendar, movers/breadth, and US Liquidity |
| `F2` / `Ctrl+2` | **Alpha** | Interactive multi-study charting, drawing tools, AI Agent (`Sentinel` confluence and `Deep` committee review), PiaScript editor, alerts, paper trading, screener, replay mode, and detached chart windows |
| `F3` / `Ctrl+3` | **Heatmap** | Zoomable multi-market treemap covering US Tech & S&P, Crypto 25, Forex & Metals, Global Indices, IDX, and Live Feed |
| `F4` / `Ctrl+4` | **Global Map** | Keyless interactive map for geopolitical zones, maritime chokepoints, vessel tracking, and flight activity |
| `F5` / `Ctrl+5` | **News** | Institutional news wire with in-app article reader and auto-translation alongside an X / Twitter feed with an in-app media lightbox |
| `F6` / `Ctrl+6` | **System Log** | Live terminal event stream and gateway diagnostics log |
| `F7` / `Ctrl+7` / `Ctrl+,` | **Settings** | Theme presets (`Dark`, `Light`, `System`, `Obsidian`, `PitchBlack`), AI provider credentials, Discord Rich Presence, translation locale, and signed auto-updates |

## Download and Installation (Windows x64)

Prebuilt binaries are published on the [GitHub Releases](https://github.com/wignn/orca/releases/latest) page:

- **NSIS Installer** (`ORCA-Enterprise_<version>_x64-setup.exe`): user-mode install into `%LOCALAPPDATA%\ORCA Enterprise` with bundled `ffmpeg.exe`, `ffplay.exe`, and `yt-dlp.exe` sidecars, Start Menu and Desktop shortcuts, and Minisign-verified in-app update support.
- **Portable Archive** (`ORCA-Enterprise_<version>_windows-x86_64-portable.zip`): self-contained directory that runs directly without installation.
- **Verification Files**: every release ships with `SHA256SUMS.txt`, an installer `.sig` Minisign signature, and `latest.json`.

Verify a downloaded installer signature locally against the embedded Minisign public key:

```powershell
cargo run --release --locked -p orca-core --example orca-release-verify -- sig ORCA-Enterprise_<version>_x64-setup.exe ORCA-Enterprise_<version>_x64-setup.exe.sig
```

## Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+K` | Open symbol search dialog |
| `F1` to `F7` or `Ctrl+1` to `Ctrl+7` | Switch active workspace |
| `Ctrl+,` | Open Settings (`F7`) |
| `/` or `` ` `` | Focus top command bar |
| `F11` | Toggle fullscreen |
| `Esc` | Close active modal, lightbox, or side drawer |

## Build from Source

Requires Rust `1.95+` (edition 2021). Building Windows installers also uses NSIS (`makensis.exe`), and release manifest scripts use Bun.

```powershell
# Run the desktop terminal
cargo run --bin orca-app

# Check all targets and run unit + UI tests
cargo check --workspace --all-targets --locked
cargo test --workspace --locked

# Package portable ZIP, NSIS installer, and SHA256SUMS.txt
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/build-native-release.ps1 `
  -OutDir dist-native -Locked -BundleMedia -CreateZip -CreateInstaller -GenerateChecksums
```

Release automation script tests:

```powershell
bun test scripts/release-bump.test.ts scripts/generate-release-manifest.test.ts
```
