"""Persistent JSON-lines worker: one request and one response per line.

stdout is reserved for the protocol; diagnostics belong on stderr.
"""

import json
import sys
from dataclasses import asdict

from .runtime import DataRuntime
from .treasury import TreasuryFeed


def dispatch(runtime: DataRuntime, treasury: TreasuryFeed, request: dict):
    method = request.get("method")
    params = request.get("params", {})
    if not isinstance(params, dict):
        raise ValueError("params must be an object")
    if method == "ping":
        return {"status": "ready", "protocol": 1}
    if method == "treasury_us10y":
        return treasury.get()
    if method == "price":
        return asdict(runtime.get_price(params["symbol"]))
    if method == "prices":
        return {key: asdict(value) for key, value in runtime.get_prices(params["symbols"]).items()}
    if method == "candles":
        return [asdict(x) for x in runtime.get_candles(params["symbol"], params.get("timeframe", "1h"), params.get("limit", 100))]
    if method == "orderbook":
        return asdict(runtime.get_orderbook(params["symbol"], params.get("depth", 20)))
    if method == "tape":
        return [asdict(x) for x in runtime.get_recent_trades(params["symbol"], params.get("limit", 30))]
    if method == "fear_greed":
        return asdict(runtime.get_fear_greed())
    raise ValueError(f"Unknown method: {method}")


def main():
    runtime = DataRuntime()
    treasury = TreasuryFeed()
    try:
        for line in sys.stdin:
            request = None
            try:
                request = json.loads(line)
                if not isinstance(request, dict):
                    raise ValueError("request must be an object")
                response = {"id": request.get("id"), "ok": True, "data": dispatch(runtime, treasury, request)}
            except Exception as exc:
                response = {"id": request.get("id") if isinstance(request, dict) else None,
                            "ok": False, "error": str(exc)}
            print(json.dumps(response, ensure_ascii=False), flush=True)
    finally:
        treasury.close()


if __name__ == "__main__":
    main()
