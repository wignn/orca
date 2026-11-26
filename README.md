# ORCA Enterprise Terminal

Bloomberg-style institutional desktop terminal powered by **Tauri v2**, **React 19**, and **Lightweight Charts**, connected to the **ORCA / PIA Production Engine** (`433M+` historical ticks).

---

## Architecture & Features

- **Bloomberg Black-Glass Interface**:
  - **World Clocks**: 9 global financial hubs (`NY`, `LDN`, `DXB`, `BOM`, `SIN`, `HK`, `TYO`, `SYD`, `UTC`).
  - **Multi-Asset Realtime Matrix**: Realtime ticks across Crypto (`BTC`, `ETH`, `SOL`), Precious Metals (`Gold XAUUSD`, `XAUEUR`), Indices (`Nasdaq 100`, `S&P 500`), and FX (`EURUSD`, `USDJPY`, `GBPUSD`).
  - **Lightweight Charts Engine**: High-performance canvas with EMA20, EMA50, volume histogram, and dynamic sub-second tick interpolation.
  - **AI Quant Intelligence**: Probabilistic direction forecasts (`UP` / `DOWN` / `FLAT`), Expected Value (`EV`), calibration skill, and base-rate alignment.
  - **L2 Orderbook & Depth Chart**: Live bid/ask depth ladders with automatic wall detection.
  - **Institutional News Wire**: Direct feed from global macroeconomic & financial reporting services.
  - **Keyboard Navigation**:
    - `F1`: Monitor dashboard
    - `F2`: Quant model evaluation
    - `F3`: Execution & order routing
    - `F4`: Institutional news wire
    - `F5`: Realtime engine logs
    - `F6`: Statistical validation & consistency probes
    - `/` or `` ` ``: Focus command line prompt

---

## Development

```bash
# Install dependencies
bun install

# Run frontend in development mode
bun run dev

# Run desktop Tauri application in dev mode
bun run tauri dev
```

## Production Build

```bash
# Build native Windows installer / executable (.exe, .msi)
bun run tauri build
```

## Private F8 vessel map

Sign in and open **F8 → Vessel Map**. **Validation** remains available in F8. The detailed [OpenFreeMap](https://openfreemap.org/) basemap uses OpenStreetMap data and requires internet access but no key. If it is unavailable, F8 shows a bundled coastline overview with a retry button. The desktop requests only basemap assets directly from the provider; AIS reports and credentials are not attached to those requests.

For live vessel reports, get an [AIS Stream key](https://aisstream.io/account) and set `AISSTREAM_API_KEY` and `AISSTREAM_BOUNDS` in `~/pia-engine/infra/env/.env.maritime` on the VPS with permissions `0600`. This file is excluded from Git and Docker builds. Launch the private PIA Engine maritime service with `docker compose --env-file infra/env/.env.maritime -p pia-maritime -f infra/compose/prod.maritime.yml up --build -d --wait maritime` from the engine checkout after coverage and provider use are approved. Forward its loopback port `55478` to local loopback and set `ORCA_MARITIME_PREVIEW=1` before launching the desktop. Never put the key in the desktop app. AIS ship and cargo categories are vessel-reported; they are not actual cargo manifests.
