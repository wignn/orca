"""US Treasury yield quote from the persistent tvscraper WebSocket session."""

from __future__ import annotations

import os
import threading
from datetime import datetime, timezone


class TreasuryFeed:
    SYMBOL = "TVC:US10Y"

    def __init__(self):
        self._lock = threading.Lock()
        self._first = threading.Event()
        self._client = None
        self._latest = None

    def _on_update(self, quote):
        if quote.last is None:
            return
        with self._lock:
            self._latest = {
                "symbol": "US10Y",
                "last": quote.last,
                "pct": quote.change_pct,
                "source": "TradingView",
                "provider_symbol": quote.symbol,
                "update_mode": quote.values.get("update_mode"),
                "delayed": quote.is_delayed,
                "received_at": quote.updated_at.isoformat(),
                "exchange_at": quote.exchange_time.isoformat() if quote.exchange_time else None,
            }
        self._first.set()

    def get(self, timeout: float = 8.0):
        if self._client is None:
            try:
                from tvscraper import QuoteStream, TradingViewClient
            except ImportError as exc:
                raise RuntimeError("Install tvscraper: python -m pip install -e https://github.com/Tekyyy/tvscraper.git") from exc
            self._client = TradingViewClient(auth_token=os.environ.get("TV_AUTH_TOKEN", "unauthorized_user_token"))
            self._stream = QuoteStream(self._client, [self.SYMBOL], on_update=self._on_update)
            self._client.start()
        self._first.wait(timeout)
        with self._lock:
            if self._latest is None:
                raise TimeoutError(f"No {self.SYMBOL} quote received within {timeout}s")
            latest = dict(self._latest)
        timestamp = latest["exchange_at"] or latest["received_at"]
        latest["stale"] = (datetime.now(timezone.utc) - datetime.fromisoformat(timestamp)).total_seconds() > 120
        return latest

    def close(self):
        if self._client is not None:
            self._client.stop()
            self._client = None
