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
