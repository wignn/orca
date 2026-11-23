#!/usr/bin/env python3
"""
Orca Enterprise - Unified Market Data Runtime
High-performance Python runtime for pulling real-time and historical market data:
- Crypto (Binance REST & WebSocket)
- Commodities & Forex (Gold/XAUUSD, Silver, Oil, FX Pairs, Indices via Yahoo Finance / Stooq)
- Orderbook Depth (Level-2 Bids & Asks)
- Real-time Trade Tape (Time, Side, Size, Price)
- Macroeconomic calendar requires a configured live provider
- Crypto Fear & Greed Sentiment Index
- Local SQLite / CSV / JSON persistence & CLI output

Can be used as a CLI tool or imported as a Python module:
    from orca_market import DataRuntime
    rt = DataRuntime()
    quote = rt.get_price("BTCUSDT")
"""

from __future__ import annotations

import argparse
import asyncio
import csv
import json
import os
import sqlite3
import sys
import time
import urllib.parse
import urllib.request
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Tuple, Union

# Set utf-8 output encoding for Windows terminals
if sys.platform == "win32" and hasattr(sys.stdout, "reconfigure"):
    try:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stderr.reconfigure(encoding="utf-8")
    except Exception:
        pass

# Optional rich formatting
try:
    from rich import print as rprint
    from rich.console import Console
    from rich.panel import Panel
    from rich.table import Table
    HAS_RICH = True
except ImportError:
    HAS_RICH = False

# Optional pandas support
try:
    import pandas as pd
    HAS_PANDAS = True
except ImportError:
    HAS_PANDAS = False

# Optional websockets support
try:
    import websockets
    HAS_WEBSOCKETS = True
except ImportError:
    HAS_WEBSOCKETS = False


# ---------------------------------------------------------------------------
# Data Models
# ---------------------------------------------------------------------------

@dataclass
class PriceQuote:
    symbol: str
    price: float
    change_24h_pct: float
    high_24h: float
    low_24h: float
    volume_24h: float
    timestamp: str
    provider: str

@dataclass
class Candle:
    time: int            # Epoch timestamp in seconds
    datetime_utc: str    # ISO format UTC
    open: float
    high: float
    low: float
    close: float
    volume: float

@dataclass
class OrderBookLevel:
    price: float
    size: float
    total: float

@dataclass
class OrderBook:
    symbol: str
    bids: List[OrderBookLevel]
    asks: List[OrderBookLevel]
    spread: float
    mid_price: float
    timestamp: str

@dataclass
class Trade:
    id: str
    time: str
    side: str            # "BUY" | "SELL"
    size: float
    price: float
    symbol: str

@dataclass
class MacroEvent:
    name: str
    currency: str
    impact: str          # "HIGH" | "MED" | "LOW"
    forecast: str
    previous: str
    actual: Optional[str]
    time_utc: str
    countdown_minutes: int

@dataclass
class FearGreed:
    score: int
    classification: str
    timestamp: str


# ---------------------------------------------------------------------------
# Symbol Resolution & Utilities
# ---------------------------------------------------------------------------

YAHOO_MAPPING = {
    "XAUUSD": "GC=F",
    "GOLD": "GC=F",
    "XAGUSD": "SI=F",
    "SILVER": "SI=F",
    "WTI": "CL=F",
    "BRENT": "BZ=F",
    "CRUDE": "CL=F",
    "EURUSD": "EURUSD=X",
    "GBPUSD": "GBPUSD=X",
    "USDJPY": "JPY=X",
    "AUDUSD": "AUDUSD=X",
    "USDCAD": "CAD=X",
    "USDCHF": "CHF=X",
    "SPX": "^GSPC",
    "NDX": "^IXIC",
    "DJI": "^DJI",
    "DXY": "DX-Y.NYB",
}

def is_crypto_symbol(sym: str) -> bool:
    clean = sym.upper().replace("/", "").replace("-", "").replace("_", "")
    if clean.endswith("USDT") or clean.endswith("BUSD") or clean.endswith("USDC") or clean.endswith("BTC"):
        return True
    if clean in {"BTC", "ETH", "SOL", "BNB", "XRP", "ADA", "DOGE", "AVAX", "LINK", "DOT"}:
        return True
    return False

def normalize_crypto_symbol(sym: str) -> str:
    clean = sym.upper().replace("/", "").replace("-", "").replace("_", "")
    if clean in {"BTC", "ETH", "SOL", "BNB", "XRP", "ADA", "DOGE", "AVAX", "LINK", "DOT"}:
        return f"{clean}USDT"
    return clean

def http_get_json(url: str, headers: Optional[Dict[str, str]] = None, timeout: float = 6.0) -> Any:
    h = {
        "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) OrcaDataRuntime/1.0",
        "Accept": "application/json",
    }
    if headers:
        h.update(headers)
    req = urllib.request.Request(url, headers=h)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


# ---------------------------------------------------------------------------
# DataRuntime Engine
# ---------------------------------------------------------------------------

class DataRuntime:
    """Core runtime engine for collecting institutional and retail market data."""

    def __init__(self, pia_engine_url: Optional[str] = None):
        self.pia_url = pia_engine_url or os.environ.get("PIA_ENGINE_URL", "http://127.0.0.1:8080")
        self.session_timeout = 6.0

    # -----------------------------------------------------------------------
    # Prices / Quotes
    # -----------------------------------------------------------------------

    def get_price(self, symbol: str) -> PriceQuote:
        """Fetch current price, 24h change, high, low, and volume for a symbol."""
        sym_clean = symbol.upper().strip()

        if is_crypto_symbol(sym_clean):
            norm = normalize_crypto_symbol(sym_clean)
            url = f"https://api.binance.com/api/v3/ticker/24hr?symbol={norm}"
            data = http_get_json(url, timeout=self.session_timeout)
            return PriceQuote(
                symbol=norm,
                price=float(data["lastPrice"]),
                change_24h_pct=float(data["priceChangePercent"]),
                high_24h=float(data["highPrice"]),
                low_24h=float(data["lowPrice"]),
                volume_24h=float(data["volume"]),
                timestamp=datetime.now(timezone.utc).isoformat(),
                provider="Binance",
            )
        else:
            # Commodity / Forex / Index via Yahoo Finance
            y_sym = YAHOO_MAPPING.get(sym_clean, sym_clean)
            url = f"https://query1.finance.yahoo.com/v8/finance/chart/{urllib.parse.quote(y_sym)}?interval=1d&range=2d"
            data = http_get_json(url, timeout=self.session_timeout)
            meta = data["chart"]["result"][0]["meta"]
            cur_p = float(meta.get("regularMarketPrice", 0.0))
            prev_close = float(meta.get("chartPreviousClose", cur_p))
            pct_chg = ((cur_p - prev_close) / prev_close * 100.0) if prev_close else 0.0

            return PriceQuote(
                symbol=sym_clean,
                price=cur_p,
                change_24h_pct=round(pct_chg, 2),
                high_24h=float(meta.get("regularMarketDayHigh", cur_p)),
                low_24h=float(meta.get("regularMarketDayLow", cur_p)),
                volume_24h=float(meta.get("regularMarketVolume", 0.0)),
                timestamp=datetime.now(timezone.utc).isoformat(),
                provider="YahooFinance",
            )

    def get_prices(self, symbols: List[str]) -> Dict[str, PriceQuote]:
        """Fetch quotes; never substitute a failed provider call with a zero price."""
        return {symbol: self.get_price(symbol) for symbol in symbols}

    # -----------------------------------------------------------------------
    # Candles / OHLCV
    # -----------------------------------------------------------------------

    def get_candles(self, symbol: str, timeframe: str = "1h", limit: int = 100) -> List[Candle]:
        """Fetch historical OHLCV candles."""
        sym_clean = symbol.upper().strip()

        if is_crypto_symbol(sym_clean):
            norm = normalize_crypto_symbol(sym_clean)
            tf_map = {
                "1m": "1m", "5m": "5m", "15m": "15m", "30m": "30m",
                "1h": "1h", "4h": "4h", "1d": "1d", "1w": "1w"
            }
            interval = tf_map.get(timeframe.lower(), "1h")
            url = f"https://api.binance.com/api/v3/klines?symbol={norm}&interval={interval}&limit={limit}"
            raw = http_get_json(url, timeout=self.session_timeout)

            candles = []
            for row in raw:
                # row: [open_time, open, high, low, close, volume, close_time, ...]
                ts_sec = int(row[0]) // 1000
                candles.append(Candle(
                    time=ts_sec,
                    datetime_utc=datetime.fromtimestamp(ts_sec, timezone.utc).strftime("%Y-%m-%d %H:%M:%S"),
                    open=float(row[1]),
                    high=float(row[2]),
                    low=float(row[3]),
                    close=float(row[4]),
                    volume=float(row[5]),
                ))
            return candles
        else:
            # Traditional finance via Yahoo Chart
            y_sym = YAHOO_MAPPING.get(sym_clean, sym_clean)
            tf_map = {
                "1m": ("1m", "1d"),
                "5m": ("5m", "5d"),
                "15m": ("15m", "5d"),
                "30m": ("30m", "1mo"),
                "1h": ("60m", "1mo"),
                "4h": ("60m", "3mo"),
                "1d": ("1d", "1y"),
            }
            interval, rng = tf_map.get(timeframe.lower(), ("60m", "1mo"))
            url = f"https://query1.finance.yahoo.com/v8/finance/chart/{urllib.parse.quote(y_sym)}?interval={interval}&range={rng}"
            data = http_get_json(url, timeout=self.session_timeout)
            res = data["chart"]["result"][0]
            timestamps = res.get("timestamp", [])
            indicators = res["indicators"]["quote"][0]
            opens = indicators.get("open", [])
            highs = indicators.get("high", [])
            lows = indicators.get("low", [])
            closes = indicators.get("close", [])
            volumes = indicators.get("volume", [])

            candles = []
            for i, ts in enumerate(timestamps):
                if opens[i] is None or closes[i] is None:
                    continue
                candles.append(Candle(
                    time=int(ts),
                    datetime_utc=datetime.fromtimestamp(ts, timezone.utc).strftime("%Y-%m-%d %H:%M:%S"),
                    open=round(float(opens[i]), 4),
                    high=round(float(highs[i]), 4),
                    low=round(float(lows[i]), 4),
                    close=round(float(closes[i]), 4),
                    volume=float(volumes[i] or 0),
                ))
            return candles[-limit:]

    def get_candles_df(self, symbol: str, timeframe: str = "1h", limit: int = 100):
        """Fetch candles directly as a Pandas DataFrame."""
        if not HAS_PANDAS:
            raise ImportError("pandas is not installed.")
        candles = self.get_candles(symbol, timeframe=timeframe, limit=limit)
        df = pd.DataFrame([asdict(c) for c in candles])
        df["datetime"] = pd.to_datetime(df["datetime_utc"])
        df.set_index("datetime", inplace=True)
        return df

    # -----------------------------------------------------------------------
    # Orderbook Depth (L2)
    # -----------------------------------------------------------------------

    def get_orderbook(self, symbol: str, depth: int = 20) -> OrderBook:
        """Fetch Level-2 order book with bids, asks, spread, and totals."""
        sym_clean = normalize_crypto_symbol(symbol.upper().strip())
        limit = min(max(depth, 5), 100)
        url = f"https://api.binance.com/api/v3/depth?symbol={sym_clean}&limit={limit}"
        data = http_get_json(url, timeout=self.session_timeout)

        bids = []
        tot_b = 0.0
        for p, s in data.get("bids", [])[:depth]:
            pf, sf = float(p), float(s)
            tot_b += sf
            bids.append(OrderBookLevel(price=pf, size=sf, total=round(tot_b, 4)))

        asks = []
        tot_a = 0.0
        for p, s in data.get("asks", [])[:depth]:
            pf, sf = float(p), float(s)
            tot_a += sf
            asks.append(OrderBookLevel(price=pf, size=sf, total=round(tot_a, 4)))

        top_bid = bids[0].price if bids else 0.0
        top_ask = asks[0].price if asks else 0.0
        spread = round(top_ask - top_bid, 4) if (top_bid and top_ask) else 0.0
        mid = round((top_bid + top_ask) / 2.0, 4) if (top_bid and top_ask) else 0.0

        return OrderBook(
            symbol=sym_clean,
            bids=bids,
            asks=asks,
            spread=spread,
            mid_price=mid,
            timestamp=datetime.now(timezone.utc).isoformat(),
        )

    # -----------------------------------------------------------------------
    # Recent Trades (Trade Tape)
    # -----------------------------------------------------------------------

    def get_recent_trades(self, symbol: str, limit: int = 30) -> List[Trade]:
        """Fetch real-time executed trades with side classification."""
        sym_clean = normalize_crypto_symbol(symbol.upper().strip())
        url = f"https://api.binance.com/api/v3/trades?symbol={sym_clean}&limit={min(limit, 100)}"
        raw = http_get_json(url, timeout=self.session_timeout)

        trades = []
        for r in reversed(raw):
            # isBuyerMaker == True means seller was the taker (SELL aggression)
            # isBuyerMaker == False means buyer was the taker (BUY aggression)
            side = "SELL" if r.get("isBuyerMaker") else "BUY"
            ts_sec = int(r["time"]) // 1000
            t_str = datetime.fromtimestamp(ts_sec, timezone.utc).strftime("%H:%M:%S")

            trades.append(Trade(
                id=str(r["id"]),
                time=t_str,
                side=side,
                size=round(float(r["qty"]), 4),
                price=float(r["price"]),
                symbol=sym_clean,
            ))
        return trades

    # -----------------------------------------------------------------------
    # Macroeconomic Calendar
    # -----------------------------------------------------------------------

    def get_macro_calendar(self, filter_impact: Optional[str] = None) -> List[MacroEvent]:
        """A live calendar provider is required; example fixtures are not market data."""
        raise NotImplementedError("Macro calendar requires a live provider")

    # -----------------------------------------------------------------------
    # Fear & Greed Sentiment
    # -----------------------------------------------------------------------

    def get_fear_greed(self) -> FearGreed:
        """Fetch current Crypto Fear & Greed sentiment index."""
        url = "https://api.alternative.me/fng/?limit=1"
        data = http_get_json(url, timeout=self.session_timeout)
        item = data["data"][0]
        ts_sec = int(item["timestamp"])
        dt_str = datetime.fromtimestamp(ts_sec, timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")

        return FearGreed(
            score=int(item["value"]),
            classification=item["value_classification"],
            timestamp=dt_str,
        )

    # -----------------------------------------------------------------------
    # Real-Time WebSocket Streaming
    # -----------------------------------------------------------------------

    async def stream_live_async(
        self,
        symbols: List[str],
        callback: Optional[Callable[[Dict[str, Any]], None]] = None,
        duration_seconds: Optional[int] = None,
    ):
        """Asynchronously stream live ticker and trade ticks over WebSocket."""
        if not HAS_WEBSOCKETS:
            raise ImportError("The 'websockets' package is required for real-time streaming.")

        norm_syms = [normalize_crypto_symbol(s).lower() for s in symbols]
        streams = "/".join([f"{s}@ticker" for s in norm_syms])
        url = f"wss://stream.binance.com:9443/ws/{streams}"

        start_time = time.time()
        async with websockets.connect(url) as ws:
            while True:
                if duration_seconds and (time.time() - start_time) > duration_seconds:
                    break
                try:
                    msg = await asyncio.wait_for(ws.recv(), timeout=2.0)
                    data = json.loads(msg)
                    payload = {
                        "symbol": data.get("s"),
                        "price": float(data.get("c", 0.0)),
                        "change_pct": float(data.get("P", 0.0)),
                        "high": float(data.get("h", 0.0)),
                        "low": float(data.get("l", 0.0)),
                        "volume": float(data.get("v", 0.0)),
                        "time": datetime.now(timezone.utc).strftime("%H:%M:%S.%f")[:-3],
                    }
                    if callback:
                        callback(payload)
                    else:
                        print(f"[{payload['time']}] {payload['symbol']:<8} "
                              f"Price: {payload['price']:>10.2f} "
                              f"24h: {payload['change_pct']:>+6.2f}% "
                              f"Vol: {payload['volume']:>12.2f}")
                except asyncio.TimeoutError:
                    continue

    def stream_live(
        self,
        symbols: List[str],
        callback: Optional[Callable[[Dict[str, Any]], None]] = None,
        duration_seconds: Optional[int] = None,
    ):
        """Synchronous wrapper to launch live WebSocket streaming."""
        asyncio.run(self.stream_live_async(symbols, callback=callback, duration_seconds=duration_seconds))

    # -----------------------------------------------------------------------
    # Export & Persistence (SQLite, CSV, JSON)
    # -----------------------------------------------------------------------

    def export_to_sqlite(self, data: List[Any], db_path: str = "market_data.sqlite", table_name: str = "records"):
        """Save any dataclass records into SQLite automatically."""
        if not data:
            return
        conn = sqlite3.connect(db_path)
        cur = conn.cursor()

        first = data[0]
        fields = asdict(first) if hasattr(first, "__dataclass_fields__") else first
        columns = list(fields.keys())

        col_defs = ", ".join([f'"{col}" TEXT' for col in columns])
        cur.execute(f'CREATE TABLE IF NOT EXISTS "{table_name}" ({col_defs})')

        placeholders = ", ".join(["?"] * len(columns))
        rows = [
            [str(v) if not isinstance(v, (int, float)) else v for v in (asdict(d) if hasattr(d, "__dataclass_fields__") else d).values()]
            for d in data
        ]
        cur.executemany(f'INSERT INTO "{table_name}" VALUES ({placeholders})', rows)
        conn.commit()
        conn.close()

    def export_to_csv(self, data: List[Any], csv_path: str):
        """Save dataclass records to CSV file."""
        if not data:
            return
        first = data[0]
        fields = asdict(first) if hasattr(first, "__dataclass_fields__") else first
        fieldnames = list(fields.keys())

        with open(csv_path, "w", newline="", encoding="utf-8") as f:
            writer = csv.DictWriter(f, fieldnames=fieldnames)
            writer.writeheader()
            for item in data:
                writer.writerow(asdict(item) if hasattr(item, "__dataclass_fields__") else item)

    def export_to_json(self, data: Any, json_path: str):
        """Save data to JSON file with indentation."""
        with open(json_path, "w", encoding="utf-8") as f:
            if isinstance(data, list):
                raw = [asdict(d) if hasattr(d, "__dataclass_fields__") else d for d in data]
            elif hasattr(data, "__dataclass_fields__"):
                raw = asdict(data)
            else:
                raw = data
            json.dump(raw, f, indent=2)


# ---------------------------------------------------------------------------
# CLI Rendering & Terminal Output
# ---------------------------------------------------------------------------

console = Console() if HAS_RICH else None

def render_prices(quotes: Dict[str, PriceQuote], output_json: bool = False):
    if output_json:
        print(json.dumps({k: asdict(v) for k, v in quotes.items()}, indent=2))
        return

    if HAS_RICH and console:
        table = Table(title="Live Market Quotes · Orca Data Runtime", header_style="bold cyan")
        table.add_column("Symbol", style="bold yellow")
        table.add_column("Price", justify="right")
        table.add_column("24h Change", justify="right")
        table.add_column("24h High", justify="right", style="dim")
        table.add_column("24h Low", justify="right", style="dim")
        table.add_column("24h Volume", justify="right")
        table.add_column("Provider", style="dim")

        for q in quotes.values():
            chg_style = "bold green" if q.change_24h_pct >= 0 else "bold red"
            table.add_row(
                q.symbol,
                f"{q.price:,.4f}" if q.price < 10 else f"{q.price:,.2f}",
                f"[{chg_style}]{q.change_24h_pct:+.2f}%[/{chg_style}]",
                f"{q.high_24h:,.2f}",
                f"{q.low_24h:,.2f}",
                f"{q.volume_24h:,.2f}",
                q.provider,
            )
        console.print(table)
    else:
        print(f"{'SYMBOL':<10} {'PRICE':>12} {'24H CHG':>10} {'24H HIGH':>12} {'24H LOW':>12} {'PROVIDER'}")
        print("-" * 75)
        for q in quotes.values():
            print(f"{q.symbol:<10} {q.price:>12.2f} {q.change_24h_pct:>+9.2f}% {q.high_24h:>12.2f} {q.low_24h:>12.2f} {q.provider}")

def render_candles(candles: List[Candle], symbol: str, tf: str, output_json: bool = False):
    if output_json:
        print(json.dumps([asdict(c) for c in candles], indent=2))
        return

    if HAS_RICH and console:
        table = Table(title=f"OHLCV Candles · {symbol} ({tf.upper()})", header_style="bold cyan")
        table.add_column("Time (UTC)", style="dim")
        table.add_column("Open", justify="right")
        table.add_column("High", justify="right", style="green")
        table.add_column("Low", justify="right", style="red")
        table.add_column("Close", justify="right", style="bold yellow")
        table.add_column("Volume", justify="right")

        for c in candles[-15:]:
            table.add_row(
                c.datetime_utc,
                f"{c.open:,.2f}",
                f"{c.high:,.2f}",
                f"{c.low:,.2f}",
                f"{c.close:,.2f}",
                f"{c.volume:,.2f}",
            )
        console.print(table)
        console.print(f"[dim]Showing latest {min(15, len(candles))} of {len(candles)} fetched bars.[/dim]")
    else:
        print(f"{'TIME (UTC)':<20} {'OPEN':>10} {'HIGH':>10} {'LOW':>10} {'CLOSE':>10} {'VOLUME':>12}")
        print("-" * 75)
        for c in candles[-15:]:
            print(f"{c.datetime_utc:<20} {c.open:>10.2f} {c.high:>10.2f} {c.low:>10.2f} {c.close:>10.2f} {c.volume:>12.2f}")

def render_orderbook(ob: OrderBook, depth: int = 10, output_json: bool = False):
    if output_json:
        print(json.dumps(asdict(ob), indent=2))
        return

    if HAS_RICH and console:
        table = Table(title=f"Level-2 Order Book · {ob.symbol} (Spread: {ob.spread})", header_style="bold cyan")
        table.add_column("Bid Size", justify="right", style="green")
        table.add_column("Bid Price", justify="right", style="bold green")
        table.add_column("Ask Price", justify="left", style="bold red")
        table.add_column("Ask Size", justify="left", style="red")

        show_n = min(depth, len(ob.bids), len(ob.asks))
        for i in range(show_n):
            b = ob.bids[i]
            a = ob.asks[i]
            table.add_row(f"{b.size:.4f}", f"{b.price:,.2f}", f"{a.price:,.2f}", f"{a.size:.4f}")
        console.print(table)
    else:
        print(f"ORDER BOOK: {ob.symbol} (Spread: {ob.spread}, Mid: {ob.mid_price})")
        print(f"{'BID SIZE':>10} {'BID PRICE':>12} | {'ASK PRICE':<12} {'ASK SIZE':<10}")
        print("-" * 50)
        show_n = min(depth, len(ob.bids), len(ob.asks))
        for i in range(show_n):
            b = ob.bids[i]
            a = ob.asks[i]
            print(f"{b.size:>10.4f} {b.price:>12.2f} | {a.price:<12.2f} {a.size:<10.4f}")

def render_tape(trades: List[Trade], output_json: bool = False):
    if output_json:
        print(json.dumps([asdict(t) for t in trades], indent=2))
        return

    if HAS_RICH and console:
        table = Table(title=f"Realtime Trade Tape · {trades[0].symbol if trades else ''}", header_style="bold cyan")
        table.add_column("Time", style="dim")
        table.add_column("Side", justify="center")
        table.add_column("Size", justify="right")
        table.add_column("Price", justify="right", style="bold yellow")

        for t in trades[:20]:
            side_style = "bold green" if t.side == "BUY" else "bold red"
            table.add_row(t.time, f"[{side_style}]{t.side}[/{side_style}]", f"{t.size:.4f}", f"{t.price:,.2f}")
        console.print(table)
    else:
        print(f"{'TIME':<10} {'SIDE':<6} {'SIZE':>10} {'PRICE':>12}")
        print("-" * 42)
        for t in trades[:20]:
            print(f"{t.time:<10} {t.side:<6} {t.size:>10.4f} {t.price:>12.2f}")

def render_macro(events: List[MacroEvent], output_json: bool = False):
    if output_json:
        print(json.dumps([asdict(e) for e in events], indent=2))
        return

    if HAS_RICH and console:
        table = Table(title="Global Macroeconomic Calendar", header_style="bold cyan")
        table.add_column("Countdown", justify="right", style="dim")
        table.add_column("Cur", justify="center", style="bold yellow")
        table.add_column("Macro Event", style="bold")
        table.add_column("Impact", justify="center")
        table.add_column("Actual", justify="right")
        table.add_column("Forecast", justify="right", style="dim")
        table.add_column("Previous", justify="right", style="dim")

        for e in events:
            cd = "RELEASED" if e.countdown_minutes <= 0 else f"{e.countdown_minutes // 60}h {e.countdown_minutes % 60}m"
            imp_style = "bold red" if e.impact == "HIGH" else "yellow" if e.impact == "MED" else "dim"
            act_style = "bold green" if e.actual else "dim"
            table.add_row(
                cd,
                e.currency,
                e.name,
                f"[{imp_style}]{e.impact}[/{imp_style}]",
                f"[{act_style}]{e.actual or '—'}[/{act_style}]",
                e.forecast,
                e.previous,
            )
        console.print(table)
    else:
        print(f"{'COUNTDOWN':<12} {'CUR':<4} {'MACRO EVENT':<32} {'IMPACT':<8} {'ACTUAL':>8} {'FCST':>8} {'PREV':>8}")
        print("-" * 85)
        for e in events:
            cd = "RELEASED" if e.countdown_minutes <= 0 else f"{e.countdown_minutes // 60}h {e.countdown_minutes % 60}m"
            print(f"{cd:<12} {e.currency:<4} {e.name:<32} {e.impact:<8} {e.actual or '—':>8} {e.forecast:>8} {e.previous:>8}")

def render_fear_greed(fg: FearGreed, output_json: bool = False):
    if output_json:
        print(json.dumps(asdict(fg), indent=2))
        return

    if HAS_RICH and console:
        color = "green" if fg.score >= 55 else "red" if fg.score <= 45 else "yellow"
        p = Panel(
            f"[bold {color}]Score: {fg.score}/100 · {fg.classification}[/bold {color}]\n"
            f"[dim]Updated: {fg.timestamp}[/dim]",
            title="Crypto Fear & Greed Sentiment",
            border_style=color,
        )
        console.print(p)
    else:
        print(f"Fear & Greed Index: {fg.score}/100 ({fg.classification}) - {fg.timestamp}")


# ---------------------------------------------------------------------------
# CLI Parser
# ---------------------------------------------------------------------------

def main():
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--json", action="store_true", help="Output raw JSON (ideal for scripting and piping)")
    common.add_argument("--save-csv", type=str, default="", help="Path to save output as CSV")
    common.add_argument("--save-json", type=str, default="", help="Path to save output as JSON file")
    common.add_argument("--save-db", type=str, default="", help="SQLite database path to append data")

    parser = argparse.ArgumentParser(
        description="Orca / PIA Unified Market Data Runtime CLI",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        parents=[common],
    )

    sub = parser.add_subparsers(dest="command", required=True)

    # Price / Quotes
    p_price = sub.add_parser("price", parents=[common], help="Get real-time quotes for one or more symbols")
    p_price.add_argument("symbols", nargs="+", help="Symbol names (e.g. BTCUSDT, ETH, XAUUSD, EURUSD)")

    # Candles / OHLCV
    p_candles = sub.add_parser("candles", parents=[common], help="Fetch OHLCV historical candles")
    p_candles.add_argument("symbol", help="Target symbol (e.g. BTCUSDT, XAUUSD)")
    p_candles.add_argument("--tf", "--timeframe", default="1h", help="Timeframe (1m, 5m, 15m, 1h, 4h, 1d)")
    p_candles.add_argument("--limit", type=int, default=100, help="Number of candles (default: 100)")

    # Orderbook
    p_book = sub.add_parser("orderbook", parents=[common], help="Fetch Level-2 order book depth")
    p_book.add_argument("symbol", help="Target symbol (e.g. BTCUSDT, ETHUSDT)")
    p_book.add_argument("--depth", type=int, default=15, help="Depth levels (default: 15)")

    # Trade Tape
    p_tape = sub.add_parser("tape", parents=[common], help="Fetch recent executed block trades")
    p_tape.add_argument("symbol", help="Target symbol (e.g. BTCUSDT)")
    p_tape.add_argument("--limit", type=int, default=30, help="Number of trades")

    # Macro Calendar
    p_macro = sub.add_parser("macro", parents=[common], help="Fetch global macroeconomic calendar")
    p_macro.add_argument("--impact", choices=["HIGH", "MED", "LOW"], default=None, help="Filter impact")

    # Fear & Greed
    sub.add_parser("fear-greed", parents=[common], help="Fetch Crypto Fear & Greed Index")

    # Real-time WebSocket Stream
    p_stream = sub.add_parser("stream", parents=[common], help="Live stream real-time prices & trades over WebSocket")
    p_stream.add_argument("symbols", nargs="+", help="Symbols to stream")
    p_stream.add_argument("--seconds", type=int, default=0, help="Stream duration in seconds (0 = forever)")

    args = parser.parse_args()
    rt = DataRuntime()

    try:
        if args.command == "price":
            quotes = rt.get_prices(args.symbols)
            render_prices(quotes, output_json=args.json)
            if args.save_csv:
                rt.export_to_csv(list(quotes.values()), args.save_csv)
            if args.save_json:
                rt.export_to_json({k: asdict(v) for k, v in quotes.items()}, args.save_json)
            if args.save_db:
                rt.export_to_sqlite(list(quotes.values()), args.save_db, "quotes")

        elif args.command == "candles":
            candles = rt.get_candles(args.symbol, timeframe=args.tf, limit=args.limit)
            render_candles(candles, args.symbol, args.tf, output_json=args.json)
            if args.save_csv:
                rt.export_to_csv(candles, args.save_csv)
            if args.save_json:
                rt.export_to_json(candles, args.save_json)
            if args.save_db:
                rt.export_to_sqlite(candles, args.save_db, f"candles_{args.symbol}_{args.tf}")

        elif args.command == "orderbook":
            ob = rt.get_orderbook(args.symbol, depth=args.depth)
            render_orderbook(ob, depth=args.depth, output_json=args.json)
            if args.save_json:
                rt.export_to_json(ob, args.save_json)

        elif args.command == "tape":
            trades = rt.get_recent_trades(args.symbol, limit=args.limit)
            render_tape(trades, output_json=args.json)
            if args.save_csv:
                rt.export_to_csv(trades, args.save_csv)
            if args.save_json:
                rt.export_to_json(trades, args.save_json)
            if args.save_db:
                rt.export_to_sqlite(trades, args.save_db, f"trades_{args.symbol}")

        elif args.command == "macro":
            events = rt.get_macro_calendar(filter_impact=args.impact)
            render_macro(events, output_json=args.json)
            if args.save_csv:
                rt.export_to_csv(events, args.save_csv)
            if args.save_json:
                rt.export_to_json(events, args.save_json)

        elif args.command == "fear-greed":
            fg = rt.get_fear_greed()
            render_fear_greed(fg, output_json=args.json)
            if args.save_json:
                rt.export_to_json(fg, args.save_json)

        elif args.command == "stream":
            dur = args.seconds if args.seconds > 0 else None
            rt.stream_live(args.symbols, duration_seconds=dur)

    except KeyboardInterrupt:
        print("\n[!] Stream stopped by user.")
    except Exception as e:
        print(f"Error executing command: {e}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
